//! Payments other than cash, customers, and what they owe.

use chrono::{Days, NaiveDate, Utc};
use tokari_data::customers::{self, CustomerInput, DebtKind, DebtPayment};
use tokari_data::products::{self, ProductInput};
use tokari_data::returns::{self, Goods, NewReturn};
use tokari_data::sales::{self, NewSale, SaleRecord};
use tokari_data::shifts::{self, CashKind};
use tokari_data::stock::By;
use tokari_data::{DataError, Db, reports, users};
use tokari_domain::*;

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn by() -> By<'static> {
    By {
        user_id: "u1",
        now: Utc::now(),
    }
}

struct Shop {
    db: Db,
    line: CartLine,
    siti: String,
}

/// Goods at 1.000 and one customer.
fn shop() -> Shop {
    let mut db = Db::open_in_memory().unwrap();
    let user = users::UserRow {
        id: "u1".into(),
        name: "Admin".into(),
        role: "owner".into(),
        pin_hash: "h".into(),
        recovery_hash: None,
        failed_count: 0,
        locked_until: None,
    };
    users::insert(db.read(), &user).unwrap();
    let input = ProductInput {
        name: "Teh".into(),
        price: Money(1000),
        barcode: None,
    };
    let p = db
        .write(|c| products::insert(c, &input, Utc::now()))
        .unwrap();
    let siti = CustomerInput {
        name: "Bu Siti".into(),
        phone: "0812".into(),
        limit: None,
    };
    let siti = customers::insert(db.read(), &siti, by()).unwrap().id;
    let unit = SellableUnit {
        unit_id: p.unit_id,
        name: p.name,
        unit_name: "pcs".into(),
        factor_milli: 1000,
        price: p.price,
        ..Default::default()
    };
    let line = CartLine {
        unit,
        qty: Qty::units(1),
        ..Default::default()
    };
    Shop { db, line, siti }
}

fn part(method: Method, amount: i64) -> Tender {
    Tender {
        method,
        ..Tender::cash(Money(amount))
    }
}

impl Shop {
    /// Sells `units` at 1.000 each.
    fn sell(&mut self, date: NaiveDate, units: u32, tenders: &[Tender]) -> SaleRecord {
        self.try_sell(date, units, tenders).unwrap()
    }

    fn try_sell(
        &mut self,
        date: NaiveDate,
        units: u32,
        tenders: &[Tender],
    ) -> Result<SaleRecord, DataError> {
        let line = CartLine {
            qty: Qty::units(units),
            ..self.line.clone()
        };
        let sale = NewSale {
            terminal: "K01",
            business_date: date,
            created_at: Utc::now(),
            user_id: "u1",
            currency: "IDR",
            lines: &[line],
            tenders,
            customer: Some((&self.siti, date + Days::new(30))),
            queue_print: false,
            terms: Default::default(),
        };
        sales::save(&mut self.db, &sale)
    }

    fn debt(&self) -> i64 {
        customers::get(self.db.read(), &self.siti).unwrap().debt.0
    }

    fn pay(&mut self, amount: i64, method: Method) -> Result<(), DataError> {
        let new = DebtPayment {
            customer_id: &self.siti,
            amount: Money(amount),
            method,
            reference: "",
            business_date: day(29),
        };
        self.db.write(|c| customers::pay(c, &new, by()))
    }

    /// Brings back `units` and returns what was handed to the customer.
    fn bring_back(&mut self, sale: &SaleRecord, units: u32, method: Method) -> i64 {
        let item = returns::lines(self.db.read(), &sale.id).unwrap()[0]
            .item_id
            .clone();
        let new = NewReturn {
            terminal: "K01",
            business_date: day(29),
            by: by(),
            approved_by: None,
            sale_id: &sale.id,
            reason: "salah",
            goods: Goods::Some {
                lines: &[(item, Qty::units(units))],
                restocked: true,
            },
            method,
            exchange: Money(0),
        };
        self.db
            .write(|c| returns::save(c, &new))
            .unwrap()
            .paid_back
            .0
    }
}

