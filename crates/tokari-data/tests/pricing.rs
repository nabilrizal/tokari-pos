//! Units, prices, discounts, tax, and exchanges as they are stored.

use chrono::{NaiveDate, Utc};
use tokari_data::customers::{self, CustomerInput};
use tokari_data::prices::{self, Level, TaxRate, Who};
use tokari_data::products::{self, ProductInput, ProductRow, Traits, UnitInput};
use tokari_data::returns::{self, Goods, NewReturn};
use tokari_data::sales::{self, NewSale, SaleRecord, Terms};
use tokari_data::stock::{self, By};
use tokari_data::{DataError, Db, drafts, reports, users};
use tokari_domain::{
    Buyer, Cart, CartLine, Discount, DiscountLeave, Method, Money, PriceReason, Qty, SellableUnit,
    TaxRule, Tender, UnitCost,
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

fn product(db: &Db, name: &str, price: i64, barcode: Option<&str>) -> ProductRow {
    let input = ProductInput {
        name: name.into(),
        price: Money(price),
        barcode: barcode.map(Into::into),
    };
    products::insert(db.read(), &input, Utc::now()).unwrap()
}

fn line(p: &ProductRow, qty: Qty, discount: Discount) -> CartLine {
    CartLine {
        unit: SellableUnit {
            unit_id: p.unit_id.clone(),
            name: p.name.clone(),
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: p.price,
            ..Default::default()
        },
        qty,
        list_price: p.price,
        discount,
        ..Default::default()
    }
}

fn sale<'a>(lines: &'a [CartLine], tenders: &'a [Tender], terms: Terms<'a>) -> NewSale<'a> {
    NewSale {
        terminal: "K01",
        business_date: day(29),
        created_at: Utc::now(),
        user_id: "u1",
        currency: "IDR",
        lines,
        tenders,
        terms,
        customer: None,
        queue_print: false,
    }
}

fn give_back(
    db: &mut Db,
    of: &SaleRecord,
    items: &[(String, Qty)],
    exchange: Money,
) -> Result<i64, DataError> {
    let new = NewReturn {
        terminal: "K01",
        business_date: day(29),
        by: by(),
        approved_by: None,
        sale_id: &of.id,
        reason: "rusak",
        goods: Goods::Some {
            lines: items,
            restocked: true,
        },
        method: Method::Cash,
        exchange,
    };
    db.write(|c| returns::save(c, &new)).map(|h| h.total.0)
}

/// The same numbers on every run.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

