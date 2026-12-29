//! What was owed on both sides before the shop began with Tokari.

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::Money;
use uuid::Uuid;

use crate::sales::{parse_date, stamp};
use crate::stock::By;
use crate::{DataError, audit};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Party {
    /// Owes the shop.
    Customer,
    /// Is owed by the shop.
    Supplier,
}

impl Party {
    /// The table of moves, the column naming the party, and its own table.
    fn tables(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Party::Customer => ("debt_move", "customer_id", "customer"),
            Party::Supplier => ("supplier_move", "supplier_id", "supplier"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub id: String,
    pub party: Party,
    pub name: String,
    pub amount: Money,
    pub due: NaiveDate,
}

/// Those that stand, in the order they were written down.
pub fn list(conn: &Connection, party: Party) -> Result<Vec<Opening>, DataError> {
    let (moves, column, table) = party.tables();
    let mut stmt = conn.prepare(&format!(
        "SELECT m.id, p.name, m.amount, m.due_date
         FROM {moves} m JOIN {table} p ON p.id = m.{column}
         WHERE m.kind = 'opening' AND m.undoes IS NULL
           AND NOT EXISTS (SELECT 1 FROM {moves} u WHERE u.undoes = m.id)
         ORDER BY m.rowid"
    ))?;
    let mut rows = stmt.query([])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(Opening {
            id: r.get(0)?,
            party,
            name: r.get(1)?,
            amount: Money(r.get(2)?),
            due: parse_date(&r.get::<_, String>(3)?)?,
        });
    }
    Ok(found)
}

pub struct NewOpening<'a> {
    pub party: Party,
    pub party_id: &'a str,
    pub amount: Money,
    pub date: NaiveDate,
    pub due: NaiveDate,
}

pub fn add(conn: &Connection, new: &NewOpening, by: By) -> Result<(), DataError> {
    let (moves, column, _) = new.party.tables();
    conn.execute(
        &format!(
            "INSERT INTO {moves} (id, {column}, at, business_date, user_id, kind, amount, due_date)
             VALUES (?1, ?2, ?3, ?4, ?5, 'opening', ?6, ?7)"
        ),
        (
            Uuid::now_v7().to_string(),
            new.party_id,
            stamp(by.now),
            new.date.to_string(),
            by.user_id,
            new.amount.0,
            new.due.to_string(),
        ),
    )?;
    let detail = format!("{} {}", new.party_id, new.amount.0);
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "opening.added",
        Some(&detail),
    )
}

/// Takes one back. Fails with [`DataError::Stale`] if that was done already or
/// part of it has been paid.
pub fn undo(
    conn: &Connection,
    party: Party,
    id: &str,
    date: NaiveDate,
    by: By,
) -> Result<(), DataError> {
    let (moves, column, _) = party.tables();
    let found: Option<(String, i64, i64)> = conn
        .query_row(
            &format!(
                "SELECT m.{column}, m.amount,
                        (SELECT sum(a.amount) FROM {moves} a WHERE a.{column} = m.{column})
                 FROM {moves} m WHERE m.id = ?1 AND m.kind = 'opening' AND m.undoes IS NULL
                   AND NOT EXISTS (SELECT 1 FROM {moves} u WHERE u.undoes = m.id)"
            ),
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((party_id, amount, _)) = found.filter(|(_, amount, debt)| debt >= amount) else {
        return Err(DataError::Stale);
    };
    conn.execute(
        &format!(
            "INSERT INTO {moves} (id, {column}, at, business_date, user_id, kind, amount, undoes)
             VALUES (?1, ?2, ?3, ?4, ?5, 'opening', ?6, ?7)"
        ),
        (
            Uuid::now_v7().to_string(),
            &party_id,
            stamp(by.now),
            date.to_string(),
            by.user_id,
            -amount,
            id,
        ),
    )?;
    let detail = format!("{party_id} {amount}");
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "opening.undone",
        Some(&detail),
    )
}
