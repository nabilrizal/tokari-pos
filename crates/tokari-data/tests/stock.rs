use std::path::Path;

use chrono::{NaiveDate, Utc};
use tokari_data::products::{self, PackInput, ProductInput, ProductRow};
use tokari_data::sales::{self, NewSale};
use tokari_data::stock::{self, By, MoveKind};
use tokari_data::{DataError, Db, backup, reports, users};
use tokari_domain::{CartLine, Money, Qty, SellableUnit, Tender, UnitCost};

fn by() -> By<'static> {
    By {
        user_id: "u1",
        now: Utc::now(),
    }
}

fn add_user(db: &Db) {
    users::insert(
        db.read(),
        &users::UserRow {
            id: "u1".into(),
            name: "Admin".into(),
            role: "owner".into(),
            pin_hash: "h".into(),
            recovery_hash: None,
            failed_count: 0,
            locked_until: None,
        },
    )
    .unwrap();
}

fn product(db: &mut Db, name: &str, barcode: Option<&str>) -> ProductRow {
    let input = ProductInput {
        name: name.into(),
        price: Money(3500),
        barcode: barcode.map(String::from),
    };
    db.write(|c| products::insert(c, &input, Utc::now()))
        .unwrap()
}

fn dus(barcode: Option<&str>) -> PackInput {
    PackInput {
        name: "dus".into(),
        size: 40,
        price: Money(130_000),
        barcode: barcode.map(String::from),
    }
}

/// Indomie, 111 by the piece and 222 by the box of 40.
fn shop() -> (Db, ProductRow) {
    let mut db = Db::open_in_memory().unwrap();
    add_user(&db);
    let p = product(&mut db, "Indomie", Some("111"));
    products::set_pack(db.read(), &p.product_id, Some(&dus(Some("222")))).unwrap();
    let p = products::get(db.read(), &p.product_id).unwrap();
    (db, p)
}

fn piece(p: &ProductRow, n: u32) -> CartLine {
    CartLine {
        unit: SellableUnit {
            unit_id: p.unit_id.clone(),
            name: p.name.clone(),
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: p.price,
            ..Default::default()
        },
        qty: Qty::units(n),
        ..Default::default()
    }
}

fn boxes(p: &ProductRow, n: u32) -> CartLine {
    let pack = p.pack.as_ref().unwrap();
    CartLine {
        unit: SellableUnit {
            unit_id: pack.unit_id.clone(),
            name: p.name.clone(),
            unit_name: pack.name.clone(),
            factor_milli: i64::from(pack.size) * 1000,
            price: pack.price,
            ..Default::default()
        },
        qty: Qty::units(n),
        ..Default::default()
    }
}

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
}

fn sell(db: &mut Db, lines: &[CartLine]) {
    let total: i64 = lines.iter().map(|l| l.unit.price.0 * l.qty.0 / 1000).sum();
    sales::save(
        db,
        &NewSale {
            terminal: "K01",
            business_date: day(),
            created_at: Utc::now(),
            user_id: "u1",
            currency: "IDR",
            lines,
            tenders: &[Tender::cash(Money(total))],
            customer: None,
            queue_print: false,
            terms: Default::default(),
        },
    )
    .unwrap();
}

fn stock_of(db: &Db, p: &ProductRow) -> i64 {
    products::get(db.read(), &p.product_id).unwrap().stock.0 / 1000
}

fn unbalanced(db: &Db) -> i64 {
    db.read()
        .query_row(
            "SELECT count(*) FROM product p WHERE stock_milli != (SELECT coalesce(sum(qty_milli), 0)
               FROM stock_move m WHERE m.product_id = p.id)",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn each_unit_has_its_own_barcode_and_price() {
    let (db, p) = shop();
    let (row, unit) = products::find_unit(db.read(), "222").unwrap().unwrap();
    assert_eq!((unit.is_base, unit.size), (false, 40));
    assert_eq!(row.pack.unwrap().price, Money(130_000));
    let (_, unit) = products::find_unit(db.read(), "111").unwrap().unwrap();
    assert!(unit.is_base);
    let found = products::search(db.read(), "222", 50).unwrap();
    assert_eq!(found[0].product_id, p.product_id);
}

#[test]
fn a_barcode_belongs_to_one_unit_only() {
    let (mut db, p) = shop();
    let other = product(&mut db, "Teh", Some("333"));
    for (id, code) in [
        (&p.product_id, "111"),
        (&p.product_id, "333"),
        (&other.product_id, "222"),
    ] {
        assert!(matches!(
            products::set_pack(db.read(), id, Some(&dus(Some(code)))),
            Err(DataError::DuplicateBarcode)
        ));
    }
    let taken = ProductInput {
        name: "Indomie".into(),
        price: Money(1),
        barcode: Some("222".into()),
    };
    assert!(matches!(
        products::update(db.read(), &p.product_id, &taken, Utc::now()),
        Err(DataError::DuplicateBarcode)
    ));
}

