//! The cash drawer, from opening to closing.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, Row};
use tokari_domain::{DomainError, Money};
use uuid::Uuid;

use crate::sales::{parse_time, stamp};
use crate::stock::By;
use crate::{DataError, audit};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shift {
    pub id: String,
    pub opened_at: DateTime<Utc>,
    pub opened_by: String,
    pub opening: Money,
    pub closed: Option<Closed>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    pub at: DateTime<Utc>,
    pub by: String,
    pub expected: Money,
    pub counted: Money,
    /// Pieces of each note and coin, like `100000x3,500x2`.
    pub detail: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashMove {
    pub at: DateTime<Utc>,
    pub user: String,
    pub out: bool,
    pub amount: Money,
    pub reason: String,
}

/// What passed through the drawer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub sales: Money,
    pub notes: i64,
    pub refunds: Money,
    pub returns: i64,
    pub cash_in: Money,
    pub cash_out: Money,
}

/// What was counted when closing.
pub struct Count<'a> {
    pub counted: Money,
    pub detail: &'a str,
    pub note: &'a str,
}

const COLUMNS: &str = "SELECT s.id, s.opened_at, o.name, s.opening, s.closed_at, c.name,
        s.expected, s.counted, s.count_detail, s.note
     FROM shift s JOIN user o ON o.id = s.opened_by LEFT JOIN user c ON c.id = s.closed_by";

fn read(r: &Row) -> Result<Shift, DataError> {
    let closed_at: Option<String> = r.get(4)?;
    Ok(Shift {
        id: r.get(0)?,
        opened_at: parse_time(&r.get::<_, String>(1)?)?,
        opened_by: r.get(2)?,
        opening: Money(r.get(3)?),
        closed: match closed_at {
            None => None,
            Some(at) => Some(Closed {
                at: parse_time(&at)?,
                by: r.get(5)?,
                expected: Money(r.get(6)?),
                counted: Money(r.get(7)?),
                detail: r.get(8)?,
                note: r.get(9)?,
            }),
        },
    })
}

/// The id of the open shift, for the rows written while it is open.
pub(crate) fn open_id(conn: &Connection) -> Result<Option<String>, DataError> {
    Ok(conn
        .query_row("SELECT id FROM shift WHERE is_open = 1", [], |r| r.get(0))
        .optional()?)
}

pub fn current(conn: &Connection) -> Result<Option<Shift>, DataError> {
    open_id(conn)?.map(|id| get(conn, &id)).transpose()
}

pub fn get(conn: &Connection, id: &str) -> Result<Shift, DataError> {
    let mut stmt = conn.prepare(&format!("{COLUMNS} WHERE s.id = ?1"))?;
    let mut rows = stmt.query([id])?;
    read(rows.next()?.ok_or(DataError::NotFound)?)
}

/// Closed shifts, the latest first.
pub fn history(conn: &Connection, limit: usize) -> Result<Vec<Shift>, DataError> {
    let mut stmt = conn.prepare(&format!(
        "{COLUMNS} WHERE s.closed_at IS NOT NULL ORDER BY s.rowid DESC LIMIT ?1"
    ))?;
    let mut rows = stmt.query([limit as i64])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(read(r)?);
    }
    Ok(found)
}

/// Fails with [`DataError::Stale`] if one is already open.
pub fn open(conn: &Connection, opening: Money, by: By) -> Result<(), DataError> {
    if open_id(conn)?.is_some() {
        return Err(DataError::Stale);
    }
    conn.execute(
        "INSERT INTO shift (id, is_open, opened_at, opened_by, opening) VALUES (?1, 1, ?2, ?3, ?4)",
        (
            Uuid::now_v7().to_string(),
            stamp(by.now),
            by.user_id,
            opening.0,
        ),
    )?;
    let detail = format!("opening={}", opening.0);
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "shift.opened",
        Some(&detail),
    )
}

