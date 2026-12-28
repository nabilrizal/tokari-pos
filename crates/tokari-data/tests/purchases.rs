use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use tokari_data::expenses::{self, NewExpense};
use tokari_data::products::{self, Details, ProductInput, ProductRow, WhenShort};
use tokari_data::purchases::{self, Correction, NewItem, NewPurchase};
use tokari_data::reports::{self, Filter, Group, Range};
use tokari_data::returns::{self, Goods, NewReturn};
use tokari_data::sales::{self, NewSale};
use tokari_data::shifts::{self, CashKind};
use tokari_data::stock::{self, By, MoveKind};
use tokari_data::{DataError, Db, checks, prices, stocktakes, users};
use tokari_domain::*;

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 28, 3, 0, 0).unwrap() + Duration::minutes(minutes)
}

fn by(minutes: i64) -> By<'static> {
    By {
        user_id: "u1",
        now: at(minutes),
    }
}

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
}

struct Shop {
    db: Db,
    supplier: String,
}

fn shop() -> Shop {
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
    let supplier = purchases::save_supplier(db.read(), None, "CV Sumber", "0812", by(0)).unwrap();
    Shop { db, supplier }
}

impl Shop {
    fn product(&self, name: &str) -> ProductRow {
        let input = ProductInput {
            name: name.into(),
            price: Money(5_000),
            barcode: None,
        };
        products::insert(self.db.read(), &input, at(0)).unwrap()
    }

    fn row(&self, p: &ProductRow) -> ProductRow {
        products::get(self.db.read(), &p.product_id).unwrap()
    }

    fn buy(&self, p: &ProductRow, qty: u32, price: i64, terms: &BuyTerms, minute: i64) -> String {
        let items = [NewItem {
            unit_id: &p.unit_id,
            product_id: &p.product_id,
            name: &p.name,
            unit_name: "pcs",
            line: BuyLine {
                price: Money(price),
                qty: Qty::units(qty),
                factor_milli: 1000,
                ..Default::default()
            },
        }];
        let new = NewPurchase {
            supplier_id: &self.supplier,
            invoice: "F-1",
            business_date: day(),
            due: day() + Duration::days(30),
            items: &items,
            terms,
        };
        purchases::insert(self.db.read(), &new, by(minute)).unwrap()
    }

    fn sell(&mut self, p: &ProductRow, qty: u32, minute: i64) -> String {
        let line = CartLine {
            unit: SellableUnit {
                unit_id: p.unit_id.clone(),
                name: p.name.clone(),
                unit_name: "pcs".into(),
                factor_milli: 1000,
                price: p.price,
                ..Default::default()
            },
            qty: Qty::units(qty),
            ..Default::default()
        };
        sales::save(
            &mut self.db,
            &NewSale {
                terminal: "K01",
                business_date: day(),
                created_at: at(minute),
                user_id: "u1",
                currency: "IDR",
                lines: &[line],
                tenders: &[Tender::cash(Money(p.price.0 * i64::from(qty)))],
                customer: None,
                queue_print: false,
                terms: Default::default(),
            },
        )
        .unwrap()
        .id
    }

    fn debt(&self) -> i64 {
        purchases::supplier(self.db.read(), &self.supplier)
            .unwrap()
            .debt
            .0
    }

    fn adjusted(&self) -> i64 {
        reports::adjustments(self.db.read(), at(-1000), at(1000))
            .unwrap()
            .iter()
            .map(|a| a.amount.0)
            .sum()
    }

    fn profit(&self) -> i64 {
        reports::summary(self.db.read(), day()).unwrap().profit.0
    }

    fn worth(&self, end: Option<DateTime<Utc>>) -> i64 {
        reports::stock_worth(self.db.read(), end)
            .unwrap()
            .iter()
            .map(|w| w.value().unwrap().unwrap_or(Money(0)).0)
            .sum()
    }

    fn sound(&self) {
        assert_eq!(checks::run(self.db.read()).unwrap(), Vec::<String>::new());
    }
}