#[test]
fn a_pack_can_be_changed_and_removed_after_being_sold() {
    let (mut db, p) = shop();
    sell(&mut db, &[boxes(&p, 1)]);
    products::set_pack(db.read(), &p.product_id, None).unwrap();
    assert!(products::find_unit(db.read(), "222").unwrap().is_none());
    assert_eq!(products::get(db.read(), &p.product_id).unwrap().pack, None);
    products::set_pack(db.read(), &p.product_id, Some(&dus(Some("222")))).unwrap();
    let (_, unit) = products::find_unit(db.read(), "222").unwrap().unwrap();
    assert!(!unit.is_base);
    let sale = sales::last(db.read()).unwrap().unwrap();
    assert_eq!(sale.items[0].unit_name, "dus");
}

#[test]
fn the_example_from_the_brief() {
    let (mut db, p) = shop();
    let id = &p.product_id;
    stock::receive(db.read(), id, Qty::units(120), None, by()).unwrap();
    sell(&mut db, &[piece(&p, 1)]);
    assert_eq!(stock_of(&db, &p), 119);
    sell(&mut db, &[boxes(&p, 1)]);
    assert_eq!(stock_of(&db, &p), 79);
}

#[test]
fn both_units_in_one_note_take_from_one_balance() {
    let (mut db, p) = shop();
    stock::receive(
        db.read(),
        &p.product_id,
        Qty::units(100),
        Some(UnitCost(27_500_000)),
        by(),
    )
    .unwrap();
    sell(&mut db, &[piece(&p, 2), boxes(&p, 1)]);
    assert_eq!(stock_of(&db, &p), 58);
    let costs: Vec<_> = reports::lines_on(db.read(), day())
        .unwrap()
        .iter()
        .map(|l| l.cost)
        .collect();
    assert_eq!(costs, [Some(Money(5_500)), Some(Money(110_000))]);
    let s = reports::summary(db.read(), day()).unwrap();
    assert_eq!((s.profit, s.without_cost), (Money(21_500), Money(0)));
    assert_eq!(s.qty, Qty::units(42));
}

#[test]
fn an_uncounted_product_is_sold_without_a_trace_in_stock() {
    let (mut db, p) = shop();
    sell(&mut db, &[piece(&p, 3)]);
    let row = products::get(db.read(), &p.product_id).unwrap();
    assert!(!row.tracked && !row.is_low());
    assert_eq!(row.stock, Qty(0));
    let s = reports::summary(db.read(), day()).unwrap();
    assert_eq!((s.profit, s.without_cost), (Money(0), Money(10_500)));
}

#[test]
fn selling_past_zero_is_kept_and_put_right_by_goods_or_a_count() {
    let (mut db, p) = shop();
    let id = &p.product_id;
    stock::receive(db.read(), id, Qty::units(1), Some(UnitCost(10_000)), by()).unwrap();
    sell(&mut db, &[piece(&p, 4)]);
    assert_eq!(stock_of(&db, &p), -3);
    assert!(products::get(db.read(), id).unwrap().is_low());
    assert_eq!(products::low_stock(db.read(), 50).unwrap().len(), 1);
    stock::receive(db.read(), id, Qty::units(10), Some(UnitCost(50_000)), by()).unwrap();
    let row = products::get(db.read(), id).unwrap();
    assert_eq!(
        (row.stock, row.average),
        (Qty::units(7), Some(UnitCost(50_000)))
    );
    stock::count(db.read(), id, Qty::units(5), by()).unwrap();
    let moves = stock::history(db.read(), id, 100).unwrap();
    let got: Vec<_> = moves
        .iter()
        .map(|m| (m.kind, m.qty.0 / 1000, m.balance.0 / 1000))
        .collect();
    assert_eq!(
        got,
        [
            (MoveKind::Count, -2, 5),
            (MoveKind::Receive, 10, 7),
            (MoveKind::Sale, -4, -3),
            (MoveKind::Receive, 1, 1)
        ]
    );
    assert_eq!(moves[0].user, "Admin");
}

#[test]
fn low_means_run_out_or_at_the_minimum() {
    let (db, p) = shop();
    let id = &p.product_id;
    for (stock, low) in [(1, false), (0, true)] {
        stock::count(db.read(), id, Qty::units(stock), by()).unwrap();
        let found = products::low_stock(db.read(), 9).unwrap().len();
        let row = products::get(db.read(), id).unwrap();
        assert_eq!((row.is_low(), found), (low, usize::from(low)), "no minimum");
    }
    products::set_min_stock(db.read(), id, Qty::units(5)).unwrap();
    for (stock, low) in [(5, true), (6, false), (0, true)] {
        stock::count(db.read(), id, Qty::units(stock), by()).unwrap();
        assert_eq!(
            products::get(db.read(), id).unwrap().is_low(),
            low,
            "{stock}"
        );
        assert_eq!(
            products::low_stock(db.read(), 9).unwrap().len(),
            usize::from(low)
        );
    }
}

