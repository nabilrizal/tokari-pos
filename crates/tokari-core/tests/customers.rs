mod common;

use common::*;
use tokari_core::*;
use tokari_data::customers::CustomerInput;
use tokari_data::shifts::CashKind;
use tokari_domain::*;

struct Shop {
    core: Core,
    clock: TestClock,
    s: Session,
    cart: Cart,
}

/// A note of 10.000 ready to be paid.
fn shop() -> Shop {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    let unit = core.add_product(&s, "Beras", Money(10_000), "").unwrap();
    let mut cart = Cart::default();
    cart.add(unit).unwrap();
    Shop {
        core,
        clock,
        s,
        cart,
    }
}

fn part(method: Method, amount: i64, reference: &str) -> Tender {
    Tender {
        method,
        reference: reference.into(),
        ..Tender::cash(Money(amount))
    }
}

impl Shop {
    fn customer(&mut self, limit: Option<i64>) -> String {
        let input = CustomerInput {
            name: " Bu Siti ".into(),
            phone: "0812-3456".into(),
            limit: limit.map(Money),
        };
        self.core.save_customer(&self.s, None, &input).unwrap().id
    }

    fn owe(&mut self, id: &str, amount: i64) -> Result<Checkout, CoreError> {
        let rest = 10_000 - amount;
        let parts = [
            part(Method::Cash, rest, ""),
            part(Method::Credit, amount, ""),
        ];
        self.core
            .checkout_with(&self.s, &self.cart, &parts, Some(id))
    }
}

#[test]
fn a_limit_is_kept_to_the_rupiah() {
    let mut shop = shop();
    let id = shop.customer(Some(15_000));
    shop.owe(&id, 10_000).unwrap();
    assert!(matches!(
        shop.owe(&id, 5001),
        Err(CoreError::Refused(text)) if text.contains("15.000")
    ));
    shop.owe(&id, 5000).unwrap();
    let none = CustomerInput {
        name: "Pak Budi".into(),
        phone: String::new(),
        limit: Some(Money(0)),
    };
    let none = shop.core.save_customer(&shop.s, None, &none).unwrap().id;
    assert!(matches!(shop.owe(&none, 1), Err(CoreError::Refused(_))));
}

#[test]
fn the_same_customer_is_not_added_twice() {
    let mut shop = shop();
    shop.customer(None);
    let again = CustomerInput {
        name: "Bu Siti".into(),
        phone: "0812-3456".into(),
        limit: None,
    };
    assert!(shop.core.save_customer(&shop.s, None, &again).is_err());
}

#[test]
fn credit_needs_a_customer() {
    let mut shop = shop();
    let parts = [part(Method::Credit, 10_000, "")];
    let made = shop.core.checkout_with(&shop.s, &shop.cart, &parts, None);
    assert!(matches!(made, Err(CoreError::InvalidInput(_))));
}

#[test]
fn card_numbers_are_never_kept() {
    let mut shop = shop();
    for number in ["4111111111111111", "4111 1111 1111 1111"] {
        let parts = [part(Method::Card, 10_000, number)];
        let made = shop.core.checkout_with(&shop.s, &shop.cart, &parts, None);
        assert!(matches!(made, Err(CoreError::InvalidInput(_))), "{number}");
    }
    let parts = [part(Method::Card, 10_000, " 004512 ")];
    let made = shop
        .core
        .checkout_with(&shop.s, &shop.cart, &parts, None)
        .unwrap();
    assert_eq!(made.sale.payments[0].reference, "004512");
}

#[test]
fn a_debt_grows_old() {
    let mut shop = shop();
    let id = shop.customer(None);
    shop.owe(&id, 10_000).unwrap();
    shop.clock.advance(31 * 86_400);
    let account = shop.core.account(&id).unwrap();
    assert_eq!(account.aging.overdue, Money(10_000));
    assert_eq!(account.aging.buckets[1], Money(10_000));
    let left = shop
        .core
        .pay_debt(&shop.s, &id, Money(10_000), Method::Cash, "")
        .unwrap();
    assert_eq!(left, Money(0));
    assert_eq!(shop.core.account(&id).unwrap().due, None);
}

#[test]
fn no_more_is_paid_than_is_owed() {
    let mut shop = shop();
    let id = shop.customer(None);
    shop.owe(&id, 4000).unwrap();
    for amount in [0, 4001] {
        let paid = shop
            .core
            .pay_debt(&shop.s, &id, Money(amount), Method::Cash, "");
        assert!(paid.is_err(), "{amount}");
    }
    assert!(matches!(
        shop.core.erase_customer(&shop.s, &id),
        Err(CoreError::InvalidInput(_))
    ));
}

#[test]
fn money_goes_back_only_the_way_it_came() {
    let mut shop = shop();
    let parts = [part(Method::Qris, 10_000, "")];
    let sale = shop
        .core
        .checkout_with(&shop.s, &shop.cart, &parts, None)
        .unwrap()
        .sale
        .id;
    let methods = shop.core.refund_methods(&sale).unwrap();
    assert_eq!(methods, [Method::Cash, Method::Qris]);
    let mut by = |method| {
        shop.core.correct_by(
            &shop.s,
            (&shop.s.user_id, "123456"),
            &sale,
            &Correction::Void,
            "salah",
            method,
        )
    };
    assert!(by(Method::Card).is_err());
    assert_eq!(by(Method::Qris).unwrap().paid_back, Money(10_000));
}

#[test]
fn the_running_report_hides_what_should_be_there() {
    let mut shop = shop();
    assert!(shop.core.x_report(&shop.s).is_err());
    shop.core.open_shift(&shop.s, Money(50_000)).unwrap();
    let parts = [part(Method::Cash, 4000, ""), part(Method::Qris, 6000, "")];
    shop.core
        .checkout_with(&shop.s, &shop.cart, &parts, None)
        .unwrap();
    shop.core
        .move_cash(&shop.s, CashKind::Drop, Money(20_000), "bos", None)
        .unwrap();
    let lines: Vec<String> = shop
        .core
        .x_report(&shop.s)
        .unwrap()
        .into_iter()
        .map(|l| l.text)
        .collect();
    let text = lines.join("\n");
    for part in ["LAPORAN X", "QRIS", "Setor: bos"] {
        assert!(text.contains(part), "{text}");
    }
    assert!(!text.contains("eharusnya"), "{text}");
    assert!(audit_actions(&shop.core).contains(&"shift.x_report".into()));
}
