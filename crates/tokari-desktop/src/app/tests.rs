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
    assert!(app.view().error.contains("barcode"));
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
    app.print_finished(&job, Err("mati".into()));
    assert!(app.view().print_warning.contains("F9"));
    assert!(app.view().print_warning.contains("tersimpan"));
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

#[test]
fn a_short_barcode_is_not_accepted_as_money() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    for code in ["01234565", "96385074", INDOMIE] {
        app.handle(Intent::OpenPay);
        app.handle(Intent::Pay(code.into()));
        assert_eq!(app.view().dialog, Dialog::Pay, "{code}");
        assert!(app.view().error.contains("barcode"), "{}", app.view().error);
        app.handle(Intent::Escape);
    }
    assert_eq!(sales(&app), 0);
}

#[test]
fn a_barcode_is_not_accepted_as_a_price() {
    let mut app = app();
    for code in ["96385074", INDOMIE] {
        scan(&mut app, "12345");
        app.handle(Intent::QuickAdd {
            name: "Teh".into(),
            price: code.into(),
        });
        assert!(
            matches!(app.view().dialog, Dialog::QuickAdd { .. }),
            "{code}"
        );
        assert!(app.view().rows.is_empty());
        app.handle(Intent::Escape);
    }
}

#[test]
fn empty_enter_does_not_close_the_done_screen() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    scan(&mut app, "");
    assert!(matches!(app.view().dialog, Dialog::Done { .. }));
}

#[test]
fn delete_still_works_after_undo() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    scan(&mut app, "555");
    app.handle(Intent::QuickAdd {
        name: "Aqua".into(),
        price: "4000".into(),
    });
    app.handle(Intent::Undo);
    app.handle(Intent::RemoveSelected);
    assert!(app.view().rows.is_empty());
}

#[test]
fn picking_a_product_to_edit_uses_the_latest_search() {
    let mut app = app();
    app.handle(Intent::OpenProducts);
    app.handle(Intent::SaveProduct {
        id: None,
        name: "Aqua".into(),
        price: "4000".into(),
        barcode: "555".into(),
    });
    app.handle(Intent::Search("555".into()));
    app.handle(Intent::PickProduct(0));
    let view = app.view();
    assert_eq!(view.editing.as_ref().map(|p| p.name.as_str()), Some("Aqua"));
    assert_eq!(view.edits, 1);
}

/// Printing for a shop with a printer: the job made by a payment.
fn job_of(effects: Vec<Effect>) -> PrintJob {
    effects
        .into_iter()
        .find_map(|e| match e {
            Effect::Print(job) => Some(job),
            _ => None,
        })
        .expect("a print job")
}

fn lan_app() -> App {
    let printer = PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 9,
        paper: Paper::Mm58,
    };
    app_on(Db::open_in_memory().unwrap(), printer)
}

#[test]
fn a_successful_print_leaves_other_messages_alone() {
    let mut app = lan_app();
    scan(&mut app, INDOMIE);
    let job = job_of(pay(&mut app, "5000"));
    app.handle(Intent::SavePdf);
    app.print_finished(&job, Ok(()));
    assert!(app.view().notice.contains(".pdf"), "{}", app.view().notice);
}

#[test]
fn a_print_failure_stays_until_that_receipt_is_printed() {
    let mut app = lan_app();
    scan(&mut app, INDOMIE);
    let first = job_of(pay(&mut app, "5000"));
    scan(&mut app, INDOMIE);
    let _second = job_of(pay(&mut app, "5000"));
    app.print_finished(&first, Err("mati".into()));
    scan(&mut app, INDOMIE);
    assert!(app.view().print_warning.contains("F9"));
    app.handle(Intent::RemoveSelected);
    let again = job_of(app.handle(Intent::Reprint));
    assert_eq!(
        again.sale_id, first.sale_id,
        "F9 prints the one that failed"
    );
    app.print_finished(&again, Ok(()));
    assert!(app.view().print_warning.is_empty());
}

#[test]
fn a_print_warning_can_be_dismissed() {
    let mut app = lan_app();
    scan(&mut app, INDOMIE);
    let job = job_of(pay(&mut app, "5000"));
    app.print_finished(&job, Err("mati".into()));
    app.handle(Intent::DismissPrintWarning);
    assert!(app.view().print_warning.is_empty());
}

#[test]
fn the_same_new_product_sent_twice_in_a_row_is_saved_once() {
    let mut app = app();
    app.handle(Intent::OpenProducts);
    let roti = || Intent::SaveProduct {
        id: None,
        name: "Roti".into(),
        price: "5000".into(),
        barcode: "".into(),
    };
    app.handle(roti());
    app.handle(roti());
    assert_eq!(app.view().products.len(), 2); // Indomie and one Roti
    // On purpose, after anything else: allowed.
    app.handle(Intent::Search("".into()));
    app.handle(roti());
    assert_eq!(app.view().products.len(), 3);
}

