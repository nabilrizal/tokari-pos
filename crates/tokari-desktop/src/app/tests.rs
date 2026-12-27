use super::*;
use tokari_core::{PrinterConfig, SetupInput, StoreProfile, SystemClock};
use tokari_data::Db;
use tokari_print::Paper;

const INDOMIE: &str = "089686010947";

fn setup_input(printer: PrinterConfig) -> SetupInput {
    SetupInput {
        store: StoreProfile {
            name: "Toko Maju".into(),
            address: "".into(),
            terminal: "K01".into(),
        },
        admin_name: "Admin".into(),
        pin: "123456".into(),
        printer,
    }
}

/// A logged-in app on the sale screen with one product, Indomie at 3.500.
fn app_on(db: Db, printer: PrinterConfig) -> App {
    let core = Core::new(db, Box::new(SystemClock));
    let mut app = App::new(core, std::env::temp_dir().join("tokari-test-pdf")).unwrap();
    app.handle(Intent::Setup(setup_input(printer)));
    app.handle(Intent::RecoveryNoted);
    let user_id = app.view().users[0].0.clone();
    app.handle(Intent::Login {
        user_id,
        pin: "123456".into(),
    });
    app.handle(Intent::OpenProducts);
    app.handle(Intent::SaveProduct {
        id: None,
        name: "Indomie".into(),
        price: "3.500".into(),
        barcode: INDOMIE.into(),
    });
    app.handle(Intent::Back);
    app
}

fn app() -> App {
    app_on(Db::open_in_memory().unwrap(), PrinterConfig::None)
}

fn scan(app: &mut App, code: &str) -> Vec<Effect> {
    app.handle(Intent::Scan(code.into()))
}

fn pay(app: &mut App, amount: &str) -> Vec<Effect> {
    app.handle(Intent::OpenPay);
    app.handle(Intent::Pay(amount.into()))
}

fn actions(app: &App) -> Vec<String> {
    app.core.audit_actions().unwrap()
}

fn sales(app: &App) -> usize {
    actions(app)
        .iter()
        .filter(|a| *a == "sale.completed")
        .count()
}

#[test]
fn starts_at_setup_then_recovery_then_login() {
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    let mut app = App::new(core, std::env::temp_dir()).unwrap();
    assert_eq!(app.view().screen, Screen::Setup);
    app.handle(Intent::Setup(setup_input(PrinterConfig::None)));
    assert!(matches!(app.view().screen, Screen::Recovery { .. }));
    app.handle(Intent::RecoveryNoted);
    assert_eq!(app.view().screen, Screen::Login);
}

#[test]
fn wrong_pin_stays_on_login_with_a_message() {
    let mut app = app();
    app.handle(Intent::Logout);
    let user_id = app.view().users[0].0.clone();
    app.handle(Intent::Login {
        user_id,
        pin: "000000".into(),
    });
    assert_eq!(app.view().screen, Screen::Login);
    assert!(app.view().error.contains("PIN salah"));
}

#[test]
fn scan_known_adds_line() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    scan(&mut app, INDOMIE);
    let view = app.view();
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.rows[0].qty, "2");
    assert_eq!(view.total, "7.000");
    assert_eq!(
        (view.line_count.as_str(), view.qty_count.as_str()),
        ("1", "2")
    );
    assert_eq!(view.selected, Some(0));
}

#[test]
fn scan_unknown_opens_quick_add_then_adds_to_cart() {
    let mut app = app();
    let effects = scan(&mut app, "089686386219");
    assert!(matches!(effects[..], [Effect::Beep(BeepKind::Error)]));
    assert_eq!(
        app.view().dialog,
        Dialog::QuickAdd {
            barcode: "0089686386219".into()
        }
    );
    app.handle(Intent::QuickAdd {
        name: "Mie Sedaap".into(),
        price: "3000".into(),
    });
    assert_eq!(app.view().dialog, Dialog::None);
    assert_eq!(app.view().rows[0].name, "Mie Sedaap");
}

#[test]
fn typed_name_opens_search_instead_of_quick_add() {
    let mut app = app();
    scan(&mut app, "indo");
    assert_eq!(app.view().dialog, Dialog::Search);
    assert_eq!(app.view().search.len(), 1);
    app.handle(Intent::Pick(0));
    assert_eq!(app.view().rows[0].name, "Indomie");
    assert_eq!(app.view().dialog, Dialog::None);
}

#[test]
fn sale_intents_ignored_without_login() {
    let mut app = app();
    app.handle(Intent::Logout);
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenPay);
    app.handle(Intent::OpenProducts);
    assert!(app.view().rows.is_empty());
    assert_eq!(app.view().screen, Screen::Login);
    assert_eq!(app.view().dialog, Dialog::None);
}

#[test]
fn scan_while_dialog_open_is_ignored() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenPay);
    scan(&mut app, INDOMIE);
    assert_eq!(app.view().rows[0].qty, "1");
    assert_eq!(app.view().dialog, Dialog::Pay);
}

#[test]
fn pay_with_barcode_as_amount_shows_error_and_saves_nothing() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    pay(&mut app, "0089686386219");
    assert_eq!(app.view().dialog, Dialog::Pay);
    assert!(app.view().error.contains("terlalu besar"));
    assert_eq!(sales(&app), 0);
}

