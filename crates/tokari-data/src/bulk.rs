//! Changes to many products at once, kept so they can be taken back.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::Money;
use uuid::Uuid;

use crate::products::{self, Label};
use crate::sales::{parse_time, stamp};
use crate::stock::By;
use crate::{DataError, prices};

/// What was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Of a unit.
    Price,
    /// Of a product.
    Label(Label),
}

impl Field {
    const ALL: [Field; 4] = [
        Field::Price,
        Field::Label(Label::Category),
        Field::Label(Label::Brand),
        Field::Label(Label::Shelf),
    ];

    fn code(self) -> &'static str {
        match self {
            Field::Price => "price",
            Field::Label(label) => label.column(),
        }
    }
}

/// One value before and after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swap {
    /// A unit when the field is the price, or else a product.
    pub target_id: String,
    /// A price in whole rupiah, or a text.
    pub old: String,
    pub new: String,
}

/// Puts `new` where `old` still is. `false` if something else is there by now.
fn swap(
    conn: &Connection,
    field: Field,
    target_id: &str,
    old: &str,
    new: &str,
    by: By,
) -> Result<bool, DataError> {
    match field {
        Field::Label(label) => products::set_label(conn, target_id, label, old, new),
        Field::Price => {
            let money = |text: &str| text.parse().map(Money).map_err(|_| DataError::Corrupt);
            prices::change(conn, target_id, money(old)?, money(new)?, by)
        }
    }
}

/// Makes the changes and remembers them. Returns how many could be made; the
/// others were changed by someone else in the meantime.
pub fn apply(
    conn: &Connection,
    title: &str,
    field: Field,
    swaps: &[Swap],
    by: By,
) -> Result<usize, DataError> {
    let id = Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO bulk_change (id, at, user_id, title, field) VALUES (?1, ?2, ?3, ?4, ?5)",
        (&id, stamp(by.now), by.user_id, title, field.code()),
    )?;
    let mut keep = conn.prepare(
        "INSERT INTO bulk_item (bulk_change_id, target_id, old, new) VALUES (?1, ?2, ?3, ?4)",
    )?;
    let mut done = 0;
    for item in swaps {
        if swap(conn, field, &item.target_id, &item.old, &item.new, by)? {
            keep.execute((&id, &item.target_id, &item.old, &item.new))?;
            done += 1;
        }
    }
    Ok(done)
}

/// How a change was taken back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Undone {
    pub back: usize,
    /// Changed again since, and so left alone.
    pub left: usize,
}

/// Puts back every old value that is still as the change left it.
pub fn undo(conn: &Connection, id: &str, by: By) -> Result<Undone, DataError> {
    let (field, undone): (String, bool) = conn
        .query_row(
            "SELECT field, undone_at IS NOT NULL FROM bulk_change WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(DataError::NotFound)?;
    if undone {
        return Err(DataError::Stale);
    }
    let field = Field::ALL
        .into_iter()
        .find(|f| f.code() == field)
        .ok_or(DataError::Corrupt)?;
    let mut stmt =
        conn.prepare("SELECT target_id, old, new FROM bulk_item WHERE bulk_change_id = ?1")?;
    let items: Vec<Swap> = stmt
        .query_map([id], |r| {
            Ok(Swap {
                target_id: r.get(0)?,
                old: r.get(1)?,
                new: r.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut result = Undone::default();
    for item in items {
        match swap(conn, field, &item.target_id, &item.new, &item.old, by)? {
            true => result.back += 1,
            false => result.left += 1,
        }
    }
    conn.execute(
        "UPDATE bulk_change SET undone_at = ?2, undone_by = ?3 WHERE id = ?1",
        (id, stamp(by.now), by.user_id),
    )?;
    Ok(result)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkRow {
    pub id: String,
    pub at: DateTime<Utc>,
    pub user: String,
    pub title: String,
    pub items: usize,
    pub undone: bool,
}

/// The newest first.
pub fn list(conn: &Connection, limit: usize) -> Result<Vec<BulkRow>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.at, u.name, b.title,
                (SELECT count(*) FROM bulk_item WHERE bulk_change_id = b.id),
                b.undone_at IS NOT NULL
         FROM bulk_change b JOIN user u ON u.id = b.user_id
         ORDER BY b.rowid DESC LIMIT ?1",
    )?;
    let mut rows = stmt.query([limit as i64])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(BulkRow {
            id: r.get(0)?,
            at: parse_time(&r.get::<_, String>(1)?)?,
            user: r.get(2)?,
            title: r.get(3)?,
            items: r.get::<_, i64>(4)? as usize,
            undone: r.get(5)?,
        });
    }
    Ok(found)
}
