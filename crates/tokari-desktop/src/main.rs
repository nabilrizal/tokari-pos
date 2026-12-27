#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Tokari POS for Windows.

mod worker;

use std::sync::mpsc::{Sender, channel};

use slint::ComponentHandle;
use tokari_core::{Core, SetupInput, StoreProfile, SystemClock};
use tokari_data::{DataError, Db};
use tokari_desktop::app::{App, Intent, parse_amount};
use tokari_desktop::{platform, ui_intent};
use tokari_domain::{Money, format_rupiah};
use worker::Msg;

slint::include_modules!();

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

fn connect(ui: &MainWindow, tx: &Sender<Msg>) {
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

    ui.on_change_for(|total, amount| change_for(&total, &amount).into());
}

fn open_app() -> Result<App, String> {
    let dir = platform::data_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Folder data tidak bisa dibuat: {}\n\n{e}", dir.display()))?;
    platform::install_panic_logger(&dir);
    let path = dir.join("tokari.db");
    let failed = |reason: String| {
        format!(
            "Tokari tidak bisa membuka data toko.\n\n{reason}\n\nLokasi file: {}\n\n\
             Jangan hapus file ini. Salin dulu sebelum mencoba memperbaikinya.",
            path.display()
        )
    };
    let db = Db::open(&path).map_err(|e| {
        failed(match e {
            DataError::NewerSchema(_) => {
                "Data dibuat oleh versi Tokari yang lebih baru. Pasang versi terbaru.".into()
            }
            DataError::Corrupt => "File data rusak.".into(),
            DataError::DiskFull => "Penyimpanan penuh.".into(),
            other => format!("{other:?}"),
        })
    })?;
    let core = Core::new(db, Box::new(SystemClock));
    App::new(core, platform::documents_dir()).map_err(|e| failed(format!("{e:?}")))
}

fn show_failure(ui: &MainWindow, text: &str) -> Result<(), slint::PlatformError> {
    ui.set_failure(text.into());
    ui.set_screen("fatal".into());
    ui.run()
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    let Some(_instance) = platform::single_instance("Local\\TokariPOS") else {
        return show_failure(&ui, "Tokari sudah berjalan. Buka jendela yang sudah ada.");
    };
    let app = match open_app() {
        Ok(app) => app,
        Err(text) => return show_failure(&ui, &text),
    };

    let (tx, rx) = channel();
    connect(&ui, &tx);
    let printers = worker::printers();
    worker::apply(&ui, worker::frame(&app, &printers));
    let worker = worker::spawn(app, printers, tx.clone(), rx, ui.as_weak());

    let result = ui.run();
    // Let a sale that is being saved finish before the process ends.
    let _ = tx.send(Msg::Quit);
    let _ = worker.join();
    result
}
