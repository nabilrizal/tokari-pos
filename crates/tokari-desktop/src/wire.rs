//! Connects the window's callbacks to the channel the worker reads.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use slint::ComponentHandle;
use tokari_core::{ROUND_TO, SetupInput, StoreProfile};
use tokari_domain::parse_decimal;
use tokari_domain::{Money, format_rupiah, parse_amount};

use crate::app::{Intent, drawer_count};
use crate::ui::{HelpBlock, MainWindow};
use crate::worker::Msg;
use crate::{guide, ui_intent};

/// Change shown while the cashier types the amount.
fn change_for(total: &str, amount: &str) -> String {
    let (Some(total), Some(paid)) = (parse_amount(total), parse_amount(amount)) else {
        return String::new();
    };
    match paid.checked_sub(total) {
        Some(change) if change >= 0 => format!("Kembali Rp {}", format_rupiah(Money(change))),
        _ => String::new(),
    }
}

/// One visible character. Slint sends function and arrow keys as private-use
/// code points and Enter, Tab and the like as control characters.
fn is_printable(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(c), None) if !c.is_control() && c != ' ' && !('\u{e000}'..='\u{f8ff}').contains(&c)
    )
}

/// A file dialog that belongs to the window, so it cannot hide behind it.
fn dialog(ui: &MainWindow, title: &str) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .set_title(title)
        .set_parent(&ui.window().window_handle())
}

/// Starts in the chosen folder, or else where this PC keeps its copies, which
/// is otherwise hard to find.
pub fn pick_backup_file(ui: &MainWindow) -> Option<PathBuf> {
    let folder = PathBuf::from(ui.get_backup_folder().as_str());
    let local = PathBuf::from(ui.get_backup_local_path().as_str());
    let mut picker = dialog(ui, "Pilih berkas backup").add_filter("Backup Tokari", &["db"]);
    if let Some(start) = [folder, local].into_iter().find(|d| d.is_dir()) {
        picker = picker.set_directory(start);
    }
    picker.pick_file()
}

fn printer_of(ui: &MainWindow) -> tokari_core::PrinterConfig {
    ui_intent::printer_config(
        ui.get_printer_kind(),
        &ui.get_printer_name(),
        &ui.get_printer_host(),
        &ui.get_printer_port(),
        ui.get_printer_paper(),
    )
}

fn store_of(ui: &MainWindow) -> StoreProfile {
    StoreProfile {
        name: ui.get_store_name().into(),
        address: ui.get_address().into(),
        terminal: ui.get_terminal().into(),
        require_shift: ui.get_require_shift(),
        // 0 is refused when the settings are saved.
        credit_days: ui.get_credit_days().trim().parse().unwrap_or(0),
        auto_drawer: ui.get_auto_drawer(),
        // A limit that makes no sense is refused as well.
        cashier_discount: parse_decimal(&ui.get_cashier_discount(), 2)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(u32::MAX),
        round_to: usize::try_from(ui.get_rounding())
            .ok()
            .and_then(|i| ROUND_TO.get(i).copied())
            .unwrap_or(0),
        pkp: ui.get_pkp(),
        tax_inclusive: ui.get_tax_inclusive(),
    }
}