#[test]
fn an_invoice_fills_the_shelf_and_is_owed_for() {
    let shop = shop();
    let p = shop.product("Teh");
    let terms = BuyTerms {
        discounts: Discounts::parse("10%+5%").unwrap(),
        freight: Money(5_000),
        ..Default::default()
    };
    let id = shop.buy(&p, 10, 10_000, &terms, 1);
    let bought = purchases::get(shop.db.read(), &id).unwrap();
    assert_eq!(bought.number, "PB-261228-001");
    // 100.000 - 14.500 + 5.000
    assert_eq!(bought.total, Money(90_500));
    assert_eq!(shop.debt(), 90_500);
    let row = shop.row(&p);
    assert_eq!(
        (row.stock, row.average),
        (Qty::units(10), Some(UnitCost(90_500_000)))
    );
    assert_eq!(shop.worth(None), 90_500);
    assert_eq!(
        purchases::total(shop.db.read(), day().into()).unwrap(),
        Money(90_500)
    );
    let history = purchases::price_history(shop.db.read(), &p.product_id, 9).unwrap();
    assert_eq!(history[0].supplier, "CV Sumber");
    shop.sound();
}

#[test]
fn a_debt_is_paid_in_parts_and_never_too_much() {
    let shop = shop();
    let p = shop.product("Teh");
    shop.buy(&p, 10, 10_000, &BuyTerms::default(), 1);
    let pay = |amount, transfer| {
        purchases::pay(
            shop.db.read(),
            &shop.supplier,
            Money(amount),
            transfer,
            "",
            day(),
            by(2),
        )
    };
    pay(40_000, true).unwrap();
    assert!(matches!(pay(60_001, true), Err(DataError::Stale)));
    assert!(matches!(pay(0, true), Err(DataError::Stale)));
    let (owed, paid) = purchases::debts(shop.db.read(), &shop.supplier).unwrap();
    assert_eq!(outstanding(&owed, paid)[0].amount, Money(60_000));

    // Cash leaves the drawer only while it is open.
    pay(10_000, false).unwrap();
    shifts::open(shop.db.read(), Money(100_000), by(3)).unwrap();
    pay(20_000, false).unwrap();
    let shift = shifts::current(shop.db.read()).unwrap().unwrap();
    assert_eq!(
        shifts::expected(shop.db.read(), &shift).unwrap(),
        Money(80_000)
    );
    let moves = purchases::moves(shop.db.read(), &shop.supplier).unwrap();
    assert_eq!(
        (moves[0].amount, moves[0].balance),
        (Money(-20_000), Money(30_000))
    );
    shop.sound();
}

#[test]
fn a_corrected_price_moves_shelf_debt_and_profit_but_no_old_note() {
    let mut shop = shop();
    let p = shop.product("Teh");
    let id = shop.buy(&p, 100, 2_000, &BuyTerms::default(), 1);
    shop.sell(&p, 40, 2);
    let profit = shop.profit();
    assert_eq!(profit, 40 * 3_000);
    let item = &purchases::items(shop.db.read(), &id).unwrap()[0];
    let new = Correction {
        item,
        price: Money(2_500),
        owed: Money(50_000),
        cost: Money(50_000),
        reason: "salah ketik",
        business_date: day(),
    };
    purchases::correct_price(shop.db.read(), &id, &new, by(3)).unwrap();
    assert_eq!(shop.debt(), 250_000);
    assert_eq!(shop.row(&p).average, Some(UnitCost(25_000_000)));
    assert_eq!(shop.profit(), profit);
    assert_eq!(shop.adjusted(), -20_000);
    // Bought = sold + on the shelf - adjusted
    assert_eq!(250_000, 80_000 + shop.worth(None) + 20_000);
    let item = &purchases::items(shop.db.read(), &id).unwrap()[0];
    assert_eq!((item.price, item.cost), (Money(2_500), Money(250_000)));
    shop.sound();
}

#[test]
fn a_cancelled_purchase_leaves_nothing_behind() {
    let mut shop = shop();
    let p = shop.product("Teh");
    shop.buy(&p, 10, 2_000, &BuyTerms::default(), 1);
    let dear = shop.buy(&p, 10, 3_000, &BuyTerms::default(), 2);
    assert_eq!(shop.row(&p).average, Some(UnitCost(25_000_000)));
    purchases::void(shop.db.read(), &dear, "salah", day(), by(3)).unwrap();
    let row = shop.row(&p);
    assert_eq!(
        (row.stock, row.average),
        (Qty::units(10), Some(UnitCost(20_000_000)))
    );
    assert_eq!((shop.debt(), shop.adjusted()), (20_000, 0));
    assert_eq!(
        purchases::total(shop.db.read(), day().into()).unwrap(),
        Money(20_000)
    );
    assert_eq!(
        purchases::price_history(shop.db.read(), &p.product_id, 9)
            .unwrap()
            .len(),
        1
    );
    assert!(matches!(
        purchases::void(shop.db.read(), &dear, "lagi", day(), by(4)),
        Err(DataError::Stale)
    ));
    shop.sound();

    // Once sold it cannot go back, and nothing half-done is left.
    let id = shop.buy(&p, 5, 2_000, &BuyTerms::default(), 5);
    shop.sell(&p, 12, 6);
    let before = (shop.debt(), shop.row(&p).stock);
    let refused = shop
        .db
        .write(|c| purchases::void(c, &id, "salah", day(), by(7)));
    assert!(matches!(refused, Err(DataError::Stale)));
    assert_eq!((shop.debt(), shop.row(&p).stock), before);
}

