use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, Row};

use crate::DataError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRow {
    pub id: String,
    pub name: String,
    pub role: String,
    pub pin_hash: String,
    pub recovery_hash: Option<String>,
    pub failed_count: u32,
    pub locked_until: Option<DateTime<Utc>>,
}

const COLUMNS: &str = "id, name, role, pin_hash, recovery_hash, failed_count, locked_until";

fn from_row(row: &Row) -> rusqlite::Result<UserRow> {
    let locked: Option<String> = row.get(6)?;
    let locked_until = match locked {
        Some(text) => Some(
            DateTime::parse_from_rfc3339(&text)
                .map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        6,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?
                .with_timezone(&Utc),
        ),
        None => None,
    };
    Ok(UserRow {
        id: row.get(0)?,
        name: row.get(1)?,
        role: row.get(2)?,
        pin_hash: row.get(3)?,
        recovery_hash: row.get(4)?,
        failed_count: row.get(5)?,
        locked_until,
    })
}

fn stamp(at: Option<DateTime<Utc>>) -> Option<String> {
    at.map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub fn insert(conn: &Connection, user: &UserRow) -> Result<(), DataError> {
    conn.execute(
        &format!("INSERT INTO user ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"),
        (
            &user.id,
            &user.name,
            &user.role,
            &user.pin_hash,
            &user.recovery_hash,
            user.failed_count,
            stamp(user.locked_until),
        ),
    )?;
    Ok(())
}

pub fn get(conn: &Connection, id: &str) -> Result<UserRow, DataError> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM user WHERE id = ?1 AND active = 1"),
        [id],
        from_row,
    )
    .map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => DataError::NotFound,
        other => other.into(),
    })
}

pub fn list_active(conn: &Connection) -> Result<Vec<UserRow>, DataError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM user WHERE active = 1 ORDER BY name"
    ))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Everyone, those switched off last.
pub fn all(conn: &Connection) -> Result<Vec<(UserRow, bool)>, DataError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS}, active FROM user ORDER BY active DESC, name"
    ))?;
    let rows = stmt.query_map([], |r| Ok((from_row(r)?, r.get(7)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn update(conn: &Connection, id: &str, name: &str, role: &str) -> Result<(), DataError> {
    let changed = conn.execute(
        "UPDATE user SET name = ?2, role = ?3 WHERE id = ?1",
        (id, name, role),
    )?;
    if changed == 0 {
        return Err(DataError::NotFound);
    }
    Ok(())
}

pub fn set_active(conn: &Connection, id: &str, active: bool) -> Result<(), DataError> {
    conn.execute(
        "UPDATE user SET active = ?2, failed_count = 0, locked_until = NULL WHERE id = ?1",
        (id, active),
    )?;
    Ok(())
}

pub fn set_failures(
    conn: &Connection,
    id: &str,
    count: u32,
    locked_until: Option<DateTime<Utc>>,
) -> Result<(), DataError> {
    conn.execute(
        "UPDATE user SET failed_count = ?2, locked_until = ?3 WHERE id = ?1",
        (id, count, stamp(locked_until)),
    )?;
    Ok(())
}

pub fn set_pin(conn: &Connection, id: &str, pin_hash: &str) -> Result<(), DataError> {
    conn.execute(
        "UPDATE user SET pin_hash = ?2 WHERE id = ?1",
        [id, pin_hash],
    )?;
    Ok(())
}
