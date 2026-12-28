use std::time::{Duration, Instant};

use chrono::{NaiveDate, Utc};
use tokari_data::products::{self, ProductInput};
use tokari_data::reports::{Filter, Group, Range};
use tokari_data::{Db, checks, reports};
use tokari_domain::Money;

/// Run with `cargo test --release -p tokari-data --test load -- --ignored --nocapture`.
#[test]
#[ignore = "slow: inserts 100 000 products"]
fn barcode_lookup_under_100ms_with_100k_products() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("load.db")).unwrap();
    db.write(|c| {
        for i in 0..100_000 {
            products::insert(
                c,
                &ProductInput {
                    name: format!("Barang {i:06}"),
                    price: Money(1000 + i),
                    barcode: Some(format!("899{i:010}")),
                },
                Utc::now(),
            )?;
        }
        Ok(())
    })
    .unwrap();

    let mut slowest = Duration::ZERO;
    for i in (0..100_000).step_by(997) {
        let code = format!("899{i:010}");
        let start = Instant::now();
        let found = products::find_by_barcode(db.read(), &code).unwrap();
        slowest = slowest.max(start.elapsed());
        assert!(found.is_some(), "{code}");
    }
    let start = Instant::now();
    assert_eq!(
        products::search(db.read(), "Barang 0999", 50)
            .unwrap()
            .len(),
        50
    );
    let search = start.elapsed();
    println!("slowest barcode lookup {slowest:?}, name search {search:?}");
    assert!(slowest < Duration::from_millis(100), "{slowest:?}");
}

#[test]
#[ignore = "slow: inserts 100 000 sales"]
fn day_report_under_1s_with_100k_sales() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("load.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO user (id, name, role, pin_hash) VALUES ('u', 'Admin', 'owner', 'h');
             INSERT INTO product (id, name, archived, created_at, updated_at, avg_cost_e4)
               VALUES ('p', 'Teh', 0, '', '', 20000000);
             INSERT INTO product_unit (id, product_id, name, factor_milli, is_base, sell_price)
               VALUES ('pu', 'p', 'pcs', 1000, 1, 3000);
             WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 99999)
             INSERT INTO sale (id, number, business_date, created_at, user_id, currency, total)
               SELECT 's' || i, 'K01-' || i, date('2026-01-01', '+' || (i / 300) || ' days'),
               '2026-01-01T03:00:00.000Z', 'u', 'IDR', 9000 FROM n;
             WITH RECURSIVE k(j) AS (SELECT 1 UNION ALL SELECT j + 1 FROM k WHERE j < 3)
             INSERT INTO sale_item (id, sale_id, line_no, product_unit_id, name, unit_name, factor_milli,
                                    qty_milli, unit_price, subtotal, cost)
               SELECT s.id || '-' || j, s.id, j, 'pu', 'Teh', 'pcs', 1000, 1000, 3000, 3000, 2000
               FROM sale s, k;
             INSERT INTO payment (id, sale_id, method, amount, tendered, change)
               SELECT id || m, id, m, 4500, 4500, 0 FROM sale, (SELECT 'cash' m UNION SELECT 'qris');
             INSERT INTO sale_return (id, number, sale_id, kind, business_date, created_at, user_id,
                                      reason, total)
               SELECT 'r' || id, 'R-' || number, id, 'return', business_date, created_at, user_id, 'x', 3000
               FROM sale;
             INSERT INTO return_payment (id, return_id, method, amount)
               SELECT id, id, 'cash', total FROM sale_return;
             INSERT INTO sale_return_item (id, return_id, sale_item_id, product_unit_id, name, unit_name,
                                           factor_milli, unit_price, qty_milli, amount, cost, restocked)
               SELECT 'r' || id, 'r' || sale_id, id, 'pu', 'Teh', 'pcs', 1000, 3000, 1000, 3000, 2000, 1 FROM sale_item WHERE line_no = 1;",
        )?;
        Ok(())
    })
    .unwrap();
    let date = chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    let start = Instant::now();
    let summary = reports::summary(db.read(), date).unwrap();
    reports::best_sellers(db.read(), date, 50).unwrap();
    reports::sales_on(db.read(), date).unwrap();
    let took = start.elapsed();
    println!("day report {took:?}");
    assert_eq!((summary.sales, summary.profit), (300, Money(300_000 * 2)));
    assert_eq!(summary.methods.total(), summary.total);
    assert!(took < Duration::from_secs(1), "{took:?}");
}

