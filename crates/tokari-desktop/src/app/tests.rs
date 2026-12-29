use super::*;
use tokari_core::{Clock, PrinterConfig, SetupInput, StoreProfile, SystemClock};
use tokari_data::Db;
use tokari_print::Paper;

mod renewal;
mod start;

const INDOMIE: &str = "089686010947";

fn setup_input(printer: PrinterConfig) -> SetupInput {
    SetupInput {
        store: StoreProfile {
            name: "Toko Maju".into(),
            address: "".into(),
            terminal: "K01".into(),
            require_shift: false,
            credit_days: 30,
            auto_drawer: false,
            ..Default::default()
        },
        admin_name: "Admin".into(),
        pin: "123456".into(),
        printer,
    }
}

/// A logged-in app on the sale screen with one product, Indomie at 3.500.
fn app_on(db: Db, printer: PrinterConfig) -> App {
    let out = std::env::temp_dir().join("tokari-test-pdf");
    app_with(db, printer, Box::new(SystemClock), out)
}

fn app_with(db: Db, printer: PrinterConfig, clock: Box<dyn Clock>, out: PathBuf) -> App {
    let core = Core::new(db, clock);
    let mut app = App::new(core, out).unwrap();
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
        extras: Default::default(),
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
    assert!(matches!(effects[..], [Effect::Beep(BeepKind::Unknown)]));
    assert_eq!(
        app.view().dialog,
        Dialog::QuickAdd {
            barcode: "0089686386219".into(),
            name: String::new(),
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
    app.handle(Intent::SetQty(Qty::units(5)));
    app.handle(Intent::OpenQty);
    app.handle(Intent::SetQty(Qty::units(2)));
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
    app.handle(Intent::SetQty(Qty::units(0)));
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
        extras: Default::default(),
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
        extras: Default::default(),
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
    app.print_finished(&job, Ok(None));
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
    app.print_finished(&again, Ok(None));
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
        extras: Default::default(),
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
            extras: Default::default(),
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

/// Backup files in `dir`, without the folder marker.
fn backups(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .map(|d| d.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    found.retain(|p| p.extension().is_some_and(|e| e == "db"));
    found.sort();
    found
}

fn folder(dir: &std::path::Path) -> std::path::PathBuf {
    let stick = dir.join("stick");
    std::fs::create_dir(&stick).unwrap();
    stick
}

fn choose(app: &mut App, path: &std::path::Path) {
    app.handle(Intent::OpenSettings);
    app.handle(Intent::SetBackupFolder(Some(path.display().to_string())));
}

#[test]
fn choosing_a_folder_copies_to_it_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let stick = folder(dir.path());
    let mut app = backed_up(dir.path());
    choose(&mut app, &stick);
    assert_eq!(backups(&stick).len(), 1);
    let view = app.view();
    assert!(!view.backup_status.is_empty());
    assert!(!view.backup_external_status.is_empty());
    assert!(view.backup_warning.is_empty(), "{}", view.backup_warning);
    assert!(view.notice.contains("salinan"), "{}", view.notice);
}

#[test]
fn a_failed_copy_still_warns_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let stick = folder(dir.path());
    let path = dir.path().join("tokari.db");
    let mut app = app_on(Db::open(&path).unwrap(), PrinterConfig::None);
    app.set_backup_dir(dir.path().join("local"));
    choose(&mut app, &stick);
    std::fs::remove_dir_all(&stick).unwrap();
    app.handle(Intent::BackupNow);
    app.handle(Intent::Back);
    scan(&mut app, INDOMIE);
    assert!(app.view().backup_warning.contains("folder"));
    drop(app);

    let core = Core::new(Db::open(&path).unwrap(), Box::new(SystemClock));
    let mut again = App::new(core, dir.path().to_path_buf()).unwrap();
    again.set_backup_dir(dir.path().join("local"));
    let user_id = again.view().users[0].0.clone();
    again.handle(Intent::Login {
        user_id,
        pin: "123456".into(),
    });
    assert!(again.view().backup_warning.contains("folder"));

    std::fs::create_dir(&stick).unwrap();
    again.handle(Intent::OpenSettings);
    // The marker went with the old folder, so it is no longer the chosen one.
    again.handle(Intent::BackupNow);
    let warning = again.view().backup_warning;
    assert!(
        warning.contains("bukan") && !warning.contains("Pasang"),
        "{warning}"
    );
    again.handle(Intent::SetBackupFolder(Some(stick.display().to_string())));
    assert!(again.view().backup_warning.is_empty());
}

#[test]
fn closing_reports_a_copy_that_failed() {
    let dir = tempfile::tempdir().unwrap();
    let stick = folder(dir.path());
    let mut app = backed_up(dir.path());
    choose(&mut app, &stick);
    assert_eq!(app.backup_on_close(), None);
    std::fs::remove_dir_all(&stick).unwrap();
    assert!(app.backup_on_close().unwrap().contains("folder"));
}

#[test]
fn closing_and_the_timer_back_up_only_when_there_is_a_shop() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    let mut fresh = App::new(core, dir.path().to_path_buf()).unwrap();
    fresh.set_backup_dir(dir.path().join("fresh"));
    fresh.tick();
    assert_eq!(fresh.backup_on_close(), None);
    assert!(backups(&dir.path().join("fresh")).is_empty());

    let mut app = backed_up(dir.path());
    assert!(app.tick());
    assert!(app.tick());
    assert_eq!(backups(&dir.path().join("local")).len(), 1, "not due twice");
    app.backup_on_close();
    assert_eq!(backups(&dir.path().join("local")).len(), 2);
}

#[test]
fn the_timed_backup_waits_for_the_note_to_be_finished() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = backed_up(dir.path());
    scan(&mut app, INDOMIE);
    assert!(!app.tick(), "asks to be called again");
    assert!(backups(&dir.path().join("local")).is_empty());
    pay(&mut app, "5000");
    assert!(app.tick());
    assert_eq!(backups(&dir.path().join("local")).len(), 1);
}

#[test]
fn restoring_says_what_will_be_lost_then_signs_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = backed_up(dir.path());
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    app.handle(Intent::CloseDone);
    app.backup_on_close();
    let file = backups(&dir.path().join("local"))[0].clone();
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    app.handle(Intent::CloseDone);
    app.handle(Intent::OpenSettings);
    app.handle(Intent::ChooseRestore(file));
    let Dialog::ConfirmRestore { summary } = app.view().dialog else {
        panic!("no question: {}", app.view().error);
    };
    for part in [
        "Toko Maju",
        "1 nota",
        "Sekarang: 2 nota",
        "1 nota akan hilang",
        "dibuat",
    ] {
        assert!(summary.contains(part), "{part} missing in {summary}");
    }
    app.handle(Intent::ConfirmRestore);
    let view = app.view();
    assert_eq!(view.screen, Screen::Login);
    assert_eq!(view.dialog, Dialog::None);
    assert!(view.notice.contains("dipulihkan"), "{}", view.notice);
}

#[test]
fn a_late_print_result_for_a_replaced_sale_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = lan_app();
    app.set_backup_dir(dir.path().join("local"));
    app.backup_on_close();
    let empty = backups(&dir.path().join("local"))[0].clone();
    scan(&mut app, INDOMIE);
    let job = job_of(pay(&mut app, "5000"));
    app.handle(Intent::CloseDone);
    app.handle(Intent::OpenSettings);
    app.handle(Intent::ChooseRestore(empty));
    app.handle(Intent::ConfirmRestore);
    app.print_finished(&job, Err("mati".into()));
    assert!(app.view().print_warning.is_empty());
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
    let file = backups(&dir.path().join("local"))[0].clone();
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    let mut new = App::new(core, dir.path().to_path_buf()).unwrap();
    new.set_backup_dir(dir.path().join("new"));
    new.handle(Intent::ChooseRestore(file));
    assert!(matches!(new.view().dialog, Dialog::ConfirmRestore { .. }));
    new.handle(Intent::ConfirmRestore);
    assert_eq!(new.view().screen, Screen::Login);
    assert_eq!(new.view().users.len(), 1);
    assert!(new.view().notice.contains("folder backup"));
}

#[test]
fn a_backup_that_could_not_be_recorded_is_not_called_done() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let mut app = app_on(Db::open(&path).unwrap(), PrinterConfig::None);
    // Stands in for a disk too full for even the bookkeeping.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER full1 BEFORE INSERT ON setting WHEN NEW.key LIKE 'backup%'
             BEGIN SELECT RAISE(ABORT, 'full'); END;
             CREATE TRIGGER full2 BEFORE UPDATE ON setting WHEN NEW.key LIKE 'backup%'
             BEGIN SELECT RAISE(ABORT, 'full'); END;",
        )
        .unwrap();
    let not_a_folder = dir.path().join("local");
    std::fs::write(&not_a_folder, "a file").unwrap();
    app.set_backup_dir(not_a_folder);
    app.handle(Intent::OpenSettings);
    app.handle(Intent::BackupNow);
    let view = app.view();
    assert!(view.notice.is_empty(), "{}", view.notice);
    assert!(
        view.backup_warning.contains("gagal"),
        "{}",
        view.backup_warning
    );
    assert!(app.backup_on_close().is_some());
}

/// Local time is UTC, moved by hand.
#[derive(Clone)]
struct HandClock(std::sync::Arc<std::sync::Mutex<DateTime<Utc>>>);

impl HandClock {
    fn new() -> HandClock {
        let start = DateTime::parse_from_rfc3339("2026-12-27T10:00:00Z").unwrap();
        HandClock(std::sync::Arc::new(std::sync::Mutex::new(start.to_utc())))
    }
    fn next_day(&self) {
        *self.0.lock().unwrap() += chrono::Duration::days(1);
    }
}

impl Clock for HandClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
    fn local(&self, at: DateTime<Utc>) -> chrono::NaiveDateTime {
        at.naive_utc()
    }
}