#[test]
fn a_note_paid_three_ways_keeps_each_part() {
    let mut shop = shop();
    let parts = [
        part(Method::Cash, 5000),
        part(Method::Qris, 4000),
        part(Method::Credit, 3000),
    ];
    let sale = shop.sell(day(29), 10, &parts);
    let kept: Vec<_> = sale
        .payments
        .iter()
        .map(|p| (p.method, p.amount.0))
        .collect();
    assert_eq!(
        kept,
        [
            (Method::Cash, 3000),
            (Method::Qris, 4000),
            (Method::Credit, 3000)
        ]
    );
    assert_eq!(sale.change, Money(2000));
    assert_eq!(sale.customer.as_deref(), Some("Bu Siti"));
    assert_eq!(sale.due, Some(day(29) + Days::new(30)));
    assert_eq!(shop.debt(), 3000);
}

#[test]
fn credit_without_a_customer_saves_nothing() {
    let mut shop = shop();
    let sale = NewSale {
        terminal: "K01",
        business_date: day(29),
        created_at: Utc::now(),
        user_id: "u1",
        currency: "IDR",
        lines: &[shop.line.clone()],
        tenders: &[part(Method::Credit, 1000)],
        customer: None,
        queue_print: false,
        terms: Default::default(),
    };
    assert!(sales::save(&mut shop.db, &sale).is_err());
    assert_eq!(sales::count(shop.db.read()).unwrap(), 0);
}

#[test]
fn a_debt_ends_at_exactly_nothing() {
    let mut shop = shop();
    shop.sell(day(1), 10, &[part(Method::Credit, 10_000)]);
    shop.sell(day(20), 5, &[part(Method::Credit, 5000)]);
    shop.pay(12_000, Method::Cash).unwrap();
    assert_eq!(shop.debt(), 3000);
    let (owed, paid) = customers::debts(shop.db.read(), &shop.siti).unwrap();
    let left = outstanding(&owed, paid);
    assert_eq!((left.len(), left[0].since), (1, day(20)));
    assert!(matches!(
        shop.pay(3001, Method::Cash),
        Err(DataError::Stale)
    ));
    shop.pay(3000, Method::Transfer).unwrap();
    assert_eq!(shop.debt(), 0);
    let moves = customers::moves(shop.db.read(), &shop.siti).unwrap();
    let kinds: Vec<_> = moves.iter().map(|m| (m.kind, m.balance.0)).collect();
    assert_eq!(
        kinds,
        [
            (DebtKind::Payment, 0),
            (DebtKind::Payment, 3000),
            (DebtKind::Sale, 15_000),
            (DebtKind::Sale, 10_000)
        ]
    );
    assert_eq!(moves[0].detail, "Transfer");
}

#[test]
fn a_return_lowers_the_debt_before_any_money_moves() {
    let mut shop = shop();
    let parts = [part(Method::Cash, 4000), part(Method::Credit, 6000)];
    let sale = shop.sell(day(29), 10, &parts);
    assert_eq!(shop.bring_back(&sale, 5, Method::Cash), 0);
    assert_eq!(shop.debt(), 1000);
    assert_eq!(shop.bring_back(&sale, 5, Method::Cash), 4000);
    assert_eq!(shop.debt(), 0);
}

#[test]
fn a_debt_already_paid_off_is_given_back_as_money() {
    let mut shop = shop();
    let sale = shop.sell(day(29), 10, &[part(Method::Credit, 10_000)]);
    shop.pay(8000, Method::Cash).unwrap();
    assert_eq!(shop.bring_back(&sale, 10, Method::Cash), 8000);
    assert_eq!(shop.debt(), 0);
}

#[test]
fn a_transfer_that_never_came_is_not_given_back() {
    let mut shop = shop();
    let awaited = Tender {
        pending: true,
        ..part(Method::Transfer, 6000)
    };
    let sale = shop.sell(day(29), 6, std::slice::from_ref(&awaited));
    assert!(reports::sales_on(shop.db.read(), day(29)).unwrap()[0].pending);
    assert_eq!(shop.bring_back(&sale, 2, Method::Cash), 0);

    let arrived = shop.sell(day(29), 6, &[awaited]);
    assert!(sales::confirm_payment(shop.db.read(), &arrived.id, by()).unwrap());
    assert!(!sales::confirm_payment(shop.db.read(), &arrived.id, by()).unwrap());
    assert_eq!(shop.bring_back(&arrived, 2, Method::Cash), 2000);
}