#[test]
fn second_pay_is_ignored() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    app.handle(Intent::Pay("5000".into()));
    assert_eq!(sales(&app), 1);
    let Dialog::Done {
        change, preview, ..
    } = app.view().dialog
    else {
        panic!("not done");
    };
    assert_eq!(change, Money(1500));
    assert!(preview.iter().any(|l| l.text.contains("Indomie")));
}

#[test]
fn empty_amount_means_exact_money() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    pay(&mut app, "");
    assert!(matches!(
        app.view().dialog,
        Dialog::Done {
            change: Money(0),
            ..
        }
    ));
}

#[test]
fn scan_after_done_closes_it_and_starts_new_sale() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    scan(&mut app, INDOMIE);
    pay(&mut app, "10000");
    scan(&mut app, INDOMIE);
    assert_eq!(app.view().dialog, Dialog::None);
    assert_eq!(app.view().rows[0].qty, "1");
}

#[test]
fn empty_cart_cannot_open_pay() {
    let mut app = app();
    app.handle(Intent::OpenPay);
    assert_eq!(app.view().dialog, Dialog::None);
}

#[test]
fn failed_save_keeps_cart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let mut app = app_on(Db::open(&path).unwrap(), PrinterConfig::None);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER boom BEFORE INSERT ON sale BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    assert_eq!(app.view().rows.len(), 1);
    assert!(matches!(app.view().dialog, Dialog::Error { .. }));
    app.handle(Intent::Escape);
    assert_eq!(app.view().dialog, Dialog::None);
    assert_eq!(app.view().rows.len(), 1);
}

#[test]
fn remove_and_clear_are_audited() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    app.handle(Intent::RemoveSelected);
    assert!(app.view().rows.is_empty());
    scan(&mut app, INDOMIE);
    app.handle(Intent::Escape);
    assert_eq!(app.view().dialog, Dialog::ConfirmClear);
    app.handle(Intent::ConfirmClear);
    assert!(app.view().rows.is_empty());
    assert!(actions(&app).contains(&"sale.line_removed".to_string()));
    assert!(actions(&app).contains(&"sale.cleared".to_string()));
}

#[test]
fn undo_and_lowering_quantity_are_audited() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenQty);
    app.handle(Intent::SetQty(5));
    app.handle(Intent::OpenQty);
    app.handle(Intent::SetQty(2));
    assert_eq!(app.view().rows[0].qty, "2");
    scan(&mut app, INDOMIE);
    app.handle(Intent::Undo);
    assert!(actions(&app).contains(&"sale.qty_reduced".to_string()));
    assert!(actions(&app).contains(&"sale.undo".to_string()));
}

#[test]
fn zero_quantity_is_refused_with_a_message() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenQty);
    app.handle(Intent::SetQty(0));
    assert_eq!(app.view().dialog, Dialog::Qty);
    assert!(app.view().error.contains("9999"));
}

#[test]
fn print_failure_sets_notice_mentioning_f9() {
    let printer = PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 9,
        paper: Paper::Mm58,
    };
    let mut app = app_on(Db::open_in_memory().unwrap(), printer);
    scan(&mut app, INDOMIE);
    let effects = pay(&mut app, "5000");
    let Some(Effect::Print(job)) = effects.into_iter().find(|e| matches!(e, Effect::Print(_)))
    else {
        panic!("no print job");
    };
    app.print_finished(&job.job_id, Err("mati".into()));
    assert!(app.view().notice.contains("F9"));
    assert!(app.view().notice.contains("tersimpan"));
    let effects = app.handle(Intent::Reprint);
    assert!(matches!(effects[..], [Effect::Print(_)]));
}

#[test]
fn price_input_accepts_dots() {
    assert_eq!(parse_amount("3.500"), Some(3500));
    assert_eq!(parse_amount(" 1.000.000 "), Some(1_000_000));
    assert_eq!(parse_amount("3500"), Some(3500));
    for bad in ["3,5", "3.5", "35.00", "", "-1", ".500", "3..500", "abc"] {
        assert_eq!(parse_amount(bad), None, "{bad}");
    }
}

#[test]
fn zero_price_requires_confirmation() {
    let mut app = app();
    scan(&mut app, "12345");
    app.handle(Intent::QuickAdd {
        name: "Bonus".into(),
        price: "0".into(),
    });
    assert_eq!(app.view().dialog, Dialog::ConfirmZeroPrice);
    assert!(app.view().rows.is_empty());
    app.handle(Intent::Escape);
    assert!(matches!(app.view().dialog, Dialog::QuickAdd { .. }));
    app.handle(Intent::QuickAdd {
        name: "Bonus".into(),
        price: "0".into(),
    });
    app.handle(Intent::ConfirmZeroPrice);
    assert_eq!(app.view().rows[0].name, "Bonus");
}

#[test]
fn products_can_be_edited_and_archived() {
    let mut app = app();
    app.handle(Intent::OpenProducts);
    let id = app.view().products[0].id.clone();
    app.handle(Intent::SaveProduct {
        id: Some(id.clone()),
        name: "Indomie Goreng".into(),
        price: "4000".into(),
        barcode: INDOMIE.into(),
    });
    assert_eq!(app.view().products[0].price, "4.000");
    app.handle(Intent::ArchiveProduct(id));
    assert!(app.view().products.is_empty());
}

#[test]
fn saving_pdf_tells_where_it_went() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    app.handle(Intent::SavePdf);
    assert!(app.view().notice.contains(".pdf"), "{}", app.view().notice);
}