fn dated(dir: &Path) -> (App, HandClock) {
    let clock = HandClock::new();
    let app = app_with(
        Db::open_in_memory().unwrap(),
        PrinterConfig::Lan {
            host: "127.0.0.1".into(),
            port: 1,
            paper: Paper::Mm58,
        },
        Box::new(clock.clone()),
        dir.join("struk"),
    );
    (app, clock)
}

fn buy(app: &mut App, units: u32) {
    for _ in 0..units {
        scan(app, INDOMIE);
    }
    pay(app, "");
    app.handle(Intent::CloseDone);
}

fn report(app: &App) -> ReportView {
    app.view().report.expect("a report")
}

#[test]
fn the_report_opens_on_today_and_goes_back_but_not_past_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, clock) = dated(dir.path());
    buy(&mut app, 2);
    clock.next_day();
    buy(&mut app, 1);
    buy(&mut app, 3);
    app.handle(Intent::OpenReport);
    let today = report(&app);
    assert_eq!(app.view().screen, Screen::Report);
    assert_eq!(today.date, "Senin, 28/12/2026");
    assert_eq!(
        (
            today.total.as_str(),
            today.notes.as_str(),
            today.items.as_str()
        ),
        ("14.000", "2", "4")
    );
    assert_eq!(today.best[0].name, "Indomie");
    assert_eq!(today.sales[0].number, "K01-261228-0002");
    assert!(today.today);
    app.handle(Intent::ReportDay(1));
    assert_eq!(report(&app).date, today.date);
    app.handle(Intent::ReportDay(-1));
    let before = report(&app);
    assert_eq!((before.total.as_str(), before.today), ("7.000", false));
    app.handle(Intent::Escape);
    assert_eq!(app.view().screen, Screen::Sale);
}

#[test]
fn a_note_in_the_report_can_be_read_and_reprinted() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    buy(&mut app, 1);
    buy(&mut app, 2);
    app.handle(Intent::OpenReport);
    app.handle(Intent::MoveSale(1));
    app.handle(Intent::MoveSale(9));
    assert_eq!(report(&app).selected, 1);
    app.handle(Intent::OpenSale);
    let Dialog::Receipt { preview, .. } = app.view().dialog else {
        panic!("no receipt");
    };
    assert!(preview.iter().any(|l| l.text.contains("0001")));
    let job = job_of(app.handle(Intent::Reprint));
    assert!(job.lines.iter().any(|l| l.text.contains("0001")));
    app.handle(Intent::SavePdf);
    assert!(
        app.view().notice.contains("0001.pdf"),
        "{}",
        app.view().notice
    );
    app.handle(Intent::Escape);
    assert_eq!(
        (app.view().dialog, app.view().screen),
        (Dialog::None, Screen::Report)
    );
}

#[test]
fn the_report_keeps_the_open_note_and_ignores_scans() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenReport);
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenSale);
    assert_eq!(app.view().dialog, Dialog::None, "no note to open");
    app.handle(Intent::Back);
    assert_eq!(app.view().rows[0].qty, "1");
    app.handle(Intent::Logout);
    app.handle(Intent::OpenReport);
    assert_eq!(app.view().screen, Screen::Login);
}

#[test]
fn exporting_says_where_the_file_went() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    buy(&mut app, 1);
    app.handle(Intent::OpenReport);
    app.handle(Intent::ExportReport);
    let path = dir.path().join("laporan").join("penjualan-2026-12-27.csv");
    assert!(path.exists());
    assert!(app.view().notice.contains("penjualan-2026-12-27.csv"));
}

fn import_file(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("daftar.csv");
    std::fs::write(&path, text).unwrap();
    path
}

const LIST: &str = "nama;harga;barcode\nTeh;6000;111\nIndomie Baru;4000;089686010947\nX;0;\n";

#[test]
fn an_import_is_previewed_then_saved_after_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.set_backup_dir(dir.path().join("local"));
    app.handle(Intent::OpenProducts);
    app.handle(Intent::ImportFile(import_file(dir.path(), LIST)));
    assert_eq!(app.view().dialog, Dialog::Import);
    let view = app.view().import.unwrap();
    assert_eq!((view.added, view.updated, view.skipped), (1, 0, 1));
    assert_eq!((view.file.as_str(), view.failures.len()), ("daftar.csv", 1));
    assert_eq!(view.failures[0].0, 4);
    app.handle(Intent::SetImportUpdate(true));
    let view = app.view().import.unwrap();
    assert_eq!((view.added, view.updated, view.skipped), (1, 1, 0));
    assert_eq!(
        view.changes,
        [(3, "Indomie Baru: 3.500 → 4.000".to_string())]
    );
    assert_eq!(app.view().products.len(), 1, "nothing saved yet");
    app.handle(Intent::ConfirmImport);
    assert_eq!(app.view().dialog, Dialog::None);
    assert_eq!(app.view().products.len(), 2);
    assert!(
        app.view().notice.contains("1 baru, 1 diperbarui"),
        "{}",
        app.view().notice
    );
    let copies = backups(&dir.path().join("local"));
    assert_eq!(copies.len(), 1);
    let inside = rusqlite::Connection::open(&copies[0])
        .unwrap()
        .query_row("SELECT count(*) FROM product", [], |r| r.get::<_, i64>(0))
        .unwrap();
    assert_eq!(inside, 1, "the backup was made before the import");
}

#[test]
fn an_import_does_not_start_without_its_backup() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    let blocked = dir.path().join("local");
    std::fs::write(&blocked, "a file").unwrap();
    app.set_backup_dir(blocked);
    app.handle(Intent::OpenProducts);
    app.handle(Intent::ImportFile(import_file(dir.path(), LIST)));
    app.handle(Intent::ConfirmImport);
    assert_eq!(app.view().products.len(), 1);
    assert_eq!(app.view().dialog, Dialog::Import);
    assert!(app.view().error.contains("Backup"), "{}", app.view().error);
}

#[test]
fn an_import_can_be_cancelled_and_its_failures_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenProducts);
    app.handle(Intent::ImportFile(import_file(dir.path(), LIST)));
    app.handle(Intent::SaveImportFailures);
    assert!(dir.path().join("impor-gagal.csv").exists());
    assert_eq!(app.view().dialog, Dialog::Import);
    app.handle(Intent::Escape);
    assert_eq!(
        (app.view().dialog, app.view().screen),
        (Dialog::None, Screen::Products)
    );
    app.handle(Intent::ConfirmImport);
    assert_eq!(app.view().products.len(), 1);
}

#[test]
fn a_file_that_cannot_be_imported_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenProducts);
    for (text, part) in [("", "harga"), ("nama;harga\n", "tidak berisi")] {
        app.handle(Intent::ImportFile(import_file(dir.path(), text)));
        assert_eq!(app.view().dialog, Dialog::None);
        assert!(app.view().error.contains(part), "{}", app.view().error);
    }
    app.handle(Intent::ImportFile(dir.path().join("none.xlsx")));
    assert!(
        app.view().error.contains("tidak bisa dibaca"),
        "{}",
        app.view().error
    );
}

#[test]
fn the_template_is_saved_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenProducts);
    app.handle(Intent::SaveTemplate);
    app.handle(Intent::SaveTemplate);
    assert!(
        app.view().notice.contains("templat-barang-2.xlsx"),
        "{}",
        app.view().notice
    );
}

#[test]
fn a_failed_reprint_is_told_where_the_note_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    scan(&mut app, INDOMIE);
    let first = job_of(pay(&mut app, ""));
    app.handle(Intent::CloseDone);
    app.print_finished(&first, Err("lama".into()));
    buy(&mut app, 2);
    app.handle(Intent::OpenReport);
    app.handle(Intent::OpenSale);
    let job = job_of(app.handle(Intent::Reprint));
    app.print_finished(&job, Err("kertas habis".into()));
    assert!(
        app.view().print_warning.contains("kertas habis"),
        "{}",
        app.view().print_warning
    );
}

fn save(app: &mut App, name: &str, barcode: &str, extras: ProductExtras) {
    app.handle(Intent::OpenProducts);
    app.handle(Intent::SaveProduct {
        id: None,
        name: name.into(),
        price: "3500".into(),
        barcode: barcode.into(),
        extras,
    });
    assert_eq!(app.view().error, "");
    app.handle(Intent::Back);
}

fn dus(barcode: &str) -> ProductExtras {
    ProductExtras {
        pack_name: "".into(),
        pack_size: "40".into(),
        pack_price: "130.000".into(),
        pack_barcode: barcode.into(),
        min_stock: "10".into(),
        ..Default::default()
    }
}

/// Opens the products screen with `name` picked for editing.
fn edit(app: &mut App, name: &str) -> String {
    app.handle(Intent::OpenProducts);
    app.handle(Intent::Search(name.into()));
    app.handle(Intent::PickProduct(0));
    app.view().editing.unwrap().id
}

#[test]
fn a_box_can_be_scanned_and_searched_for() {
    let mut app = app();
    save(&mut app, "Mie", "111", dus("222"));
    scan(&mut app, "222");
    scan(&mut app, "111");
    let rows = app.view().rows;
    assert_eq!(
        (rows[0].name.as_str(), rows[0].subtotal.as_str()),
        ("Mie (dus)", "130.000")
    );
    assert_eq!(rows[1].name, "Mie");
    pay(&mut app, "");
    app.handle(Intent::CloseDone);
    app.handle(Intent::OpenReport);
    let best: Vec<String> = report(&app).best.iter().map(|b| b.name.clone()).collect();
    assert_eq!(best, ["Mie (dus)", "Mie"]);
    app.handle(Intent::Back);
    scan(&mut app, "222");
    app.handle(Intent::OpenSearch);
    app.handle(Intent::Search("mie".into()));
    let names: Vec<String> = app.view().search.iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, ["Indomie", "Mie", "Mie (dus isi 40)"]);
    app.handle(Intent::Pick(2));
    assert_eq!(app.view().rows[0].qty, "2");
    app.handle(Intent::OpenSearch);
    app.handle(Intent::Search("222".into()));
    assert_eq!(
        app.view().search[0].name,
        "Mie (dus isi 40)",
        "its own barcode first"
    );
}