#[test]
fn a_product_has_many_units_and_each_many_barcodes() {
    let mut db = shop();
    let p = product(&db, "Mie", 3500, Some("1"));
    let unit = |name: &str, size, price, codes: &[&str]| UnitInput {
        name: name.into(),
        size,
        price: Money(price),
        barcodes: codes.iter().map(|c| c.to_string()).collect(),
    };
    let add = |db: &mut Db, id: Option<&str>, input: &UnitInput| {
        db.write(|c| products::save_unit(c, &p.product_id, id, input))
    };
    let dus = add(&mut db, None, &unit("dus", 40, 130_000, &["40", "41"])).unwrap();
    let renceng = add(&mut db, None, &unit("renceng", 5, 17_000, &["5"])).unwrap();
    add(
        &mut db,
        Some(&p.unit_id),
        &unit("pcs", 1, 3500, &["1", "2"]),
    )
    .unwrap();

    let units = products::units(db.read(), &p.product_id).unwrap();
    let names: Vec<_> = units.iter().map(|u| (u.name.as_str(), u.size)).collect();
    assert_eq!(names, [("pcs", 1), ("renceng", 5), ("dus", 40)]);
    assert_eq!(units[2].barcodes, ["40", "41"]);
    for (code, id) in [("2", &p.unit_id), ("41", &dus), ("5", &renceng)] {
        let (row, unit) = products::find_unit(db.read(), code).unwrap().unwrap();
        assert_eq!((&unit.id, &row.product_id), (id, &p.product_id));
    }
    // One row a product, however many units and barcodes it has.
    let found = products::search(db.read(), "mie", 50).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].barcode.as_deref(), Some("1"));
    assert_eq!(found[0].pack.as_ref().unwrap().unit_id, dus);
    assert_eq!(products::search(db.read(), "41", 50).unwrap().len(), 1);

    // A code of another unit is refused and nothing of the change is kept.
    let taken = add(
        &mut db,
        Some(&renceng),
        &unit("renteng", 5, 17_000, &["41"]),
    );
    assert!(matches!(taken, Err(DataError::DuplicateBarcode)));
    let units = products::units(db.read(), &p.product_id).unwrap();
    assert_eq!(
        (units[2].name.as_str(), units[2].barcodes.len()),
        ("renceng", 1)
    );

    // The form for the main barcode leaves the others.
    let input = ProductInput {
        name: "Mie".into(),
        price: Money(3500),
        barcode: Some("9".into()),
    };
    db.write(|c| products::update(c, &p.product_id, &input, Utc::now()))
        .unwrap();
    let units = products::units(db.read(), &p.product_id).unwrap();
    assert_eq!(units[0].barcodes, ["9", "2"]);

    products::archive_unit(db.read(), &dus).unwrap();
    assert!(products::find_unit(db.read(), "41").unwrap().is_none());
    assert!(matches!(
        products::archive_unit(db.read(), &p.unit_id),
        Err(DataError::NotFound)
    ));
}

#[test]
fn prices_depend_on_who_buys_and_how_much() {
    let db = shop();
    let p = product(&db, "Mie", 3500, None);
    let customer = |name: &str| {
        let input = CustomerInput {
            name: name.into(),
            phone: String::new(),
            limit: None,
        };
        customers::insert(db.read(), &input, by()).unwrap().id
    };
    let (siti, budi) = (customer("Siti"), customer("Budi"));
    customers::set_level(db.read(), &siti, Level::Member, by()).unwrap();
    let set = |min, who: Who, price| {
        prices::set(db.read(), &p.unit_id, Qty::units(min), &who, Money(price)).unwrap()
    };
    set(12, Who::Level(Level::Normal), 3300);
    set(0, Who::Level(Level::Member), 3400);
    set(0, Who::Level(Level::Wholesale), 3000);
    set(0, Who::Customer(budi.clone()), 3200);
    set(12, Who::Level(Level::Normal), 3250);

    let seen = |who: Option<&str>| {
        let mut all: Vec<_> = prices::offers(db.read(), &p.unit_id, who)
            .unwrap()
            .into_iter()
            .map(|o| (o.price.0, o.reason))
            .collect();
        all.sort_by_key(|o| o.0);
        all
    };
    assert_eq!(seen(None), [(3250, PriceReason::Tier)]);
    assert_eq!(
        seen(Some(&siti)),
        [(3250, PriceReason::Tier), (3400, PriceReason::Member)]
    );
    assert_eq!(
        seen(Some(&budi)),
        [(3200, PriceReason::Customer), (3250, PriceReason::Tier)]
    );
    let listed = prices::of_product(db.read(), &p.product_id).unwrap();
    assert_eq!(listed.len(), 4);
    customers::erase(db.read(), &budi, by()).unwrap();
    assert_eq!(
        prices::of_product(db.read(), &p.product_id).unwrap().len(),
        3
    );
    prices::remove(db.read(), &listed[0].id).unwrap();
    assert!(prices::remove(db.read(), &listed[0].id).is_err());
}

