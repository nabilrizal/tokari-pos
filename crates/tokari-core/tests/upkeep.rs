//! Updating the program, everything in one file, and the diagnosis.

mod common;

use calamine::{Data, Reader, Xlsx, open_workbook};
use common::*;
use tokari_core::*;
use tokari_data::customers::CustomerInput;
use tokari_domain::*;

fn shop() -> (Core, TestClock, Session) {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    (core, clock, s)
}

fn sell(core: &mut Core, s: &Session) {
    let unit = core.add_product(s, "Beras Rahasia", Money(10_000), "899");
    let mut cart = Cart::default();
    cart.add(unit.unwrap()).unwrap();
    core.checkout(s, &cart, Money(10_000)).unwrap();
}

#[test]
fn the_program_is_not_replaced_while_the_drawer_is_open() {
    let (mut core, _, s) = shop();
    let dir = tempfile::tempdir().unwrap();
    core.open_shift(&s, Money(100_000)).unwrap();
    let refused = core.before_update(&s, "0.12.0", dir.path());
    assert!(matches!(refused, Err(CoreError::InvalidInput(t)) if t.contains("Tutup kas")));
    let mut count = DrawerCount([0; DENOMINATIONS.len()]);
    count.0[0] = 1;
    core.close_shift(&s, &count, "").unwrap();
    let copy = core.before_update(&s, "0.12.0", dir.path()).unwrap();
    assert!(copy.exists());
    assert_eq!(audit_actions(&core).last().unwrap(), "update.started");
}

#[test]
fn going_back_is_only_free_while_nothing_was_recorded() {
    let (mut core, clock, s) = shop();
    let dir = tempfile::tempdir().unwrap();
    let copy = core.before_update(&s, "0.12.0", dir.path()).unwrap();
    // Signing in and backing up are no loss.
    clock.advance(60);
    let user = s.user_id.clone();
    core.login(&user, "123456").unwrap();
    core.after_update("0.12.0", None).unwrap();
    assert!(!core.recorded_since(&copy).unwrap());
    sell(&mut core, &s);
    assert!(core.recorded_since(&copy).unwrap());
}

#[test]
fn updates_are_looked_for_once_a_day_and_only_if_allowed() {
    let (mut core, clock, s) = shop();
    assert!(!core.update_check_due().unwrap());
    core.allow_update_checks(&s, true).unwrap();
    assert!(core.update_check_due().unwrap());
    core.update_checked().unwrap();
    assert!(!core.update_check_due().unwrap());
    clock.advance(24 * 3600);
    assert!(core.update_check_due().unwrap());
    // A look made while the clock was wrong does not stop the next.
    core.update_checked().unwrap();
    clock.advance(-10 * 24 * 3600);
    assert!(core.update_check_due().unwrap());
}

#[test]
fn everything_ends_up_in_one_workbook_without_secrets() {
    let (mut core, _, s) = shop();
    sell(&mut core, &s);
    let dir = tempfile::tempdir().unwrap();
    let held = core.everything(&s).unwrap();
    assert!(
        held.contains(&("Nota", 1)) && held.contains(&("Barang", 1)),
        "{held:?}"
    );
    let path = core.export_everything(&s, dir.path()).unwrap();
    let again = core.export_everything(&s, dir.path()).unwrap();
    assert_ne!(path, again);
    // Nothing half written is left beside them.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);

    let mut book: Xlsx<_> = open_workbook(&path).unwrap();
    let notes = book.worksheet_range("Nota").unwrap();
    assert_eq!(notes.height(), 2);
    let find = |name: &str| notes.rows().next().unwrap().iter().position(|c| c == name);
    let total = &notes.rows().nth(1).unwrap()[find("Total").unwrap()];
    assert_eq!(total, &Data::Float(10_000.0));
    for name in book.sheet_names() {
        let sheet = book.worksheet_range(&name).unwrap();
        let secret = |c: &Data| c.to_string().contains("$argon2");
        assert!(!sheet.rows().flatten().any(secret), "{name}");
    }
}

#[test]
fn a_cashier_cannot_take_everything_along() {
    let (mut core, _, s) = shop();
    let dir = tempfile::tempdir().unwrap();
    core.save_user(&s, None, "Rina", Role::Cashier, "111111")
        .unwrap();
    let rina = core.users().unwrap();
    let rina = &rina.iter().find(|(_, name)| name == "Rina").unwrap().0;
    let rina = core.login(rina, "111111").unwrap();
    let refused = core.export_everything(&rina, dir.path());
    assert!(matches!(
        refused,
        Err(CoreError::NeedsApproval(Right::Manage))
    ));
    assert!(core.allow_update_checks(&rina, true).is_err());
}

#[test]
fn the_diagnosis_names_nobody() {
    let (mut core, _, s) = shop();
    sell(&mut core, &s);
    let siti = CustomerInput {
        name: "Bu Siti".into(),
        phone: "08123456".into(),
        limit: None,
    };
    core.save_customer(&s, None, &siti).unwrap();
    let printer = PrinterConfig::Lan {
        host: "192.168.7.77".into(),
        port: 9100,
        paper: tokari_print::Paper::Mm58,
    };
    let store = core.store().unwrap();
    core.save_settings(&s, store, printer).unwrap();
    let text = core.diagnosis().unwrap().join("\n");
    assert!(text.contains("Baris sale: 1"), "{text}");
    for private in [
        "Maju", "Melati", "Admin", "Siti", "0812", "Rahasia", "192.168", "899",
    ] {
        assert!(!text.contains(private), "{private}\n{text}");
    }
}