#[test]
fn money_comes_back_from_a_supplier_paid_too_much() {
    let shop = shop();
    let p = shop.product("Teh");
    let id = shop.buy(&p, 10, 1_000, &BuyTerms::default(), 1);
    let pay = |amount| {
        purchases::pay(
            shop.db.read(),
            &shop.supplier,
            Money(amount),
            false,
            "",
            day(),
            by(2),
        )
    };
    pay(10_000).unwrap();
    purchases::void(shop.db.read(), &id, "rusak semua", day(), by(3)).unwrap();
    assert_eq!(shop.debt(), -10_000);
    shifts::open(shop.db.read(), Money(0), by(4)).unwrap();
    pay(10_000).unwrap();
    assert_eq!(shop.debt(), 0);
    let shift = shifts::current(shop.db.read()).unwrap().unwrap();
    assert_eq!(
        shifts::expected(shop.db.read(), &shift).unwrap(),
        Money(10_000)
    );
}

#[test]
fn goods_sold_before_they_were_written_down_are_settled_on_arrival() {
    let mut shop = shop();
    let p = shop.product("Teh");
    shop.buy(&p, 1, 2_000, &BuyTerms::default(), 1);
    shop.sell(&p, 6, 2);
    assert_eq!(shop.worth(None), -10_000);
    shop.buy(&p, 10, 2_500, &BuyTerms::default(), 3);
    // five of the six were 500 dearer
    assert_eq!(shop.adjusted(), -2_500);
    // 27.000 bought, 12.000 in the note, 2.500 settled
    assert_eq!(shop.worth(None), 12_500);
    shop.sound();
}

#[test]
fn losses_have_a_reason_and_a_worth() {
    let shop = shop();
    let p = shop.product("Teh");
    shop.buy(&p, 10, 2_000, &BuyTerms::default(), 1);
    stock::adjust(shop.db.read(), &p.product_id, Qty(-3_000), "Rusak", by(2)).unwrap();
    let lost = &reports::adjustments(shop.db.read(), at(0), at(9)).unwrap()[0];
    assert_eq!((lost.kind, lost.amount), (MoveKind::Adjust, Money(-6_000)));
    assert_eq!(lost.reason, "Rusak");
    stock::set_cost(
        shop.db.read(),
        &p.product_id,
        UnitCost(30_000_000),
        "cek",
        by(3),
    )
    .unwrap();
    assert_eq!(shop.adjusted(), -6_000 + 7_000);
    assert_eq!(shop.worth(None), 21_000);
    shop.sound();
}

#[test]
fn the_worth_of_the_stock_is_known_for_any_moment() {
    let mut shop = shop();
    let p = shop.product("Teh");
    shop.buy(&p, 10, 2_000, &BuyTerms::default(), 10);
    shop.sell(&p, 4, 20);
    shop.buy(&p, 6, 3_000, &BuyTerms::default(), 30);
    assert_eq!(shop.worth(Some(at(10))), 0);
    assert_eq!(shop.worth(Some(at(11))), 20_000);
    assert_eq!(shop.worth(Some(at(21))), 12_000);
    assert_eq!(shop.worth(Some(at(31))), 30_000);
    assert_eq!(shop.worth(Some(at(31))), shop.worth(None));
}