#[test]
fn half_a_pack_or_a_scan_in_its_fields_is_refused() {
    let mut app = app();
    app.handle(Intent::OpenProducts);
    let good = dus("");
    for bad in [
        ProductExtras {
            pack_size: "".into(),
            ..good.clone()
        },
        ProductExtras {
            pack_size: "1".into(),
            ..good.clone()
        },
        ProductExtras {
            pack_size: "8992761002015".into(),
            ..good.clone()
        },
        ProductExtras {
            pack_price: "".into(),
            ..good.clone()
        },
        ProductExtras {
            pack_price: "0".into(),
            ..good.clone()
        },
        ProductExtras {
            min_stock: "8992761002015".into(),
            ..good.clone()
        },
    ] {
        app.handle(Intent::SaveProduct {
            id: None,
            name: "Mie".into(),
            price: "3500".into(),
            barcode: "".into(),
            extras: bad.clone(),
        });
        assert!(!app.view().error.is_empty(), "{bad:?}");
    }
    assert_eq!(app.view().products.len(), 1);
}

#[test]
fn editing_shows_and_keeps_the_pack() {
    let mut app = app();
    save(&mut app, "Mie", "111", dus("222"));
    edit(&mut app, "111");
    let p = app.view().editing.unwrap();
    assert_eq!(
        p.extras,
        ProductExtras {
            pack_name: "dus".into(),
            ..dus("222")
        }
    );
}

#[test]
fn goods_received_and_counted_show_in_boxes() {
    let mut app = app();
    save(&mut app, "Mie", "111", dus("222"));
    let id = edit(&mut app, "111");
    app.handle(Intent::OpenStockIn(id.clone()));
    assert_eq!(app.view().dialog, Dialog::StockIn { in_pack: true });
    app.handle(Intent::StockIn {
        count: "3".into(),
        price: "110.000".into(),
    });
    assert_eq!(app.view().dialog, Dialog::None);
    assert!(app.view().notice.contains("3 dus"), "{}", app.view().notice);
    assert_eq!(app.view().products[0].stock, "3 dus");
    let stock = app.view().editing.unwrap();
    assert_eq!(
        (stock.stock.as_str(), stock.average.as_str()),
        ("3 dus", "2.750")
    );
    app.handle(Intent::OpenStockIn(id.clone()));
    app.handle(Intent::StockUnit);
    app.handle(Intent::StockIn {
        count: "5".into(),
        price: "".into(),
    });
    assert_eq!(app.view().products[0].stock, "3 dus 5 pcs");
    app.handle(Intent::OpenStockCount(id.clone()));
    app.handle(Intent::StockCount {
        packs: "".into(),
        pieces: "".into(),
    });
    assert_eq!(
        app.view().dialog,
        Dialog::StockCount,
        "nothing typed is not zero"
    );
    app.handle(Intent::StockCount {
        packs: "2".into(),
        pieces: "".into(),
    });
    assert_eq!(app.view().products[0].stock, "2 dus");
    app.handle(Intent::OpenStockCard(id));
    let moves = app.view().stock_card;
    let got: Vec<(&str, &str, &str)> = moves
        .iter()
        .map(|m| (m.kind.as_str(), m.qty.as_str(), m.balance.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("Hitung stok", "-45", "80"),
            ("Barang masuk", "+5", "125"),
            ("Barang masuk", "+120", "120")
        ]
    );
    app.handle(Intent::Escape);
    assert_eq!(
        (app.view().dialog, app.view().screen),
        (Dialog::None, Screen::Products)
    );
}

#[test]
fn a_scan_into_the_stock_fields_changes_nothing() {
    let mut app = app();
    save(&mut app, "Mie", "111", dus("222"));
    let id = edit(&mut app, "111");
    app.handle(Intent::OpenStockIn(id));
    for (count, price) in [
        ("8992761002015", ""),
        ("0", ""),
        ("", ""),
        ("2", "8992761002015"),
    ] {
        app.handle(Intent::StockIn {
            count: count.into(),
            price: price.into(),
        });
        assert!(
            matches!(app.view().dialog, Dialog::StockIn { .. }),
            "{count} {price}"
        );
        assert!(!app.view().error.is_empty());
    }
    assert_eq!(app.view().products[0].stock, "");
}

#[test]
fn a_note_that_exceeds_the_stock_is_marked_and_still_sold() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    assert_eq!(
        app.view().rows[0].warning,
        "",
        "never counted, so no word about stock"
    );
    app.handle(Intent::RemoveSelected);
    let id = edit(&mut app, "Indomie");
    app.handle(Intent::OpenStockCount(id));
    app.handle(Intent::StockCount {
        packs: "".into(),
        pieces: "1".into(),
    });
    app.handle(Intent::Back);
    scan(&mut app, INDOMIE);
    assert_eq!(app.view().rows[0].warning, "");
    scan(&mut app, INDOMIE);
    assert_eq!(app.view().rows[0].warning, "stok tercatat 1 pcs");
    pay(&mut app, "");
    app.handle(Intent::CloseDone);
    scan(&mut app, INDOMIE);
    assert_eq!(app.view().rows[0].warning, "stok tercatat -1 pcs");
    app.handle(Intent::RemoveSelected);
    app.handle(Intent::OpenProducts);
    let view = app.view();
    assert_eq!(
        (view.products[0].stock.as_str(), view.products[0].low),
        ("-1 pcs", true)
    );
}

#[test]
fn low_stock_can_be_listed_alone() {
    let mut app = app();
    save(&mut app, "Mie", "111", dus("222"));
    let id = edit(&mut app, "111");
    app.handle(Intent::OpenStockCount(id));
    app.handle(Intent::StockCount {
        packs: "".into(),
        pieces: "10".into(),
    });
    app.handle(Intent::Search("".into()));
    assert_eq!((app.view().products.len(), app.view().low_count), (2, 1));
    app.handle(Intent::ToggleLow);
    assert_eq!(app.view().products[0].name, "Mie");
    assert_eq!((app.view().products.len(), app.view().only_low), (1, true));
    app.handle(Intent::ToggleLow);
    assert_eq!(app.view().products.len(), 2);
}

#[test]
fn the_report_tells_profit_and_what_it_leaves_out() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    let id = edit(&mut app, "Indomie");
    app.handle(Intent::OpenStockIn(id));
    app.handle(Intent::StockIn {
        count: "10".into(),
        price: "2.500".into(),
    });
    app.handle(Intent::Back);
    save(&mut app, "Teh", "333", ProductExtras::default());
    buy(&mut app, 2);
    app.handle(Intent::OpenReport);
    assert_eq!(
        (
            report(&app).profit.as_str(),
            report(&app).profit_note.as_str()
        ),
        ("2.000", "")
    );
    app.handle(Intent::Back);
    scan(&mut app, "333");
    pay(&mut app, "");
    app.handle(Intent::CloseDone);
    app.handle(Intent::OpenReport);
    assert_eq!(report(&app).profit, "2.000");
    assert!(
        report(&app).profit_note.contains("3.500"),
        "{}",
        report(&app).profit_note
    );
}

#[test]
fn a_short_product_code_can_still_be_a_count() {
    let mut app = app();
    save(&mut app, "Es batu", "12", ProductExtras::default());
    let id = edit(&mut app, "Es batu");
    app.handle(Intent::OpenStockIn(id));
    app.handle(Intent::StockIn {
        count: "12".into(),
        price: "".into(),
    });
    assert_eq!(
        app.view().products[0].stock,
        "12 pcs",
        "{}",
        app.view().error
    );
}

#[test]
fn the_same_goods_with_a_pack_are_not_taken_for_a_double_enter() {
    let mut app = app();
    app.handle(Intent::OpenProducts);
    let save = |extras| Intent::SaveProduct {
        id: None,
        name: "Mie".into(),
        price: "3500".into(),
        barcode: "".into(),
        extras,
    };
    app.handle(save(ProductExtras::default()));
    app.handle(save(ProductExtras::default()));
    assert_eq!(app.view().products.len(), 2);
    app.handle(save(dus("")));
    assert_eq!(app.view().products.len(), 3);
}

#[test]
fn saving_a_product_corrects_the_open_note() {
    let mut app = app();
    save(&mut app, "Mie", "111", dus("222"));
    scan(&mut app, "222");
    let id = edit(&mut app, "111");
    app.handle(Intent::SaveProduct {
        id: Some(id),
        name: "Mie".into(),
        price: "3500".into(),
        barcode: "111".into(),
        extras: ProductExtras {
            pack_size: "24".into(),
            pack_price: "80.000".into(),
            ..dus("222")
        },
    });
    assert!(app.view().notice.contains("nota"), "{}", app.view().notice);
    app.handle(Intent::Back);
    scan(&mut app, "222");
    assert_eq!(app.view().rows[0].subtotal, "160.000");
}

#[test]
fn searching_leaves_the_low_stock_list() {
    let mut app = app();
    save(&mut app, "Aqua", "555", ProductExtras::default());
    let id = edit(&mut app, "Aqua");
    app.handle(Intent::OpenStockCount(id));
    app.handle(Intent::StockCount {
        packs: "".into(),
        pieces: "0".into(),
    });
    app.handle(Intent::ToggleLow);
    assert_eq!(app.view().products[0].name, "Aqua");
    app.handle(Intent::Search("Indomie".into()));
    assert_eq!(app.view().products[0].name, "Indomie");
    assert!(!app.view().only_low);
    app.handle(Intent::ToggleLow);
    app.handle(Intent::ToggleLow);
    assert_eq!(app.view().products.len(), 2, "the old search is gone");
}