#[test]
fn the_vat_rate_follows_the_date() {
    let db = shop();
    let on = |y, m, d| {
        prices::tax_on(db.read(), NaiveDate::from_ymd_opt(y, m, d).unwrap())
            .unwrap()
            .map(|t| (t.rate, t.base_num, t.base_den))
    };
    assert_eq!(on(2022, 3, 31), None);
    assert_eq!(on(2024, 12, 31), Some((1100, 1, 1)));
    assert_eq!(on(2025, 1, 1), Some((1200, 11, 12)));
    let next = TaxRate {
        from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
        rate: 1300,
        base_num: 1,
        base_den: 1,
    };
    prices::set_tax(db.read(), &next).unwrap();
    assert_eq!(on(2026, 12, 31), Some((1200, 11, 12)));
    assert_eq!(on(2027, 1, 1), Some((1300, 1, 1)));
    assert_eq!(prices::tax_rates(db.read()).unwrap().len(), 3);
}

#[test]
fn a_kept_note_keeps_its_prices_discounts_and_customer() {
    let mut db = shop();
    let p = product(&db, "Beras", 12_000, None);
    products::set_traits(
        db.read(),
        &p.product_id,
        Traits {
            weighed: true,
            ..Default::default()
        },
    )
    .unwrap();
    let input = CustomerInput {
        name: "Siti".into(),
        phone: String::new(),
        limit: None,
    };
    let siti = customers::insert(db.read(), &input, by()).unwrap();
    let mut kept = line(&p, Qty(1_250), Discount::Percent(1000));
    kept.unit.weighed = true;
    kept.unit.price = Money(11_000);
    kept.reason = PriceReason::Member;
    let mut cart = Cart::from_lines(vec![kept]);
    cart.discount = Discount::Amount(Money(500));
    cart.buyer = Some(Buyer {
        id: siti.id,
        name: siti.name,
    });
    cart.leave = Some(DiscountLeave {
        by: "u1".into(),
        up_to: 1500,
    });
    db.write(|c| drafts::hold(c, "Siti", &cart, by())).unwrap();
    let held = drafts::held(db.read()).unwrap();
    assert_eq!(held[0].cart, cart);
    // 13.750 less 10% less 500.
    assert_eq!(held[0].total, Money(11_875));
}

#[test]
fn a_sale_keeps_what_its_price_was_made_of() {
    let mut db = shop();
    let p = product(&db, "Mie", 10_030, None);
    let cost = Some(UnitCost(60_000_000));
    stock::receive(db.read(), &p.product_id, Qty::units(10), cost, by()).unwrap();
    let lines = [line(&p, Qty::units(2), Discount::Percent(1000))];
    let terms = Terms {
        discount: Discount::Amount(Money(1_000)),
        discount_by: Some("u1"),
        tax: Some(TaxRule {
            rate: 1200,
            base_num: 11,
            base_den: 12,
            inclusive: false,
        }),
        round_to: 100,
    };
    let tenders = [Tender::cash(Money(20_000))];
    let made = sales::save(&mut db, &sale(&lines, &tenders, terms)).unwrap();
    // 20.060 - 2.006 - 1.000 = 17.054; the tax is 11% of it.
    let item = &made.items[0];
    assert_eq!(
        (item.discount, item.note_discount),
        (Money(2_006), Money(1_000))
    );
    assert_eq!((item.tax, item.subtotal), (Money(1_876), Money(18_930)));
    assert_eq!(item.discount_label, "10%");
    assert_eq!((made.rounding, made.total), (Money(-30), Money(18_900)));
    assert_eq!(made.change, Money(1_100));

    let day = reports::summary(db.read(), day(29)).unwrap();
    assert_eq!((day.tax, day.discounts), (Money(1_876), Money(3_006)));
    // 17.054 without tax, less the cost and what rounding took.
    assert_eq!(day.profit, Money(17_054 - 12_000 - 30));

    // No cash, no rounding.
    let qris = [Tender {
        method: Method::Qris,
        ..Tender::cash(Money(18_930))
    }];
    let made = sales::save(&mut db, &sale(&lines, &qris, terms)).unwrap();
    assert_eq!((made.rounding, made.total), (Money(0), Money(18_930)));
}

