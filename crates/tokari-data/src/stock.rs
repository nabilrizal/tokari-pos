//! Stock on hand and the moves that explain it. Every change writes both, in
//! the caller's transaction.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::{Money, Qty, UnitCost, line_cost, moving_average};
use uuid::Uuid;

use crate::DataError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    Sale,
    Receive,
    Count,
    /// Goods of a cancelled sale.
    Void,
    /// Goods brought back.
    Return,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub at: DateTime<Utc>,
    pub kind: MoveKind,
    pub qty: Qty,
    pub balance: Qty,
    pub cost: Option<UnitCost>,
    pub user: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    /// Counting began with the first receipt or count.
    pub tracked: bool,
    pub stock: Qty,
    pub average: Option<UnitCost>,
}

/// Who did it and when.
#[derive(Clone, Copy)]
pub struct By<'a> {
    pub user_id: &'a str,
    pub now: DateTime<Utc>,
}

pub fn level(conn: &Connection, product_id: &str) -> Result<Level, DataError> {
    conn.query_row(
        "SELECT track_stock, stock_milli, avg_cost_e4 FROM product WHERE id = ?1",
        [product_id],
        |r| {
            Ok(Level {
                tracked: r.get(0)?,
                stock: Qty(r.get(1)?),
                average: r.get::<_, Option<i64>>(2)?.map(UnitCost),
            })
        },
    )
    .optional()?
    .ok_or(DataError::NotFound)
}

struct Change<'a> {
    kind: &'a str,
    qty: Qty,
    cost: Option<UnitCost>,
    sale_id: Option<&'a str>,
}

fn record(
    conn: &Connection,
    product_id: &str,
    before: Level,
    change: Change,
    by: By,
) -> Result<Qty, DataError> {
    let balance = before
        .stock
        .0
        .checked_add(change.qty.0)
        .ok_or(tokari_domain::DomainError::Overflow)?;
    conn.execute(
        "INSERT INTO stock_move (id, product_id, at, user_id, kind, qty_milli, balance_milli,
                                 cost_e4, sale_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            Uuid::now_v7().to_string(),
            product_id,
            by.now.to_rfc3339_opts(SecondsFormat::Millis, true),
            by.user_id,
            change.kind,
            change.qty.0,
            balance,
            change.cost.map(|c| c.0),
            change.sale_id,
        ),
    )?;
    conn.execute(
        "UPDATE product SET track_stock = 1, stock_milli = ?2 WHERE id = ?1",
        (product_id, balance),
    )?;
    Ok(Qty(balance))
}

/// Sets the cost without touching the stock.
pub fn set_cost(conn: &Connection, product_id: &str, cost: UnitCost) -> Result<(), DataError> {
    conn.execute(
        "UPDATE product SET avg_cost_e4 = ?2 WHERE id = ?1",
        (product_id, cost.0),
    )?;
    Ok(())
}

/// Adds goods that came in. Without a cost the average stays as it is.
pub fn receive(
    conn: &Connection,
    product_id: &str,
    qty: Qty,
    cost: Option<UnitCost>,
    by: By,
) -> Result<Qty, DataError> {
    let before = level(conn, product_id)?;
    if let Some(cost) = cost {
        let average = moving_average(before.stock, before.average, qty, cost)?;
        set_cost(conn, product_id, average)?;
    }
    let change = Change {
        kind: "receive",
        qty,
        cost,
        sale_id: None,
    };
    record(conn, product_id, before, change, by)
}

/// Replaces the balance with what was counted on the shelf.
pub fn count(conn: &Connection, product_id: &str, actual: Qty, by: By) -> Result<Qty, DataError> {
    let before = level(conn, product_id)?;
    let change = Change {
        kind: "count",
        qty: Qty(actual.0 - before.stock.0),
        cost: None,
        sale_id: None,
    };
    record(conn, product_id, before, change, by)
}

/// Takes sold goods out, below zero if need be, and returns what they cost.
pub(crate) fn sell(
    conn: &Connection,
    unit_id: &str,
    base: Qty,
    sale_id: &str,
    by: By,
) -> Result<Option<Money>, DataError> {
    let product_id: String = conn.query_row(
        "SELECT product_id FROM product_unit WHERE id = ?1",
        [unit_id],
        |r| r.get(0),
    )?;
    let before = level(conn, &product_id)?;
    if before.tracked {
        let change = Change {
            kind: "sale",
            qty: Qty(-base.0),
            cost: None,
            sale_id: Some(sale_id),
        };
        record(conn, &product_id, before, change, by)?;
    }
    Ok(match before.average {
        Some(cost) => Some(line_cost(cost, base)?),
        None => None,
    })
}

/// Puts back goods from a sale. The average cost stays as it is.
pub(crate) fn put_back(
    conn: &Connection,
    unit_id: &str,
    base: Qty,
    sale_id: &str,
    kind: &str,
    by: By,
) -> Result<(), DataError> {
    let Some((product_id, before)) = on_hand(conn, unit_id)? else {
        return Err(DataError::NotFound);
    };
    if before.tracked {
        let change = Change {
            kind,
            qty: base,
            cost: None,
            sale_id: Some(sale_id),
        };
        record(conn, &product_id, before, change, by)?;
    }
    Ok(())
}

/// Newest first.
pub fn history(conn: &Connection, product_id: &str, limit: usize) -> Result<Vec<Move>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT m.at, m.kind, m.qty_milli, m.balance_milli, m.cost_e4, u.name
         FROM stock_move m JOIN user u ON u.id = m.user_id
         WHERE m.product_id = ?1 ORDER BY m.rowid DESC LIMIT ?2",
    )?;
    let mut rows = stmt.query((product_id, limit as i64))?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(Move {
            at: DateTime::parse_from_rfc3339(&r.get::<_, String>(0)?)
                .map_err(|_| DataError::Corrupt)?
                .to_utc(),
            kind: match r.get::<_, String>(1)?.as_str() {
                "sale" => MoveKind::Sale,
                "receive" => MoveKind::Receive,
                "void" => MoveKind::Void,
                "return" => MoveKind::Return,
                _ => MoveKind::Count,
            },
            qty: Qty(r.get(2)?),
            balance: Qty(r.get(3)?),
            cost: r.get::<_, Option<i64>>(4)?.map(UnitCost),
            user: r.get(5)?,
        });
    }
    Ok(found)
}

/// For each unit, its product with whether and how much is on hand.
pub fn on_hand(conn: &Connection, unit_id: &str) -> Result<Option<(String, Level)>, DataError> {
    let product: Option<String> = conn
        .query_row(
            "SELECT product_id FROM product_unit WHERE id = ?1",
            [unit_id],
            |r| r.get(0),
        )
        .optional()?;
    product
        .map(|id| level(conn, &id).map(|l| (id, l)))
        .transpose()
}