#[test]
fn an_unlikely_purchase_price_has_to_be_confirmed() {
    let mut app = app();
    save(&mut app, "Mie", "111", dus("222"));
    let id = edit(&mut app, "111");
    let receive = |app: &mut App, price: &str| {
        app.handle(Intent::StockIn {
            count: "2".into(),
            price: price.into(),
        });
    };
    app.handle(Intent::OpenStockIn(id.clone()));
    app.handle(Intent::StockUnit); // pieces, with the price of a box
    for _ in 0..2 {
        receive(&mut app, "110.000");
        assert!(app.view().stock_in_doubt, "Enter alone is not enough");
        assert!(app.view().error.contains("110.000"));
    }
    app.handle(Intent::StockInEdited);
    app.handle(Intent::StockInAnyway);
    assert!(
        matches!(app.view().dialog, Dialog::StockIn { .. }),
        "edited since"
    );
    receive(&mut app, "110.000");
    app.handle(Intent::StockInAnyway);
    assert_eq!(app.view().dialog, Dialog::None);
    assert_eq!(app.view().products[0].stock, "2 pcs");
    assert!(
        app.view().notice.contains("modal 110.000"),
        "{}",
        app.view().notice
    );
    // The price of a piece for a whole box.
    app.handle(Intent::OpenStockIn(id));
    receive(&mut app, "2.750");
    assert!(app.view().stock_in_doubt);
    app.handle(Intent::Escape);
    assert!(!app.view().stock_in_doubt);
}

#[test]
fn a_second_enter_keeps_the_stock_notice() {
    let mut app = app();
    let id = edit(&mut app, "Indomie");
    app.handle(Intent::OpenStockIn(id));
    for _ in 0..2 {
        app.handle(Intent::StockIn {
            count: "5".into(),
            price: "".into(),
        });
    }
    assert!(app.view().notice.contains("5 pcs"));
    assert_eq!(app.view().products[0].stock, "5 pcs");
}

/// Opens the latest note.
fn open_last(app: &mut App) {
    app.handle(Intent::OpenFindNote);
    app.handle(Intent::FindNote(String::new()));
    assert!(matches!(app.view().dialog, Dialog::Receipt { .. }));
}

fn approve(app: &mut App, pin: &str) -> Vec<Effect> {
    app.handle(Intent::Approve {
        reason: "salah input".into(),
        pin: pin.into(),
    })
}

#[test]
fn a_cancelled_note_tells_what_to_give_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    buy(&mut app, 2);
    open_last(&mut app);
    app.handle(Intent::OpenVoid);
    assert_eq!(app.view().dialog, Dialog::Approve);
    assert_eq!(app.view().correction.unwrap().refund, "7.000");
    approve(&mut app, "000000");
    assert_eq!(app.view().dialog, Dialog::Approve);
    assert!(app.view().error.contains("PIN salah"));
    let effects = approve(&mut app, "123456");
    assert!(matches!(&effects[..], [Effect::Print(job)] if job.title == "Nota retur"));
    let view = app.view();
    assert!(view.notice.contains("Rp 7.000"), "{}", view.notice);
    let Dialog::Receipt { can, .. } = view.dialog else {
        panic!("{:?}", view.dialog)
    };
    assert_eq!(can, Correctable::default());
    let day = view.report.unwrap();
    assert_eq!(
        (day.total.as_str(), day.sales[0].status.as_str()),
        ("0", "Batal")
    );

    // A failed slip must not hide the money to give back.
    let Effect::Print(job) = &effects[0] else {
        unreachable!()
    };
    app.print_finished(job, Err("printer mati".into()));
    let notice = app.view().notice;
    assert!(
        notice.contains("Rp 7.000") && notice.contains("printer mati"),
        "{notice}"
    );
    assert_eq!(app.view().print_warning, "");
    // The Enter that was pressed twice.
    assert!(approve(&mut app, "123456").is_empty());
    assert!(app.view().notice.contains("Rp 7.000"));
}

#[test]
fn goods_are_chosen_and_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, clock) = dated(dir.path());
    buy(&mut app, 3);
    clock.next_day();
    open_last(&mut app);
    // The day of the note is shown.
    assert_eq!(report(&app).date, "Minggu, 27/12/2026");
    app.handle(Intent::OpenVoid);
    assert!(app.view().error.contains("Pakai retur"));
    app.handle(Intent::OpenReturn);
    app.handle(Intent::ReturnNext);
    assert_eq!(app.view().dialog, Dialog::ReturnItems);
    assert!(!app.view().error.is_empty());
    let more = |step| Intent::ReturnQty { line: None, step };
    app.handle(more(-1));
    for _ in 0..5 {
        app.handle(more(1));
    }
    assert_eq!(app.view().correction.unwrap().rows[0].qty, "3");
    app.handle(more(-1));
    app.handle(Intent::ToggleRestock);
    app.handle(Intent::ReturnNext);
    // Back to change something, and forward again.
    app.handle(Intent::Escape);
    let c = app.view().correction.unwrap();
    assert_eq!((c.refund.as_str(), c.restocked), ("7.000", false));
    app.handle(Intent::ReturnNext);
    approve(&mut app, "123456");
    assert_eq!(report(&app).sales[0].status, "Retur");
    app.handle(Intent::OpenReturn);
    let c = app.view().correction.unwrap();
    assert_eq!((c.rows[0].left.as_str(), c.restocked), ("1", true));
    app.handle(Intent::Escape);
    assert!(matches!(app.view().dialog, Dialog::Receipt { .. }));
}

#[test]
fn an_unknown_note_is_asked_again() {
    let mut app = app();
    app.handle(Intent::OpenFindNote);
    app.handle(Intent::FindNote("K01-000000-0009".into()));
    assert_eq!(app.view().dialog, Dialog::FindNote);
    assert!(app.view().error.contains("tidak ditemukan"));
    app.handle(Intent::Escape);
    assert_eq!(app.view().dialog, Dialog::None);
}

fn counted(pieces_of_1000: &str) -> Intent {
    let mut typed = vec![String::new(); 10];
    typed[6] = pieces_of_1000.into();
    Intent::CashCount(typed)
}

#[test]
fn the_drawer_is_counted_before_the_answer_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenShift("".into()));
    assert!(!app.view().error.is_empty());
    app.handle(Intent::OpenShift("50000".into()));
    app.handle(Intent::OpenShift("50000".into()));
    assert_eq!(app.view().error, "");
    app.handle(Intent::OpenCashMove {
        kind: CashKind::Out,
    });
    app.handle(Intent::SubmitForm(vec![
        "10000".into(),
        "Bukan biaya".into(),
        "beli galon".into(),
    ]));
    let cash = app.view().cash.unwrap();
    assert_eq!(cash.moves[0].amount, "-10.000");
    app.handle(Intent::Back);
    buy(&mut app, 2);

    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenCashCount);
    app.handle(counted(""));
    assert_eq!(app.view().dialog, Dialog::CashCount);
    assert!(!app.view().error.is_empty());
    app.handle(counted("40"));
    assert_eq!(
        app.view().dialog,
        Dialog::CashDiff {
            expected: "47.000".into(),
            counted: "40.000".into(),
            difference: "-7.000".into(),
        }
    );
    app.handle(Intent::CloseShift(" ".into()));
    assert!(app.view().error.contains("alasan"));
    app.handle(Intent::Escape);
    assert_eq!(app.view().dialog, Dialog::CashCount);
    app.handle(counted("47"));
    assert!(matches!(app.view().dialog, Dialog::ShiftReport { .. }));
    assert!(app.view().notice.contains("Kas ditutup"));
    let effects = app.handle(Intent::Reprint);
    assert!(matches!(&effects[..], [Effect::Print(job)] if job.title == "Laporan kas"));
    app.handle(Intent::Escape);
    let cash = app.view().cash.unwrap();
    assert!(!cash.open);
    assert!(cash.history[0].matches);
    // Both counts are on record.
    let counts = actions(&app)
        .iter()
        .filter(|a| *a == "shift.counted")
        .count();
    assert_eq!(counts, 2);
    app.handle(Intent::OpenShiftReport);
    assert!(matches!(app.view().dialog, Dialog::ShiftReport { .. }));
}

#[test]
fn an_open_note_holds_up_the_closing() {
    let mut app = app();
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenShift("0".into()));
    app.handle(Intent::Back);
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenCashCount);
    assert_eq!(app.view().dialog, Dialog::None);
    assert!(!app.view().error.is_empty());
}

#[test]
fn a_drawer_left_open_is_mentioned_the_next_day() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, clock) = dated(dir.path());
    let again = |app: &mut App| {
        app.handle(Intent::Logout);
        let user_id = app.view().users[0].0.clone();
        app.handle(Intent::Login {
            user_id,
            pin: "123456".into(),
        });
        app.view().notice
    };
    assert_eq!(again(&mut app), "");
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenShift("0".into()));
    app.handle(Intent::Back);
    assert_eq!(again(&mut app), "");
    clock.next_day();
    assert!(again(&mut app).contains("masih terbuka"));
}

#[test]
fn a_shop_that_insists_on_the_drawer_is_told_before_paying() {
    let mut app = app();
    let mut store = app.view().store.unwrap();
    store.require_shift = true;
    app.handle(Intent::OpenSettings);
    app.handle(Intent::SaveSettings(store, PrinterConfig::None));
    app.handle(Intent::Back);
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenPay);
    assert_eq!(app.view().dialog, Dialog::None);
    assert!(app.view().notice.contains("Ctrl+K"));
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenShift("0".into()));
    app.handle(Intent::Back);
    pay(&mut app, "");
    assert!(matches!(app.view().dialog, Dialog::Done { .. }));
}

/// A note of 7.000 with the payment dialog open.
fn paying() -> App {
    let mut app = app();
    scan(&mut app, INDOMIE);
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenPay);
    app
}

fn with(app: &mut App, method: Method, amount: &str) {
    app.handle(Intent::PayWith {
        method,
        amount: amount.into(),
    });
}

