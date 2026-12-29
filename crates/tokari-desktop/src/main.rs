#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Tokari POS for Windows.

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use slint::ComponentHandle;
use tokari_core::{Core, SystemClock};
use tokari_data::{DataError, Db};
use tokari_desktop::app::App;
use tokari_desktop::ui::MainWindow;
use tokari_desktop::wire::{connect, pick_backup_file};
use tokari_desktop::worker::{self, Msg};
use tokari_desktop::{fatal, platform, recovery, renew, zoom};

/// Why the program could not start, and whether a restore could get it going.
struct Failure {
    text: String,
    restorable: bool,
}

impl From<String> for Failure {
    fn from(text: String) -> Failure {
        Failure {
            text,
            restorable: false,
        }
    }
}

fn open_app() -> Result<App, Failure> {
    let dir = platform::data_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Folder data tidak bisa dibuat: {}\n\n{e}", dir.display()))?;
    let logs = platform::log_dir();
    std::fs::create_dir_all(&logs)
        .map_err(|e| format!("Folder log tidak bisa dibuat: {}\n\n{e}", logs.display()))?;
    platform::install_panic_logger(&logs);
    let path = dir.join("tokari.db");
    let failed = |reason: String, restorable: bool| Failure {
        text: format!(
            "Tokari tidak bisa membuka data toko.\n\n{reason}\n\nLokasi file: {}\n\n\
             Jangan hapus file ini. Salin dulu sebelum mencoba memperbaikinya.",
            path.display()
        ),
        restorable,
    };
    let db = Db::open(&path).map_err(|e| match e {
        DataError::NewerSchema(_) => failed(
            "Data dibuat oleh versi Tokari yang lebih baru. Pasang versi terbaru.".into(),
            false,
        ),
        DataError::DiskFull => failed("Penyimpanan penuh.".into(), false),
        DataError::Corrupt => failed("File data rusak.".into(), true),
        other => failed(
            format!(
                "Coba tutup lalu buka lagi dulu. Bila tetap gagal, pulihkan dari backup.\n\n\
                 Rincian: {other:?}"
            ),
            true,
        ),
    })?;
    let mut core = Core::new(db, Box::new(SystemClock));
    // The shop sells without it; the catalog page says that it is missing.
    let _ = core.open_catalog(&dir);
    let mut app =
        App::new(core, platform::documents_dir()).map_err(|e| failed(format!("{e:?}"), true))?;
    app.set_backup_dir(dir.join("backup"));
    if let Some(place) = renew::place(&dir) {
        app.set_place(place);
    }
    Ok(app)
}

fn show_failure(ui: &MainWindow, text: &str) -> Result<(), slint::PlatformError> {
    ui.set_failure(text.into());
    ui.set_screen("fatal".into());
    ui.run()
}

fn main() -> Result<(), slint::PlatformError> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next().unwrap_or_default();
    if first == renew::REPLACE {
        return renew::run(Path::new(&args.next().unwrap_or_default()));
    }
    // Opened by the copy that put this version in place. If it does not work,
    // that copy brings the old one back, so nobody is asked anything.
    let tried = first == renew::TRIED;
    let data = platform::data_dir();

    let ui = MainWindow::new()?;
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    fatal::wire(&ui, &data);
    if !tried && renew::in_progress() {
        return show_failure(
            &ui,
            "Tokari sedang diperbarui. Tunggu sebentar, nanti terbuka sendiri.",
        );
    }
    let Some(_instance) = platform::single_instance(renew::PROGRAM) else {
        if tried {
            renew::report_failure(&data, "Tokari yang lama masih terbuka");
            return Ok(());
        }
        return show_failure(&ui, "Tokari sudah berjalan. Buka jendela yang sudah ada.");
    };
    let mut app = match open_app() {
        Ok(app) => app,
        Err(failure) if tried => {
            let why = failure.text.split("\n\n").nth(1).unwrap_or(&failure.text);
            renew::report_failure(&data, &format!("data toko tidak bisa dibuka ({why})"));
            return Ok(());
        }
        Err(failure) => {
            if failure.restorable {
                offer_restore(&ui, &failure.text);
            }
            return show_failure(&ui, &failure.text);
        }
    };

    if tried {
        app.renewed();
    }

    let (tx, rx) = channel();
    connect(&ui, &tx);
    let printers = worker::printers();
    let view = worker::frame(&app, &printers);
    let display = view.view.display;
    worker::apply(&ui, view);
    // Shown first: only then is the scale of the monitor known.
    ui.show()?;
    zoom::apply(&ui, display, platform::screen_size());
    if tried {
        renew::report_success(&data);
    }
    worker::wire_close(&ui, tx.clone(), Duration::from_secs(15));
    let options = worker::Options {
        check_every: Duration::from_secs(600),
        catalog_home: tokari_catalog::HOME.into(),
        releases: renew::sources(),
        downloads: data.join("pembaruan"),
        on_closed: Box::new(|warning| {
            if let Some(warning) = warning {
                platform::message_box(&warning);
            }
            // Fails only if the window already closed the loop.
            let _ = slint::quit_event_loop();
        }),
    };
    let worker = worker::spawn(app, printers, tx.clone(), rx, ui.as_weak(), options);

    let result = ui.run();
    // Let a sale that is being saved finish before the process ends.
    let _ = tx.send(Msg::Quit);
    let _ = worker.join();
    result
}

fn offer_restore(ui: &MainWindow, text: &str) {
    ui.set_failure(text.into());
    let dir = platform::data_dir();
    let copies = dir.join("backup");
    ui.set_backup_local_path(copies.display().to_string().into());
    let weak = ui.as_weak();
    recovery::offer(ui, dir.join("tokari.db"), copies, move || {
        pick_backup_file(&weak.upgrade()?)
    });
}
