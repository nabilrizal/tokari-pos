//! Prices, discounts, tax, and exchanges as the cashier meets them.

mod common;

use chrono::NaiveDate;
use common::*;
use tokari_core::*;
use tokari_data::customers::CustomerInput;
use tokari_data::prices::{Level, TaxRate, Who};
use tokari_data::products::Traits;
use tokari_domain::*;

struct Shop {
    core: Core,
    admin: Session,
    cashier: Session,
    admin_id: String,
}

fn shop(change: impl FnOnce(&mut StoreProfile)) -> Shop {
    let (mut core, _, admin_id, _) = ready();
    let admin = core.login(&admin_id, "123456").unwrap();
    core.save_user(&admin, None, "Sari", Role::Cashier, "654321")
        .unwrap();
    let sari = core.users().unwrap();
    let sari = sari.iter().find(|u| u.1 == "Sari").unwrap().0.clone();
    let cashier = core.login(&sari, "654321").unwrap();
    let mut store = core.store().unwrap();
    change(&mut store);
    core.save_settings(&admin, store, PrinterConfig::None)
        .unwrap();
    Shop {
        core,
        admin,
        cashier,
        admin_id,
    }
}

impl Shop {
    fn product(&mut self, name: &str, price: i64) -> SellableUnit {
        self.product_with(name, price, Traits::default())
    }

    fn product_with(&mut self, name: &str, price: i64, traits: Traits) -> SellableUnit {
        let form = ProductForm {
            name: name.into(),
            price: Money(price),
            ..Default::default()
        };
        let row = self.core.save_product(&self.admin, None, &form).unwrap();
        let id = row.product_id;
        self.core.set_traits(&self.admin, &id, traits).unwrap();
        if traits.weighed {
            let kg = UnitForm {
                name: "kg".into(),
                price: Money(price),
                ..Default::default()
            };
            self.core
                .save_unit(&self.admin, &id, Some(&row.unit_id), &kg)
                .unwrap();
        }
        let units = self.core.units_like(&row.unit_id).unwrap();
        units.into_iter().next().unwrap()
    }

    fn customer(&mut self, name: &str, level: Level) -> Buyer {
        let input = CustomerInput {
            name: name.into(),
            phone: String::new(),
            limit: None,
        };
        let c = self.core.save_customer(&self.admin, None, &input).unwrap();
        self.core
            .set_customer_level(&self.admin, &c.id, level)
            .unwrap();
        Buyer {
            id: c.id,
            name: c.name,
        }
    }
}

fn text(core: &Core, sale: &str) -> String {
    let lines = core.receipt_lines(sale, false).unwrap();
    lines.iter().map(|l| format!("{}\n", l.text)).collect()
}

#[test]
fn the_best_price_is_used_and_leaves_with_its_reason() {
    let mut shop = shop(|_| ());
    let mie = shop.product("Mie", 3500);
    let siti = shop.customer("Siti", Level::Member);
    let everyone = Who::Level(Level::Normal);
    let set = |shop: &mut Shop, min, who: &Who, price| {
        let min = Qty::units(min);
        shop.core
            .set_offer(&shop.admin, &mie.unit_id, min, who, Money(price))
    };
    set(&mut shop, 12, &everyone, 3200).unwrap();
    set(&mut shop, 0, &Who::Level(Level::Member), 3400).unwrap();
    assert!(set(&mut shop, 12, &everyone, 3500).is_err());
    assert!(set(&mut shop, 1, &everyone, 3000).is_err());
    let cashier = shop.cashier.clone();
    assert!(matches!(
        shop.core
            .set_offer(&cashier, &mie.unit_id, Qty::units(5), &everyone, Money(1)),
        Err(CoreError::NeedsApproval(Right::ChangePrice))
    ));

    let mut cart = Cart::default();
    cart.add_many(mie, 11).unwrap();
    let seen = |shop: &Shop, cart: &mut Cart| {
        shop.core.price_cart(cart).unwrap();
        (cart.lines()[0].unit.price.0, cart.lines()[0].reason)
    };
    assert_eq!(seen(&shop, &mut cart), (3500, PriceReason::Normal));
    cart.buyer = Some(siti);
    assert_eq!(seen(&shop, &mut cart), (3400, PriceReason::Member));
    cart.set_qty(0, 12).unwrap();
    assert_eq!(seen(&shop, &mut cart), (3200, PriceReason::Tier));
    cart.set_qty(0, 1).unwrap();
    cart.buyer = None;
    assert_eq!(seen(&shop, &mut cart), (3500, PriceReason::Normal));
}