#[test]
fn a_note_is_paid_in_three_parts() {
    let mut app = paying();
    with(&mut app, Method::Qris, "2000");
    app.handle(Intent::PayReference("881".into()));
    assert_eq!(app.view().pay.rest, "5.000");
    app.handle(Intent::PayPartCash("1000".into()));
    assert_eq!(app.view().pay.rest, "4.000");
    // Enter pressed twice must not settle the rest in cash.
    app.handle(Intent::Pay(String::new()));
    assert_eq!(sales(&app), 0);
    with(&mut app, Method::Credit, "");
    app.handle(Intent::OpenNewCustomer);
    app.handle(Intent::NewCustomer {
        name: "Bu Siti".into(),
        phone: String::new(),
    });
    let view = app.view();
    assert!(matches!(
        view.dialog,
        Dialog::Done {
            change: Money(0),
            ..
        }
    ));
    assert!(view.notice.contains("Bu Siti"), "{}", view.notice);
    assert_eq!(app.core.customers("siti").unwrap()[0].debt, Money(4000));
}

#[test]
fn escape_takes_back_the_last_part_first() {
    let mut app = paying();
    with(&mut app, Method::Qris, "2000");
    app.handle(Intent::PayReference(String::new()));
    app.handle(Intent::Escape);
    assert_eq!(app.view().dialog, Dialog::Pay);
    assert_eq!(app.view().pay.rest, "7.000");
    app.handle(Intent::Escape);
    assert_eq!(app.view().dialog, Dialog::None);
    assert_eq!(app.view().rows.len(), 1);
}

#[test]
fn more_than_is_due_is_refused_without_cash() {
    let mut app = paying();
    with(&mut app, Method::Card, "7001");
    assert_eq!(app.view().dialog, Dialog::Pay);
    assert!(app.view().error.contains("Lebih dari sisa"));
}

#[test]
fn an_awaited_transfer_is_confirmed_from_the_report() {
    let mut app = paying();
    with(&mut app, Method::Transfer, "");
    app.handle(Intent::TogglePending);
    app.handle(Intent::PayReference(String::new()));
    app.handle(Intent::CloseDone);
    open_last(&mut app);
    assert!(matches!(
        app.view().dialog,
        Dialog::Receipt { pending: true, .. }
    ));
    assert_eq!(report(&app).sales[0].status, "Menunggu");
    app.handle(Intent::ConfirmPayment);
    assert!(matches!(
        app.view().dialog,
        Dialog::Receipt { pending: false, .. }
    ));
    assert_eq!(report(&app).sales[0].status, "");
}

#[test]
fn money_can_go_back_by_the_way_it_came() {
    let mut app = paying();
    with(&mut app, Method::Qris, "");
    app.handle(Intent::PayReference(String::new()));
    app.handle(Intent::CloseDone);
    open_last(&mut app);
    app.handle(Intent::OpenVoid);
    assert_eq!(app.view().correction.unwrap().method, "Tunai");
    app.handle(Intent::NextRefundMethod);
    assert_eq!(app.view().correction.unwrap().method, "QRIS");
    approve(&mut app, "123456");
    assert!(app.view().notice.contains("lewat QRIS"));
}

/// The customers screen with someone who owes 7.000.
fn owing() -> App {
    let mut app = paying();
    with(&mut app, Method::Credit, "");
    app.handle(Intent::OpenNewCustomer);
    app.handle(Intent::NewCustomer {
        name: "Bu Siti".into(),
        phone: "0812".into(),
    });
    app.handle(Intent::CloseDone);
    app.handle(Intent::OpenCustomers);
    app
}

fn pay_debt(app: &mut App, amount: &str) {
    app.handle(Intent::PayDebt {
        amount: amount.into(),
        reference: String::new(),
    });
}

#[test]
fn a_debt_is_paid_bit_by_bit() {
    let mut app = owing();
    app.handle(Intent::OpenDebtPay);
    pay_debt(&mut app, "8000");
    assert!(app.view().error.contains("7.000"), "{}", app.view().error);
    pay_debt(&mut app, "3000");
    assert!(app.view().notice.contains("Sisa Rp 4.000"));
    // The second half of a double Enter.
    pay_debt(&mut app, "3000");
    assert_eq!(app.view().customers.unwrap().debt, "4.000");
    app.handle(Intent::OpenErase);
    assert_eq!(app.view().dialog, Dialog::None);
    app.handle(Intent::OpenDebtPay);
    pay_debt(&mut app, "");
    app.handle(Intent::OpenErase);
    app.handle(Intent::ConfirmErase);
    assert!(app.view().customers.unwrap().rows.is_empty());
}

#[test]
fn a_limit_stops_the_next_debt_where_it_can_still_be_changed() {
    let mut app = owing();
    let id = app.view().customers.unwrap().id;
    app.handle(Intent::SaveCustomer {
        id,
        name: "Bu Siti".into(),
        phone: "0812".into(),
        limit: "10.000".into(),
    });
    assert_eq!(app.view().customers.unwrap().limit, "10.000");
    app.handle(Intent::Back);
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenPay);
    with(&mut app, Method::Credit, "");
    app.handle(Intent::PickCustomer(0));
    assert!(matches!(app.view().dialog, Dialog::PickCustomer { .. }));
    assert!(app.view().error.contains("batas kasbon"));
}

#[test]
fn a_running_report_and_a_drop_leave_the_drawer_open() {
    let mut app = app();
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenShift("100000".into()));
    app.handle(Intent::OpenXReport);
    assert!(matches!(app.view().dialog, Dialog::ShiftReport { .. }));
    app.handle(Intent::Escape);
    app.handle(Intent::OpenCashMove {
        kind: CashKind::Drop,
    });
    app.handle(Intent::CashMove {
        amount: "50000".into(),
        reason: "pemilik".into(),
    });
    let cash = app.view().cash.unwrap();
    assert!(cash.open);
    assert_eq!(cash.moves[0].amount, "-50.000");
    assert_eq!(cash.moves[0].reason, "Setor: pemilik");
}

const PIN: &str = "123456";

/// Adds a user and signs them in.
fn sign_in(app: &mut App, name: &str, role: tokari_core::Role) {
    let owner = app.session.clone().unwrap();
    app.core.save_user(&owner, None, name, role, PIN).unwrap();
    switch(app, name);
}

fn switch(app: &mut App, name: &str) {
    if app.screen != Screen::Login {
        app.handle(Intent::Logout);
    }
    let users = app.view().users;
    let user_id = users.iter().find(|u| u.1 == name).unwrap().0.clone();
    app.handle(Intent::Login {
        user_id,
        pin: PIN.into(),
    });
}

fn answer(app: &mut App, reason: &str, pin: &str) -> Vec<Effect> {
    app.handle(Intent::Answer {
        reason: reason.into(),
        pin: pin.into(),
    })
}

fn receipt_printer() -> PrinterConfig {
    PrinterConfig::Windows {
        name: "Tidak ada".into(),
        paper: Paper::Mm58,
    }
}

#[test]
fn a_count_before_the_star_goes_to_the_next_item_only() {
    let mut app = app();
    scan(&mut app, "12*");
    assert_eq!(app.view().times, "12 x");
    scan(&mut app, INDOMIE);
    assert_eq!(app.view().rows[0].qty, "12");
    scan(&mut app, INDOMIE);
    assert_eq!(app.view().rows[0].qty, "13");
    scan(&mut app, &format!("5*{INDOMIE}"));
    assert_eq!(app.view().rows[0].qty, "18");
    app.handle(Intent::Undo);
    assert_eq!(app.view().rows[0].qty, "13");

    scan(&mut app, "3*");
    app.handle(Intent::Escape);
    assert_eq!(
        (app.view().times.as_str(), app.view().dialog),
        ("", Dialog::None)
    );
    assert!(matches!(
        scan(&mut app, "0*")[..],
        [Effect::Beep(BeepKind::Refused)]
    ));
}

#[test]
fn the_three_outcomes_of_a_scan_sound_different() {
    let mut app = app();
    let sound = |effects: Vec<Effect>| match effects[..] {
        [Effect::Beep(kind)] => kind,
        _ => panic!("no sound"),
    };
    assert_eq!(sound(scan(&mut app, INDOMIE)), BeepKind::Ok);
    assert_eq!(sound(scan(&mut app, "8999999999999")), BeepKind::Unknown);
    app.handle(Intent::Escape);
    let full = sound(scan(&mut app, &format!("9999*{INDOMIE}")));
    assert_eq!(full, BeepKind::Refused);
}

#[test]
fn five_hundred_scans_in_a_row_all_count_and_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let mut app = app_on(Db::open(&path).unwrap(), PrinterConfig::None);
    let start = std::time::Instant::now();
    for _ in 0..500 {
        scan(&mut app, INDOMIE);
    }
    println!("500 scans in {:?}", start.elapsed());
    assert_eq!(app.view().rows[0].qty, "500");
    drop(app);

    // As after a power cut: nothing was closed or signed out.
    let core = Core::new(Db::open(&path).unwrap(), Box::new(SystemClock));
    let mut app = App::new(core, std::env::temp_dir()).unwrap();
    switch(&mut app, "Admin");
    let view = app.view();
    assert_eq!((view.rows[0].qty.as_str(), view.rows.len()), ("500", 1));
    assert!(view.notice.contains("dibuka lagi"), "{}", view.notice);
    pay(&mut app, "");
    assert_eq!(sales(&app), 1);
    assert!(app.core.open_note().unwrap().lines().is_empty());
}

