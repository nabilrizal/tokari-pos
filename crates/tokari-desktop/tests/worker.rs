//! What the background thread does without being asked.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDateTime, Utc};

use tokari_core::{Clock, Core, PrinterConfig, SetupInput, StoreProfile, SystemClock};
use tokari_data::Db;
use tokari_desktop::app::{App, Intent};
use tokari_desktop::worker::{self, Msg};
use tokari_update::Sources;

fn nowhere() -> Sources {
    Sources {
        news: String::new(),
        installers: String::new(),
    }
}

#[test]
fn closing_waits_for_the_receipt_and_records_the_result() {
    // Windows takes a couple of seconds to refuse a closed port, which keeps
    // the print still running when Quit arrives. Nothing listens on port 1.
    let port = 1;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let core = Core::new(Db::open(&path).unwrap(), Box::new(SystemClock));
    let mut app = App::new(core, dir.path().to_path_buf()).unwrap();
    app.handle(Intent::Setup(SetupInput {
        store: StoreProfile {
            name: "Toko".into(),
            address: "".into(),
            terminal: "K01".into(),
            require_shift: false,
            credit_days: 30,
            auto_drawer: false,
            ..Default::default()
        },
        admin_name: "Admin".into(),
        pin: "123456".into(),
        printer: PrinterConfig::Lan {
            host: "127.0.0.1".into(),
            port,
            paper: tokari_print::Paper::Mm58,
        },
    }));
    app.handle(Intent::RecoveryNoted);
    let user_id = app.view().users[0].0.clone();
    app.handle(Intent::Login {
        user_id,
        pin: "123456".into(),
    });
    app.handle(Intent::Scan("12345".into()));
    app.handle(Intent::QuickAdd {
        name: "Teh".into(),
        price: "3000".into(),
    });
    app.handle(Intent::OpenPay);

    let (tx, rx) = channel();
    let thread = worker::spawn(
        app,
        Vec::new(),
        tx.clone(),
        rx,
        Default::default(),
        worker::Options {
            check_every: Duration::from_secs(600),
            catalog_home: String::new(),
            releases: nowhere(),
            downloads: std::env::temp_dir(),
            on_closed: Box::new(|_| {}),
        },
    );
    tx.send(Msg::Intent(Intent::Pay("".into()))).unwrap();
    tx.send(Msg::Quit).unwrap();
    thread.join().unwrap();

    let core = Core::new(Db::open(&path).unwrap(), Box::new(SystemClock));
    assert!(core.last_sale_id().unwrap().is_some());
    assert_eq!(core.pending_print_jobs().unwrap(), 0);
}

#[derive(Clone)]
struct HandClock(Arc<Mutex<DateTime<Utc>>>);

impl Clock for HandClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
    fn local(&self, at: DateTime<Utc>) -> NaiveDateTime {
        at.naive_utc()
    }
}

/// Finished backup files. One still being written has another name, and its
/// journal beside it, so counting every file depends on how fast the disk is.
fn backups(dir: &std::path::Path) -> usize {
    listing(dir)
        .iter()
        .filter(|n| n.starts_with("tokari-backup-") && n.ends_with(".db"))
        .count()
}

fn listing(dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect()
}

/// Waits for `count` backups, calling `meanwhile` as it does. A slow machine
/// gets all the time it needs.
fn wait_for(dir: &std::path::Path, count: usize, mut meanwhile: impl FnMut()) {
    let start = Instant::now();
    while backups(dir) < count && start.elapsed() < Duration::from_secs(30) {
        meanwhile();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(backups(dir), count, "{:?}", listing(dir));
}

/// A shop that has been set up, and the folder its backups go to.
fn shop(clock: HandClock, dir: &std::path::Path) -> App {
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(clock));
    let mut app = App::new(core, dir.to_path_buf()).unwrap();
    app.set_backup_dir(dir.join("local"));
    app.handle(Intent::Setup(SetupInput {
        store: StoreProfile {
            name: "Toko".into(),
            address: "".into(),
            terminal: "K01".into(),
            require_shift: false,
            credit_days: 30,
            auto_drawer: false,
            ..Default::default()
        },
        admin_name: "Admin".into(),
        pin: "123456".into(),
        printer: PrinterConfig::None,
    }));
    app
}

#[test]
fn timed_backups_run_while_messages_keep_coming_and_closing_reports() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("local");
    let clock = HandClock(Arc::new(Mutex::new(Utc::now())));
    let app = shop(clock.clone(), dir.path());
    let (closed_tx, closed_rx) = channel();
    let (tx, rx) = channel();
    let thread = worker::spawn(
        app,
        Vec::new(),
        tx.clone(),
        rx,
        Default::default(),
        worker::Options {
            check_every: Duration::from_millis(100),
            catalog_home: String::new(),
            releases: nowhere(),
            downloads: std::env::temp_dir(),
            on_closed: Box::new(move |warning| closed_tx.send(warning).unwrap()),
        },
    );
    let busy = || tx.send(Msg::Intent(Intent::Escape)).unwrap();
    wait_for(&local, 1, busy); // one at start
    *clock.0.lock().unwrap() += chrono::Duration::hours(5);
    // Never idle, still backed up.
    wait_for(&local, 2, busy);
    for _ in 0..30 {
        busy();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(backups(&local), 2, "not again: {:?}", listing(&local));
    tx.send(Msg::Quit).unwrap();
    thread.join().unwrap();
    assert_eq!(closed_rx.recv().unwrap(), None);
    assert_eq!(backups(&local), 3);
}

#[test]
fn a_backup_put_off_by_an_open_note_runs_as_soon_as_it_is_finished() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("local");
    let clock = HandClock(Arc::new(Mutex::new(Utc::now())));
    let mut app = shop(clock.clone(), dir.path());
    app.handle(Intent::RecoveryNoted);
    let user_id = app.view().users[0].0.clone();
    app.handle(Intent::Login {
        user_id,
        pin: "123456".into(),
    });
    let (tx, rx) = channel();
    let thread = worker::spawn(
        app,
        Vec::new(),
        tx.clone(),
        rx,
        Default::default(),
        worker::Options {
            check_every: Duration::from_secs(4),
            catalog_home: String::new(),
            releases: nowhere(),
            downloads: std::env::temp_dir(),
            on_closed: Box::new(|_| {}),
        },
    );
    let send = |intent| tx.send(Msg::Intent(intent)).unwrap();
    send(Intent::Scan("12345".into()));
    send(Intent::QuickAdd {
        name: "Teh".into(),
        price: "3000".into(),
    });
    wait_for(&local, 1, || {}); // one at start
    let started = Instant::now();
    *clock.0.lock().unwrap() += chrono::Duration::hours(5);
    std::thread::sleep(Duration::from_millis(4500));
    assert_eq!(backups(&local), 1, "put off while the note is open");
    send(Intent::OpenPay);
    send(Intent::Pay("".into()));
    wait_for(&local, 2, || {});
    // The next timed look would not come before eight seconds.
    assert!(
        started.elapsed() < Duration::from_millis(7500),
        "waited for the timer: {:?}",
        started.elapsed()
    );
    tx.send(Msg::Quit).unwrap();
    thread.join().unwrap();
}
