//! Append-only log whose rows are chained by hash, so edits can be detected.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::DataError;

pub fn append(
    conn: &Connection,
    at: DateTime<Utc>,
    user_id: Option<&str>,
    action: &str,
    detail: Option<&str>,
) -> Result<(), DataError> {
    let prev: Option<String> = conn
        .query_row(
            "SELECT hash FROM audit_log ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let at = at.to_rfc3339_opts(SecondsFormat::Millis, true);
    let hash = chain_hash(prev.as_deref(), &at, user_id, action, detail);
    conn.execute(
        "INSERT INTO audit_log (at, user_id, action, detail, prev_hash, hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (at, user_id, action, detail, prev, hash),
    )?;
    Ok(())
}

/// `Err` holds the sequence number of the first row that breaks the chain.
/// Removing rows from the very end cannot be detected this way.
pub fn verify(conn: &Connection) -> Result<(), i64> {
    let broken = |_| 0;
    let mut stmt = conn
        .prepare(
            "SELECT seq, at, user_id, action, detail, prev_hash, hash
             FROM audit_log ORDER BY seq",
        )
        .map_err(broken)?;
    let mut rows = stmt.query([]).map_err(broken)?;
    let mut expected_prev: Option<String> = None;
    while let Some(row) = rows.next().map_err(broken)? {
        let seq: i64 = row.get(0).map_err(broken)?;
        let bad = |_| seq;
        let at: String = row.get(1).map_err(bad)?;
        let user_id: Option<String> = row.get(2).map_err(bad)?;
        let action: String = row.get(3).map_err(bad)?;
        let detail: Option<String> = row.get(4).map_err(bad)?;
        let prev: Option<String> = row.get(5).map_err(bad)?;
        let hash: String = row.get(6).map_err(bad)?;
        let computed = chain_hash(
            prev.as_deref(),
            &at,
            user_id.as_deref(),
            &action,
            detail.as_deref(),
        );
        if prev != expected_prev || hash != computed {
            return Err(seq);
        }
        expected_prev = Some(hash);
    }
    Ok(())
}

fn chain_hash(
    prev: Option<&str>,
    at: &str,
    user_id: Option<&str>,
    action: &str,
    detail: Option<&str>,
) -> String {
    let mut h = Sha256::new();
    // Length prefixes keep text from moving between neighbouring fields.
    for field in [prev, Some(at), user_id, Some(action), detail] {
        match field {
            Some(text) => {
                h.update((text.len() as u64).to_le_bytes());
                h.update(text.as_bytes());
            }
            None => h.update(u64::MAX.to_le_bytes()),
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// `(action, detail)` pairs, oldest first.
pub fn entries(conn: &Connection) -> Result<Vec<(String, Option<String>)>, DataError> {
    let mut stmt = conn.prepare("SELECT action, detail FROM audit_log ORDER BY seq")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}
