//! Many products changed at once, and barcodes of the shop's own.

use chrono::{DateTime, TimeZone, Utc};
use tokari_data::bulk::{self, Field, Swap, Undone};
use tokari_data::products::{self, Goods, Label, ProductInput, ProductRow, UnitInput};
use tokari_data::stock::By;
use tokari_data::{DataError, Db, prices, users};
use tokari_domain::{Money, Qty, is_shop_barcode};

fn at(minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 29, 3, minute, 0).unwrap()
}

fn by(minute: u32) -> By<'static> {
    By {
        user_id: "u1",
        now: at(minute),
    }
}

fn shop() -> Db {
    let db = Db::open_in_memory().unwrap();
    let admin = users::UserRow {
        id: "u1".into(),
        name: "Admin".into(),
        role: "owner".into(),
        pin_hash: "h".into(),
        recovery_hash: None,
        failed_count: 0,
        locked_until: None,
    };
    users::insert(db.read(), &admin).unwrap();
    db
}

fn product(db: &Db, name: &str, price: i64) -> ProductRow {
    let input = ProductInput {
        name: name.into(),
        price: Money(price),
        barcode: None,
    };
    products::insert(db.read(), &input, at(0)).unwrap()
}

fn swap(p: &ProductRow, new: i64) -> Swap {
    Swap {
        target_id: p.unit_id.clone(),
        old: p.price.0.to_string(),
        new: new.to_string(),
    }
}

fn price(db: &Db, p: &ProductRow) -> i64 {
    products::price_of(db.read(), &p.product_id).unwrap().0
}

#[test]
fn prices_go_up_and_come_back_with_a_trace() {
    let mut db = shop();
    let (tea, salt) = (product(&db, "Teh", 3_000), product(&db, "Garam", 2_000));
    let done = db
        .write(|c| {
            let swaps = [swap(&tea, 3_300), swap(&salt, 2_200)];
            bulk::apply(c, "Naik 10%", Field::Price, &swaps, by(1))
        })
        .unwrap();
    assert_eq!(done, 2);
    assert_eq!((price(&db, &tea), price(&db, &salt)), (3_300, 2_200));
    let listed = bulk::list(db.read(), 10).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].items, listed[0].undone), (2, false));
    assert_eq!(listed[0].title, "Naik 10%");

    let back = db.write(|c| bulk::undo(c, &listed[0].id, by(2))).unwrap();
    assert_eq!(back, Undone { back: 2, left: 0 });
    assert_eq!((price(&db, &tea), price(&db, &salt)), (3_000, 2_000));
    assert!(bulk::list(db.read(), 10).unwrap()[0].undone);
    let seen = prices::changes(db.read(), &tea.product_id, 10).unwrap();
    let seen: Vec<(i64, i64)> = seen.iter().map(|c| (c.old.0, c.new.0)).collect();
    assert_eq!(seen, [(3_300, 3_000), (3_000, 3_300)]);

    // Once is enough.
    assert!(matches!(
        db.write(|c| bulk::undo(c, &listed[0].id, by(3))),
        Err(DataError::Stale)
    ));
    assert!(matches!(
        db.write(|c| bulk::undo(c, "none", by(3))),
        Err(DataError::NotFound)
    ));
}

#[test]
fn what_changed_in_between_is_left_alone() {
    let mut db = shop();
    let (tea, salt) = (product(&db, "Teh", 3_000), product(&db, "Garam", 2_000));
    let gone = product(&db, "Gula", 1_000);
    // Someone sets a price while the preview is on screen.
    db.write(|c| prices::change(c, &salt.unit_id, Money(2_000), Money(2_500), by(1)))
        .unwrap();
    products::archive(db.read(), &gone.product_id, at(1)).unwrap();
    let swaps = [swap(&tea, 3_300), swap(&salt, 2_200), swap(&gone, 1_100)];
    let done = db
        .write(|c| bulk::apply(c, "Naik", Field::Price, &swaps, by(2)))
        .unwrap();
    assert_eq!(done, 1);
    assert_eq!((price(&db, &tea), price(&db, &salt)), (3_300, 2_500));

    db.write(|c| prices::change(c, &tea.unit_id, Money(3_300), Money(3_400), by(3)))
        .unwrap();
    let id = bulk::list(db.read(), 1).unwrap()[0].id.clone();
    let back = db.write(|c| bulk::undo(c, &id, by(4))).unwrap();
    assert_eq!(back, Undone { back: 0, left: 1 });
    assert_eq!(price(&db, &tea), 3_400);
}

