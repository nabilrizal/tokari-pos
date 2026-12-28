//! Corrections to a sale and the cash drawer.

use chrono::{NaiveDate, Utc};
use tokari_data::products::{self, PackInput, ProductInput, ProductRow};
use tokari_data::returns::{self, BlindReturn, Goods, NewReturn, ReturnHead, ReturnKind};
use tokari_data::sales::{self, NewSale};
use tokari_data::shifts::{self, CashKind, Count};
use tokari_data::stock::{self, By, MoveKind};
use tokari_data::{DataError, Db, reports, users};
use tokari_domain::{
    CartLine, Discount, Method, Money, Qty, SellableUnit, Tender, UnitCost, price,
};

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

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

/// Mie at 3.500 a piece and 130.000 a box of 40, 100 pieces in stock at 2.500.
fn shop() -> (Db, ProductRow) {
    let mut db = Db::open_in_memory().unwrap();
    add_user(&db);
    let input = ProductInput {
        name: "Mie".into(),
        price: Money(3500),
        barcode: None,
    };
    let p = db
        .write(|c| products::insert(c, &input, Utc::now()))
        .unwrap();
    let pack = PackInput {
        name: "dus".into(),
        size: 40,
        price: Money(130_000),
        barcode: None,
    };
    products::set_pack(db.read(), &p.product_id, Some(&pack)).unwrap();
    let cost = Some(UnitCost(25_000_000));
    stock::receive(db.read(), &p.product_id, Qty::units(100), cost, by()).unwrap();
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
            factor_milli: 40_000,
            price: pack.price,
            ..Default::default()
        },
        qty: Qty::units(n),
        ..Default::default()
    }
}

fn sell(db: &mut Db, date: NaiveDate, lines: &[CartLine]) -> String {
    let total = lines.iter().map(|l| l.unit.price.0 * l.qty.0 / 1000).sum();
    let sale = NewSale {
        terminal: "K01",
        business_date: date,
        created_at: Utc::now(),
        user_id: "u1",
        currency: "IDR",
        lines,
        tenders: &[Tender::cash(Money(total))],
        customer: None,
        queue_print: false,
        terms: Default::default(),
    };
    sales::save(db, &sale).unwrap().id
}

fn correct(
    db: &mut Db,
    date: NaiveDate,
    sale_id: &str,
    goods: Goods,
) -> Result<ReturnHead, DataError> {
    db.write(|c| {
        returns::save(
            c,
            &NewReturn {
                terminal: "K01",
                business_date: date,
                by: by(),
                approved_by: None,
                sale_id,
                reason: "salah barang",
                goods,
                method: Method::Cash,
                exchange: Money(0),
            },
        )
    })
}

/// Brings back `units` of the sale's line `line`.
fn bring_back(
    db: &mut Db,
    date: NaiveDate,
    sale_id: &str,
    line: usize,
    units: u32,
    restocked: bool,
) -> Result<ReturnHead, DataError> {
    let item = returns::lines(db.read(), sale_id).unwrap()[line]
        .item_id
        .clone();
    let lines = [(item, Qty::units(units))];
    let goods = Goods::Some {
        lines: &lines,
        restocked,
    };
    correct(db, date, sale_id, goods)
}

fn on_hand(db: &Db, p: &ProductRow) -> i64 {
    stock::level(db.read(), &p.product_id).unwrap().stock.0 / 1000
}

#[test]
fn a_cancelled_sale_leaves_nothing_behind_but_its_trace() {
    let (mut db, p) = shop();
    let id = sell(&mut db, day(29), &[boxes(&p, 1), piece(&p, 2)]);
    assert_eq!(on_hand(&db, &p), 58);
    let before = sales::load(db.read(), &id).unwrap();
    let made = correct(&mut db, day(29), &id, Goods::All).unwrap();
    assert_eq!(made.number, "K01-261229-R001");
    assert_eq!((made.kind, made.total), (ReturnKind::Void, Money(137_000)));
    assert_eq!(on_hand(&db, &p), 100);
    assert_eq!(sales::load(db.read(), &id).unwrap(), before);

    let s = reports::summary(db.read(), day(29)).unwrap();
    assert_eq!((s.total, s.sales, s.qty), (Money(0), 0, Qty(0)));
    assert_eq!((s.profit, s.without_cost), (Money(0), Money(0)));
    assert_eq!((s.refunds, s.voids, s.returns), (Money(137_000), 1, 0));
    assert!(
        reports::best_sellers(db.read(), day(29), 9)
            .unwrap()
            .is_empty()
    );
    let note = &reports::sales_on(db.read(), day(29)).unwrap()[0];
    assert!(note.voided);
    let moves = stock::history(db.read(), &p.product_id, 9).unwrap();
    assert_eq!(moves[0].kind, MoveKind::Void);
}