#[test]
fn a_stocktake_is_right_although_the_shop_keeps_selling() {
    let mut shop = shop();
    let (a, b, c) = (shop.product("A"), shop.product("B"), shop.product("C"));
    for p in [&a, &b, &c] {
        shop.buy(p, 20, 1_000, &BuyTerms::default(), 1);
    }
    stocktakes::start(shop.db.read(), "", by(2)).unwrap();
    assert!(matches!(
        stocktakes::start(shop.db.read(), "", by(2)),
        Err(DataError::Stale)
    ));
    shop.sell(&a, 2, 3);
    // 18 on record, 17 there; two more go before it is done
    stocktakes::put(shop.db.read(), &a.product_id, Qty::units(17), false, by(4)).unwrap();
    shop.sell(&a, 2, 5);
    // B lies in two places, and one is sold between them
    stocktakes::put(shop.db.read(), &b.product_id, Qty::units(5), false, by(6)).unwrap();
    shop.sell(&b, 1, 7);
    stocktakes::put(shop.db.read(), &b.product_id, Qty::units(15), true, by(8)).unwrap();
    let take = stocktakes::current(shop.db.read()).unwrap().unwrap();
    let sheet = stocktakes::sheet(shop.db.read(), &take).unwrap();
    assert_eq!(sheet.len(), 3);
    assert_eq!((sheet[0].name.as_str(), sheet[0].off()), ("B", Qty(0)));
    assert_eq!((sheet[1].name.as_str(), sheet[1].off()), ("A", Qty(-1_000)));
    assert_eq!(sheet[1].worth().unwrap(), Money(-1_000));
    assert_eq!(sheet[2].counted, None);
    shop.db
        .write(|conn| stocktakes::finish(conn, false, by(9)))
        .unwrap();
    assert_eq!(shop.row(&a).stock, Qty::units(15));
    assert_eq!(shop.row(&b).stock, Qty::units(19));
    assert_eq!(shop.row(&c).stock, Qty::units(20));
    assert_eq!(shop.adjusted(), -1_000);
    assert!(stocktakes::current(shop.db.read()).unwrap().is_none());
    shop.sound();
}

#[test]
fn a_shelf_is_counted_alone_and_what_is_missing_may_be_emptied() {
    let mut shop = shop();
    let (a, b) = (shop.product("A"), shop.product("B"));
    for p in [&a, &b] {
        shop.buy(p, 5, 1_000, &BuyTerms::default(), 1);
    }
    let details = Details {
        shelf: "R1".into(),
        category: "Minuman".into(),
        when_short: WhenShort::Block,
        ..Default::default()
    };
    products::set_details(shop.db.read(), &a.product_id, &details).unwrap();
    assert_eq!(shop.row(&a).details, details);
    assert_eq!(
        products::labels(shop.db.read(), products::Label::Shelf).unwrap(),
        ["R1"]
    );
    stocktakes::start(shop.db.read(), "r1", by(2)).unwrap();
    shop.db
        .write(|c| stocktakes::finish(c, true, by(3)))
        .unwrap();
    assert_eq!(
        (shop.row(&a).stock, shop.row(&b).stock),
        (Qty(0), Qty::units(5))
    );

    stocktakes::start(shop.db.read(), "", by(4)).unwrap();
    stocktakes::put(shop.db.read(), &b.product_id, Qty(0), false, by(4)).unwrap();
    stocktakes::cancel(shop.db.read(), by(5)).unwrap();
    assert_eq!(shop.row(&b).stock, Qty::units(5));
}

