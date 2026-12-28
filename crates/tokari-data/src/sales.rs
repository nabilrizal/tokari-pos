use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::{
    ByMethod, CartLine, Discount, Method, Money, PriceReason, Qty, TaxRule, Tender, base_qty,
    cash_rounding, line_subtotal, price, settle,
};
use uuid::Uuid;

use crate::customers::{self, NewMove};
use crate::{DataError, Db, audit, drafts, shifts, stock};

/// How a note is priced besides its lines.
#[derive(Clone, Copy, Default)]
pub struct Terms<'a> {
    /// Off the whole note.
    pub discount: Discount,
    /// Who allowed the discounts, if someone else had to.
    pub discount_by: Option<&'a str>,
    /// `None` for a store that charges no VAT.
    pub tax: Option<TaxRule>,
    /// Cash is rounded to a multiple of this; 0 for not at all.
    pub round_to: i64,
}

pub struct NewSale<'a> {
    pub terminal: &'a str,
    pub business_date: NaiveDate,
    pub created_at: DateTime<Utc>,
    pub user_id: &'a str,
    pub currency: &'a str,
    pub lines: &'a [CartLine],
    pub tenders: &'a [Tender],
    pub terms: Terms<'a>,
    /// Whom it is for, and until when any part on credit is owed.
    pub customer: Option<(&'a str, NaiveDate)>,
    pub queue_print: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleRecord {
    pub id: String,
    pub number: String,
    pub business_date: NaiveDate,
    pub created_at: DateTime<Utc>,
    pub cashier: String,
    pub items: Vec<SaleItem>,
    pub discount: Discount,
    pub tax: Option<TaxRule>,
    pub rounding: Money,
    /// What was paid: the items and rounding.
    pub total: Money,
    /// Cash first.
    pub payments: Vec<Payment>,
    pub customer: Option<String>,
    pub due: Option<NaiveDate>,
    pub tendered: Money,
    pub change: Money,
    /// Print job still waiting to be sent.
    pub print_job_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    pub method: Method,
    pub amount: Money,
    pub tendered: Money,
    pub reference: String,
    pub pending: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaleItem {
    pub name: String,
    pub unit_name: String,
    pub qty: Qty,
    pub unit_price: Money,
    /// The normal price, if `reason` made it another.
    pub list_price: Money,
    pub reason: PriceReason,
    pub discount: Money,
    /// Such as `10%`, or empty.
    pub discount_label: String,
    pub note_discount: Money,
    /// Held in `subtotal`.
    pub tax: Money,
    /// What is paid for the line.
    pub subtotal: Money,
}

impl SaleItem {
    /// Price times quantity.
    pub fn gross(&self) -> Money {
        line_subtotal(self.unit_price, self.qty).unwrap_or(self.subtotal)
    }
}

pub(crate) fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub(crate) fn parse_time(stored: &str) -> Result<DateTime<Utc>, DataError> {
    Ok(DateTime::parse_from_rfc3339(stored)
        .map_err(|_| DataError::Corrupt)?
        .with_timezone(&Utc))
}

pub(crate) fn parse_date(stored: &str) -> Result<NaiveDate, DataError> {
    NaiveDate::parse_from_str(stored, "%Y-%m-%d").map_err(|_| DataError::Corrupt)
}

/// Writes number, sale, items, payment, audit entry, and print job in one
/// transaction: all of it or none of it.
pub fn save(db: &mut Db, sale: &NewSale) -> Result<SaleRecord, DataError> {
    let id = db.write(|c| insert(c, sale))?;
    load(db.read(), &id)
}

/// The writing part of [`save`], for the caller's transaction. Returns the id.
pub fn insert(c: &Connection, sale: &NewSale) -> Result<String, DataError> {
    if sale.lines.is_empty() {
        return Err(DataError::EmptySale);
    }
    let terms = &sale.terms;
    let priced = price(sale.lines, terms.discount, terms.tax.as_ref())?;
    let rounding = cash_rounding(priced.total, sale.tenders, terms.round_to)?;
    let total = Money(priced.total.0 + rounding.0);
    let paid = settle(total, sale.tenders)?;
    let owed: i64 = paid
        .iter()
        .filter(|p| p.tender.method == Method::Credit)
        .map(|p| p.amount.0)
        .sum();
    if owed > 0 && sale.customer.is_none() {
        return Err(DataError::NotFound);
    }

    let id = Uuid::now_v7().to_string();
    let number = next_number(
        c,
        "sale",
        &format!("{}-{}-", sale.terminal, sale.business_date.format("%y%m%d")),
        4,
    )?;
    c.execute(
        "INSERT INTO sale (id, number, business_date, created_at, user_id, currency, total,
                               shift_id, customer_id, rounding, discount, discount_by, tax_rate,
                               tax_base_num, tax_base_den, tax_inclusive)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        (
            &id,
            &number,
            sale.business_date.format("%Y-%m-%d").to_string(),
            stamp(sale.created_at),
            sale.user_id,
            sale.currency,
            total.0,
            shifts::open_id(c)?,
            sale.customer.map(|(id, _)| id),
            rounding.0,
            terms.discount.text(),
            terms.discount_by,
            terms.tax.map(|t| t.rate),
            terms.tax.map(|t| t.base_num),
            terms.tax.map(|t| t.base_den),
            terms.tax.map(|t| t.inclusive),
        ),
    )?;
    let by = stock::By {
        user_id: sale.user_id,
        now: sale.created_at,
    };
    for (line_no, (line, sums)) in sale.lines.iter().zip(&priced.lines).enumerate() {
        let base = base_qty(line.qty, line.unit.factor_milli)?;
        let cost = stock::sell(c, &line.unit.unit_id, base, &id, by)?;
        c.execute(
                "INSERT INTO sale_item (id, sale_id, line_no, product_unit_id, name, unit_name,
                                        factor_milli, qty_milli, unit_price, subtotal, cost,
                                        list_price, price_reason, discount_text, discount,
                                        note_discount, tax)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                rusqlite::params![
                    Uuid::now_v7().to_string(),
                    &id,
                    line_no as i64 + 1,
                    &line.unit.unit_id,
                    &line.unit.name,
                    &line.unit.unit_name,
                    line.unit.factor_milli,
                    line.qty.0,
                    line.unit.price.0,
                    sums.total.0,
                    cost.map(|c| c.0),
                    line.list_price.0,
                    line.reason.code(),
                    line.discount.text(),
                    sums.discount.0,
                    sums.note_discount.0,
                    sums.tax.0,
                ],
            )?;
    }
    drafts::clear_open(c)?;
    let mut ways = Vec::new();
    for p in &paid {
        c.execute(
            "INSERT INTO payment (id, sale_id, method, amount, tendered, change, reference,
                                      pending)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            (
                Uuid::now_v7().to_string(),
                &id,
                p.tender.method.code(),
                p.amount.0,
                p.tender.amount.0,
                p.change.0,
                &p.tender.reference,
                p.tender.pending,
            ),
        )?;
        ways.push(format!("{}={}", p.tender.method.code(), p.amount.0));
    }
    if let (Some((customer_id, due)), 1..) = (sale.customer, owed) {
        let new = NewMove {
            customer_id,
            kind: "sale",
            amount: owed,
            sale_id: Some(&id),
            business_date: sale.business_date,
            due: Some(due),
            method: None,
            reference: "",
        };
        customers::record(c, &new, by)?;
    }
    if sale.queue_print {
        add_print_job(c, &id, sale.created_at)?;
    }
    audit::append(
        c,
        sale.created_at,
        Some(sale.user_id),
        "sale.completed",
        Some(&format!(
            "{number} total={} {}{}",
            total.0,
            ways.join(" "),
            match priced
                .lines
                .iter()
                .map(|l| l.discount.0 + l.note_discount.0)
                .sum()
            {
                0 => String::new(),
                n => format!(" diskon={n}"),
            }
        )),
    )?;
    Ok(id)
}

