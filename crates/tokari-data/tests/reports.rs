use chrono::{NaiveDate, Utc};
use tokari_data::products::{self, ProductInput};
use tokari_data::sales::{self, NewSale};
use tokari_data::{Db, reports, users};
use tokari_domain::{CartLine, Money, Qty, SellableUnit, Tender};

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

struct Shop {
    db: Db,
}

impl Shop {
    fn new() -> Shop {
        let db = Db::open_in_memory().unwrap();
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
        Shop { db }
    }

    fn product(&mut self, name: &str, price: i64) -> SellableUnit {
        let input = ProductInput {
            name: name.into(),
            price: Money(price),
            barcode: None,
        };
        let row = self
            .db
            .write(|c| products::insert(c, &input, Utc::now()))
            .unwrap();
        SellableUnit {
            unit_id: row.unit_id,
            name: row.name,
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: row.price,
            ..Default::default()
        }
    }

    fn sell(&mut self, date: NaiveDate, items: &[(&SellableUnit, u32)]) -> String {
        let lines: Vec<CartLine> = items
            .iter()
            .map(|(unit, qty)| CartLine {
                unit: (*unit).clone(),
                qty: Qty::units(*qty),
                ..Default::default()
            })
            .collect();
        let total: i64 = items.iter().map(|(u, q)| u.price.0 * i64::from(*q)).sum();
        sales::save(
            &mut self.db,
            &NewSale {
                terminal: "K01",
                business_date: date,
                created_at: Utc::now(),
                user_id: "u1",
                currency: "IDR",
                lines: &lines,
                tenders: &[Tender::cash(Money(total))],
                customer: None,
                queue_print: false,
                terms: Default::default(),
            },
        )
        .unwrap()
        .number
    }
}

#[test]
fn an_empty_day_is_all_zero() {
    let shop = Shop::new();
    let s = reports::summary(shop.db.read(), day(27)).unwrap();
    assert_eq!((s.total, s.sales, s.qty), (Money(0), 0, Qty(0)));
    assert!(
        reports::best_sellers(shop.db.read(), day(27), 50)
            .unwrap()
            .is_empty()
    );
    assert!(
        reports::sales_on(shop.db.read(), day(27))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn summary_counts_only_that_day_and_equals_its_notes() {
    let mut shop = Shop::new();
    let (tea, rice) = (shop.product("Teh", 3000), shop.product("Beras", 70_000));
    shop.sell(day(26), &[(&rice, 9)]);
    shop.sell(day(27), &[(&tea, 2), (&rice, 1)]);
    shop.sell(day(27), &[(&tea, 1)]);
    let s = reports::summary(shop.db.read(), day(27)).unwrap();
    assert_eq!((s.total, s.sales, s.qty), (Money(79_000), 2, Qty::units(4)));
    let notes = reports::sales_on(shop.db.read(), day(27)).unwrap();
    assert_eq!(notes.iter().map(|n| n.total.0).sum::<i64>(), s.total.0);
    let lines = reports::lines_on(shop.db.read(), day(27)).unwrap();
    assert_eq!(lines.iter().map(|l| l.subtotal.0).sum::<i64>(), s.total.0);
}

#[test]
fn best_sellers_group_by_unit_and_use_the_latest_name() {
    let mut shop = Shop::new();
    let mut tea = shop.product("Teh", 3000);
    let (soap, rice) = (shop.product("Sabun", 4000), shop.product("Beras", 70_000));
    shop.sell(day(27), &[(&tea, 2), (&soap, 1), (&rice, 1)]);
    tea.name = "Teh Botol".into();
    shop.sell(day(27), &[(&tea, 1)]);
    let best = reports::best_sellers(shop.db.read(), day(27), 50).unwrap();
    let got: Vec<(&str, i64, i64)> = best
        .iter()
        .map(|b| (b.name.as_str(), b.qty.0 / 1000, b.total.0))
        .collect();
    // Same quantity: the larger turnover comes first.
    assert_eq!(
        got,
        [
            ("Teh Botol", 3, 9000),
            ("Beras", 1, 70_000),
            ("Sabun", 1, 4000)
        ]
    );
    let limited = reports::best_sellers(shop.db.read(), day(27), 2).unwrap();
    assert_eq!(limited.len(), 2);
}

#[test]
fn notes_come_newest_first_and_lines_in_the_order_sold() {
    let mut shop = Shop::new();
    let (tea, soap) = (shop.product("Teh", 3000), shop.product("Sabun", 4000));
    let first = shop.sell(day(27), &[(&tea, 1), (&soap, 1)]);
    let second = shop.sell(day(27), &[(&soap, 1)]);
    let notes = reports::sales_on(shop.db.read(), day(27)).unwrap();
    let numbers: Vec<&str> = notes.iter().map(|n| n.number.as_str()).collect();
    assert_eq!(numbers, [second.as_str(), first.as_str()]);
    assert_eq!(notes[0].cashier, "Admin");
    let lines = reports::lines_on(shop.db.read(), day(27)).unwrap();
    let got: Vec<(&str, &str)> = lines
        .iter()
        .map(|l| (l.number.as_str(), l.name.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            (first.as_str(), "Teh"),
            (first.as_str(), "Sabun"),
            (second.as_str(), "Sabun")
        ]
    );
}
