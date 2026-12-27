//! Connects the window's callbacks to the channel the worker reads.

use std::sync::mpsc::Sender;

use slint::ComponentHandle;
use tokari_core::{SetupInput, StoreProfile};
use tokari_domain::{Money, format_rupiah};

use crate::app::{Intent, parse_amount};
use crate::ui::MainWindow;
use crate::ui_intent;
use crate::worker::Msg;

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
    ui.on_submit_setup(move || {
        let Some(ui) = weak.upgrade() else { return };
        let input = SetupInput {
            store: store_of(&ui),
            admin_name: ui.get_admin_name().into(),
            pin: ui.get_pin().into(),
            printer: printer_of(&ui),
        };
        send(&sender, Intent::Setup(input));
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
    let sender = tx.clone();
    ui.on_pick_backup_folder(move || {
        let picked = rfd::FileDialog::new()
            .set_title("Pilih folder backup, misalnya di flashdisk")
            .pick_folder();
        if let Some(folder) = picked {
            let folder = folder.display().to_string();
            send(&sender, Intent::SetBackupFolder(Some(folder)));
        }
    });

    let sender = tx.clone();
    ui.on_pick_restore_file(move || {
        let picked = rfd::FileDialog::new()
            .set_title("Pilih berkas backup")
            .add_filter("Backup Tokari", &["db"])
            .pick_file();
        if let Some(file) = picked {
            send(&sender, Intent::ChooseRestore(file));
        }
    });

    ui.on_change_for(|total, amount| change_for(&total, &amount).into());
    ui.on_is_printable(|text| is_printable(&text));
    ui.on_is_listed(|names, name| {
        use slint::Model;
        names.iter().any(|n| n == name)
    });
}
