//! Stock on hand and the moves that explain it. Every change writes both, in
//! the caller's transaction.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::{
    Effect, Money, Qty, UnitCost, corrected, line_cost, moving_average, oversold, sent_back,
};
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
    /// Goods on a supplier's invoice.
    Purchase,
    /// Goods of a cancelled invoice.
    SendBack,
    /// Broken, lost, used, or found.
    Adjust,
    /// Only the cost changed.
    Cost,
}

impl MoveKind {
    pub(crate) fn from_code(code: &str) -> MoveKind {
        match code {
            "sale" => MoveKind::Sale,
            "receive" => MoveKind::Receive,
            "void" => MoveKind::Void,
            "return" => MoveKind::Return,
            "purchase" => MoveKind::Purchase,
            "send_back" => MoveKind::SendBack,
            "adjust" => MoveKind::Adjust,
            "cost" => MoveKind::Cost,
            _ => MoveKind::Count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub at: DateTime<Utc>,
    pub kind: MoveKind,
    pub qty: Qty,
    pub balance: Qty,
    pub cost: Option<UnitCost>,
    pub user: String,
    pub reason: String,
    /// What went straight to profit; negative is a loss.
    pub adjust: Money,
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

#[derive(Default)]
struct Change<'a> {
    kind: &'a str,
    qty: Qty,
    cost: Option<UnitCost>,
    /// The average from now on.
    average: Option<UnitCost>,
    adjust: Money,
    reason: &'a str,
    sale_id: Option<&'a str>,
    purchase_id: Option<&'a str>,
}

/// Writes a move with the balance and average it leaves. Only goods that move
/// start the counting.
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
    conn.prepare_cached(
        "INSERT INTO stock_move (id, product_id, at, user_id, kind, qty_milli, balance_milli,
                                 cost_e4, average_e4, adjust, reason, sale_id, purchase_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
    )?
    .execute((
        Uuid::now_v7().to_string(),
        product_id,
        by.now.to_rfc3339_opts(SecondsFormat::Millis, true),
        by.user_id,
        change.kind,
        change.qty.0,
        balance,
        change.cost.map(|c| c.0),
        change.average.map(|c| c.0),
        change.adjust.0,
        change.reason,
        change.sale_id,
        change.purchase_id,
    ))?;
    conn.prepare_cached(
        "UPDATE product SET track_stock = ?3, stock_milli = ?2, avg_cost_e4 = ?4 WHERE id = ?1",
    )?
    .execute((
        product_id,
        balance,
        before.tracked || change.kind != "cost",
        change.average.map(|c| c.0),
    ))?;
    Ok(Qty(balance))
}

/// Sets what a product costs from now on. What is on hand is worth more or less
/// at once, and that is profit or loss.
pub fn set_cost(
    conn: &Connection,
    product_id: &str,
    cost: UnitCost,
    reason: &str,
    by: By,
) -> Result<(), DataError> {
    let before = level(conn, product_id)?;
    let adjust = match before.average {
        Some(old) if before.stock.0 > 0 => {
            line_cost(cost, before.stock)?.0 - line_cost(old, before.stock)?.0
        }
        _ => 0,
    };
    let change = Change {
        kind: "cost",
        cost: Some(cost),
        average: Some(cost),
        adjust: Money(adjust),
        reason,
        ..Default::default()
    };
    record(conn, product_id, before, change, by)?;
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
    arrive(conn, product_id, qty, cost, None, by)
}

/// Goods of the invoice `purchase_id`, or of none.
pub(crate) fn arrive(
    conn: &Connection,
    product_id: &str,
    qty: Qty,
    cost: Option<UnitCost>,
    purchase_id: Option<&str>,
    by: By,
) -> Result<Qty, DataError> {
    let before = level(conn, product_id)?;
    let (average, adjust) = match cost {
        None => (before.average, Money(0)),
        Some(cost) => (
            Some(moving_average(before.stock, before.average, qty, cost)?),
            oversold(before.stock, before.average, qty, cost)?,
        ),
    };
    let change = Change {
        kind: match purchase_id {
            Some(_) => "purchase",
            None => "receive",
        },
        qty,
        cost,
        average,
        adjust,
        purchase_id,
        ..Default::default()
    };
    record(conn, product_id, before, change, by)
}

/// `bought` pieces of an invoice cost `more` than was recorded.
pub(crate) fn correct_purchase(
    conn: &Connection,
    product_id: &str,
    bought: Qty,
    more: Money,
    purchase_id: &str,
    by: By,
) -> Result<(), DataError> {
    let before = level(conn, product_id)?;
    let average = before.average.unwrap_or(UnitCost(0));
    let effect = corrected(before.stock, average, bought, more)?;
    let change = Change {
        kind: "cost",
        cost: Some(effect.average),
        average: Some(effect.average),
        adjust: effect.adjust,
        reason: "Koreksi harga beli",
        purchase_id: Some(purchase_id),
        ..Default::default()
    };
    record(conn, product_id, before, change, by)?;
    Ok(())
}

/// Takes the goods of a cancelled invoice out for what they `cost`. Fails with
/// [`DataError::Stale`] when they are no longer all there.
pub(crate) fn send_back(
    conn: &Connection,
    product_id: &str,
    qty: Qty,
    cost: Money,
    purchase_id: &str,
    by: By,
) -> Result<(), DataError> {
    let before = level(conn, product_id)?;
    if before.stock < qty {
        return Err(DataError::Stale);
    }
    let average = before.average.unwrap_or(UnitCost(0));
    let Effect { average, adjust } = sent_back(before.stock, average, qty, cost)?;
    let change = Change {
        kind: "send_back",
        qty: Qty(-qty.0),
        cost: Some(UnitCost::of(cost, qty)?),
        average: Some(average),
        adjust,
        purchase_id: Some(purchase_id),
        ..Default::default()
    };
    record(conn, product_id, before, change, by)?;
    Ok(())
}

/// Changes the balance by `qty` for something other than buying and selling. Its
/// worth is a loss, or a gain if there is more.
pub fn adjust(
    conn: &Connection,
    product_id: &str,
    qty: Qty,
    reason: &str,
    by: By,
) -> Result<Qty, DataError> {
    shift_by(conn, product_id, qty, "adjust", reason, by)
}

/// The balance is off by `qty`, as was found by counting.
pub(crate) fn counted_off(
    conn: &Connection,
    product_id: &str,
    qty: Qty,
    reason: &str,
    by: By,
) -> Result<Qty, DataError> {
    shift_by(conn, product_id, qty, "count", reason, by)
}

fn shift_by(
    conn: &Connection,
    product_id: &str,
    qty: Qty,
    kind: &str,
    reason: &str,
    by: By,
) -> Result<Qty, DataError> {
    let before = level(conn, product_id)?;
    // The first count of a product finds what was never written down.
    let worth = match before.average.filter(|_| before.tracked) {
        Some(cost) => line_cost(cost, qty)?,
        None => Money(0),
    };
    let change = Change {
        kind,
        qty,
        average: before.average,
        adjust: worth,
        reason,
        ..Default::default()
    };
    record(conn, product_id, before, change, by)
}

/// Replaces the balance with what was counted on the shelf.
pub fn count(conn: &Connection, product_id: &str, actual: Qty, by: By) -> Result<Qty, DataError> {
    let before = level(conn, product_id)?;
    let off = Qty(actual.0 - before.stock.0);
    counted_off(conn, product_id, off, "", by)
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
            average: before.average,
            sale_id: Some(sale_id),
            ..Default::default()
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
    sale_id: Option<&str>,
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
            average: before.average,
            sale_id,
            ..Default::default()
        };
        record(conn, &product_id, before, change, by)?;
    }
    Ok(())
}

/// Newest first.
pub fn history(conn: &Connection, product_id: &str, limit: usize) -> Result<Vec<Move>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT m.at, m.kind, m.qty_milli, m.balance_milli, m.cost_e4, u.name, m.reason, m.adjust
         FROM stock_move m JOIN user u ON u.id = m.user_id
         WHERE m.product_id = ?1 ORDER BY m.at DESC, m.rowid DESC LIMIT ?2",
    )?;
    let mut rows = stmt.query((product_id, limit as i64))?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(Move {
            at: DateTime::parse_from_rfc3339(&r.get::<_, String>(0)?)
                .map_err(|_| DataError::Corrupt)?
                .to_utc(),
            kind: MoveKind::from_code(&r.get::<_, String>(1)?),
            qty: Qty(r.get(2)?),
            balance: Qty(r.get(3)?),
            cost: r.get::<_, Option<i64>>(4)?.map(UnitCost),
            user: r.get(5)?,
            reason: r.get(6)?,
            adjust: Money(r.get(7)?),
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