#[test]
fn a_sale_is_cancelled_once_and_not_after_a_return() {
    let (mut db, p) = shop();
    let id = sell(&mut db, day(29), &[piece(&p, 3)]);
    bring_back(&mut db, day(29), &id, 0, 1, true).unwrap();
    assert!(matches!(
        correct(&mut db, day(29), &id, Goods::All),
        Err(DataError::Stale)
    ));
    let id = sell(&mut db, day(29), &[piece(&p, 3)]);
    correct(&mut db, day(29), &id, Goods::All).unwrap();
    assert!(matches!(
        correct(&mut db, day(29), &id, Goods::All),
        Err(DataError::Stale)
    ));
    assert!(matches!(
        bring_back(&mut db, day(29), &id, 0, 1, true),
        Err(DataError::Stale)
    ));
}

#[test]
fn no_more_comes_back_than_was_sold() {
    let (mut db, p) = shop();
    let id = sell(&mut db, day(29), &[piece(&p, 3)]);
    assert!(bring_back(&mut db, day(29), &id, 0, 4, true).is_err());
    bring_back(&mut db, day(29), &id, 0, 2, true).unwrap();
    assert!(bring_back(&mut db, day(29), &id, 0, 2, true).is_err());
    let second = bring_back(&mut db, day(29), &id, 0, 1, true).unwrap();
    assert_eq!(second.number, "K01-261229-R002");
    assert_eq!(returns::lines(db.read(), &id).unwrap()[0].left(), Qty(0));
    assert_eq!(on_hand(&db, &p), 100);

    // The same line twice in one request.
    let id = sell(&mut db, day(29), &[piece(&p, 3)]);
    let item = returns::lines(db.read(), &id).unwrap()[0].item_id.clone();
    let lines = [(item.clone(), Qty::units(2)), (item, Qty::units(2))];
    let goods = Goods::Some {
        lines: &lines,
        restocked: true,
    };
    assert!(correct(&mut db, day(29), &id, goods).is_err());
}

#[test]
fn a_later_return_changes_its_own_day_and_not_the_day_of_sale() {
    let (mut db, p) = shop();
    let id = sell(&mut db, day(28), &[boxes(&p, 1), piece(&p, 4)]);
    let sold = reports::summary(db.read(), day(28)).unwrap();
    sell(&mut db, day(29), &[piece(&p, 10)]);
    bring_back(&mut db, day(29), &id, 1, 1, true).unwrap();
    assert_eq!(reports::summary(db.read(), day(28)).unwrap(), sold);
    let s = reports::summary(db.read(), day(29)).unwrap();
    assert_eq!((s.total, s.sales, s.qty), (Money(31_500), 1, Qty::units(9)));
    assert_eq!(s.profit, Money(9 * 1000));
    let best = reports::best_sellers(db.read(), day(29), 9).unwrap();
    assert_eq!((best[0].qty, best[0].total), (Qty::units(9), Money(31_500)));
    let lines = reports::lines_on(db.read(), day(29)).unwrap();
    assert_eq!(lines.iter().map(|l| l.subtotal.0).sum::<i64>(), s.total.0);
    assert_eq!(lines[1].qty, Qty(-1000));
    assert_eq!(
        lines[1].correction,
        Some((ReturnKind::Return, "salah barang".into()))
    );
}

#[test]
fn damaged_goods_stay_out_of_stock_and_cost_the_shop() {
    let (mut db, p) = shop();
    let id = sell(&mut db, day(29), &[piece(&p, 2)]);
    bring_back(&mut db, day(29), &id, 0, 1, false).unwrap();
    assert_eq!(on_hand(&db, &p), 98);
    let s = reports::summary(db.read(), day(29)).unwrap();
    // One sold with a margin of 1.000, one given away at a cost of 2.500.
    assert_eq!((s.total, s.profit), (Money(3500), Money(-1500)));
    let lines = reports::lines_on(db.read(), day(29)).unwrap();
    let profit: i64 = lines.iter().map(|l| l.subtotal.0 - l.cost.unwrap().0).sum();
    assert_eq!(profit, s.profit.0);
}

#[test]
fn goods_without_a_known_cost_can_come_back() {
    let (mut db, _) = shop();
    let input = ProductInput {
        name: "Teh".into(),
        price: Money(4000),
        barcode: None,
    };
    let tea = db
        .write(|c| products::insert(c, &input, Utc::now()))
        .unwrap();
    let id = sell(&mut db, day(29), &[piece(&tea, 2)]);
    bring_back(&mut db, day(29), &id, 0, 1, true).unwrap();
    let s = reports::summary(db.read(), day(29)).unwrap();
    assert_eq!((s.profit, s.without_cost), (Money(0), Money(4000)));
    assert!(
        !stock::level(db.read(), &tea.product_id).unwrap().tracked,
        "stock is not counted for goods nobody counted"
    );
}

