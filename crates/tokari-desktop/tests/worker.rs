//! What the background thread does without being asked.

use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};

use tokari_core::{Clock, Core, PrinterConfig, SetupInput, StoreProfile, SystemClock};
use tokari_data::Db;
use tokari_desktop::app::{App, Intent};
use tokari_desktop::worker::{self, Msg};

#[test]
fn closing_waits_for_the_receipt_and_records_the_result() {
    // Windows takes a couple of seconds to refuse a closed port, which keeps
    // the print still running when Quit arrives.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let core = Core::new(Db::open(&path).unwrap(), Box::new(SystemClock));
    let mut app = App::new(core, dir.path().to_path_buf()).unwrap();
    app.handle(Intent::Setup(SetupInput {
        store: StoreProfile {
            name: "Toko".into(),
            address: "".into(),
            terminal: "K01".into(),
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

fn backups(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0)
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
            on_closed: Box::new(move |warning| closed_tx.send(warning).unwrap()),
        },
    );
    let busy = |for_ms: u64| {
        for _ in 0..for_ms / 10 {
            tx.send(Msg::Intent(Intent::Escape)).unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    busy(200);
    assert_eq!(backups(&local), 1, "one at start");
    *clock.0.lock().unwrap() += chrono::Duration::hours(5);
    busy(500);
    assert_eq!(backups(&local), 2, "never idle, still backed up");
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
            check_every: Duration::from_secs(1),
            on_closed: Box::new(|_| {}),
        },
    );
    let send = |intent| tx.send(Msg::Intent(intent)).unwrap();
    send(Intent::Scan("12345".into()));
    send(Intent::QuickAdd {
        name: "Teh".into(),
        price: "3000".into(),
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(backups(&local), 1, "one at start");
    *clock.0.lock().unwrap() += chrono::Duration::hours(5);
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(backups(&local), 1, "put off while the note is open");
    send(Intent::OpenPay);
    send(Intent::Pay("".into()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(backups(&local), 2);
    tx.send(Msg::Quit).unwrap();
    thread.join().unwrap();
}