#[test]
fn notes_are_held_by_name_and_called_back() {
    let mut app = app();
    app.handle(Intent::OpenHold);
    assert!(app.view().notice.contains("Tidak ada"));
    for (name, qty) in [("Bu Ani", "2*"), ("", "3*")] {
        scan(&mut app, qty);
        scan(&mut app, INDOMIE);
        app.handle(Intent::OpenHold);
        assert_eq!(app.view().dialog, Dialog::Hold);
        app.handle(Intent::Hold(name.into()));
        assert!(app.view().rows.is_empty());
    }
    assert_eq!(app.view().held_count, 2);
    app.handle(Intent::OpenHold);
    let view = app.view();
    assert_eq!(view.held[0].name, "Bu Ani");
    assert!(view.held[1].name.starts_with("Nota "));
    app.handle(Intent::Recall);
    assert_eq!(app.view().rows[0].qty, "2");
    assert_eq!(app.view().held_count, 1);
    // A second Enter does nothing more.
    app.handle(Intent::Recall);
    pay(&mut app, "");
    app.handle(Intent::CloseDone);

    app.handle(Intent::OpenHold);
    app.handle(Intent::OpenDiscard);
    app.handle(Intent::Escape);
    assert_eq!(app.view().dialog, Dialog::Held);
    app.handle(Intent::OpenDiscard);
    app.handle(Intent::ConfirmDiscard);
    assert_eq!(
        (app.view().held_count, app.view().dialog),
        (0, Dialog::None)
    );
    assert!(actions(&app).contains(&"note.discarded".to_string()));
}

#[test]
fn quick_keys_follow_the_products_marked_for_them() {
    let mut app = app();
    app.handle(Intent::OpenProducts);
    app.handle(Intent::PickProduct(0));
    let id = app.view().editing.unwrap().id;
    app.handle(Intent::SaveProduct {
        id: Some(id),
        name: "Indomie".into(),
        price: "3.500".into(),
        barcode: INDOMIE.into(),
        extras: ProductExtras {
            alias: "supermi".into(),
            quick: true,
            ..Default::default()
        },
    });
    app.handle(Intent::Search("supermi".into()));
    assert!(app.view().products[0].extras.quick);
    app.handle(Intent::Back);
    assert_eq!(app.view().quick, ["Indomie"]);
    scan(&mut app, "4*");
    app.handle(Intent::Quick(0));
    app.handle(Intent::Quick(7));
    assert_eq!(app.view().rows[0].qty, "4");
}

#[test]
fn a_cashier_sees_only_what_a_cashier_may() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    pay(&mut app, "");
    app.handle(Intent::CloseDone);
    app.handle(Intent::OpenProducts);
    app.handle(Intent::PickProduct(0));
    let id = app.view().editing.unwrap().id;
    app.handle(Intent::OpenStockIn(id.clone()));
    app.handle(Intent::StockIn {
        count: "10".into(),
        price: "2500".into(),
    });
    assert_eq!(app.view().editing.unwrap().average, "2.500");
    app.handle(Intent::Back);

    sign_in(&mut app, "Sari", tokari_core::Role::Cashier);
    app.handle(Intent::OpenSettings);
    assert_eq!(app.view().screen, Screen::Sale);
    assert!(app.view().error.contains("admin dan pemilik"));
    app.handle(Intent::OpenReport);
    let report = app.view().report.unwrap();
    assert!(!report.full && report.total.is_empty() && report.profit.is_empty());
    assert!(report.best.is_empty());
    assert_eq!(report.sales.len(), 1);
    app.handle(Intent::ExportReport);
    assert!(app.view().error.contains("pemilik"));
    app.handle(Intent::Back);

    app.handle(Intent::OpenProducts);
    app.handle(Intent::PickProduct(0));
    assert_eq!(app.view().editing.unwrap().average, "");
    app.handle(Intent::SaveProduct {
        id: Some(id),
        name: "Indomie".into(),
        price: "1".into(),
        barcode: INDOMIE.into(),
        extras: Default::default(),
    });
    assert!(app.view().error.contains("harganya"));
    app.handle(Intent::Back);
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenShift("0".into()));
    app.handle(Intent::OpenXReport);
    assert_eq!(app.view().dialog, Dialog::None);
    app.handle(Intent::OpenBalances);
    assert_eq!(app.view().dialog, Dialog::None);
}

#[test]
fn stock_keepers_start_at_the_products_and_ask_to_count() {
    let mut app = app();
    sign_in(&mut app, "Gudang", tokari_core::Role::Stock);
    assert_eq!(app.view().screen, Screen::Products);
    app.handle(Intent::Back);
    app.handle(Intent::Escape);
    assert_eq!(app.view().screen, Screen::Products);
    app.handle(Intent::PickProduct(0));
    let id = app.view().editing.unwrap().id;
    app.handle(Intent::OpenStockCount(id));
    app.handle(Intent::StockCount {
        packs: "".into(),
        pieces: "7".into(),
    });
    assert!(matches!(
        app.view().dialog,
        Dialog::Ask { reason: false, .. }
    ));
    assert_eq!(app.view().approver, "Admin");
    answer(&mut app, "", "000000");
    assert!(app.view().error.contains("PIN salah"));
    assert_eq!(app.view().editing.unwrap().stock, "");
    answer(&mut app, "", PIN);
    assert_eq!(app.view().dialog, Dialog::None);
    assert_eq!(app.view().editing.unwrap().stock, "7 pcs");
    app.handle(Intent::Logout);
    assert_eq!(app.view().screen, Screen::Login);
}

#[test]
fn a_cashier_adds_an_unknown_product_with_leave() {
    let mut app = app();
    sign_in(&mut app, "Sari", tokari_core::Role::Cashier);
    scan(&mut app, "2*8991002101654");
    app.handle(Intent::QuickAdd {
        name: "Teh".into(),
        price: "4000".into(),
    });
    assert!(matches!(app.view().dialog, Dialog::Ask { .. }));
    app.handle(Intent::Escape);
    assert!(matches!(app.view().dialog, Dialog::QuickAdd { .. }));
    app.handle(Intent::QuickAdd {
        name: "Teh".into(),
        price: "4000".into(),
    });
    answer(&mut app, "", PIN);
    assert_eq!(app.view().dialog, Dialog::None);
    assert_eq!(app.view().rows[0].qty, "2");
    // The leave was for that one only.
    scan(&mut app, "8991002101630");
    app.handle(Intent::QuickAdd {
        name: "Kopi".into(),
        price: "4000".into(),
    });
    assert!(matches!(app.view().dialog, Dialog::Ask { .. }));
}

#[test]
fn a_cashier_cancels_a_note_with_someone_elses_pin() {
    let mut app = app();
    sign_in(&mut app, "Budi", tokari_core::Role::Supervisor);
    switch(&mut app, "Admin");
    sign_in(&mut app, "Sari", tokari_core::Role::Cashier);
    scan(&mut app, INDOMIE);
    pay(&mut app, "");
    app.handle(Intent::CloseDone);
    app.handle(Intent::OpenReport);
    app.handle(Intent::OpenSale);
    app.handle(Intent::OpenVoid);
    assert_eq!(app.view().approver, "Admin");
    assert!(app.view().more_approvers);
    app.handle(Intent::NextApprover);
    assert_eq!(app.view().approver, "Budi");
    app.handle(Intent::Approve {
        reason: "salah".into(),
        pin: PIN.into(),
    });
    assert!(app.view().notice.contains("Kembalikan uang"));
    assert_eq!(app.view().report.unwrap().sales[0].status, "Batal");
}

#[test]
fn goods_come_back_without_a_note() {
    let mut app = app();
    app.handle(Intent::OpenFindNote);
    app.handle(Intent::OpenBlindReturn);
    assert_eq!(app.view().screen, Screen::Sale);
    assert!(app.view().notice.contains("Ctrl+J"));
    scan(&mut app, INDOMIE);
    app.handle(Intent::OpenBlindReturn);
    let view = app.view().correction.unwrap();
    assert!(view.blind && view.restocked);
    assert_eq!(view.refund, "3.500");
    app.handle(Intent::Approve {
        reason: "".into(),
        pin: PIN.into(),
    });
    assert!(app.view().error.contains("alasan"));
    app.handle(Intent::Approve {
        reason: "struk hilang".into(),
        pin: PIN.into(),
    });
    assert_eq!(app.view().dialog, Dialog::None);
    assert!(app.view().rows.is_empty());
    assert!(app.view().notice.contains("3.500"));
    app.handle(Intent::OpenReport);
    let report = app.view().report.unwrap();
    assert_eq!(
        (report.total.as_str(), report.sales[0].status.as_str()),
        ("-3.500", "Retur")
    );
    app.handle(Intent::OpenSale);
    assert!(matches!(app.view().dialog, Dialog::ReturnSlip { .. }));
}

#[test]
fn the_drawer_opens_only_with_a_reason() {
    let mut app = app_on(Db::open_in_memory().unwrap(), receipt_printer());
    app.handle(Intent::OpenDrawer);
    assert!(matches!(
        app.view().dialog,
        Dialog::Ask { reason: true, .. }
    ));
    assert_eq!(app.view().approver, "");
    answer(&mut app, "", "");
    assert!(app.view().error.contains("alasan"));
    app.handle(Intent::OpenDrawer);
    let job = job_of(answer(&mut app, "tukar uang", ""));
    assert!(job.open_drawer && job.lines.is_empty());
    let log = app.core.audit_entries().unwrap();
    assert!(log.contains(&("drawer.opened".into(), Some("tukar uang".into()))));

    sign_in(&mut app, "Sari", tokari_core::Role::Cashier);
    app.handle(Intent::OpenDrawer);
    assert_eq!(app.view().approver, "Admin");
    answer(&mut app, "", PIN);
    assert!(app.view().error.contains("alasan"));
    job_of(answer(&mut app, "tukar uang", PIN));
}

fn count_hundreds(app: &mut App, hundreds: &str) {
    let mut typed = vec![String::new(); 10];
    typed[0] = hundreds.into();
    app.handle(Intent::CashCount(typed));
}