#[test]
fn a_cashier_needs_leave_above_the_limit() {
    let mut shop = shop(|store| store.cashier_discount = 1000);
    let mut cart = Cart::default();
    cart.add(shop.product("Mie", 10_000)).unwrap();
    cart.set_discount(0, Discount::Percent(1000)).unwrap();
    assert_eq!(
        shop.core.check_discount(&shop.cashier, &cart).unwrap(),
        None
    );
    // The line and the note count together.
    cart.discount = Discount::Percent(500);
    let refused = |shop: &mut Shop, cart: &Cart| {
        let result = shop.core.checkout(&shop.cashier, cart, Money(20_000));
        matches!(result, Err(CoreError::NeedsApproval(Right::Discount)))
    };
    assert!(refused(&mut shop, &cart));
    let admin = shop.admin_id.clone();
    let try_pin = |shop: &mut Shop, cart: &mut Cart, pin| {
        let allowed = shop
            .core
            .approve(&shop.cashier, Right::Discount, &admin, pin)?;
        shop.core.allow_discount(&allowed, cart)
    };
    assert!(matches!(
        try_pin(&mut shop, &mut cart, "000000"),
        Err(CoreError::WrongPin)
    ));
    let cashier = shop.cashier.clone();
    assert!(shop.core.allow_discount(&cashier, &mut cart).is_err());
    try_pin(&mut shop, &mut cart, "123456").unwrap();
    // Leave for 14,5% is not leave for half.
    cart.discount = Discount::Percent(5000);
    assert!(refused(&mut shop, &cart));
    cart.discount = Discount::Percent(500);
    let sold = shop
        .core
        .checkout(&shop.cashier, &cart, Money(20_000))
        .unwrap();
    assert_eq!(sold.sale.total, Money(8_550));
    assert!(text(&shop.core, &sold.sale.id).contains("Diskon 5%"));
    // The owner needs nobody.
    cart.leave = None;
    cart.discount = Discount::Percent(9000);
    shop.core
        .checkout(&shop.admin, &cart, Money(20_000))
        .unwrap();
}

#[test]
fn vat_and_rounding_reach_the_receipt_and_the_report() {
    let mut shop = shop(|store| {
        store.pkp = true;
        store.tax_inclusive = false;
        store.round_to = 100;
    });
    let mut cart = Cart::default();
    cart.add(shop.product("Baju", 100_030)).unwrap();
    let rice = Traits {
        tax_free: true,
        weighed: true,
        ..Traits::default()
    };
    let rice = shop.product_with("Beras", 12_000, rice);
    assert_eq!(rice.unit_name, "kg");
    cart.add_qty(rice, Qty(1_250)).unwrap();
    // 11% of 100.030 is 11.003,3.
    let due = shop.core.due(&cart, &[]).unwrap();
    assert_eq!(due.priced.tax, Money(11_003));
    assert_eq!((due.rounding, due.total), (Money(-33), Money(126_000)));
    let sold = shop
        .core
        .checkout(&shop.cashier, &cart, Money(126_000))
        .unwrap();
    let receipt = text(&shop.core, &sold.sale.id);
    for part in [
        "1,25 kg x 12.000",
        "PPN 12%",
        "DPP nilai lain",
        "91.694",
        "Pembulatan",
    ] {
        assert!(receipt.contains(part), "{part}: {receipt}");
    }
    let report = shop
        .core
        .day_report(&shop.admin, shop.core.today())
        .unwrap()
        .summary
        .unwrap();
    assert_eq!((report.total, report.tax), (Money(126_000), Money(11_003)));
}

#[test]
fn a_new_vat_rate_starts_on_its_day() {
    let mut shop = shop(|store| store.pkp = true);
    let rate = |day| TaxRate {
        from: NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
        rate: 1300,
        base_num: 1,
        base_den: 1,
    };
    assert!(shop.core.set_tax_rate(&shop.admin, rate(26)).is_err());
    assert!(shop.core.set_tax_rate(&shop.cashier, rate(28)).is_err());
    shop.core.set_tax_rate(&shop.admin, rate(28)).unwrap();
    assert_eq!(shop.core.tax_rule().unwrap().unwrap().rate, 1200);
    shop.core.set_tax_rate(&shop.admin, rate(27)).unwrap();
    assert_eq!(shop.core.tax_rule().unwrap().unwrap().rate, 1300);
}