#[test]
fn the_drawer_adds_up() {
    let (mut db, p) = shop();
    sell(&mut db, day(29), &[piece(&p, 1)]);
    db.write(|c| shifts::open(c, Money(100_000), by())).unwrap();
    assert!(matches!(
        db.write(|c| shifts::open(c, Money(0), by())),
        Err(DataError::Stale)
    ));
    let id = sell(&mut db, day(29), &[piece(&p, 10)]);
    bring_back(&mut db, day(29), &id, 0, 2, true).unwrap();
    db.write(|c| {
        shifts::move_cash(c, CashKind::In, Money(50_000), "tukar receh", by())?;
        shifts::move_cash(c, CashKind::Out, Money(20_000), "beli es", by())
    })
    .unwrap();
    let shift = shifts::current(db.read()).unwrap().unwrap();
    // The sale made before the drawer was opened is not in it.
    let expected = 100_000 + 35_000 - 7_000 + 50_000 - 20_000;
    assert_eq!(shifts::expected(db.read(), &shift).unwrap().0, expected);
    assert_eq!(
        shifts::moves(db.read(), &shift.id).unwrap()[0].reason,
        "beli es"
    );

    let count = Count {
        counted: Money(expected - 500),
        detail: "500x1",
        note: "kurang kembalian",
    };
    let closed = db.write(|c| shifts::close(c, &count, by())).unwrap();
    let end = closed.closed.clone().unwrap();
    assert_eq!((end.expected.0, end.counted.0), (expected, expected - 500));
    assert!(shifts::current(db.read()).unwrap().is_none());
    sell(&mut db, day(29), &[piece(&p, 1)]);
    assert_eq!(shifts::expected(db.read(), &closed).unwrap().0, expected);
    assert!(db.write(|c| shifts::close(c, &count, by())).is_err());
    assert!(
        db.write(|c| shifts::move_cash(c, CashKind::Out, Money(1), "x", by()))
            .is_err()
    );
    db.write(|c| shifts::open(c, Money(0), by())).unwrap();
    assert_eq!(shifts::history(db.read(), 9).unwrap(), [closed]);
}

#[test]
fn a_0_4_shop_is_upgraded_with_its_stock_moves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    old.execute_batch(include_str!("../src/schema_v2.sql"))
        .unwrap();
    old.execute_batch(
        "INSERT INTO user (id, name, role, pin_hash) VALUES ('u1', 'Admin', 'admin', 'h');
         INSERT INTO product (id, name, archived, created_at, updated_at, track_stock, stock_milli)
           VALUES ('p', 'Teh', 0, '', '', 1, 7000);
         INSERT INTO product_unit (id, product_id, name, factor_milli, is_base, sell_price)
           VALUES ('pu', 'p', 'pcs', 1000, 1, 4000);
         INSERT INTO sale (id, number, business_date, created_at, user_id, currency, total)
           VALUES ('s', 'K01-261228-0001', '2026-12-28', '2026-12-28T10:00:00.000Z', 'u1', 'IDR',
                   12000);
         INSERT INTO sale_item VALUES ('i', 's', 1, 'pu', 'Teh', 'pcs', 1000, 3000, 4000, 12000,
                                       NULL);
         INSERT INTO payment VALUES ('y', 's', 'cash', 12000, 12000, 0);
         INSERT INTO stock_move VALUES
           ('z', 'p', '2026-12-28T09:00:00.000Z', 'u1', 'count', 10000, 10000, NULL, NULL),
           ('a', 'p', '2026-12-28T10:00:00.000Z', 'u1', 'sale', -3000, 7000, NULL, 's');
         PRAGMA user_version = 2;",
    )
    .unwrap();
    drop(old);
    let mut db = Db::open(&path).unwrap();
    assert!(dir.path().join("tokari.db.bak-v2").exists());
    let kinds: Vec<MoveKind> = stock::history(db.read(), "p", 9)
        .unwrap()
        .iter()
        .map(|m| m.kind)
        .collect();
    assert_eq!(kinds, [MoveKind::Sale, MoveKind::Count]);
    let broken: i64 = db
        .read()
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(broken, 0);
    bring_back(&mut db, day(29), "s", 0, 3, true).unwrap();
    assert_eq!(stock::level(db.read(), "p").unwrap().stock, Qty(10_000));
}