/// Adds up rows of a method and an amount.
pub(crate) fn sum_by_method(
    conn: &Connection,
    sql: &str,
    (from, to): (&str, &str),
) -> Result<ByMethod, DataError> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query([from, to])?;
    let mut sums = ByMethod::default();
    while let Some(r) = rows.next()? {
        let method = Method::from_code(&r.get::<_, String>(0)?).ok_or(DataError::Corrupt)?;
        sums.add(method, Money(r.get(1)?));
    }
    Ok(sums)
}

/// Payments of sales whose `column` is within `keys`.
pub(crate) fn by_method(
    conn: &Connection,
    column: &str,
    keys: (&str, &str),
) -> Result<ByMethod, DataError> {
    sum_by_method(
        conn,
        &format!(
            "SELECT p.method, sum(p.amount) FROM sale s JOIN payment p ON p.sale_id = s.id
             WHERE s.{column} BETWEEN ?1 AND ?2 GROUP BY 1"
        ),
        keys,
    )
}

/// A range on `number` lets the index skip every other day and terminal.
fn last_sequence(table: &str) -> String {
    format!(
        "SELECT max(CAST(substr(number, length(?1) + 1) AS INTEGER)) FROM {table}
         WHERE number >= ?1 AND number < ?1 || ':'"
    )
}

