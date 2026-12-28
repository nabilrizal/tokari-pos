//! What was sold on one business day.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::Connection;
use tokari_domain::{Money, Qty};

use crate::DataError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaySummary {
    pub total: Money,
    pub sales: i64,
    pub qty: Qty,
    /// Turnover less cost, of the lines whose cost is known.
    pub profit: Money,
    /// Turnover of the lines whose cost is not.
    pub without_cost: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BestSeller {
    pub name: String,
    pub unit_name: String,
    pub qty: Qty,
    pub total: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleHead {
    pub id: String,
    pub number: String,
    pub created_at: DateTime<Utc>,
    pub cashier: String,
    pub total: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoldLine {
    pub number: String,
    pub created_at: DateTime<Utc>,
    pub cashier: String,
    pub name: String,
    pub unit_name: String,
    pub qty: Qty,
    pub unit_price: Money,
    pub subtotal: Money,
    /// `None` if it was not known when sold.
    pub cost: Option<Money>,
}

fn key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

fn time(stored: &str) -> Result<DateTime<Utc>, DataError> {
    Ok(DateTime::parse_from_rfc3339(stored)
        .map_err(|_| DataError::Corrupt)?
        .with_timezone(&Utc))
}

pub fn summary(conn: &Connection, date: NaiveDate) -> Result<DaySummary, DataError> {
    let (total, sales) = conn.query_row(
        "SELECT coalesce(sum(total), 0), count(*) FROM sale WHERE business_date = ?1",
        [key(date)],
        |r| Ok((Money(r.get(0)?), r.get(1)?)),
    )?;
    let (qty, profit, without_cost) = conn.query_row(
        "SELECT coalesce(sum(i.qty_milli * i.factor_milli / 1000), 0),
                coalesce(sum(i.subtotal - i.cost), 0),
                coalesce(sum(CASE WHEN i.cost IS NULL THEN i.subtotal END), 0)
         FROM sale s
         JOIN sale_item i ON i.sale_id = s.id WHERE s.business_date = ?1",
        [key(date)],
        |r| Ok((Qty(r.get(0)?), Money(r.get(1)?), Money(r.get(2)?))),
    )?;
    Ok(DaySummary {
        total,
        sales,
        qty,
        profit,
        without_cost,
    })
}

/// Most pieces sold first; the larger turnover wins a tie.
pub fn best_sellers(
    conn: &Connection,
    date: NaiveDate,
    limit: usize,
) -> Result<Vec<BestSeller>, DataError> {
    // With max(), SQLite takes the other columns from the row holding it, which
    // here is the latest sale and so the latest name.
    let mut stmt = conn.prepare(
        "SELECT i.name, i.unit_name, sum(i.qty_milli) AS qty, sum(i.subtotal) AS total,
                max(s.rowid)
         FROM sale s JOIN sale_item i ON i.sale_id = s.id
         WHERE s.business_date = ?1
         GROUP BY i.product_unit_id
         ORDER BY sum(i.qty_milli * i.factor_milli) DESC, total DESC, i.name LIMIT ?2",
    )?;
    let rows = stmt.query_map((key(date), limit as i64), |r| {
        Ok(BestSeller {
            name: r.get(0)?,
            unit_name: r.get(1)?,
            qty: Qty(r.get(2)?),
            total: Money(r.get(3)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Newest first, in the order they were saved whatever the PC clock said.
pub fn sales_on(conn: &Connection, date: NaiveDate) -> Result<Vec<SaleHead>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.number, s.created_at, u.name, s.total
         FROM sale s JOIN user u ON u.id = s.user_id
         WHERE s.business_date = ?1 ORDER BY s.rowid DESC",
    )?;
    let mut rows = stmt.query([key(date)])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(SaleHead {
            id: r.get(0)?,
            number: r.get(1)?,
            created_at: time(&r.get::<_, String>(2)?)?,
            cashier: r.get(3)?,
            total: Money(r.get(4)?),
        });
    }
    Ok(found)
}

pub fn lines_on(conn: &Connection, date: NaiveDate) -> Result<Vec<SoldLine>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT s.number, s.created_at, u.name, i.name, i.unit_name, i.qty_milli,
                i.unit_price, i.subtotal, i.cost
         FROM sale s JOIN user u ON u.id = s.user_id JOIN sale_item i ON i.sale_id = s.id
         WHERE s.business_date = ?1 ORDER BY s.rowid, i.line_no",
    )?;
    let mut rows = stmt.query([key(date)])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(SoldLine {
            number: r.get(0)?,
            created_at: time(&r.get::<_, String>(1)?)?,
            cashier: r.get(2)?,
            name: r.get(3)?,
            unit_name: r.get(4)?,
            qty: Qty(r.get(5)?),
            unit_price: Money(r.get(6)?),
            subtotal: Money(r.get(7)?),
            cost: r.get::<_, Option<i64>>(8)?.map(Money),
        });
    }
    Ok(found)
}