/// Several years of a busy shop: 5 million lines on 1.25 million notes.
#[test]
#[ignore = "slow: inserts 5 million sale lines and needs 3 GB of disk"]
fn month_reports_under_3s_with_5m_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("load.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO user (id, name, role, pin_hash) VALUES ('u', 'Admin', 'owner', 'h');
             WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 4999)
             INSERT INTO product (id, name, archived, created_at, updated_at, avg_cost_e4, category)
               SELECT 'p' || i, 'Barang ' || i, 0, '', '', 20000000, 'Kategori ' || (i % 20) FROM n;
             INSERT INTO product_unit (id, product_id, name, factor_milli, is_base, sell_price)
               SELECT 'u' || id, id, 'pcs', 1000, 1, 3000 FROM product;
             WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 1249999)
             INSERT INTO sale (id, number, business_date, created_at, user_id, currency, total)
               SELECT printf('s%08d', i), 'K01-' || i, date('2023-01-01', '+' || (i / 1000) || ' days'),
               date('2023-01-01', '+' || (i / 1000) || ' days') ||
                 printf('T%02d:00:00.000Z', i % 14), 'u', 'IDR', 12000 FROM n;
             INSERT INTO sale_item (id, sale_id, line_no, product_unit_id, name, unit_name, factor_milli,
                                    qty_milli, unit_price, subtotal, cost)
               SELECT s.id || '-' || j, s.id, j, 'up' || ((s.rowid * 7 + j * 131) % 5000), 'Barang',
                 'pcs', 1000, 1000, 3000, 3000, 2000
               FROM sale s, (SELECT 1 j UNION SELECT 2 UNION SELECT 3 UNION SELECT 4);
             INSERT INTO payment (id, sale_id, method, amount, tendered, change)
               SELECT id, id, 'cash', 12000, 12000, 0 FROM sale;
             INSERT INTO stock_move (id, product_id, at, user_id, kind, qty_milli, balance_milli,
                                     average_e4, sale_id)
               SELECT i.id, substr(i.product_unit_id, 2), s.created_at, 'u', 'sale', -1000, -1000,
                 20000000, s.id
               FROM sale s JOIN sale_item i ON i.sale_id = s.id;",
        )?;
        Ok(())
    })
    .unwrap();
    let day = |m, d| NaiveDate::from_ymd_opt(2025, m, d).unwrap();
    let month = Range {
        from: day(5, 1),
        to: day(5, 31),
    };
    let conn = db.read();
    let mut slowest = Duration::ZERO;
    let mut timed = |what: &str, run: &dyn Fn() -> i64| {
        let start = Instant::now();
        let total = run();
        let took = start.elapsed();
        println!("{what}: {took:?}");
        slowest = slowest.max(took);
        total
    };
    let expected = 31 * 1000 * 12_000;
    let sum = |found: std::collections::BTreeMap<String, reports::Sums>| {
        found.values().map(|s| s.total.0).sum::<i64>()
    };
    let total = timed("summary", &|| {
        reports::summary(conn, month).unwrap().total.0
    });
    assert_eq!(total, expected);
    for (what, group) in [
        ("hours", Group::Hour { offset: 420 }),
        ("days", Group::Day),
        ("cashiers", Group::Cashier),
    ] {
        let total = timed(what, &|| sum(reports::grouped(conn, month, group).unwrap()));
        assert_eq!(total, expected);
    }
    let total = timed("products", &|| {
        let found = reports::by_product(conn, month).unwrap();
        found.iter().map(|p| p.sums.total.0).sum()
    });
    assert_eq!(total, expected);
    for (what, filter) in [
        ("notes", Filter::All),
        ("notes of a product", Filter::Product("p7".into())),
        ("notes of a category", Filter::Category("Kategori 3".into())),
    ] {
        timed(what, &|| {
            reports::entries(conn, month, &filter, 500).unwrap().len() as i64
        });
    }
    let end = Some("2025-06-01T00:00:00Z".parse().unwrap());
    timed("stock at a date", &|| {
        reports::stock_worth(conn, end).unwrap().len() as i64
    });
    let start = Instant::now();
    let year = Range {
        from: day(1, 1),
        to: day(12, 31),
    };
    reports::grouped(conn, year, Group::Month).unwrap();
    println!("a year by month: {:?}", start.elapsed());
    let start = Instant::now();
    checks::run(conn).unwrap();
    println!("daily check: {:?}", start.elapsed());
    assert!(slowest < Duration::from_secs(3), "{slowest:?}");
}