#[test]
fn balances_equal_their_moves_after_random_work() {
    let (mut db, p) = shop();
    let q = product(&mut db, "Teh", None);
    let mut seed = 20_261_228u64;
    let mut random = |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % n
    };
    for _ in 0..2_000 {
        let which = if random(2) == 0 { &p } else { &q };
        let n = random(50) as u32 + 1;
        match random(5) {
            0 => {
                let cost = (random(2) == 0).then(|| UnitCost(random(90_000_000) as i64));
                stock::receive(db.read(), &which.product_id, Qty::units(n), cost, by()).unwrap();
            }
            1 => {
                stock::count(db.read(), &which.product_id, Qty::units(n), by()).unwrap();
            }
            2 => sell(&mut db, &[boxes(&p, 1), piece(&q, n)]),
            _ => sell(&mut db, &[piece(which, n)]),
        }
    }
    assert_eq!(unbalanced(&db), 0);
    let last: i64 = stock::history(db.read(), &p.product_id, 1).unwrap()[0]
        .balance
        .0;
    assert_eq!(
        last,
        products::get(db.read(), &p.product_id).unwrap().stock.0
    );
}

/// A database as 0.3.0 left it, with one product and one sale.
fn version_1(path: &Path) {
    let old = rusqlite::Connection::open(path).unwrap();
    old.execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    old.execute_batch(
        "INSERT INTO user (id, name, role, pin_hash) VALUES ('u1', 'Admin', 'admin', 'h');
         INSERT INTO product VALUES ('p', 'Teh', 0, '', '');
         INSERT INTO product_unit VALUES ('pu', 'p', 'pcs', 1000, 1, 3000);
         INSERT INTO product_barcode VALUES ('111', 'pu');
         INSERT INTO sale VALUES ('s', 'K01-261228-0001', '2026-12-28', '2026-12-28T03:00:00.000Z', 'u1', 'IDR', 3000);
         INSERT INTO sale_item VALUES ('i', 's', 1, 'pu', 'Teh', 'pcs', 1000, 1000, 3000, 3000);
         INSERT INTO payment VALUES ('y', 's', 'cash', 3000, 3000, 0);
         PRAGMA user_version = 1;",
    )
    .unwrap();
}

fn works_as_new(db: &mut Db) {
    let p = products::find_by_barcode(db.read(), "111")
        .unwrap()
        .unwrap();
    assert!(!p.tracked);
    let s = reports::summary(db.read(), day()).unwrap();
    assert_eq!(
        (s.total, s.profit, s.without_cost),
        (Money(3000), Money(0), Money(3000))
    );
    stock::receive(db.read(), &p.product_id, Qty::units(5), None, by()).unwrap();
    sell(db, &[piece(&p, 1)]);
    assert_eq!(stock_of(db, &p), 4);
}

#[test]
fn a_0_3_0_database_is_upgraded_with_a_copy_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    version_1(&path);
    let mut db = Db::open(&path).unwrap();
    works_as_new(&mut db);
    assert!(dir.path().join("tokari.db.bak-v1").exists());
    drop(db);
    Db::open(&path).unwrap();
}

#[test]
fn a_0_3_0_backup_can_be_restored_and_used_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("tokari-backup-old.db");
    version_1(&old);
    let (mut db, _) = shop();
    backup::restore(&mut db, &old).unwrap();
    works_as_new(&mut db);
    let version: i64 = rusqlite::Connection::open(&old)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 1, "the backup itself is not changed");
}

#[test]
fn a_backup_that_cannot_be_brought_up_to_date_replaces_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("tokari-backup-old.db");
    version_1(&old);
    // Makes the upgrade fail halfway.
    rusqlite::Connection::open(&old)
        .unwrap()
        .execute_batch("CREATE TABLE stock_move (x);")
        .unwrap();
    let (mut db, p) = shop();
    assert!(backup::restore(&mut db, &old).is_err());
    let row = products::get(db.read(), &p.product_id).unwrap();
    assert_eq!(row.name, "Indomie");
    let version: i64 = db
        .read()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, tokari_data::SCHEMA_VERSION);
}

#[test]
fn an_old_backup_in_wal_mode_can_be_restored() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("tokari-backup-old.db");
    version_1(&old);
    rusqlite::Connection::open(&old)
        .unwrap()
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    let mut db = Db::open(&dir.path().join("tokari.db")).unwrap();
    backup::restore(&mut db, &old).unwrap();
    works_as_new(&mut db);
}

#[test]
fn best_sellers_are_ranked_by_pieces() {
    let (mut db, p) = shop();
    let tea = product(&mut db, "Teh", None);
    sell(&mut db, &[boxes(&p, 2), piece(&tea, 3)]);
    let best = reports::best_sellers(db.read(), day(), 9).unwrap();
    let names: Vec<&str> = best.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["Indomie", "Teh"], "two boxes are eighty pieces");
}
