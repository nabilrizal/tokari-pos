//! Counting the shelves while the shop stays open.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::{Money, Qty, UnitCost, line_cost};
use uuid::Uuid;

use crate::sales::{parse_time, stamp};
use crate::stock::{self, By};
use crate::{DataError, audit};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stocktake {
    pub id: String,
    /// Empty for the whole shop.
    pub shelf: String,
    pub opened_at: DateTime<Utc>,
    pub opened_by: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    pub product_id: String,
    pub name: String,
    pub unit_name: String,
    /// `None` while it still has to be counted.
    pub counted: Option<Qty>,
    /// The stock on record when it was counted, or now.
    pub recorded: Qty,
    pub average: Option<UnitCost>,
}

impl Counted {
    pub fn off(&self) -> Qty {
        Qty(self.counted.map_or(0, |n| n.0 - self.recorded.0))
    }

    pub fn worth(&self) -> Result<Money, DataError> {
        Ok(match self.average {
            Some(cost) => line_cost(cost, self.off())?,
            None => Money(0),
        })
    }
}

pub fn current(conn: &Connection) -> Result<Option<Stocktake>, DataError> {
    let found = conn
        .query_row(
            "SELECT t.id, t.shelf, t.opened_at, u.name FROM stocktake t
             JOIN user u ON u.id = t.opened_by WHERE t.is_open = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((id, shelf, at, opened_by)) = found else {
        return Ok(None);
    };
    Ok(Some(Stocktake {
        id,
        shelf,
        opened_at: parse_time(&at)?,
        opened_by,
    }))
}

/// Fails with [`DataError::Stale`] if one is already going on.
pub fn start(conn: &Connection, shelf: &str, by: By) -> Result<(), DataError> {
    if current(conn)?.is_some() {
        return Err(DataError::Stale);
    }
    conn.execute(
        "INSERT INTO stocktake (id, is_open, shelf, opened_at, opened_by)
         VALUES (?1, 1, ?2, ?3, ?4)",
        (Uuid::now_v7().to_string(), shelf, stamp(by.now), by.user_id),
    )?;
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "stocktake.started",
        Some(shelf),
    )
}

/// Notes how much there is, or how much more on another shelf when `add`. The
/// stock on record is taken now.
pub fn put(
    conn: &Connection,
    product_id: &str,
    counted: Qty,
    add: bool,
    by: By,
) -> Result<(), DataError> {
    let take = current(conn)?.ok_or(DataError::Stale)?;
    let now = stock::level(conn, product_id)?.stock;
    let earlier: Option<(i64, i64)> = conn
        .query_row(
            "SELECT counted_milli, recorded_milli FROM stocktake_item
             WHERE stocktake_id = ?1 AND product_id = ?2",
            [&take.id, product_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    // What was sold since the first shelf is no longer on it.
    let before = match earlier.filter(|_| add) {
        Some((counted, recorded)) => counted + now.0 - recorded,
        None => 0,
    };
    conn.execute(
        "INSERT OR REPLACE INTO stocktake_item (stocktake_id, product_id, counted_milli,
                                                recorded_milli, at, user_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            &take.id,
            product_id,
            before + counted.0,
            now.0,
            stamp(by.now),
            by.user_id,
        ),
    )?;
    Ok(())
}

/// Forgets the count of a product.
pub fn remove(conn: &Connection, product_id: &str) -> Result<(), DataError> {
    let take = current(conn)?.ok_or(DataError::Stale)?;
    conn.execute(
        "DELETE FROM stocktake_item WHERE stocktake_id = ?1 AND product_id = ?2",
        [&take.id, product_id],
    )?;
    Ok(())
}

/// Counted products, the latest first, then those of the shelf that still have to
/// be. A product counted elsewhere is listed too.
pub fn sheet(conn: &Connection, take: &Stocktake) -> Result<Vec<Counted>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.name, u.name, i.counted_milli, coalesce(i.recorded_milli, p.stock_milli),
                p.avg_cost_e4
         FROM product p JOIN product_unit u ON u.product_id = p.id AND u.is_base = 1
         LEFT JOIN stocktake_item i ON i.product_id = p.id AND i.stocktake_id = ?1
         WHERE i.product_id IS NOT NULL
            OR (p.archived = 0 AND p.track_stock = 1
                AND (?2 = '' OR p.shelf = ?2 COLLATE NOCASE))
         ORDER BY i.at IS NULL, i.at DESC, p.name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([&take.id, &take.shelf], |r| {
        Ok(Counted {
            product_id: r.get(0)?,
            name: r.get(1)?,
            unit_name: r.get(2)?,
            counted: r.get::<_, Option<i64>>(3)?.map(Qty),
            recorded: Qty(r.get(4)?),
            average: r.get::<_, Option<i64>>(5)?.map(UnitCost),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Ends it, applying what was off, not what was counted, so that what was sold
/// since stays sold. `empty_rest` takes what was not counted to be gone.
pub fn finish(conn: &Connection, empty_rest: bool, by: By) -> Result<(), DataError> {
    let take = current(conn)?.ok_or(DataError::Stale)?;
    let mut changed = 0;
    for row in sheet(conn, &take)? {
        let off = match row.counted {
            Some(_) => row.off(),
            None if empty_rest => Qty(-row.recorded.0),
            None => continue,
        };
        let tracked = stock::level(conn, &row.product_id)?.tracked;
        if off.0 != 0 || !tracked {
            stock::counted_off(conn, &row.product_id, off, "Opname", by)?;
            changed += 1;
        }
    }
    close(conn, &take, false, by)?;
    let detail = format!("{} berubah={changed} kosongkan={empty_rest}", take.shelf);
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "stocktake.finished",
        Some(detail.trim_start()),
    )
}

/// Ends it without changing any stock.
pub fn cancel(conn: &Connection, by: By) -> Result<(), DataError> {
    let take = current(conn)?.ok_or(DataError::Stale)?;
    close(conn, &take, true, by)?;
    audit::append(conn, by.now, Some(by.user_id), "stocktake.cancelled", None)
}

fn close(conn: &Connection, take: &Stocktake, cancelled: bool, by: By) -> Result<(), DataError> {
    conn.execute(
        "UPDATE stocktake SET is_open = NULL, closed_at = ?2, closed_by = ?3, cancelled = ?4
         WHERE id = ?1",
        (&take.id, stamp(by.now), by.user_id, cancelled),
    )?;
    Ok(())
}