#[test]
fn only_cash_counts_for_the_drawer() {
    let mut shop = shop();
    shifts::open(shop.db.read(), Money(50_000), by()).unwrap();
    let sale = shop.sell(
        day(29),
        20,
        &[
            part(Method::Cash, 10_000),
            part(Method::Qris, 6000),
            part(Method::Credit, 4000),
        ],
    );
    shop.pay(1000, Method::Cash).unwrap();
    shop.pay(1000, Method::Transfer).unwrap();
    // 2.000 of the debt is left, so 3.000 is paid back.
    assert_eq!(shop.bring_back(&sale, 5, Method::Qris), 3000);
    shifts::move_cash(shop.db.read(), CashKind::Drop, Money(20_000), "bos", by()).unwrap();
    let shift = shifts::current(shop.db.read()).unwrap().unwrap();
    assert_eq!(
        shifts::expected(shop.db.read(), &shift).unwrap(),
        Money(50_000 + 10_000 + 1000 - 20_000)
    );
    let t = shifts::totals(shop.db.read(), &shift.id).unwrap();
    assert_eq!(t.sales.total(), Money(20_000));
    assert_eq!(t.refunds.get(Method::Qris), Money(3000));
    assert_eq!(t.debts.total(), Money(2000));
    assert_eq!(t.drops, Money(20_000));

    let summary = reports::summary(shop.db.read(), day(29)).unwrap();
    assert_eq!(summary.total, Money(15_000));
    assert_eq!(summary.methods.total(), summary.total);
    assert_eq!(summary.debts.total(), Money(2000));
}

#[test]
fn an_erased_customer_leaves_the_notes_without_a_name() {
    let mut shop = shop();
    let sale = shop.sell(day(29), 1, &[part(Method::Credit, 1000)]);
    let id = shop.siti.clone();
    assert!(customers::erase(shop.db.read(), &id, by()).is_err());
    shop.pay(1000, Method::Cash).unwrap();
    customers::erase(shop.db.read(), &id, by()).unwrap();
    let kept = sales::load(shop.db.read(), &sale.id).unwrap();
    assert_eq!(kept.customer.as_deref(), Some(customers::ERASED));
    assert!(customers::search(shop.db.read(), "", 9).unwrap().is_empty());
    let named: i64 = shop
        .db
        .read()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE detail LIKE '%Siti%' OR detail LIKE '%0812%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(named, 0);
}

#[test]
fn a_0_5_shop_is_upgraded_with_its_cash_payments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let old = rusqlite::Connection::open(&path).unwrap();
    for sql in [
        include_str!("../src/schema.sql"),
        include_str!("../src/schema_v2.sql"),
        include_str!("../src/schema_v3.sql"),
        "INSERT INTO user (id, name, role, pin_hash) VALUES ('u1', 'Admin', 'admin', 'h');
         INSERT INTO shift (id, is_open, opened_at, opened_by, opening)
           VALUES ('k', 1, '2026-12-28T08:00:00.000Z', 'u1', 50000);
         INSERT INTO sale (id, number, business_date, created_at, user_id, currency, total, shift_id)
           VALUES ('s', 'K01-261228-0001', '2026-12-28', '2026-12-28T10:00:00.000Z', 'u1', 'IDR',
                   12000, 'k');
         INSERT INTO payment VALUES ('y', 's', 'cash', 12000, 20000, 8000);
         INSERT INTO sale_return (id, sale_id, number, kind, business_date, created_at, user_id,
                                  reason, total, shift_id)
           VALUES ('r', 's', 'R1', 'void', '2026-12-28', '2026-12-28T11:00:00.000Z', 'u1', 'x',
                   12000, 'k');
         INSERT INTO cash_move (id, shift_id, at, user_id, kind, amount, reason)
           VALUES ('m', 'k', '2026-12-28T11:00:00.000Z', 'u1', 'out', 5000, 'es');
         PRAGMA user_version = 3;",
    ] {
        old.execute_batch(sql).unwrap();
    }
    drop(old);
    let db = Db::open(&path).unwrap();
    let sale = sales::load(db.read(), "s").unwrap();
    assert_eq!((sale.tendered, sale.change), (Money(20_000), Money(8000)));
    let shift = shifts::current(db.read()).unwrap().unwrap();
    assert_eq!(shifts::expected(db.read(), &shift).unwrap(), Money(45_000));
    let summary = reports::summary(db.read(), day(28)).unwrap();
    assert_eq!(summary.methods.get(Method::Cash), Money(0));
    let broken: i64 = db
        .read()
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(broken, 0);
}
