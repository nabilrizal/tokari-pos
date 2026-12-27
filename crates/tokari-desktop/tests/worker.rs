//! Closing the program while a receipt is being sent.

use std::net::TcpListener;
use std::sync::mpsc::channel;

use tokari_core::{Core, PrinterConfig, SetupInput, StoreProfile, SystemClock};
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
    let thread = worker::spawn(app, Vec::new(), tx.clone(), rx, Default::default());
    tx.send(Msg::Intent(Intent::Pay("".into()))).unwrap();
    tx.send(Msg::Quit).unwrap();
    thread.join().unwrap();

    let core = Core::new(Db::open(&path).unwrap(), Box::new(SystemClock));
    assert!(core.last_sale_id().unwrap().is_some());
    assert_eq!(core.pending_print_jobs().unwrap(), 0);
}