#[test]
fn goods_come_back_without_their_note() {
    let (mut db, p) = shop();
    db.write(|c| shifts::open(c, Money(50_000), by())).unwrap();
    sell(&mut db, day(28), &[piece(&p, 5)]);
    let lines = [boxes(&p, 1), piece(&p, 2)];
    let priced = price(&lines, Discount::None, None).unwrap();
    let new = |restocked| BlindReturn {
        priced: &priced,
        terminal: "K01",
        business_date: day(28),
        by: by(),
        approved_by: Some("u1"),
        reason: "struk hilang",
        lines: &lines,
        restocked,
    };
    let made = db.write(|c| returns::save_blind(c, &new(true))).unwrap();
    assert_eq!(made.head.number, "K01-261228-R001");
    assert_eq!(made.head.paid_back, Money(137_000));
    assert_eq!(made.approved_by.as_deref(), Some("Admin"));
    assert_eq!(made.items.len(), 2);
    let on_hand = |db: &Db| stock::level(db.read(), &p.product_id).unwrap().stock;
    assert_eq!(on_hand(&db), Qty::units(100 - 5 + 42));

    let summary = reports::summary(db.read(), day(28)).unwrap();
    assert_eq!(summary.total, Money(17_500 - 137_000));
    assert_eq!((summary.sales, summary.returns), (1, 1));
    // 5 pieces earned 1.000 each; 42 that cost 2.500 went for 137.000.
    assert_eq!(summary.profit, Money(5_000 - (137_000 - 105_000)));
    let shift = shifts::current(db.read()).unwrap().unwrap();
    let left = shifts::expected(db.read(), &shift).unwrap();
    assert_eq!(left, Money(50_000 + 17_500 - 137_000));
    let heads = reports::sales_on(db.read(), day(28)).unwrap();
    assert!(heads.iter().any(|h| h.blind && h.total == Money(-137_000)));
    let exported = reports::lines_on(db.read(), day(28)).unwrap();
    assert_eq!(exported.iter().map(|l| l.subtotal.0).sum::<i64>(), -119_500);

    // Broken goods stay out, and all they cost is lost.
    db.write(|c| returns::save_blind(c, &new(false))).unwrap();
    assert_eq!(on_hand(&db), Qty::units(137));
    let summary = reports::summary(db.read(), day(28)).unwrap();
    assert_eq!(summary.profit, Money(5_000 - 32_000 - 137_000));
}

#[test]
fn a_0_6_shop_is_upgraded_with_its_returns_and_its_owner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let old = rusqlite::Connection::open(&path).unwrap();
    for sql in [
        include_str!("../src/schema.sql"),
        include_str!("../src/schema_v2.sql"),
        include_str!("../src/schema_v3.sql"),
        include_str!("../src/schema_v4.sql"),
        "INSERT INTO user (id, name, role, pin_hash) VALUES ('u1', 'Admin', 'admin', 'h');
         INSERT INTO product (id, name, archived, created_at, updated_at) VALUES ('p', 'Teh', 0, '', '');
         INSERT INTO product_unit (id, product_id, name, factor_milli, is_base, sell_price)
           VALUES ('pu', 'p', 'pcs', 1000, 1, 4000);
         INSERT INTO sale (id, number, business_date, created_at, user_id, currency, total)
           VALUES ('s', 'K01-261228-0001', '2026-12-28', '2026-12-28T10:00:00.000Z', 'u1', 'IDR',
                   12000);
         INSERT INTO sale_item VALUES ('i', 's', 1, 'pu', 'Teh', 'pcs', 1000, 3000, 4000, 12000,
                                       9000);
         INSERT INTO payment (id, sale_id, method, amount, tendered, change)
           VALUES ('y', 's', 'cash', 12000, 12000, 0);
         INSERT INTO sale_return (id, sale_id, number, kind, business_date, created_at, user_id,
                                  reason, total)
           VALUES ('r', 's', 'K01-261228-R001', 'return', '2026-12-28',
                   '2026-12-28T11:00:00.000Z', 'u1', 'x', 4000);
         INSERT INTO sale_return_item VALUES ('ri', 'r', 'i', 1000, 4000, 3000, 1);
         INSERT INTO return_payment (id, return_id, method, amount) VALUES ('rp', 'r', 'cash', 4000);
         PRAGMA user_version = 4;",
    ] {
        old.execute_batch(sql).unwrap();
    }
    drop(old);
    let mut db = Db::open(&path).unwrap();
    assert_eq!(users::get(db.read(), "u1").unwrap().role, "owner");
    let summary = reports::summary(db.read(), day(28)).unwrap();
    assert_eq!((summary.total, summary.profit), (Money(8000), Money(2000)));
    assert_eq!(summary.qty, Qty::units(2));
    let line = &reports::lines_on(db.read(), day(28)).unwrap()[1];
    assert_eq!((line.name.as_str(), line.qty), ("Teh", Qty(-1000)));
    // What is left can still come back, and the rows still point to a user.
    bring_back(&mut db, day(29), "s", 0, 2, true).unwrap();
    assert!(bring_back(&mut db, day(29), "s", 0, 1, true).is_err());
    assert!(db.read().execute("DELETE FROM user", []).is_err());
}
