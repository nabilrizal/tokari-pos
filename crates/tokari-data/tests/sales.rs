use chrono::{NaiveDate, Utc};
use tokari_data::products::{self, ProductInput};
use tokari_data::sales::{self, NewSale, SaleRecord};
use tokari_data::{DataError, Db, audit, users};
use tokari_domain::{CartLine, DomainError, Money, Qty, SellableUnit, Tender};

fn setup() -> (Db, Vec<CartLine>) {
    let mut db = Db::open_in_memory().unwrap();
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
    let p = db
        .write(|c| {
            products::insert(
                c,
                &ProductInput {
                    name: "Indomie".into(),
                    price: Money(3500),
                    barcode: None,
                },
                Utc::now(),
            )
        })
        .unwrap();
    let line = CartLine {
        unit: SellableUnit {
            unit_id: p.unit_id,
            name: p.name,
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: p.price,
            ..Default::default()
        },
        qty: Qty::units(5),
        ..Default::default()
    };
    (db, vec![line])
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn sell(db: &mut Db, lines: &[CartLine], date: NaiveDate) -> Result<SaleRecord, DataError> {
    sales::save(
        db,
        &NewSale {
            terminal: "K01",
            business_date: date,
            created_at: Utc::now(),
            user_id: "u1",
            currency: "IDR",
            lines,
            tenders: &[Tender::cash(Money(20_000))],
            customer: None,
            queue_print: false,
            terms: Default::default(),
        },
    )
}

fn count(db: &Db, table: &str) -> i64 {
    db.read()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn number_is_terminal_date_sequence() {
    let (mut db, lines) = setup();
    assert_eq!(
        sell(&mut db, &lines, day(27)).unwrap().number,
        "K01-261227-0001"
    );
    assert_eq!(
        sell(&mut db, &lines, day(27)).unwrap().number,
        "K01-261227-0002"
    );
}

#[test]
fn sequence_restarts_next_day_and_continues_after_clock_goes_back() {
    let (mut db, lines) = setup();
    sell(&mut db, &lines, day(27)).unwrap();
    assert_eq!(
        sell(&mut db, &lines, day(28)).unwrap().number,
        "K01-261228-0001"
    );
    assert_eq!(
        sell(&mut db, &lines, day(27)).unwrap().number,
        "K01-261227-0002"
    );
}

#[test]
fn record_holds_totals_change_and_cashier() {
    let (mut db, lines) = setup();
    let sale = sell(&mut db, &lines, day(27)).unwrap();
    assert_eq!(
        (sale.total, sale.tendered, sale.change),
        (Money(17_500), Money(20_000), Money(2_500))
    );
    assert_eq!(sale.cashier, "Admin");
    assert_eq!(sale.items[0].subtotal, Money(17_500));
    assert_eq!(sales::last(db.read()).unwrap(), Some(sale.clone()));
    assert_eq!(sales::load(db.read(), &sale.id).unwrap(), sale);
    assert_eq!(audit::verify(db.read()), Ok(()));
}

#[test]
fn failure_writes_nothing() {
    let (mut db, lines) = setup();
    let mut bad = lines.clone();
    bad.push(CartLine {
        unit: SellableUnit {
            unit_id: "missing".into(),
            ..lines[0].unit.clone()
        },
        qty: Qty::units(1),
        ..Default::default()
    });
    assert!(sell(&mut db, &bad, day(27)).is_err());
    for table in ["sale", "sale_item", "payment", "print_job", "audit_log"] {
        assert_eq!(count(&db, table), 0, "{table}");
    }
}

#[test]
fn empty_cart_rejected() {
    let (mut db, _) = setup();
    assert!(matches!(
        sell(&mut db, &[], day(27)),
        Err(DataError::EmptySale)
    ));
}

#[test]
fn not_enough_cash_saves_nothing() {
    let (mut db, mut lines) = setup();
    lines[0].qty = Qty::units(100);
    assert!(matches!(
        sell(&mut db, &lines, day(27)),
        Err(DataError::Invalid(DomainError::NotEnoughCash))
    ));
    assert_eq!(count(&db, "sale"), 0);
}

#[test]
fn name_and_price_are_snapshotted() {
    let (mut db, lines) = setup();
    let sale = sell(&mut db, &lines, day(27)).unwrap();
    db.read()
        .execute_batch("UPDATE product SET name='Lain'; UPDATE product_unit SET sell_price=1;")
        .unwrap();
    let again = sales::load(db.read(), &sale.id).unwrap();
    assert_eq!(
        (again.items[0].name.as_str(), again.items[0].unit_price),
        ("Indomie", Money(3500))
    );
}

#[test]
fn print_job_only_when_queued_and_results_recorded() {
    let (mut db, lines) = setup();
    assert_eq!(sell(&mut db, &lines, day(27)).unwrap().print_job_id, None);
    assert_eq!(count(&db, "print_job"), 0);
    let queued = sales::save(
        &mut db,
        &NewSale {
            terminal: "K01",
            business_date: day(27),
            created_at: Utc::now(),
            user_id: "u1",
            currency: "IDR",
            lines: &lines,
            tenders: &[Tender::cash(Money(17_500))],
            customer: None,
            queue_print: true,
            terms: Default::default(),
        },
    )
    .unwrap();
    let job = queued.print_job_id.unwrap();
    assert_eq!(sales::fail_pending_jobs(db.read()).unwrap(), 1);
    sales::set_print_result(db.read(), &job, None).unwrap();
    let status: (String, i64) = db
        .read()
        .query_row("SELECT status, attempts FROM print_job", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(status, ("sent".to_string(), 1));
}