/// Puts money in the drawer or takes it out for something other than a sale.
pub fn move_cash(
    conn: &Connection,
    out: bool,
    amount: Money,
    reason: &str,
    by: By,
) -> Result<(), DataError> {
    let shift = open_id(conn)?.ok_or(DataError::Stale)?;
    let (kind, action) = if out {
        ("out", "cash.out")
    } else {
        ("in", "cash.in")
    };
    conn.execute(
        "INSERT INTO cash_move (id, shift_id, at, user_id, kind, amount, reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            Uuid::now_v7().to_string(),
            shift,
            stamp(by.now),
            by.user_id,
            kind,
            amount.0,
            reason,
        ),
    )?;
    let detail = format!("{} {reason}", amount.0);
    audit::append(conn, by.now, Some(by.user_id), action, Some(&detail))
}

/// Newest first.
pub fn moves(conn: &Connection, shift_id: &str) -> Result<Vec<CashMove>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT m.at, u.name, m.kind = 'out', m.amount, m.reason
         FROM cash_move m JOIN user u ON u.id = m.user_id
         WHERE m.shift_id = ?1 ORDER BY m.rowid DESC",
    )?;
    let mut rows = stmt.query([shift_id])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(CashMove {
            at: parse_time(&r.get::<_, String>(0)?)?,
            user: r.get(1)?,
            out: r.get(2)?,
            amount: Money(r.get(3)?),
            reason: r.get(4)?,
        });
    }
    Ok(found)
}

pub fn totals(conn: &Connection, shift_id: &str) -> Result<Totals, DataError> {
    let (sales, notes) = conn.query_row(
        "SELECT coalesce(sum(p.amount), 0), count(*)
         FROM sale s JOIN payment p ON p.sale_id = s.id WHERE s.shift_id = ?1",
        [shift_id],
        |r| Ok((Money(r.get(0)?), r.get(1)?)),
    )?;
    let (refunds, returns) = conn.query_row(
        "SELECT coalesce(sum(total), 0), count(*) FROM sale_return WHERE shift_id = ?1",
        [shift_id],
        |r| Ok((Money(r.get(0)?), r.get(1)?)),
    )?;
    let (cash_in, cash_out) = conn.query_row(
        "SELECT coalesce(sum(CASE WHEN kind = 'in' THEN amount END), 0),
                coalesce(sum(CASE WHEN kind = 'out' THEN amount END), 0)
         FROM cash_move WHERE shift_id = ?1",
        [shift_id],
        |r| Ok((Money(r.get(0)?), Money(r.get(1)?))),
    )?;
    Ok(Totals {
        sales,
        notes,
        refunds,
        returns,
        cash_in,
        cash_out,
    })
}

/// What should be in the drawer.
pub fn expected(conn: &Connection, shift: &Shift) -> Result<Money, DataError> {
    let t = totals(conn, &shift.id)?;
    [t.sales.0, -t.refunds.0, t.cash_in.0, -t.cash_out.0]
        .into_iter()
        .try_fold(shift.opening.0, i64::checked_add)
        .map(Money)
        .ok_or(DataError::Invalid(DomainError::Overflow))
}

/// Closes the open shift for good and returns it.
pub fn close(conn: &Connection, count: &Count, by: By) -> Result<Shift, DataError> {
    let shift = current(conn)?.ok_or(DataError::Stale)?;
    let expected = expected(conn, &shift)?;
    conn.execute(
        "UPDATE shift SET is_open = NULL, closed_at = ?2, closed_by = ?3, expected = ?4,
                counted = ?5, count_detail = ?6, note = ?7
         WHERE id = ?1",
        (
            &shift.id,
            stamp(by.now),
            by.user_id,
            expected.0,
            count.counted.0,
            count.detail,
            count.note,
        ),
    )?;
    let detail = format!(
        "expected={} counted={} {}",
        expected.0, count.counted.0, count.note
    );
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "shift.closed",
        Some(detail.trim_end()),
    )?;
    get(conn, &shift.id)
}