#[test]
fn every_report_of_a_period_comes_to_the_same() {
    let mut shop = shop();
    let (a, b) = (shop.product("A"), shop.product("B"));
    shop.buy(&a, 20, 1_000, &BuyTerms::default(), 1);
    let first = shop.sell(&a, 3, 2);
    shop.sell(&b, 2, 70);
    let sold: String = shop
        .db
        .read()
        .query_row(
            "SELECT id FROM sale_item WHERE sale_id = ?1",
            [&first],
            |r| r.get(0),
        )
        .unwrap();
    let back = NewReturn {
        terminal: "K01",
        business_date: day(),
        by: by(75),
        approved_by: None,
        sale_id: &first,
        reason: "salah",
        goods: Goods::Some {
            lines: &[(sold, Qty::units(1))],
            restocked: true,
        },
        method: Method::Cash,
        exchange: Money(0),
    };
    returns::save(shop.db.read(), &back).unwrap();

    let summary = reports::summary(shop.db.read(), day()).unwrap();
    assert_eq!(summary.total, Money(20_000));
    for group in [
        Group::Hour { offset: 420 },
        Group::Day,
        Group::Month,
        Group::Cashier,
    ] {
        let mut all = reports::Sums::default();
        let found = reports::grouped(shop.db.read(), day(), group).unwrap();
        for sums in found.values() {
            all.add(sums);
        }
        assert_eq!(
            (all.total, all.profit),
            (summary.total, summary.profit),
            "{group:?}"
        );
        assert_eq!(
            (all.notes, all.qty),
            (summary.sales, summary.qty),
            "{group:?}"
        );
        if matches!(group, Group::Hour { .. }) {
            // 03.02 UTC is ten in the shop
            assert_eq!(found.keys().collect::<Vec<_>>(), ["10", "11"]);
        }
    }
    let products = reports::by_product(shop.db.read(), day()).unwrap();
    let of = |f: fn(&reports::Sums) -> i64| products.iter().map(|p| f(&p.sums)).sum::<i64>();
    let rounding = reports::rounding(shop.db.read(), day()).unwrap().0;
    assert_eq!(of(|s| s.total.0) + rounding, summary.total.0);
    assert_eq!(of(|s| s.profit.0) + rounding, summary.profit.0);
    assert_eq!(
        reports::methods(shop.db.read(), day()).unwrap().total(),
        summary.total
    );

    // Each figure is the sum of the notes behind it.
    let behind = |filter: Filter| -> (i64, usize) {
        let found = reports::entries(shop.db.read(), day(), &filter, 99).unwrap();
        (found.iter().map(|e| e.amount.0).sum(), found.len())
    };
    assert_eq!(behind(Filter::All), (20_000, 3));
    assert_eq!(behind(Filter::Cashier("u1".into())), (20_000, 3));
    assert_eq!(behind(Filter::Method(Method::Cash)), (20_000, 3));
    assert_eq!(behind(Filter::Method(Method::Qris)), (0, 0));
    assert_eq!(behind(Filter::Product(a.product_id.clone())), (10_000, 2));
    assert_eq!(behind(Filter::Category(String::new())), (20_000, 3));
    assert_eq!(behind(Filter::Watched("u1".into())), (-5_000, 1));
    let hour = Filter::Hour {
        hour: "11".into(),
        offset: 420,
    };
    assert_eq!(behind(hour), (5_000, 2));
    let profits: i64 = reports::entries(shop.db.read(), day(), &Filter::All, 99)
        .unwrap()
        .iter()
        .filter_map(|e| e.profit.map(|p| p.0))
        .sum();
    assert_eq!(profits, summary.profit.0);
    let range = Range {
        from: day() - Duration::days(9),
        to: day() - Duration::days(1),
    };
    assert_eq!(
        reports::summary(shop.db.read(), range).unwrap().total,
        Money(0)
    );
}

#[test]
fn expenses_add_up_by_kind_and_can_be_undone() {
    let shop = shop();
    let add = |category, amount, undoes: Option<&str>| {
        let new = NewExpense {
            category,
            amount: Money(amount),
            note: "",
            business_date: day(),
            cash_move_id: None,
            undoes,
        };
        expenses::insert(shop.db.read(), &new, by(1))
    };
    add("Listrik", 50_000, None).unwrap();
    add("Gaji", 900_000, None).unwrap();
    let light = expenses::list(shop.db.read(), day().into()).unwrap()[1].clone();
    add("Listrik", -50_000, Some(&light.id)).unwrap();
    assert!(add("Listrik", -50_000, Some(&light.id)).is_err());
    assert_eq!(
        expenses::by_category(shop.db.read(), day().into()).unwrap(),
        [("Gaji".to_string(), Money(900_000))]
    );
    assert!(expenses::list(shop.db.read(), day().into()).unwrap()[2].undone);
    shifts::open(shop.db.read(), Money(0), by(2)).unwrap();
    let id = shifts::move_cash(shop.db.read(), CashKind::Out, Money(1), "x", by(3)).unwrap();
    assert!(!id.is_empty());
}

#[test]
fn old_prices_are_kept() {
    let shop = shop();
    let p = shop.product("Teh");
    let input = ProductInput {
        name: "Teh".into(),
        price: Money(6_000),
        barcode: None,
    };
    for _ in 0..2 {
        prices::tracked(shop.db.read(), &p.product_id, by(1), || {
            products::update(shop.db.read(), &p.product_id, &input, at(1))
        })
        .unwrap();
    }
    let found = prices::changes(shop.db.read(), &p.product_id, 9).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].old, found[0].new), (Money(5_000), Money(6_000)));
}

#[test]
fn the_check_tells_what_no_longer_agrees() {
    let mut shop = shop();
    let p = shop.product("Teh");
    shop.buy(&p, 5, 1_000, &BuyTerms::default(), 1);
    shop.sell(&p, 1, 2);
    shop.sound();
    for sql in [
        "UPDATE product SET stock_milli = 9",
        "UPDATE sale SET total = 9",
        "UPDATE supplier_move SET amount = 9",
    ] {
        shop.db.read().execute(sql, []).unwrap();
    }
    let found = checks::run(shop.db.read()).unwrap();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[0].contains("Teh"));
}