#[test]
fn moving_the_selection_counts_every_press() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    for i in 0..5 {
        scan(&mut app, "555");
        if i == 0 {
            app.handle(Intent::QuickAdd {
                name: "Aqua".into(),
                price: "4000".into(),
            });
        }
    }
    for name in ["Teh", "Kopi"] {
        scan(&mut app, "777");
        app.handle(Intent::Escape);
        app.handle(Intent::OpenProducts);
        app.handle(Intent::SaveProduct {
            id: None,
            name: name.into(),
            price: "1000".into(),
            barcode: name.into(),
        });
        app.handle(Intent::Back);
        scan(&mut app, name);
    }
    assert_eq!(app.view().selected, Some(3));
    app.handle(Intent::MoveSelection(-1));
    app.handle(Intent::MoveSelection(-1));
    assert_eq!(app.view().selected, Some(1));
    app.handle(Intent::MoveSelection(-9));
    assert_eq!(app.view().selected, Some(0));
    app.handle(Intent::MoveSelection(9));
    assert_eq!(app.view().selected, Some(3));
}

/// An app that backs up into `dir/local`.
fn backed_up(dir: &std::path::Path) -> App {
    let mut app = app();
    app.set_backup_dir(dir.join("local"));
    app
}

fn count_files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0)
}

#[test]
fn backup_now_writes_both_copies_and_says_when() {
    let dir = tempfile::tempdir().unwrap();
    let stick = dir.path().join("stick");
    std::fs::create_dir(&stick).unwrap();
    let mut app = backed_up(dir.path());
    app.handle(Intent::OpenSettings);
    app.handle(Intent::SetBackupFolder(Some(stick.display().to_string())));
    app.handle(Intent::BackupNow);
    assert_eq!(count_files(&stick), 1);
    assert_eq!(count_files(&dir.path().join("local")), 1);
    let view = app.view();
    assert!(view.notice.contains("Backup selesai"), "{}", view.notice);
    assert!(!view.backup_status.is_empty());
    assert!(view.backup_warning.is_empty());
}

#[test]
fn a_missing_folder_warns_on_the_sale_screen_until_a_backup_works() {
    let dir = tempfile::tempdir().unwrap();
    let stick = dir.path().join("stick");
    let mut app = backed_up(dir.path());
    app.handle(Intent::OpenSettings);
    app.handle(Intent::SetBackupFolder(Some(stick.display().to_string())));
    app.handle(Intent::BackupNow);
    app.handle(Intent::Back);
    scan(&mut app, INDOMIE);
    assert!(app.view().backup_warning.contains("stick"));
    std::fs::create_dir(&stick).unwrap();
    app.handle(Intent::Escape);
    app.handle(Intent::ConfirmClear);
    app.handle(Intent::OpenSettings);
    app.handle(Intent::BackupNow);
    assert!(app.view().backup_warning.is_empty());
}

#[test]
fn closing_and_the_timer_back_up_only_when_there_is_a_shop() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    let mut fresh = App::new(core, dir.path().to_path_buf()).unwrap();
    fresh.set_backup_dir(dir.path().join("fresh"));
    fresh.tick();
    fresh.backup_on_close();
    assert_eq!(count_files(&dir.path().join("fresh")), 0);

    let mut app = backed_up(dir.path());
    app.tick();
    app.tick();
    assert_eq!(count_files(&dir.path().join("local")), 1, "not due twice");
    app.backup_on_close();
    assert_eq!(count_files(&dir.path().join("local")), 2);
}

#[test]
fn restoring_shows_what_is_in_the_file_then_signs_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = backed_up(dir.path());
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    app.handle(Intent::CloseDone);
    app.handle(Intent::OpenSettings);
    app.handle(Intent::BackupNow);
    let file = std::fs::read_dir(dir.path().join("local"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    app.handle(Intent::ChooseRestore(file));
    let Dialog::ConfirmRestore { summary } = app.view().dialog else {
        panic!("no question: {}", app.view().error);
    };
    assert!(summary.contains("Toko Maju"), "{summary}");
    assert!(summary.contains("1 nota"), "{summary}");
    app.handle(Intent::ConfirmRestore);
    let view = app.view();
    assert_eq!(view.screen, Screen::Login);
    assert_eq!(view.dialog, Dialog::None);
    assert!(view.notice.contains("dipulihkan"), "{}", view.notice);
}

#[test]
fn restore_is_refused_with_a_note_open_or_a_bad_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = backed_up(dir.path());
    let bad = dir.path().join("bad.db");
    std::fs::write(&bad, "x").unwrap();
    app.handle(Intent::OpenSettings);
    app.handle(Intent::ChooseRestore(bad.clone()));
    assert_eq!(app.view().dialog, Dialog::None);
    assert!(app.view().error.contains("backup"), "{}", app.view().error);
    app.handle(Intent::Back);
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenSettings);
    app.handle(Intent::ChooseRestore(bad));
    assert!(app.view().error.contains("nota"), "{}", app.view().error);
}

#[test]
fn a_new_pc_can_restore_from_the_setup_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut old = backed_up(dir.path());
    old.backup_on_close();
    let file = std::fs::read_dir(dir.path().join("local"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    let mut new = App::new(core, dir.path().to_path_buf()).unwrap();
    new.set_backup_dir(dir.path().join("new"));
    new.handle(Intent::ChooseRestore(file));
    assert!(matches!(new.view().dialog, Dialog::ConfirmRestore { .. }));
    new.handle(Intent::ConfirmRestore);
    assert_eq!(new.view().screen, Screen::Login);
    assert_eq!(new.view().users.len(), 1);
}