#[test]
fn goods_are_exchanged_for_dearer_and_for_cheaper_ones() {
    let mut shop = shop(|_| ());
    let shirt = shop.product("Kaos", 50_000);
    let (hat, sock) = (
        shop.product("Topi", 70_000),
        shop.product("Kaus kaki", 20_000),
    );
    let mut cart = Cart::default();
    cart.add_many(shirt, 2).unwrap();
    let first = shop
        .core
        .checkout(&shop.cashier, &cart, Money(100_000))
        .unwrap()
        .sale;
    let item = shop.core.returnable(&first.id).unwrap()[0].item_id.clone();
    let what = Correction::Return {
        lines: vec![(item, Qty::units(1))],
        restocked: true,
    };
    let admin = shop.admin_id.clone();
    let begin = |shop: &mut Shop| {
        shop.core.begin_exchange(
            &shop.cashier,
            (&admin, "123456"),
            &first.id,
            &what,
            "kekecilan",
        )
    };
    let exchange = begin(&mut shop).unwrap();
    assert_eq!(exchange.worth, Money(50_000));
    // Nothing has happened yet.
    assert_eq!(shop.core.returnable(&first.id).unwrap()[0].returned, Qty(0));

    let mut dearer = Cart::default();
    dearer.add(hat).unwrap();
    let short = shop.core.checkout_exchange(
        &shop.cashier,
        &dearer,
        &[Tender::cash(Money(10_000))],
        None,
        &exchange,
    );
    assert!(short.is_err());
    assert_eq!(shop.core.returnable(&first.id).unwrap()[0].returned, Qty(0));
    let made = shop
        .core
        .checkout_exchange(
            &shop.cashier,
            &dearer,
            &[Tender::cash(Money(20_000))],
            None,
            &exchange,
        )
        .unwrap();
    assert!(text(&shop.core, &made.sale.id).contains("Tukar"));
    let cash = |shop: &Shop| {
        let day = shop.core.day_report(&shop.admin, shop.core.today());
        day.unwrap().summary.unwrap().methods.get(Method::Cash)
    };
    assert_eq!(cash(&shop), Money(120_000));

    // The same goods cannot come back twice, but the second shirt can.
    let exchange = begin(&mut shop).unwrap();
    let mut cheaper = Cart::default();
    cheaper.add(sock).unwrap();
    shop.core
        .checkout_exchange(&shop.cashier, &cheaper, &[], None, &exchange)
        .unwrap();
    // 30.000 of the 50.000 was handed back.
    assert_eq!(cash(&shop), Money(90_000));
    let again = shop
        .core
        .checkout_exchange(&shop.cashier, &cheaper, &[], None, &exchange);
    assert!(matches!(again, Err(CoreError::Data(_))));
    let total = shop
        .core
        .day_report(&shop.admin, shop.core.today())
        .unwrap()
        .summary
        .unwrap()
        .total;
    assert_eq!(total, Money(90_000));
}

#[test]
fn units_are_added_changed_and_taken_away() {
    let mut shop = shop(|_| ());
    let mie = shop.product("Mie", 3500);
    let id = shop.core.search("Mie").unwrap()[0].product_id.clone();
    let form = |name: &str, size, codes: &str| UnitForm {
        name: name.into(),
        size,
        price: Money(17_000),
        barcodes: codes.into(),
    };
    let add = |shop: &mut Shop, unit: Option<&str>, f: UnitForm| {
        shop.core.save_unit(&shop.admin, &id, unit, &f)
    };
    add(&mut shop, None, form("renceng", 5, "8991, 8992 8991")).unwrap();
    for bad in [form("PCS", 5, ""), form("", 5, ""), form("dus", 1, "")] {
        assert!(add(&mut shop, None, bad).is_err());
    }
    let Scan::Found(found) = shop.core.scan("8992").unwrap() else {
        panic!("not found");
    };
    assert_eq!(
        (found.unit_name.as_str(), found.factor_milli),
        ("renceng", 5_000)
    );
    assert_eq!(shop.core.units_like(&mie.unit_id).unwrap().len(), 2);

    // An open note follows, and keeps what is no longer sold.
    let mut cart = Cart::default();
    cart.add(found.clone()).unwrap();
    let mut cheaper = form("renceng", 5, "8991");
    cheaper.price = Money(16_000);
    add(&mut shop, Some(&found.unit_id), cheaper).unwrap();
    assert!(shop.core.refresh_cart(&mut cart).unwrap());
    assert_eq!(cart.lines()[0].unit.price, Money(16_000));
    assert!(!shop.core.refresh_cart(&mut cart).unwrap());
    shop.core.remove_unit(&shop.admin, &found.unit_id).unwrap();
    assert!(!shop.core.refresh_cart(&mut cart).unwrap());
    assert!(matches!(shop.core.scan("8991").unwrap(), Scan::Unknown(_)));
    assert!(shop.core.remove_unit(&shop.admin, &mie.unit_id).is_err());
}

#[test]
fn a_typed_price_survives_a_refresh() {
    let mut shop = shop(|_| ());
    let open = Traits {
        open_price: true,
        ..Traits::default()
    };
    let mut fee = shop.product_with("Jasa", 0, open);
    fee.price = Money(7_500);
    let mut cart = Cart::default();
    cart.add(fee).unwrap();
    assert!(!shop.core.refresh_cart(&mut cart).unwrap());
    let sold = shop
        .core
        .checkout(&shop.cashier, &cart, Money(7_500))
        .unwrap();
    assert_eq!(sold.sale.items[0].reason, PriceReason::Open);
}
