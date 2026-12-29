//! The catalog in use at the counter, and that it leaves the shop alone.

mod common;

use std::path::Path;

use common::*;
use ed25519_dalek::SigningKey;
use tokari_catalog::{Entry, Store, full, unpack, update};
use tokari_core::*;
use tokari_data::Db;
use tokari_data::products::Details;
use tokari_domain::{Cart, Money, Qty, is_gtin};

const APP: &str = "0.10.0";

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn gtin(n: u32) -> String {
    (0..10)
        .map(|check| format!("8991{n:08}{check}"))
        .find(|code| is_gtin(code))
        .unwrap()
}

fn entry(n: u32, name: &str) -> Entry {
    Entry {
        gtin: gtin(n),
        name: format!("{name} {n}"),
        brand: "Sosro".into(),
        category: "minuman".into(),
        unit: "botol".into(),
        source: "buatan sendiri".into(),
        updated: "2026-12-29".into(),
        ..Entry::default()
    }
}

fn entries(n: u32, name: &str) -> Vec<Entry> {
    (0..n).map(|n| entry(n, name)).collect()
}

fn with_catalog(core: &mut Core, dir: &Path, n: u32) -> Vec<u8> {
    let first = full(&entries(n, "Teh"), "2026.12.1", APP, &key()).unwrap();
    core.set_catalog(Store::open(dir, &first, key().verifying_key(), APP).unwrap());
    first
}

fn newer(first: &[u8], n: u32) -> Vec<u8> {
    let earlier = unpack(first, &key().verifying_key()).unwrap();
    update(&earlier, &entries(n, "Teh Baru"), "2026.12.2", APP, &key()).unwrap()
}

fn shop() -> (Core, Session, TestClock) {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    (core, s, clock)
}

#[test]
fn a_new_product_takes_over_what_the_catalog_knows() {
    let (mut core, s, _) = shop();
    let dir = tempfile::tempdir().unwrap();
    with_catalog(&mut core, dir.path(), 3);
    core.add_product(&s, "Kopi", Money(2_000), "").unwrap();
    let kopi = core.search("Kopi").unwrap().remove(0);
    let details = Details {
        category: "Minuman".into(),
        ..Details::default()
    };
    core.set_details(&s, &kopi.product_id, &details).unwrap();
    let code = gtin(1);
    assert!(matches!(core.scan(&code).unwrap(), Scan::Unknown(_)));
    let known = core.catalog_entry(&code).unwrap();
    assert_eq!(known.name, "Teh 1");
    let unit = core
        .add_product(&s, &known.name, Money(5_000), &code)
        .unwrap();
    assert_eq!(
        (unit.unit_name.as_str(), unit.price),
        ("botol", Money(5_000))
    );
    let row = core.search("Teh 1").unwrap().remove(0);
    assert_eq!(row.details.category, "Minuman", "as the shop spells it");
    assert_eq!(row.details.brand, "Sosro");
    // The form on the products page does the same.
    let form = ProductForm {
        name: "Teh Botol".into(),
        price: Money(5_000),
        barcode: gtin(2),
        ..ProductForm::default()
    };
    let row = core.save_product(&s, None, &form).unwrap();
    assert_eq!(
        (row.unit_name.as_str(), row.details.brand.as_str()),
        ("botol", "Sosro")
    );
    assert!(core.catalog_entry("8992761002015").is_none());
}

/// The promise of the plan: whatever the catalog brings, prices, costs, and
/// stock are the shop's own.
#[test]
fn five_thousand_changes_leave_the_shop_alone() {
    let dir = tempfile::tempdir().unwrap();
    let clock = TestClock::new();
    let shop = dir.path().join("tokari.db");
    let mut core = Core::new(Db::open(&shop).unwrap(), Box::new(clock));
    core.setup(setup_input()).unwrap();
    let user = core.users().unwrap()[0].0.clone();
    let s = core.login(&user, "123456").unwrap();
    let first = with_catalog(&mut core, dir.path(), 5_000);
    for n in 0..20 {
        let known = core.catalog_entry(&gtin(n)).unwrap();
        core.add_product(&s, &known.name, Money(5_000 + i64::from(n)), &gtin(n))
            .unwrap();
        let row = core.search(&known.name).unwrap().remove(0);
        core.receive_stock(
            &s,
            &row.product_id,
            Qty::units(9),
            false,
            Some(Money(4_000)),
        )
        .unwrap();
    }
    let everything = |path: &Path| -> Vec<String> {
        let db = rusqlite::Connection::open(path).unwrap();
        let mut found = Vec::new();
        for table in [
            "product",
            "product_unit",
            "product_barcode",
            "price_change",
            "unit_price",
            "stock_move",
        ] {
            let mut rows = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let columns = rows.column_count();
            let lines = rows
                .query_map([], |r| {
                    (0..columns)
                        .map(|c| r.get::<_, rusqlite::types::Value>(c))
                        .collect::<Result<Vec<_>, _>>()
                })
                .unwrap();
            found.extend(lines.map(|l| format!("{table} {:?}", l.unwrap())));
        }
        found
    };
    let before = everything(&shop);
    assert!(before.len() >= 80, "{}", before.len());
    let manifest = core
        .install_catalog(Some(&s), &newer(&first, 5_000))
        .unwrap();
    assert_eq!(manifest.changed, 5_000);
    assert_eq!(core.catalog_entry(&gtin(7)).unwrap().name, "Teh Baru 7");
    assert_eq!(everything(&shop), before);
    core.roll_back_catalog(&s).unwrap();
    assert_eq!(everything(&shop), before);
    assert_eq!(core.catalog_entry(&gtin(7)).unwrap().name, "Teh 7");
    let actions = audit_actions(&core);
    for action in ["catalog.installed", "catalog.rolled_back"] {
        assert!(actions.contains(&action.to_string()), "{action}");
    }
}

