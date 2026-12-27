mod common;

use common::*;
use tokari_core::*;
use tokari_domain::{Cart, DomainError, MAX_PRICE, Money, SellableUnit};

fn session(core: &mut Core, user: &str) -> Session {
    core.login(user, "123456").unwrap()
}

fn shop() -> (Core, TestClock, Session, SellableUnit) {
    let (mut core, clock, user, _) = ready();
    let s = session(&mut core, &user);
    let unit = core
        .add_product(&s, "Indomie", Money(3500), "089686010947")
        .unwrap();
    (core, clock, s, unit)
}

fn cart_of(unit: &SellableUnit) -> Cart {
    let mut cart = Cart::default();
    cart.add(unit.clone()).unwrap();
    cart
}

#[test]
fn scan_finds_upc_saved_as_13_digits() {
    let (core, _, _, unit) = shop();
    for code in ["089686010947", "0089686010947", " 089686010947 "] {
        assert_eq!(
            core.scan(code).unwrap(),
            Scan::Found(unit.clone()),
            "{code}"
        );
    }
}

#[test]
fn scan_unknown_returns_normalized_code() {
    let (core, ..) = shop();
    assert_eq!(
        core.scan("089686386219").unwrap(),
        Scan::Unknown("0089686386219".into())
    );
    assert_eq!(core.scan("  ").unwrap(), Scan::Empty);
}

#[test]
fn name_that_looks_like_barcode_rejected() {
    let (mut core, _, s, _) = shop();
    for name in ["89686010", "0089686386219"] {
        assert!(matches!(
            core.add_product(&s, name, Money(1), ""),
            Err(CoreError::InvalidInput(_))
        ));
    }
    core.add_product(&s, "555", Money(1), "").unwrap();
}

#[test]
fn name_required_and_max_100_chars() {
    let (mut core, _, s, _) = shop();
    for name in ["", "   ", &"a".repeat(101)] {
        assert!(matches!(
            core.add_product(&s, name, Money(1), ""),
            Err(CoreError::InvalidInput(_))
        ));
    }
    core.add_product(&s, &"é".repeat(100), Money(1), "")
        .unwrap();
}

#[test]
fn price_range_enforced() {
    let (mut core, _, s, _) = shop();
    for price in [-1, MAX_PRICE + 1] {
        assert!(matches!(
            core.add_product(&s, "X", Money(price), ""),
            Err(CoreError::Domain(DomainError::PriceOutOfRange))
        ));
    }
    core.add_product(&s, "Gratis", Money(0), "").unwrap();
}

#[test]
fn product_changes_are_audited_with_old_and_new_price() {
    let (mut core, _, s, _) = shop();
    let id = core.search("Indomie").unwrap()[0].product_id.clone();
    core.update_product(&s, &id, "Indomie", Money(4000), "089686010947")
        .unwrap();
    core.archive_product(&s, &id).unwrap();
    let entries = core.audit_entries().unwrap();
    let detail = |action: &str| {
        entries
            .iter()
            .find(|(a, _)| a == action)
            .and_then(|(_, d)| d.clone())
            .unwrap()
    };
    assert!(detail("product.updated").contains("3500 -> 4000"));
    assert!(detail("product.created").contains("Indomie"));
    assert!(detail("product.archived").contains(&id));
}

#[test]
fn checkout_uses_cart_price_after_product_edit() {
    let (mut core, _, s, unit) = shop();
    let cart = cart_of(&unit);
    let id = core.search("Indomie").unwrap()[0].product_id.clone();
    core.update_product(&s, &id, "Indomie", Money(9000), "")
        .unwrap();
    let done = core.checkout(&s, &cart, Money(5000)).unwrap();
    assert_eq!(
        (done.sale.total, done.sale.change),
        (Money(3500), Money(1500))
    );
}

#[test]
fn checkout_after_archive_still_succeeds() {
    let (mut core, _, s, unit) = shop();
    let cart = cart_of(&unit);
    let id = core.search("Indomie").unwrap()[0].product_id.clone();
    core.archive_product(&s, &id).unwrap();
    core.checkout(&s, &cart, Money(3500)).unwrap();
}

#[test]
fn checkout_numbers_the_receipt_and_queues_printing_only_with_a_printer() {
    let (mut core, _, s, unit) = shop();
    let done = core.checkout(&s, &cart_of(&unit), Money(3500)).unwrap();
    assert_eq!(done.sale.number, "K01-261227-0001");
    assert_eq!(done.sale.print_job_id, None);
    assert!(!done.clock_rolled_back);
    let store = core.store().unwrap();
    let printer = PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 9100,
        paper: tokari_print::Paper::Mm58,
    };
    core.save_settings(&s, store, printer).unwrap();
    let done = core.checkout(&s, &cart_of(&unit), Money(3500)).unwrap();
    assert!(done.sale.print_job_id.is_some());
}

#[test]
fn clock_rollback_flagged_and_audited() {
    let (mut core, clock, s, unit) = shop();
    core.checkout(&s, &cart_of(&unit), Money(3500)).unwrap();
    clock.advance(-3600);
    let done = core.checkout(&s, &cart_of(&unit), Money(3500)).unwrap();
    assert!(done.clock_rolled_back);
    assert!(audit_actions(&core).contains(&"clock.rollback".to_string()));
}

#[test]
fn tendered_below_total_saves_nothing() {
    let (mut core, _, s, unit) = shop();
    assert!(core.checkout(&s, &cart_of(&unit), Money(3000)).is_err());
    assert!(!audit_actions(&core).contains(&"sale.completed".to_string()));
}

#[test]
fn search_puts_the_exact_barcode_first() {
    let (mut core, _, s, _) = shop();
    core.add_product(&s, "Aqua", Money(4000), "8991010")
        .unwrap();
    core.add_product(&s, "Zaitun", Money(9000), "1010").unwrap();
    assert_eq!(core.search("1010").unwrap()[0].name, "Zaitun");
    assert_eq!(core.search("1010").unwrap().len(), 2);
}

#[test]
fn name_containing_a_scanned_barcode_rejected() {
    let (mut core, _, s, _) = shop();
    for name in ["Sabun 8996001600269", "0089686010947Teh Botol"] {
        assert!(matches!(
            core.add_product(&s, name, Money(1), ""),
            Err(CoreError::InvalidInput(_))
        ));
    }
    core.add_product(&s, "Baterai 2500mAh isi 4", Money(1), "")
        .unwrap();
}
