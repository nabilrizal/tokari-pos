use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::{CartLine, DomainError, Money, Qty, base_qty, check_cash, line_subtotal};
use uuid::Uuid;

use crate::{DataError, Db, audit, shifts, stock};

pub struct NewSale<'a> {
    pub terminal: &'a str,
    pub business_date: NaiveDate,
    pub created_at: DateTime<Utc>,
    pub user_id: &'a str,
    pub currency: &'a str,
    pub lines: &'a [CartLine],
    pub tendered: Money,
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
    pub total: Money,
    pub tendered: Money,
    pub change: Money,
    /// Print job still waiting to be sent.
    pub print_job_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleItem {
    pub name: String,
    pub unit_name: String,
    pub qty: Qty,
    pub unit_price: Money,
    pub subtotal: Money,
}

pub(crate) fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub(crate) fn parse_time(stored: &str) -> Result<DateTime<Utc>, DataError> {
    Ok(DateTime::parse_from_rfc3339(stored)
        .map_err(|_| DataError::Corrupt)?
        .with_timezone(&Utc))
}

/// Writes number, sale, items, payment, audit entry, and print job in one
/// transaction: all of it or none of it.
pub fn save(db: &mut Db, sale: &NewSale) -> Result<SaleRecord, DataError> {
    if sale.lines.is_empty() {
        return Err(DataError::EmptySale);
    }
    let mut total = Money(0);
    for line in sale.lines {
        let sub = line_subtotal(line.unit.price, line.qty)?;
        total = Money(total.0.checked_add(sub.0).ok_or(DomainError::Overflow)?);
    }
    let change = check_cash(total, sale.tendered)?;

    let id = Uuid::now_v7().to_string();
    db.write(|c| {
        let number = next_number(
            c,
            "sale",
            &format!("{}-{}-", sale.terminal, sale.business_date.format("%y%m%d")),
            4,
        )?;
        c.execute(
            "INSERT INTO sale (id, number, business_date, created_at, user_id, currency, total,
                               shift_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            (
                &id,
                &number,
                sale.business_date.format("%Y-%m-%d").to_string(),
                stamp(sale.created_at),
                sale.user_id,
                sale.currency,
                total.0,
                shifts::open_id(c)?,
            ),
        )?;
        let by = stock::By {
            user_id: sale.user_id,
            now: sale.created_at,
        };
        for (line_no, line) in sale.lines.iter().enumerate() {
            let base = base_qty(line.qty, line.unit.factor_milli)?;
            let cost = stock::sell(c, &line.unit.unit_id, base, &id, by)?;
            c.execute(
                "INSERT INTO sale_item (id, sale_id, line_no, product_unit_id, name, unit_name,
                                        factor_milli, qty_milli, unit_price, subtotal, cost)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                (
                    Uuid::now_v7().to_string(),
                    &id,
                    line_no as i64 + 1,
                    &line.unit.unit_id,
                    &line.unit.name,
                    &line.unit.unit_name,
                    line.unit.factor_milli,
                    line.qty.0,
                    line.unit.price.0,
                    line_subtotal(line.unit.price, line.qty)?.0,
                    cost.map(|c| c.0),
                ),
            )?;
        }
        c.execute(
            "INSERT INTO payment (id, sale_id, method, amount, tendered, change)
             VALUES (?1, ?2, 'cash', ?3, ?4, ?5)",
            (
                Uuid::now_v7().to_string(),
                &id,
                total.0,
                sale.tendered.0,
                change.0,
            ),
        )?;
        if sale.queue_print {
            add_print_job(c, &id, sale.created_at)?;
        }
        audit::append(
            c,
            sale.created_at,
            Some(sale.user_id),
            "sale.completed",
            Some(&format!("{number} total={}", total.0)),
        )
    })?;
    load(db.read(), &id)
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
    let (number, date, created, cashier, total, tendered, change) = conn
        .query_row(
            "SELECT s.number, s.business_date, s.created_at, u.name, s.total, p.tendered, p.change
             FROM sale s
             JOIN user u ON u.id = s.user_id
             JOIN payment p ON p.sale_id = s.id
             WHERE s.id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            },
        )
        .optional()?
        .ok_or(DataError::NotFound)?;
    let mut stmt = conn.prepare(
        "SELECT name, unit_name, qty_milli, unit_price, subtotal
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
            })
        })?
        .collect::<Result<_, _>>()?;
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
        business_date: NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map_err(|_| DataError::Corrupt)?,
        created_at: parse_time(&created)?,
        cashier,
        items,
        total: Money(total),
        tendered: Money(tendered),
        change: Money(change),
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