#[test]
fn the_shop_sells_without_a_catalog() {
    let (mut core, s, _) = shop();
    core.add_product(&s, "Kopi", Money(2_000), &gtin(1))
        .unwrap();
    assert!(core.catalog_entry(&gtin(1)).is_none());
    assert!(core.catalog_search("teh", 10).unwrap().is_empty());
    assert_eq!(core.catalog_info().unwrap(), CatalogInfo::default());
    assert!(core.look_at_catalog(b"x").is_err());
    assert!(core.install_catalog(Some(&s), b"x").is_err());
    assert!(!core.catalog_check_due().unwrap());
    let mut cart = Cart::default();
    let Scan::Found(unit) = core.scan(&gtin(1)).unwrap() else {
        panic!("not found")
    };
    cart.add(unit).unwrap();
    core.checkout(&s, &cart, Money(2_000)).unwrap();
}

#[test]
fn looking_for_updates_needs_permission_and_a_day_between() {
    let (mut core, s, clock) = shop();
    let dir = tempfile::tempdir().unwrap();
    with_catalog(&mut core, dir.path(), 3);
    assert!(!core.catalog_check_due().unwrap(), "off until allowed");
    core.allow_catalog_checks(&s, true).unwrap();
    assert!(core.catalog_check_due().unwrap());
    core.catalog_checked().unwrap();
    assert!(!core.catalog_check_due().unwrap());
    clock.advance(23 * 3_600);
    assert!(!core.catalog_check_due().unwrap());
    clock.advance(3_600);
    assert!(core.catalog_check_due().unwrap());
    // The clock was a year ahead at the last look.
    clock.advance(365 * 86_400);
    core.catalog_checked().unwrap();
    clock.advance(-365 * 86_400);
    assert!(core.catalog_check_due().unwrap());
    core.allow_catalog_checks(&s, false).unwrap();
    assert!(!core.catalog_check_due().unwrap());
}

#[test]
fn a_version_turned_away_is_remembered() {
    let (mut core, s, _) = shop();
    let dir = tempfile::tempdir().unwrap();
    let first = with_catalog(&mut core, dir.path(), 3);
    let info = core.catalog_info().unwrap();
    assert_eq!((info.version.as_str(), info.products), ("2026.12.1", 3));
    assert_eq!(info.previous, None);
    assert_eq!(core.look_at_catalog(&newer(&first, 4)).unwrap().added, 1);
    core.install_catalog(None, &newer(&first, 4)).unwrap();
    let info = core.catalog_info().unwrap();
    assert_eq!(
        (info.products, info.previous.as_deref()),
        (4, Some("2026.12.1"))
    );
    assert_eq!(core.roll_back_catalog(&s).unwrap(), "2026.12.1");
    assert_eq!(core.catalog_skipped().as_deref(), Some("2026.12.2"));
}

#[test]
fn a_cashier_leaves_the_catalog_alone() {
    let (mut core, s, _) = shop();
    let dir = tempfile::tempdir().unwrap();
    let first = with_catalog(&mut core, dir.path(), 3);
    core.save_user(&s, None, "Kasir", Role::Cashier, "123456")
        .unwrap();
    let users = core.users().unwrap();
    let id = users.iter().find(|u| u.1 == "Kasir").unwrap().0.clone();
    let cashier = core.login(&id, "123456").unwrap();
    assert!(
        core.install_catalog(Some(&cashier), &newer(&first, 4))
            .is_err()
    );
    assert!(core.roll_back_catalog(&cashier).is_err());
    assert!(core.allow_catalog_checks(&cashier, true).is_err());
    assert_eq!(core.catalog_info().unwrap().version, "2026.12.1");
}

#[test]
fn the_catalog_that_comes_along_opens() {
    let (mut core, ..) = shop();
    let dir = tempfile::tempdir().unwrap();
    core.open_catalog(dir.path()).unwrap();
    let info = core.catalog_info().unwrap();
    assert!(info.products > 0 && !info.version.is_empty());
    assert!(!info.checks);
}
