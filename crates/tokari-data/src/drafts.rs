//! Notes that are not paid yet: the one on screen, kept so that a power cut
//! does not lose it, and those set aside for later.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::{CartLine, Money, Qty, SellableUnit, line_subtotal};
use uuid::Uuid;

use crate::sales::{parse_time, stamp};
use crate::stock::By;
use crate::{DataError, audit};

/// A note set aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub id: String,
    pub label: String,
    pub at: DateTime<Utc>,
    pub user: String,
    pub lines: Vec<CartLine>,
    pub total: Money,
}

fn write(
    conn: &Connection,
    held: bool,
    label: &str,
    lines: &[CartLine],
    by: By,
) -> Result<(), DataError> {
    let id = Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO draft (id, held, label, at, user_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        (&id, held, label, stamp(by.now), by.user_id),
    )?;
    let mut stmt = conn.prepare_cached(
        "INSERT INTO draft_line (draft_id, line_no, product_unit_id, name, unit_name,
                                 factor_milli, qty_milli, unit_price)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for (line_no, line) in lines.iter().enumerate() {
        stmt.execute((
            &id,
            line_no as i64 + 1,
            &line.unit.unit_id,
            &line.unit.name,
            &line.unit.unit_name,
            line.unit.factor_milli,
            line.qty.0,
            line.unit.price.0,
        ))?;
    }
    Ok(())
}

fn lines(conn: &Connection, id: &str) -> Result<Vec<CartLine>, DataError> {
    let mut stmt = conn.prepare_cached(
        "SELECT product_unit_id, name, unit_name, factor_milli, qty_milli, unit_price
         FROM draft_line WHERE draft_id = ?1 ORDER BY line_no",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(CartLine {
            unit: SellableUnit {
                unit_id: r.get(0)?,
                name: r.get(1)?,
                unit_name: r.get(2)?,
                factor_milli: r.get(3)?,
                price: Money(r.get(5)?),
            },
            qty: Qty(r.get(4)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Forgets the note on screen. Part of saving a sale, so that a note is never
/// both sold and still open.
pub fn clear_open(conn: &Connection) -> Result<(), DataError> {
    conn.execute("DELETE FROM draft WHERE held = 0", [])?;
    Ok(())
}

/// Keeps the note on screen as it is now.
pub fn save_open(conn: &Connection, lines: &[CartLine], by: By) -> Result<(), DataError> {
    clear_open(conn)?;
    if lines.is_empty() {
        return Ok(());
    }
    write(conn, false, "", lines, by)
}

pub fn open(conn: &Connection) -> Result<Vec<CartLine>, DataError> {
    let id: Option<String> = conn
        .query_row("SELECT id FROM draft WHERE held = 0", [], |r| r.get(0))
        .optional()?;
    id.map_or(Ok(Vec::new()), |id| lines(conn, &id))
}

/// Sets the note on screen aside.
pub fn hold(conn: &Connection, label: &str, lines: &[CartLine], by: By) -> Result<(), DataError> {
    if lines.is_empty() {
        return Err(DataError::EmptySale);
    }
    clear_open(conn)?;
    write(conn, true, label, lines, by)?;
    let detail = format!("{label} lines={}", lines.len());
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "note.held",
        Some(detail.trim()),
    )
}

/// Oldest first.
pub fn held(conn: &Connection) -> Result<Vec<Held>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT d.id, d.label, d.at, u.name FROM draft d JOIN user u ON u.id = d.user_id
         WHERE d.held = 1 ORDER BY d.rowid",
    )?;
    let mut rows = stmt.query([])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let lines = lines(conn, &id)?;
        let mut total = 0;
        for line in &lines {
            total += line_subtotal(line.unit.price, line.qty)?.0;
        }
        found.push(Held {
            id,
            label: r.get(1)?,
            at: parse_time(&r.get::<_, String>(2)?)?,
            user: r.get(3)?,
            lines,
            total: Money(total),
        });
    }
    Ok(found)
}

pub fn held_count(conn: &Connection) -> Result<i64, DataError> {
    Ok(
        conn.query_row("SELECT count(*) FROM draft WHERE held = 1", [], |r| {
            r.get(0)
        })?,
    )
}

fn take(conn: &Connection, id: &str) -> Result<Vec<CartLine>, DataError> {
    let lines = lines(conn, id)?;
    if conn.execute("DELETE FROM draft WHERE id = ?1 AND held = 1", [id])? == 0 {
        return Err(DataError::Stale);
    }
    Ok(lines)
}

/// Puts a note set aside back on screen.
pub fn recall(conn: &Connection, id: &str, by: By) -> Result<Vec<CartLine>, DataError> {
    let lines = take(conn, id)?;
    save_open(conn, &lines, by)?;
    audit::append(conn, by.now, Some(by.user_id), "note.recalled", None)?;
    Ok(lines)
}

/// Throws away a note set aside.
pub fn discard(conn: &Connection, id: &str, by: By) -> Result<(), DataError> {
    let mut total = 0;
    let lines = take(conn, id)?;
    for line in &lines {
        total += line_subtotal(line.unit.price, line.qty)?.0;
    }
    let detail = format!("lines={} total={total}", lines.len());
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "note.discarded",
        Some(&detail),
    )
}
