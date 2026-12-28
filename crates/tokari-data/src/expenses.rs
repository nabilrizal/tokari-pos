//! What running the shop costs, besides the goods.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::Connection;
use tokari_domain::Money;
use uuid::Uuid;

use crate::reports::Range;
use crate::sales::{parse_date, parse_time, stamp};
use crate::stock::By;
use crate::{DataError, audit};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expense {
    pub id: String,
    pub at: DateTime<Utc>,
    pub business_date: NaiveDate,
    pub user: String,
    pub category: String,
    /// Negative if it undoes another.
    pub amount: Money,
    pub note: String,
    pub from_drawer: bool,
    pub undone: bool,
}

pub struct NewExpense<'a> {
    pub category: &'a str,
    pub amount: Money,
    pub note: &'a str,
    pub business_date: NaiveDate,
    /// The move that took it from the drawer, or put it back.
    pub cash_move_id: Option<&'a str>,
    pub undoes: Option<&'a str>,
}

pub fn insert(conn: &Connection, new: &NewExpense, by: By) -> Result<(), DataError> {
    conn.execute(
        "INSERT INTO expense (id, at, business_date, user_id, category, amount, note, cash_move_id,
                              undoes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            Uuid::now_v7().to_string(),
            stamp(by.now),
            new.business_date.to_string(),
            by.user_id,
            new.category,
            new.amount.0,
            new.note,
            new.cash_move_id,
            new.undoes,
        ),
    )?;
    let detail = format!("{} {} {}", new.category, new.amount.0, new.note);
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "expense.added",
        Some(detail.trim_end()),
    )
}

/// Newest first.
pub fn list(conn: &Connection, range: Range) -> Result<Vec<Expense>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT e.id, e.at, e.business_date, u.name, e.category, e.amount, e.note,
                e.cash_move_id IS NOT NULL,
                EXISTS (SELECT 1 FROM expense x WHERE x.undoes = e.id)
         FROM expense e JOIN user u ON u.id = e.user_id
         WHERE e.business_date BETWEEN ?1 AND ?2 ORDER BY e.rowid DESC",
    )?;
    let mut rows = stmt.query(range.keys())?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(Expense {
            id: r.get(0)?,
            at: parse_time(&r.get::<_, String>(1)?)?,
            business_date: parse_date(&r.get::<_, String>(2)?)?,
            user: r.get(3)?,
            category: r.get(4)?,
            amount: Money(r.get(5)?),
            note: r.get(6)?,
            from_drawer: r.get(7)?,
            undone: r.get(8)?,
        });
    }
    Ok(found)
}

/// By category, the largest first.
pub fn by_category(conn: &Connection, range: Range) -> Result<Vec<(String, Money)>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT category, sum(amount) FROM expense WHERE business_date BETWEEN ?1 AND ?2
         GROUP BY category HAVING sum(amount) <> 0 ORDER BY 2 DESC, 1",
    )?;
    let rows = stmt.query_map(range.keys(), |r| Ok((r.get(0)?, Money(r.get(1)?))))?;
    Ok(rows.collect::<Result<_, _>>()?)
}