/// Whatever comes back of a discounted, taxed, and rounded note, in whatever
/// pieces: never more than was paid, and exactly that when all of it is back.
#[test]
fn what_comes_back_in_parts_adds_up_to_what_was_paid() {
    let mut db = shop();
    let goods: Vec<_> = [999, 3_333, 10_030, 125_000]
        .iter()
        .map(|price| product(&db, &format!("Barang {price}"), *price, None))
        .collect();
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    for round in 0..150 {
        let lines: Vec<_> = goods
            .iter()
            .take(1 + random.below(4) as usize)
            .map(|p| {
                let off = match random.below(3) {
                    0 => Discount::None,
                    1 => Discount::Percent(1 + random.below(5_000) as u32),
                    _ => Discount::Amount(Money(random.below(900) as i64)),
                };
                line(p, Qty::units(1 + random.below(7) as u32), off)
            })
            .collect();
        let terms = Terms {
            discount: Discount::Percent(random.below(3_000) as u32),
            discount_by: None,
            tax: (random.below(2) == 0).then_some(TaxRule {
                rate: 1200,
                base_num: 11,
                base_den: 12,
                inclusive: random.below(2) == 0,
            }),
            round_to: [0, 100, 500][random.below(3) as usize],
        };
        let tenders = [Tender::cash(Money(10_000_000))];
        let made = sales::save(&mut db, &sale(&lines, &tenders, terms)).unwrap();
        let sum: i64 = made.items.iter().map(|i| i.subtotal.0).sum();
        assert_eq!(sum + made.rounding.0, made.total.0, "round {round}");

        let mut back = 0;
        loop {
            let left: Vec<_> = returns::lines(db.read(), &made.id)
                .unwrap()
                .into_iter()
                .filter(|l| l.left().0 > 0)
                .collect();
            if left.is_empty() {
                break;
            }
            let pick = &left[random.below(left.len() as u64) as usize];
            let n = 1 + random.below(pick.left().0 as u64 / 1000) as u32;
            let items = [(pick.item_id.clone(), Qty::units(n))];
            let given = give_back(&mut db, &made, &items, Money(0)).unwrap();
            assert!(given >= 0, "round {round}: {given}");
            back += given;
            assert!(back <= made.total.0, "round {round}");
        }
        assert_eq!(back, made.total.0, "round {round}");
    }
    let day = reports::summary(db.read(), day(29)).unwrap();
    assert_eq!((day.total, day.tax), (Money(0), Money(0)));
}

#[test]
fn an_exchange_moves_no_cash_for_what_it_covers() {
    let mut db = shop();
    let shirt = product(&db, "Kaos", 50_000, None);
    let hat = product(&db, "Topi", 70_000, None);
    let lines = [line(&shirt, Qty::units(1), Discount::None)];
    let paid = [Tender::cash(Money(50_000))];
    let first = sales::save(&mut db, &sale(&lines, &paid, Terms::default())).unwrap();
    let item = returns::lines(db.read(), &first.id).unwrap()[0]
        .item_id
        .clone();
    let items = [(item, Qty::units(1))];
    assert!(matches!(
        give_back(&mut db, &first, &items, Money(50_001)),
        Err(DataError::Stale)
    ));
    assert_eq!(
        give_back(&mut db, &first, &items, Money(50_000)).unwrap(),
        50_000
    );
    let lines = [line(&hat, Qty::units(1), Discount::None)];
    let tenders = [
        Tender {
            method: Method::Exchange,
            ..Tender::cash(Money(50_000))
        },
        Tender::cash(Money(20_000)),
    ];
    sales::save(&mut db, &sale(&lines, &tenders, Terms::default())).unwrap();
    let day = reports::summary(db.read(), day(29)).unwrap();
    assert_eq!(day.total, Money(70_000));
    assert_eq!(day.methods.get(Method::Cash), Money(70_000));
    assert_eq!(day.methods.get(Method::Exchange), Money(0));
}
