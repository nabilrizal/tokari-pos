//! Corrections to a saved sale. The sale itself is never changed.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::Connection;
use tokari_domain::{DomainError, Money, Qty, base_qty, line_subtotal, share};
use uuid::Uuid;

use crate::sales::{next_number, parse_time, stamp};
use crate::stock::{self, By};
use crate::{DataError, audit, shifts};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnKind {
    /// The whole sale, as if it had not happened.
    Void,
    Return,
}

/// A line of a sale and how much of it has come back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Returnable {
    pub item_id: String,
    pub name: String,
    pub unit_name: String,
    pub unit_price: Money,
    pub sold: Qty,
    pub returned: Qty,
}

impl Returnable {
    pub fn left(&self) -> Qty {
        Qty(self.sold.0 - self.returned.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnHead {
    pub number: String,
    pub kind: ReturnKind,
    pub created_at: DateTime<Utc>,
    pub reason: String,
    pub total: Money,
}

pub struct NewReturn<'a> {
    pub terminal: &'a str,
    pub business_date: NaiveDate,
    pub by: By<'a>,
    pub sale_id: &'a str,
    pub reason: &'a str,
    pub goods: Goods<'a>,
}

pub enum Goods<'a> {
    /// Everything on the sale; the goods never left.
    All,
    /// Lines by item id. Goods not `restocked` are written off.
    Some {
        lines: &'a [(String, Qty)],
        restocked: bool,
    },
}

pub fn lines(conn: &Connection, sale_id: &str) -> Result<Vec<Returnable>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.name, i.unit_name, i.unit_price, i.qty_milli,
                (SELECT coalesce(sum(r.qty_milli), 0) FROM sale_return_item r
                 WHERE r.sale_item_id = i.id)
         FROM sale_item i WHERE i.sale_id = ?1 ORDER BY i.line_no",
    )?;
    let rows = stmt.query_map([sale_id], |r| {
        Ok(Returnable {
            item_id: r.get(0)?,
            name: r.get(1)?,
            unit_name: r.get(2)?,
            unit_price: Money(r.get(3)?),
            sold: Qty(r.get(4)?),
            returned: Qty(r.get(5)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Oldest first.
pub fn of_sale(conn: &Connection, sale_id: &str) -> Result<Vec<ReturnHead>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT number, kind = 'void', created_at, reason, total
         FROM sale_return WHERE sale_id = ?1 ORDER BY rowid",
    )?;
    let mut rows = stmt.query([sale_id])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(ReturnHead {
            number: r.get(0)?,
            kind: if r.get(1)? {
                ReturnKind::Void
            } else {
                ReturnKind::Return
            },
            created_at: parse_time(&r.get::<_, String>(2)?)?,
            reason: r.get(3)?,
            total: Money(r.get(4)?),
        });
    }
    Ok(found)
}

/// Writes the correction, its stock moves, and the audit entry. Fails with
/// [`DataError::Stale`] if the goods asked for have come back already.
pub fn save(conn: &Connection, new: &NewReturn) -> Result<ReturnHead, DataError> {
    let sold = lines(conn, new.sale_id)?;
    let (kind, chosen, restocked): (_, Vec<(&Returnable, Qty)>, _) = match new.goods {
        Goods::All => {
            if sold.iter().any(|l| l.returned.0 > 0) {
                return Err(DataError::Stale);
            }
            let all = sold.iter().map(|l| (l, l.sold)).collect();
            (ReturnKind::Void, all, true)
        }
        Goods::Some { lines, restocked } => {
            let mut chosen: Vec<(&Returnable, Qty)> = Vec::new();
            for (id, qty) in lines {
                let line = sold
                    .iter()
                    .find(|l| l.item_id == *id)
                    .ok_or(DataError::NotFound)?;
                let twice = chosen.iter().any(|(l, _)| l.item_id == *id);
                if qty.0 <= 0 || qty.0 > line.left().0 || twice {
                    return Err(DataError::Stale);
                }
                chosen.push((line, *qty));
            }
            (ReturnKind::Return, chosen, restocked)
        }
    };
    if chosen.is_empty() {
        return Err(DataError::EmptySale);
    }
    let mut total = Money(0);
    for (line, qty) in &chosen {
        let amount = line_subtotal(line.unit_price, *qty)?;
        total = Money(total.0.checked_add(amount.0).ok_or(DomainError::Overflow)?);
    }

    let id = Uuid::now_v7().to_string();
    let number = next_number(
        conn,
        "sale_return",
        &format!("{}-{}-R", new.terminal, new.business_date.format("%y%m%d")),
        3,
    )?;
    let (word, action) = match kind {
        ReturnKind::Void => ("void", "sale.voided"),
        ReturnKind::Return => ("return", "sale.returned"),
    };
    conn.execute(
        "INSERT INTO sale_return (id, number, sale_id, kind, business_date, created_at, user_id,
                                  reason, total, shift_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        (
            &id,
            &number,
            new.sale_id,
            word,
            new.business_date.format("%Y-%m-%d").to_string(),
            stamp(new.by.now),
            new.by.user_id,
            new.reason,
            total.0,
            shifts::open_id(conn)?,
        ),
    )?;
    for (line, qty) in &chosen {
        let (unit_id, factor, cost): (String, i64, Option<i64>) = conn.query_row(
            "SELECT product_unit_id, factor_milli, cost FROM sale_item WHERE id = ?1",
            [&line.item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let cost = cost.map(|c| share(Money(c), line.returned, *qty, line.sold));
        conn.execute(
            "INSERT INTO sale_return_item (id, return_id, sale_item_id, qty_milli, amount, cost,
                                           restocked)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (
                Uuid::now_v7().to_string(),
                &id,
                &line.item_id,
                qty.0,
                line_subtotal(line.unit_price, *qty)?.0,
                cost.map(|c| c.0),
                restocked,
            ),
        )?;
        if restocked {
            stock::put_back(
                conn,
                &unit_id,
                base_qty(*qty, factor)?,
                new.sale_id,
                word,
                new.by,
            )?;
        }
    }
    let sale_number: String = conn.query_row(
        "SELECT number FROM sale WHERE id = ?1",
        [new.sale_id],
        |r| r.get(0),
    )?;
    let detail = format!(
        "{number} nota={sale_number} total={} {}",
        total.0, new.reason
    );
    audit::append(
        conn,
        new.by.now,
        Some(new.by.user_id),
        action,
        Some(&detail),
    )?;
    Ok(ReturnHead {
        number,
        kind,
        created_at: new.by.now,
        reason: new.reason.into(),
        total,
    })
}