pub fn connect(ui: &MainWindow, tx: &Sender<Msg>) {
    // The receiver is gone only while the program is closing.
    let send = |tx: &Sender<Msg>, intent| drop(tx.send(Msg::Intent(intent)));

    let sender = tx.clone();
    ui.on_act(move |name, args| {
        use slint::Model;
        let args: Vec<String> = args.iter().map(String::from).collect();
        if let Some(intent) = ui_intent::parse(&name, &args) {
            send(&sender, intent);
        }
    });

    let (sender, weak) = (tx.clone(), ui.as_weak());
    ui.on_submit_setup(move |last| {
        let Some(ui) = weak.upgrade() else { return };
        let input = SetupInput {
            store: store_of(&ui),
            admin_name: ui.get_admin_name().into(),
            pin: ui.get_pin().into(),
            printer: printer_of(&ui),
        };
        let trade = usize::try_from(ui.get_trade()).unwrap_or(0);
        let intent = match last {
            true => Intent::Setup(input),
            false => Intent::SetupNext { trade, input },
        };
        send(&sender, intent);
    });

    use slint::{ModelRc, SharedString, VecModel};
    let names = |all: Vec<String>| {
        let all: Vec<SharedString> = all.into_iter().map(SharedString::from).collect();
        ModelRc::new(VecModel::from(all))
    };
    let trades = tokari_core::Trade::ALL.iter().map(|t| t.label().into());
    ui.set_trades(names(trades.collect()));
    ui.set_help_titles(names(guide::titles()));
    ui.on_help_about(|screen, dialog, page| {
        let topic = match (screen.as_str(), dialog.as_str()) {
            ("office", "") => guide::about_page(&page),
            _ => guide::about(&screen, &dialog),
        };
        topic as i32
    });
    ui.on_help_text(|index| {
        let blocks = guide::topic(usize::try_from(index).unwrap_or(0));
        let blocks: Vec<HelpBlock> = blocks
            .into_iter()
            .map(|b| HelpBlock {
                heading: b.kind == guide::Kind::Heading,
                item: b.kind == guide::Kind::Item,
                text: b.text.into(),
            })
            .collect();
        ModelRc::new(VecModel::from(blocks))
    });
    let weak = ui.as_weak();
    ui.on_toggle_full_screen(move || {
        let Some(ui) = weak.upgrade() else { return };
        ui.window().set_fullscreen(!ui.window().is_fullscreen());
    });

    let (sender, weak) = (tx.clone(), ui.as_weak());
    ui.on_save_settings(move || {
        let Some(ui) = weak.upgrade() else { return };
        send(
            &sender,
            Intent::SaveSettings(store_of(&ui), printer_of(&ui)),
        );
    });

    let (sender, weak) = (tx.clone(), ui.as_weak());
    ui.on_test_print(move || {
        let Some(ui) = weak.upgrade() else { return };
        send(&sender, Intent::TestPrint(printer_of(&ui)));
    });

    // The dialogs run on the window's thread, which is what they expect.
    let (sender, weak) = (tx.clone(), ui.as_weak());
    ui.on_pick_backup_folder(move || {
        let Some(ui) = weak.upgrade() else { return };
        let picked = dialog(&ui, "Pilih folder backup, misalnya di flashdisk").pick_folder();
        if let Some(folder) = picked {
            let folder = folder.display().to_string();
            send(&sender, Intent::SetBackupFolder(Some(folder)));
        }
    });

    let (sender, weak) = (tx.clone(), ui.as_weak());
    ui.on_pick_restore_file(move || {
        let Some(ui) = weak.upgrade() else { return };
        if let Some(file) = pick_backup_file(&ui) {
            send(&sender, Intent::ChooseRestore(file));
        }
    });

    let (sender, weak) = (tx.clone(), ui.as_weak());
    ui.on_pick_import_file(move || {
        let Some(ui) = weak.upgrade() else { return };
        let picked = dialog(&ui, "Pilih daftar barang")
            .add_filter("Excel atau CSV", &["xlsx", "xls", "csv"])
            .pick_file();
        if let Some(file) = picked {
            ui.set_busy(true);
            send(&sender, Intent::ImportFile(file));
        }
    });

    let (sender, weak) = (tx.clone(), ui.as_weak());
    ui.on_pick_catalog_file(move || {
        let Some(ui) = weak.upgrade() else { return };
        let picked = dialog(&ui, "Pilih paket katalog")
            .add_filter("Paket katalog Tokari", &["katalog"])
            .pick_file();
        if let Some(file) = picked {
            send(&sender, Intent::CatalogFile(file));
        }
    });

    let weak = ui.as_weak();
    ui.on_open_backup_folder(move || {
        let Some(ui) = weak.upgrade() else { return };
        // Explorer reports failure only by opening another folder.
        let _ = std::process::Command::new("explorer")
            .arg(ui.get_backup_local_path().as_str())
            .spawn();
    });

    ui.on_change_for(|total, amount| change_for(&total, &amount).into());
    ui.on_sum_counts(|counts| {
        use slint::Model;
        let typed: Vec<String> = counts.iter().map(String::from).collect();
        drawer_count(&typed)
            .map_or("?".into(), |count| format_rupiah(count.total()))
            .into()
    });
    ui.on_is_printable(|text| is_printable(&text));
    ui.on_is_action(|actions, key| {
        use slint::Model;
        actions.iter().any(|a| a.key == key)
    });
    ui.on_is_listed(|names, name| {
        use slint::Model;
        names.iter().any(|n| n == name)
    });
}