#[test]
fn goods_move_to_another_category_and_back() {
    let mut db = shop();
    let tea = product(&db, "Teh", 3_000);
    for label in [Label::Category, Label::Brand, Label::Shelf] {
        let swaps = [Swap {
            target_id: tea.product_id.clone(),
            old: String::new(),
            new: "Minuman".into(),
        }];
        db.write(|c| bulk::apply(c, "Pindah", Field::Label(label), &swaps, by(1)))
            .unwrap();
        let moved = products::goods(db.read(), &Goods::In(label, "Minuman".into())).unwrap();
        assert_eq!(moved.len(), 1, "{label:?}");
        let id = bulk::list(db.read(), 1).unwrap()[0].id.clone();
        db.write(|c| bulk::undo(c, &id, by(2))).unwrap();
        let moved = products::goods(db.read(), &Goods::In(label, "Minuman".into())).unwrap();
        assert!(moved.is_empty(), "{label:?}");
    }
}

#[test]
fn goods_are_listed_by_unit_and_by_what_is_new() {
    let mut db = shop();
    let tea = product(&db, "Teh", 3_000);
    let old = product(&db, "Garam", 2_000);
    let unit = UnitInput {
        name: "dus".into(),
        size: 24,
        price: Money(70_000),
        barcodes: vec!["18886008101050".into(), "X-1".into()],
    };
    let dus = products::save_unit(db.read(), &tea.product_id, None, &unit).unwrap();
    prices::set(
        db.read(),
        &tea.unit_id,
        Qty::units(12),
        &prices::Who::Level(prices::Level::Normal),
        Money(2_800),
    )
    .unwrap();

    let all = products::goods(db.read(), &Goods::All).unwrap();
    let shown: Vec<_> = all
        .iter()
        .map(|g| (g.name.as_str(), g.unit_name.as_str(), g.size, g.price.0))
        .collect();
    assert_eq!(
        shown,
        [
            ("Garam", "pcs", 1, 2_000),
            ("Teh", "pcs", 1, 3_000),
            ("Teh", "dus", 24, 70_000)
        ]
    );
    assert_eq!(all[2].barcode.as_deref(), Some("18886008101050"));
    assert!(all[1].offers && !all[2].offers && !all[0].offers);
    let one = products::goods(db.read(), &Goods::Unit(dus.clone())).unwrap();
    assert_eq!(one.len(), 1);

    // Both were made at minute 0; only the box has a new price since.
    let since = |minute| products::goods(db.read(), &Goods::ChangedSince(at(minute))).unwrap();
    assert_eq!(since(0).len(), 3);
    assert!(since(1).is_empty());
    db.write(|c| prices::change(c, &dus, Money(70_000), Money(72_000), by(5)))
        .unwrap();
    let new = products::goods(db.read(), &Goods::ChangedSince(at(5))).unwrap();
    assert_eq!(new.len(), 1);
    assert_eq!((new[0].name.as_str(), new[0].price.0), ("Teh", 72_000));
    assert_eq!(price(&db, &old), 2_000);
}

#[test]
fn a_shop_barcode_is_never_given_twice() {
    let db = shop();
    let (tea, salt) = (product(&db, "Teh", 3_000), product(&db, "Garam", 2_000));
    let first = products::give_shop_barcode(db.read(), &tea.unit_id).unwrap();
    assert!(is_shop_barcode(&first));
    let found = products::find_by_barcode(db.read(), &first).unwrap();
    assert_eq!(found.unwrap().product_id, tea.product_id);

    // The product goes, but its label may still be on a shelf.
    products::archive(db.read(), &tea.product_id, at(1)).unwrap();
    let second = products::give_shop_barcode(db.read(), &salt.unit_id).unwrap();
    assert_ne!(first, second);

    // A backup brought back an older count.
    tokari_data::settings::set(db.read(), "shop_barcode", "0").unwrap();
    let sugar = product(&db, "Gula", 1_000);
    let third = products::give_shop_barcode(db.read(), &sugar.unit_id).unwrap();
    assert_ne!(third, second);
}