/// The number after the last one in `table` that starts with `prefix`.
pub(crate) fn next_number(
    conn: &Connection,
    table: &str,
    prefix: &str,
    digits: usize,
) -> Result<String, DataError> {
    let last: Option<i64> = conn.query_row(&last_sequence(table), [prefix], |r| r.get(0))?;
    Ok(format!("{prefix}{:0digits$}", last.unwrap_or(0) + 1))
}

pub fn load(conn: &Connection, id: &str) -> Result<SaleRecord, DataError> {
    let (number, date, created, cashier, total, customer, due, rounding, discount, tax) = conn
        .query_row(
            "SELECT s.number, s.business_date, s.created_at, u.name, s.total, c.name,
                    (SELECT m.due_date FROM debt_move m
                     WHERE m.sale_id = s.id AND m.kind = 'sale'),
                    s.rounding, s.discount, s.tax_rate, s.tax_base_num, s.tax_base_den,
                    s.tax_inclusive
             FROM sale s
             JOIN user u ON u.id = s.user_id
             LEFT JOIN customer c ON c.id = s.customer_id
             WHERE s.id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, String>(8)?,
                    match r.get(9)? {
                        Some(rate) => Some(TaxRule {
                            rate,
                            base_num: r.get(10)?,
                            base_den: r.get(11)?,
                            inclusive: r.get(12)?,
                        }),
                        None => None,
                    },
                ))
            },
        )
        .optional()?
        .ok_or(DataError::NotFound)?;
    let mut stmt = conn.prepare(
        "SELECT name, unit_name, qty_milli, unit_price, subtotal,
                coalesce(list_price, unit_price), price_reason, discount_text, discount,
                note_discount, tax
         FROM sale_item WHERE sale_id = ?1 ORDER BY line_no",
    )?;
    let items = stmt
        .query_map([id], |r| {
            Ok(SaleItem {
                name: r.get(0)?,
                unit_name: r.get(1)?,
                qty: Qty(r.get(2)?),
                unit_price: Money(r.get(3)?),
                subtotal: Money(r.get(4)?),
                list_price: Money(r.get(5)?),
                reason: PriceReason::from_code(&r.get::<_, String>(6)?).unwrap_or_default(),
                discount_label: Discount::parse(&r.get::<_, String>(7)?)
                    .unwrap_or_default()
                    .label(),
                discount: Money(r.get(8)?),
                note_discount: Money(r.get(9)?),
                tax: Money(r.get(10)?),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut change = 0;
    let mut payments = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT method, amount, tendered, change, reference, pending
         FROM payment WHERE sale_id = ?1 ORDER BY rowid",
    )?;
    let mut rows = stmt.query([id])?;
    while let Some(r) = rows.next()? {
        change += r.get::<_, i64>(3)?;
        payments.push(Payment {
            method: Method::from_code(&r.get::<_, String>(0)?).ok_or(DataError::Corrupt)?,
            amount: Money(r.get(1)?),
            tendered: Money(r.get(2)?),
            reference: r.get(4)?,
            pending: r.get(5)?,
        });
    }
    let print_job_id = conn
        .query_row(
            "SELECT id FROM print_job WHERE sale_id = ?1 AND status = 'pending'
             ORDER BY created_at DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(SaleRecord {
        id: id.to_string(),
        number,
        business_date: parse_date(&date)?,
        created_at: parse_time(&created)?,
        cashier,
        items,
        discount: Discount::parse(&discount).unwrap_or_default(),
        tax,
        rounding: Money(rounding),
        total: Money(total),
        tendered: Money(payments.iter().map(|p| p.tendered.0).sum()),
        change: Money(change),
        payments,
        customer,
        due: due.map(|d| parse_date(&d)).transpose()?,
        print_job_id,
    })
}

/// The most recently saved sale, whatever the PC clock said at the time.
pub fn last(conn: &Connection) -> Result<Option<SaleRecord>, DataError> {
    let id: Option<String> = conn
        .query_row("SELECT id FROM sale ORDER BY rowid DESC LIMIT 1", [], |r| {
            r.get(0)
        })
        .optional()?;
    id.map(|id| load(conn, &id)).transpose()
}

/// The sale with this number, whatever the case it was typed in.
pub fn find(conn: &Connection, number: &str) -> Result<Option<String>, DataError> {
    Ok(conn
        .query_row(
            "SELECT id FROM sale WHERE number = ?1",
            [number.to_uppercase()],
            |r| r.get(0),
        )
        .optional()?)
}

/// Marks the money awaited for a sale as arrived. `false` if none was.
pub fn confirm_payment(conn: &Connection, sale_id: &str, by: stock::By) -> Result<bool, DataError> {
    let changed = conn.execute(
        "UPDATE payment SET pending = 0 WHERE sale_id = ?1 AND pending = 1",
        [sale_id],
    )?;
    if changed > 0 {
        audit::append(
            conn,
            by.now,
            Some(by.user_id),
            "payment.confirmed",
            Some(sale_id),
        )?;
    }
    Ok(changed > 0)
}

pub fn add_print_job(
    conn: &Connection,
    sale_id: &str,
    now: DateTime<Utc>,
) -> Result<String, DataError> {
    let id = Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO print_job (id, sale_id, status, created_at) VALUES (?1, ?2, 'pending', ?3)",
        (&id, sale_id, stamp(now)),
    )?;
    Ok(id)
}

pub fn set_print_result(
    conn: &Connection,
    job_id: &str,
    error: Option<&str>,
) -> Result<(), DataError> {
    let status = if error.is_some() { "failed" } else { "sent" };
    conn.execute(
        "UPDATE print_job SET status = ?2, last_error = ?3, attempts = attempts + 1
         WHERE id = ?1",
        (job_id, status, error),
    )?;
    Ok(())
}

/// Jobs left over from a session that ended before they were sent.
pub fn fail_pending_jobs(conn: &Connection) -> Result<u32, DataError> {
    let n = conn.execute(
        "UPDATE print_job SET status = 'failed', last_error = 'aplikasi ditutup'
         WHERE status = 'pending'",
        [],
    )?;
    Ok(n as u32)
}

pub fn count(conn: &Connection) -> Result<i64, DataError> {
    Ok(conn.query_row("SELECT count(*) FROM sale", [], |r| r.get(0))?)
}

pub fn pending_jobs(conn: &Connection) -> Result<u32, DataError> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM print_job WHERE status = 'pending'",
        [],
        |r| r.get(0),
    )?;
    Ok(n as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finding_the_last_number_does_not_read_every_sale() {
        let db = Db::open_in_memory().unwrap();
        let mut plan = db
            .read()
            .prepare(&format!("EXPLAIN QUERY PLAN {}", last_sequence("sale")))
            .unwrap();
        let steps: Vec<String> = plan
            .query_map(["K01-261227-"], |r| r.get(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(steps.iter().any(|s| s.contains("number>?")), "{steps:?}");
    }
}
