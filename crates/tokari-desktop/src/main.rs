#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Tokari POS for Windows.

use std::sync::mpsc::channel;

use slint::ComponentHandle;
use tokari_core::{Core, SystemClock};
use tokari_data::{DataError, Db};
use tokari_desktop::app::App;
use tokari_desktop::platform;
use tokari_desktop::ui::MainWindow;
use tokari_desktop::wire::connect;
use tokari_desktop::worker::{self, Msg};

fn open_app() -> Result<App, String> {
    let dir = platform::data_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Folder data tidak bisa dibuat: {}\n\n{e}", dir.display()))?;
    let logs = platform::log_dir();
    std::fs::create_dir_all(&logs)
        .map_err(|e| format!("Folder log tidak bisa dibuat: {}\n\n{e}", logs.display()))?;
    platform::install_panic_logger(&logs);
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
    let mut app =
        App::new(core, platform::documents_dir()).map_err(|e| failed(format!("{e:?}")))?;
    app.set_backup_dir(dir.join("backup"));
    Ok(app)
}

fn show_failure(ui: &MainWindow, text: &str) -> Result<(), slint::PlatformError> {
    ui.set_failure(text.into());
    ui.set_screen("fatal".into());
    ui.run()
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    let Some(_instance) = platform::single_instance("TokariPOS") else {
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
