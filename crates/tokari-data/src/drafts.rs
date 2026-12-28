//! Notes that are not paid yet: the one on screen, kept so that a power cut
//! does not lose it, and those set aside for later.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::{
    Buyer, Cart, CartLine, Discount, DiscountLeave, Money, PriceReason, Qty, SellableUnit, price,
};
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
    pub cart: Cart,
    /// Before tax that comes on top.
    pub total: Money,
}

fn write(conn: &Connection, held: bool, label: &str, cart: &Cart, by: By) -> Result<(), DataError> {
    let id = Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO draft (id, held, label, at, user_id, discount, customer_id, leave_by,
                            leave_up_to)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            &id,
            held,
            label,
            stamp(by.now),
            by.user_id,
            cart.discount.text(),
            cart.buyer.as_ref().map(|b| &b.id),
            cart.leave.as_ref().map(|l| &l.by),
            cart.leave.as_ref().map_or(0, |l| l.up_to),
        ),
    )?;
    let mut stmt = conn.prepare_cached(
        "INSERT INTO draft_line (draft_id, line_no, product_unit_id, name, unit_name,
                                 factor_milli, qty_milli, unit_price, list_price,
                                 price_reason, discount)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?;
    for (line_no, line) in cart.lines().iter().enumerate() {
        stmt.execute((
            &id,
            line_no as i64 + 1,
            &line.unit.unit_id,
            &line.unit.name,
            &line.unit.unit_name,
            line.unit.factor_milli,
            line.qty.0,
            line.unit.price.0,
            line.list_price.0,
            line.reason.code(),
            line.discount.text(),
        ))?;
    }
    Ok(())
}

fn read(conn: &Connection, id: &str) -> Result<Cart, DataError> {
    let mut stmt = conn.prepare_cached(
        "SELECT l.product_unit_id, l.name, l.unit_name, l.factor_milli, l.qty_milli, l.unit_price,
                coalesce(l.list_price, l.unit_price), l.price_reason, l.discount,
                p.weighed, p.open_price, p.tax_free
         FROM draft_line l
         JOIN product_unit u ON u.id = l.product_unit_id
         JOIN product p ON p.id = u.product_id
         WHERE l.draft_id = ?1 ORDER BY l.line_no",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(CartLine {
            unit: SellableUnit {
                unit_id: r.get(0)?,
                name: r.get(1)?,
                unit_name: r.get(2)?,
                factor_milli: r.get(3)?,
                price: Money(r.get(5)?),
                weighed: r.get(9)?,
                open_price: r.get(10)?,
                tax_free: r.get(11)?,
            },
            qty: Qty(r.get(4)?),
            list_price: Money(r.get(6)?),
            reason: PriceReason::from_code(&r.get::<_, String>(7)?).unwrap_or_default(),
            discount: Discount::parse(&r.get::<_, String>(8)?).unwrap_or_default(),
        })
    })?;
    let mut cart = Cart::from_lines(rows.collect::<Result<_, _>>()?);
    conn.query_row(
        "SELECT d.discount, d.leave_by, d.leave_up_to, c.id, c.name
         FROM draft d LEFT JOIN customer c ON c.id = d.customer_id AND c.archived = 0
         WHERE d.id = ?1",
        [id],
        |r| {
            cart.discount = Discount::parse(&r.get::<_, String>(0)?).unwrap_or_default();
            cart.leave = match r.get(1)? {
                Some(by) => Some(DiscountLeave {
                    by,
                    up_to: r.get(2)?,
                }),
                None => None,
            };
            cart.buyer = match r.get(3)? {
                Some(id) => Some(Buyer {
                    id,
                    name: r.get(4)?,
                }),
                None => None,
            };
            Ok(())
        },
    )
    .optional()?;
    Ok(cart)
}

fn total(cart: &Cart) -> Result<Money, DataError> {
    Ok(price(cart.lines(), cart.discount, None)?.total)
}

/// Forgets the note on screen. Part of saving a sale, so that a note is never
/// both sold and still open.
pub fn clear_open(conn: &Connection) -> Result<(), DataError> {
    conn.execute("DELETE FROM draft WHERE held = 0", [])?;
    Ok(())
}

/// Keeps the note on screen as it is now.
pub fn save_open(conn: &Connection, cart: &Cart, by: By) -> Result<(), DataError> {
    clear_open(conn)?;
    if cart.lines().is_empty() {
        return Ok(());
    }
    write(conn, false, "", cart, by)
}

pub fn open(conn: &Connection) -> Result<Cart, DataError> {
    let id: Option<String> = conn
        .query_row("SELECT id FROM draft WHERE held = 0", [], |r| r.get(0))
        .optional()?;
    id.map_or(Ok(Cart::default()), |id| read(conn, &id))
}

/// Sets the note on screen aside.
pub fn hold(conn: &Connection, label: &str, cart: &Cart, by: By) -> Result<(), DataError> {
    if cart.lines().is_empty() {
        return Err(DataError::EmptySale);
    }
    clear_open(conn)?;
    write(conn, true, label, cart, by)?;
    let detail = format!("{label} lines={}", cart.lines().len());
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
        let cart = read(conn, &id)?;
        found.push(Held {
            id,
            label: r.get(1)?,
            at: parse_time(&r.get::<_, String>(2)?)?,
            user: r.get(3)?,
            total: total(&cart)?,
            cart,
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

fn take(conn: &Connection, id: &str) -> Result<Cart, DataError> {
    let cart = read(conn, id)?;
    if conn.execute("DELETE FROM draft WHERE id = ?1 AND held = 1", [id])? == 0 {
        return Err(DataError::Stale);
    }
    Ok(cart)
}

/// Puts a note set aside back on screen.
pub fn recall(conn: &Connection, id: &str, by: By) -> Result<Cart, DataError> {
    let cart = take(conn, id)?;
    save_open(conn, &cart, by)?;
    audit::append(conn, by.now, Some(by.user_id), "note.recalled", None)?;
    Ok(cart)
}

/// Throws away a note set aside.
pub fn discard(conn: &Connection, id: &str, by: By) -> Result<(), DataError> {
    let cart = take(conn, id)?;
    let detail = format!("lines={} total={}", cart.lines().len(), total(&cart)?.0);
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "note.discarded",
        Some(&detail),
    )
}