#[test]
fn the_drawer_is_handed_to_the_next_cashier() {
    let mut app = app();
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenShift("150000".into()));
    app.handle(Intent::OpenHandOver);
    assert!(app.view().error.contains("Belum ada kasir lain"));
    app.handle(Intent::Back);
    sign_in(&mut app, "Sari", tokari_core::Role::Cashier);
    app.handle(Intent::OpenCash);
    app.handle(Intent::OpenHandOver);
    count_hundreds(&mut app, "1");
    assert!(matches!(app.view().dialog, Dialog::CashDiff { .. }));
    app.handle(Intent::CloseShift("".into()));
    assert!(app.view().error.contains("alasan"));
    app.handle(Intent::CloseShift("tidak tahu".into()));
    assert_eq!(app.view().dialog, Dialog::HandOver);
    app.handle(Intent::HandOver("999999".into()));
    assert!(app.view().error.contains("PIN salah"));
    app.handle(Intent::HandOver(PIN.into()));
    let view = app.view();
    assert_eq!(view.user_name, "Admin");
    assert!(matches!(view.dialog, Dialog::ShiftReport { .. }));
    let cash = view.cash.unwrap();
    assert!(cash.open && cash.opened.contains("Admin") && cash.opened.contains("100.000"));
    app.handle(Intent::Escape);
    app.handle(Intent::OpenBalances);
    let sum = app.view().balances[0].clone();
    assert_eq!((sum.name.as_str(), sum.short.as_str()), ("Sari", "-50.000"));
}

#[test]
fn users_are_added_and_switched_off_on_their_screen() {
    let mut app = app();
    app.handle(Intent::OpenSettings);
    app.handle(Intent::OpenUsers);
    let staff = app.view().staff.unwrap();
    assert_eq!((staff.rows.len(), staff.access.len()), (1, 4));
    app.handle(Intent::NewUser);
    let staff = app.view().staff.unwrap();
    assert_eq!(
        (staff.id.as_str(), staff.roles[staff.role].as_str()),
        ("", "Kasir")
    );
    app.handle(Intent::SaveUser {
        id: "".into(),
        name: "Sari".into(),
        role: staff.role,
        pin: "12".into(),
    });
    assert!(app.view().error.contains("6 angka"));
    app.handle(Intent::SaveUser {
        id: "".into(),
        name: "Sari".into(),
        role: staff.role,
        pin: PIN.into(),
    });
    assert_eq!(app.view().staff.unwrap().name, "Sari");
    app.handle(Intent::ToggleUser);
    assert!(!app.view().staff.unwrap().active);
    assert_eq!(app.view().users.len(), 1);
    app.handle(Intent::ToggleAccess(2));
    assert!(app.view().staff.unwrap().access[2]);
    app.handle(Intent::Back);
    assert_eq!(app.view().screen, Screen::Settings);
}

#[test]
fn unknown_headings_are_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenProducts);
    let list = "No;Item;Jual;EAN;Beli\n1;Teh;6000;111;5000\n";
    app.handle(Intent::ImportFile(import_file(dir.path(), list)));
    assert_eq!(app.view().dialog, Dialog::Form, "{}", app.view().error);
    let form = app.view().form.unwrap();
    assert_eq!(form.title, "Kolom di daftar.csv");
    assert_eq!(
        form.fields[0].options[..3],
        ["Pilih kolomnya", "A: No", "B: Item"]
    );
    assert_eq!(form.fields[2].value, "Tidak ada");
    let send = |app: &mut App, choices: [&str; 3], part: &str| {
        let mut values: Vec<String> = choices.map(String::from).to_vec();
        values.resize(8, "Tidak ada".into());
        app.handle(Intent::SubmitForm(values));
        assert!(app.view().error.contains(part), "{}", app.view().error);
    };
    send(
        &mut app,
        ["Pilih kolomnya", "C: Jual", "D: EAN"],
        "nama barang dan harga",
    );
    send(&mut app, ["B: Item", "C: Jual", "C: Jual"], "dua kali");
    assert_eq!(app.view().dialog, Dialog::Form);
    send(&mut app, ["B: Item", "C: Jual", "D: EAN"], "");
    assert_eq!(app.view().dialog, Dialog::Import);
    app.handle(Intent::ConfirmImport);
    let found = app.view().products;
    let tea = found.iter().find(|p| p.name == "Teh").unwrap();
    assert_eq!((tea.price.as_str(), tea.barcode.as_str()), ("6.000", "111"));
    // Known headings are filled in already.
    let list = "nama;Jual\nKopi;2000\n";
    app.handle(Intent::ImportFile(import_file(dir.path(), list)));
    assert_eq!(app.view().form.unwrap().fields[0].value, "A: nama");
    app.handle(Intent::Escape);
    assert_eq!(
        (app.view().dialog, app.view().screen),
        (Dialog::None, Screen::Products)
    );
}

#[test]
fn a_new_price_for_the_box_is_shown_before_it_is_imported() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenProducts);
    let list = |price: &str| {
        format!(
            "nama;harga;barcode;satuan besar;isi;harga satuan besar\n\
             Indomie;3500;{INDOMIE};dus;40;{price}\n"
        )
    };
    for (price, expected) in [("130000", None), ("135000", Some("130.000 → 135.000"))] {
        app.handle(Intent::ImportFile(import_file(dir.path(), &list(price))));
        app.handle(Intent::SetImportUpdate(true));
        let changes = app.view().import.unwrap().changes;
        match expected {
            None => assert!(changes.is_empty(), "{changes:?}"),
            Some(text) => assert!(changes[0].1.contains(text), "{changes:?}"),
        }
        app.handle(Intent::ConfirmImport);
    }
}

#[test]
fn the_product_list_is_exported() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenProducts);
    app.handle(Intent::ExportProducts);
    let path = dir.path().join("daftar-barang-2026-12-27.xlsx");
    assert!(path.exists(), "{}", app.view().notice);
    app.handle(Intent::ImportFile(path));
    let view = app.view().import.unwrap();
    assert_eq!((view.added, view.updated, view.skipped), (0, 0, 1));
}

/// A catalog of `n` drinks, signed with a key of its own.
mod catalog {
    use ed25519_dalek::SigningKey;
    use tokari_catalog::{Entry, Store, full, unpack, update};

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    pub fn code(n: u32) -> String {
        (0..10)
            .map(|check| format!("8991{n:08}{check}"))
            .find(|code| tokari_domain::is_gtin(code))
            .unwrap()
    }

    fn entries(n: u32, name: &str) -> Vec<Entry> {
        (0..n)
            .map(|i| Entry {
                gtin: code(i),
                name: format!("{name} {i}"),
                brand: "Sosro".into(),
                category: "Minuman".into(),
                unit: "botol".into(),
                source: "buatan sendiri".into(),
                updated: "2026-12-29".into(),
                ..Entry::default()
            })
            .collect()
    }

    pub fn first(n: u32) -> Vec<u8> {
        full(&entries(n, "Teh"), "2026.12.1", "0.10.0", &key()).unwrap()
    }

    pub fn next(n: u32) -> Vec<u8> {
        let earlier = unpack(&first(3), &key().verifying_key()).unwrap();
        update(
            &earlier,
            &entries(n, "Teh Baru"),
            "2026.12.2",
            "0.10.0",
            &key(),
        )
        .unwrap()
    }

    pub fn open(dir: &std::path::Path) -> Store {
        Store::open(dir, &first(3), key().verifying_key(), "0.10.0").unwrap()
    }
}

fn with_catalog(dir: &Path) -> (App, HandClock) {
    let (mut app, clock) = dated(dir);
    app.core.set_catalog(catalog::open(dir));
    (app, clock)
}

fn office(app: &App) -> OfficeView {
    app.view().office.unwrap()
}

/// Opens a page of the back office by its name in the menu.
fn open_page(app: &mut App, name: &str) {
    app.handle(Intent::OpenOffice);
    let at = office(app).rows.iter().position(|r| r[0] == name);
    let at = at.unwrap_or_else(|| panic!("no {name}"));
    app.handle(Intent::OfficeSelect(at));
    app.handle(Intent::OfficeEnter(String::new()));
}

fn press(app: &mut App, key: &str) -> Vec<Effect> {
    app.handle(Intent::OfficeKey(key.into()))
}

fn submit(app: &mut App, values: &[&str]) {
    let values = values.iter().map(|v| v.to_string()).collect();
    app.handle(Intent::SubmitForm(values));
}

#[test]
fn the_catalog_names_what_is_scanned_for_the_first_time() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = with_catalog(dir.path());
    let code = catalog::code(1);
    scan(&mut app, &code);
    let Dialog::QuickAdd { barcode, name } = app.view().dialog else {
        panic!("{:?}", app.view().dialog)
    };
    assert_eq!((barcode, name.as_str()), (code.clone(), "Teh 1"));
    app.handle(Intent::QuickAdd {
        name,
        price: "5000".into(),
    });
    assert_eq!(app.view().rows[0].name, "Teh 1 (botol)");
    assert_eq!(app.view().total, "5.000");
}

#[test]
fn a_catalog_that_was_found_waits_for_the_note_to_be_paid() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = with_catalog(dir.path());
    assert!(app.catalog_due().is_none(), "not without permission");
    open_page(&mut app, "Katalog barcode");
    press(&mut app, "i");
    assert!(app.view().notice.contains("sekali sehari"));
    app.handle(Intent::Escape);
    app.handle(Intent::Escape);
    let Some(Effect::FetchCatalog { current, skip }) = app.catalog_due() else {
        panic!("should look")
    };
    assert_eq!((current.as_str(), skip), ("2026.12.1", None));
    assert!(app.catalog_due().is_none(), "one at a time");
    scan(&mut app, INDOMIE);
    app.catalog_fetched(Ok(Some(catalog::next(4))));
    assert!(!app.tick(), "to be repeated soon");
    assert_eq!(app.core.catalog_info().unwrap().version, "2026.12.1");
    pay(&mut app, "");
    assert!(app.tick());
    assert_eq!(app.core.catalog_info().unwrap().version, "2026.12.2");
    assert!(app.catalog_due().is_none(), "not again today");
}

#[test]
fn a_failed_look_is_repeated_and_shown_on_its_page() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = with_catalog(dir.path());
    open_page(&mut app, "Katalog barcode");
    press(&mut app, "i");
    assert!(app.catalog_due().is_some());
    app.catalog_fetched(Err("Tidak ada internet.".into()));
    assert!(app.view().error.is_empty(), "nobody asked");
    assert!(office(&app).note.contains("Tidak ada internet."));
    assert!(app.catalog_due().is_some());
    // Someone presses the key while that is still going on.
    assert!(press(&mut app, "u").is_empty());
    app.catalog_fetched(Err("Tidak ada internet.".into()));
    assert_eq!(app.view().error, "Tidak ada internet.");
}

#[test]
fn a_newer_catalog_is_offered_installed_and_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, clock) = with_catalog(dir.path());
    open_page(&mut app, "Katalog barcode");
    assert_eq!(office(&app).period, "versi 2026.12.1, 3 barang");
    assert_eq!(office(&app).rows[0][1], "Teh 0");
    app.handle(Intent::OfficeEnter("teh 2".into()));
    assert_eq!(office(&app).rows.len(), 1);
    app.handle(Intent::OfficeEnter(String::new()));
    assert_eq!(office(&app).rows.len(), 3);
    let effects = press(&mut app, "u");
    assert!(matches!(effects[..], [Effect::FetchCatalog { .. }]));
    assert!(office(&app).note.contains("Sedang memeriksa"));
    app.catalog_fetched(Ok(None));
    assert_eq!(app.view().notice, "Katalog sudah yang terbaru.");
    press(&mut app, "u");
    app.catalog_fetched(Ok(Some(catalog::next(4))));
    let Dialog::Confirm { title, .. } = app.view().dialog else {
        panic!("{}", app.view().error)
    };
    assert!(
        title.contains("2026.12.2") && title.contains("1 barang baru"),
        "{title}"
    );
    app.handle(Intent::Accept);
    assert_eq!(office(&app).period, "versi 2026.12.2, 4 barang");
    press(&mut app, "b");
    app.handle(Intent::Accept);
    assert_eq!(office(&app).period, "versi 2026.12.1, 3 barang");
    // The one turned away does not come back by itself.
    press(&mut app, "i");
    assert!(app.catalog_due().is_none(), "someone looked just now");
    clock.next_day();
    let Some(Effect::FetchCatalog { skip, .. }) = app.catalog_due() else {
        panic!("should look")
    };
    assert_eq!(skip.as_deref(), Some("2026.12.2"));
}

#[test]
fn a_package_from_a_file_is_checked_before_it_is_offered() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = with_catalog(dir.path());
    let path = dir.path().join("baru.katalog");
    std::fs::write(&path, catalog::next(4)).unwrap();
    app.handle(Intent::CatalogFile(path.clone()));
    assert_eq!(app.view().dialog, Dialog::None, "only on its page");
    open_page(&mut app, "Katalog barcode");
    assert!(matches!(
        press(&mut app, "n")[..],
        [Effect::PickCatalogFile]
    ));
    let mut forged = catalog::next(4);
    let last = forged.len() - 1;
    forged[last] ^= 1;
    let bad = dir.path().join("palsu.katalog");
    std::fs::write(&bad, forged).unwrap();
    app.handle(Intent::CatalogFile(bad));
    // Damage behind the signature shows when it is unpacked.
    if matches!(app.view().dialog, Dialog::Confirm { .. }) {
        app.handle(Intent::Accept);
    }
    assert!(!app.view().error.is_empty());
    assert_eq!(office(&app).period, "versi 2026.12.1, 3 barang");
    app.handle(Intent::CatalogFile(path));
    app.handle(Intent::Accept);
    assert_eq!(office(&app).period, "versi 2026.12.2, 4 barang");
}

#[test]
fn many_prices_change_after_a_preview_and_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenProducts);
    app.handle(Intent::SaveProduct {
        id: None,
        name: "Aqua".into(),
        price: "4000".into(),
        barcode: "555".into(),
        extras: ProductExtras {
            quick: true,
            ..Default::default()
        },
    });
    app.handle(Intent::Back);
    scan(&mut app, INDOMIE);
    open_page(&mut app, "Ubah massal");
    press(&mut app, "n");
    let mut form = ["Satu kategori", "", "Naikkan harga", "10%", "Kelipatan 500"];
    submit(&mut app, &form);
    assert!(
        app.view().error.contains("Belum ada kategori"),
        "{}",
        app.view().error
    );
    form[0] = "Semua barang";
    for wrong in ["", "0", "0%", "banyak", "5000%"] {
        form[3] = wrong;
        submit(&mut app, &form);
        assert!(
            app.view().error.contains("contoh 5%"),
            "{wrong} {}",
            app.view().error
        );
    }
    form[3] = "10%";
    submit(&mut app, &form);
    let view = office(&app);
    assert_eq!(view.title, "Naik 10%, semua barang");
    assert_eq!(view.rows[0][..4], ["Aqua", "pcs", "4.000", "4.500"]);
    assert_eq!(view.rows[1][..4], ["Indomie", "pcs", "3.500", "4.000"]);
    press(&mut app, "s");
    app.handle(Intent::Accept);
    assert_eq!(office(&app).title, "Ubah massal");
    assert_eq!(office(&app).rows[0][3], "2");
    assert!(
        app.view().notice.contains("2 harga diubah"),
        "{}",
        app.view().notice
    );
    // The open note and the quick keys follow.
    assert_eq!(app.view().total, "4.000");
    app.handle(Intent::Escape);
    app.handle(Intent::Escape);
    app.handle(Intent::Quick(0));
    assert_eq!(app.view().total, "8.500");
    open_page(&mut app, "Ubah massal");
    press(&mut app, "b");
    app.handle(Intent::Accept);
    assert_eq!(app.view().total, "7.500");
    assert_eq!(office(&app).rows[0][4], "Dibatalkan");
    press(&mut app, "b");
    assert!(app.view().error.contains("sudah dibatalkan"));
}

#[test]
fn leaving_a_preview_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    open_page(&mut app, "Ubah massal");
    press(&mut app, "n");
    submit(
        &mut app,
        &["Semua barang", "", "Pindah rak", "A1", "Tidak dibulatkan"],
    );
    assert_eq!(office(&app).rows[0], ["Indomie", "pcs", "", "A1"]);
    press(&mut app, "d");
    assert!(office(&app).rows.is_empty());
    press(&mut app, "s");
    assert!(app.view().error.contains("Tidak ada"));
    app.handle(Intent::Escape);
    assert_eq!(office(&app).title, "Ubah massal");
    assert!(office(&app).rows.is_empty());
}

#[test]
fn labels_are_gathered_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = dated(dir.path());
    app.handle(Intent::OpenProducts);
    app.handle(Intent::SaveProduct {
        id: None,
        name: "Es batu".into(),
        price: "2000".into(),
        barcode: "".into(),
        extras: Default::default(),
    });
    app.handle(Intent::Back);
    open_page(&mut app, "Label dan barcode");
    app.handle(Intent::OfficeEnter(INDOMIE.into()));
    app.handle(Intent::OfficeEnter(INDOMIE.into()));
    assert_eq!(
        office(&app).rows,
        [["Indomie", "pcs", "3.500", "0089686010947", "", "2"]]
    );
    press(&mut app, "t");
    submit(&mut app, &["Semua barang", "", ""]);
    assert_eq!(app.view().notice, "1 barang ditambahkan.");
    assert_eq!(office(&app).rows[1][3], "belum ada");
    press(&mut app, "k");
    app.handle(Intent::Accept);
    let code = office(&app).rows[1][3].clone();
    assert!(tokari_domain::is_shop_barcode(&code), "{code}");
    app.handle(Intent::OfficeSelect(1));
    app.handle(Intent::OfficeEnter(String::new()));
    submit(&mut app, &["0"]);
    assert!(app.view().error.contains("1 sampai 500"));
    submit(&mut app, &["30"]);
    assert_eq!(office(&app).period, "32 label");
    press(&mut app, "s");
    let sheet = app.view().form.unwrap().fields[0].options[1].clone();
    submit(&mut app, &[&sheet, "66", "Tidak, kertas stiker"]);
    assert!(
        app.view().error.contains("65 label"),
        "{}",
        app.view().error
    );
    submit(&mut app, &[&sheet, "3", "Tidak, kertas stiker"]);
    let path = dir.path().join("label").join("label-2026-12-27.pdf");
    assert!(path.exists(), "{} {}", app.view().error, app.view().notice);
    // The list is still there after a look elsewhere, with today's prices.
    app.handle(Intent::Escape);
    app.handle(Intent::Escape);
    open_page(&mut app, "Label dan barcode");
    assert_eq!(office(&app).rows.len(), 2);
    press(&mut app, "b");
    app.handle(Intent::Accept);
    assert!(office(&app).rows.is_empty());
}

#[test]
fn a_cashier_sees_none_of_these_pages() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = with_catalog(dir.path());
    let s = app.session.clone().unwrap();
    app.core
        .save_user(&s, None, "Gudi", tokari_core::Role::Stock, "123456")
        .unwrap();
    app.handle(Intent::Logout);
    let users = app.view().users;
    let id = users.iter().find(|u| u.1 == "Gudi").unwrap().0.clone();
    app.handle(Intent::Login {
        user_id: id,
        pin: "123456".into(),
    });
    app.handle(Intent::OpenOffice);
    let names: Vec<String> = office(&app).rows.iter().map(|r| r[0].clone()).collect();
    assert_eq!(names, ["Opname stok", "Label dan barcode"]);
    app.handle(Intent::OfficeSelect(1));
    app.handle(Intent::OfficeEnter(String::new()));
    app.handle(Intent::OfficeEnter("Indomie".into()));
    assert_eq!(office(&app).rows.len(), 1);
    app.handle(Intent::Escape);
    app.handle(Intent::Escape);
    app.handle(Intent::ExportProducts);
    assert!(
        app.view().error.contains("admin atau pemilik"),
        "{}",
        app.view().error
    );
}
