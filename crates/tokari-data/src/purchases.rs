//! Suppliers, what was bought from them, and what the shop owes them.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, Row};
use tokari_domain::{BuyLine, BuyTerms, Money, Owed, Qty, UnitCost, base_qty, land};
use uuid::Uuid;

use crate::reports::Range;
use crate::sales::{next_number, parse_date, parse_time, stamp};
use crate::stock::{self, By};
use crate::{DataError, audit, shifts};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Supplier {
    pub id: String,
    pub name: String,
    pub phone: String,
    /// Negative when the supplier owes the shop.
    pub debt: Money,
}

const SUPPLIER: &str = "SELECT s.id, s.name, s.phone,
        (SELECT coalesce(sum(m.amount), 0) FROM supplier_move m WHERE m.supplier_id = s.id)
     FROM supplier s WHERE s.archived = 0";

fn read_supplier(r: &Row) -> rusqlite::Result<Supplier> {
    Ok(Supplier {
        id: r.get(0)?,
        name: r.get(1)?,
        phone: r.get(2)?,
        debt: Money(r.get(3)?),
    })
}

pub fn supplier(conn: &Connection, id: &str) -> Result<Supplier, DataError> {
    conn.query_row(&format!("{SUPPLIER} AND s.id = ?1"), [id], read_supplier)
        .optional()?
        .ok_or(DataError::NotFound)
}

/// By part of a name; those owed the most come first when nothing is asked for.
pub fn suppliers(conn: &Connection, text: &str, limit: usize) -> Result<Vec<Supplier>, DataError> {
    let order = match text.trim() {
        "" => "4 DESC, s.name COLLATE NOCASE",
        _ => "s.name COLLATE NOCASE",
    };
    let mut stmt = conn.prepare(&format!(
        "{SUPPLIER} AND instr(lower(s.name), lower(?1)) > 0 ORDER BY {order} LIMIT ?2"
    ))?;
    let rows = stmt.query_map((text.trim(), limit as i64), read_supplier)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn supplier_named(conn: &Connection, name: &str) -> Result<Option<Supplier>, DataError> {
    Ok(conn
        .query_row(
            &format!("{SUPPLIER} AND s.name = ?1 COLLATE NOCASE"),
            [name],
            read_supplier,
        )
        .optional()?)
}

/// Adds a supplier, or changes the one with `id`. Returns the id.
pub fn save_supplier(
    conn: &Connection,
    id: Option<&str>,
    name: &str,
    phone: &str,
    by: By,
) -> Result<String, DataError> {
    let (id, action) = match id {
        Some(id) => {
            supplier(conn, id)?;
            conn.execute(
                "UPDATE supplier SET name = ?2, phone = ?3 WHERE id = ?1",
                (id, name, phone),
            )?;
            (id.to_string(), "supplier.changed")
        }
        None => {
            let id = Uuid::now_v7().to_string();
            conn.execute(
                "INSERT INTO supplier (id, name, phone, created_at) VALUES (?1, ?2, ?3, ?4)",
                (&id, name, phone, stamp(by.now)),
            )?;
            (id, "supplier.added")
        }
    };
    audit::append(conn, by.now, Some(by.user_id), action, Some(&id))?;
    Ok(id)
}

pub struct NewItem<'a> {
    pub unit_id: &'a str,
    pub product_id: &'a str,
    pub name: &'a str,
    pub unit_name: &'a str,
    pub line: BuyLine,
}

pub struct NewPurchase<'a> {
    pub supplier_id: &'a str,
    pub invoice: &'a str,
    pub business_date: NaiveDate,
    pub due: NaiveDate,
    pub items: &'a [NewItem<'a>],
    pub terms: &'a BuyTerms,
}

struct NewMove<'a> {
    supplier_id: &'a str,
    kind: &'a str,
    amount: i64,
    business_date: NaiveDate,
    purchase_id: Option<&'a str>,
    due: Option<NaiveDate>,
    /// Whether by transfer, for a payment.
    transfer: Option<bool>,
    note: &'a str,
}

fn record(conn: &Connection, new: &NewMove, by: By) -> Result<(), DataError> {
    let shift = match new.transfer {
        Some(false) => shifts::open_id(conn)?,
        _ => None,
    };
    conn.execute(
        "INSERT INTO supplier_move (id, supplier_id, at, business_date, user_id, kind, amount,
                                    purchase_id, due_date, method, note, shift_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        (
            Uuid::now_v7().to_string(),
            new.supplier_id,
            stamp(by.now),
            new.business_date.to_string(),
            by.user_id,
            new.kind,
            new.amount,
            new.purchase_id,
            new.due.map(|d| d.to_string()),
            new.transfer.map(|t| if t { "transfer" } else { "cash" }),
            new.note,
            shift,
        ),
    )?;
    Ok(())
}

/// Saves the invoice, takes in its goods, and owes the supplier for it. Returns
/// the id.
pub fn insert(conn: &Connection, new: &NewPurchase, by: By) -> Result<String, DataError> {
    if new.items.is_empty() {
        return Err(DataError::EmptySale);
    }
    let lines: Vec<BuyLine> = new.items.iter().map(|i| i.line.clone()).collect();
    let landed = land(&lines, new.terms)?;
    let id = Uuid::now_v7().to_string();
    let prefix = format!("PB-{}-", new.business_date.format("%y%m%d"));
    let number = next_number(conn, "purchase", &prefix, 3)?;
    conn.execute(
        "INSERT INTO purchase (id, number, supplier_id, invoice, business_date, created_at,
                               user_id, discount, freight, tax, tax_credited, total, due_date,
                               tax_text)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        (
            &id,
            &number,
            new.supplier_id,
            new.invoice,
            new.business_date.to_string(),
            stamp(by.now),
            by.user_id,
            new.terms.discounts.text(),
            new.terms.freight.0,
            landed.tax.0,
            new.terms.tax_credited,
            landed.total.0,
            new.due.to_string(),
            new.terms.tax.text(),
        ),
    )?;
    for (n, (item, sums)) in new.items.iter().zip(&landed.lines).enumerate() {
        conn.execute(
            "INSERT INTO purchase_item (id, purchase_id, line_no, product_unit_id, name, unit_name,
                                        factor_milli, qty_milli, bonus_milli, price, discount,
                                        net, cost)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            (
                Uuid::now_v7().to_string(),
                &id,
                n as i64 + 1,
                item.unit_id,
                item.name,
                item.unit_name,
                item.line.factor_milli,
                item.line.qty.0,
                item.line.bonus.0,
                item.line.price.0,
                item.line.discounts.text(),
                sums.net.0,
                sums.cost.0,
            ),
        )?;
        let base = item.line.base()?;
        if base.0 <= 0 {
            return Err(DataError::Invalid(
                tokari_domain::DomainError::QtyOutOfRange,
            ));
        }
        let cost = UnitCost::of(sums.cost, base)?;
        stock::arrive(conn, item.product_id, base, Some(cost), Some(&id), by)?;
    }
    let owed = NewMove {
        supplier_id: new.supplier_id,
        kind: "purchase",
        amount: landed.total.0,
        business_date: new.business_date,
        purchase_id: Some(&id),
        due: Some(new.due),
        transfer: None,
        note: "",
    };
    record(conn, &owed, by)?;
    let detail = format!("{number} {} total={}", new.supplier_id, landed.total.0);
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "purchase.saved",
        Some(&detail),
    )?;
    Ok(id)
}

/// Lowers what is owed by `amount`, or takes that much back from a supplier who
/// owes the shop. Fails with [`DataError::Stale`] when it is more than that.
pub fn pay(
    conn: &Connection,
    supplier_id: &str,
    amount: Money,
    transfer: bool,
    note: &str,
    business_date: NaiveDate,
    by: By,
) -> Result<(), DataError> {
    let debt = supplier(conn, supplier_id)?.debt.0;
    if amount.0 <= 0 || amount.0 > debt.abs() {
        return Err(DataError::Stale);
    }
    let paid = NewMove {
        supplier_id,
        kind: "payment",
        amount: -amount.0 * debt.signum(),
        business_date,
        purchase_id: None,
        due: None,
        transfer: Some(transfer),
        note,
    };
    record(conn, &paid, by)?;
    let detail = format!("{supplier_id} {}", paid.amount);
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "supplier.paid",
        Some(&detail),
    )
}

/// Pays `amount` of a purchase as it is saved, whatever else is owed.
pub fn pay_at_once(
    conn: &Connection,
    purchase_id: &str,
    amount: Money,
    transfer: bool,
    by: By,
) -> Result<(), DataError> {
    let purchase = get(conn, purchase_id)?;
    let paid = NewMove {
        supplier_id: &purchase.supplier_id,
        kind: "payment",
        amount: -amount.0,
        business_date: purchase.business_date,
        purchase_id: None,
        due: None,
        transfer: Some(transfer),
        note: &purchase.number,
    };
    record(conn, &paid, by)?;
    let detail = format!("{} {}", purchase.supplier_id, paid.amount);
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "supplier.paid",
        Some(&detail),
    )
}

/// Cash that went from the drawer to suppliers during a shift, less what came
/// back.
pub(crate) fn from_drawer(conn: &Connection, shift_id: &str) -> Result<Money, DataError> {
    Ok(conn.query_row(
        "SELECT -coalesce(sum(amount), 0) FROM supplier_move WHERE shift_id = ?1",
        [shift_id],
        |r| Ok(Money(r.get(0)?)),
    )?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub product_id: String,
    pub name: String,
    pub unit_name: String,
    pub factor_milli: i64,
    pub qty: Qty,
    pub bonus: Qty,
    /// As it stands after corrections.
    pub price: Money,
    pub discount: String,
    pub net: Money,
    pub cost: Money,
}

impl Item {
    /// Everything that arrived, in base units.
    pub fn base(&self) -> Result<Qty, DataError> {
        Ok(base_qty(Qty(self.qty.0 + self.bonus.0), self.factor_milli)?)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Purchase {
    pub id: String,
    pub number: String,
    pub supplier_id: String,
    pub supplier: String,
    pub invoice: String,
    pub business_date: NaiveDate,
    pub created_at: DateTime<Utc>,
    pub user: String,
    pub discount: String,
    pub freight: Money,
    pub tax: Money,
    /// As typed: `11%` or an amount.
    pub tax_text: String,
    pub tax_credited: bool,
    /// As first saved.
    pub total: Money,
    /// What corrections added; a cancelled one adds up to zero with `total`.
    pub changed: Money,
    pub due: NaiveDate,
    pub voided: bool,
}

const PURCHASE: &str = "SELECT p.id, p.number, p.supplier_id, s.name, p.invoice, p.business_date,
        p.created_at, u.name, p.discount, p.freight, p.tax, p.tax_credited, p.total,
        (SELECT coalesce(sum(c.amount), 0) FROM purchase_change c WHERE c.purchase_id = p.id),
        p.due_date,
        EXISTS (SELECT 1 FROM purchase_change c WHERE c.purchase_id = p.id AND c.kind = 'void'),
        p.tax_text
     FROM purchase p JOIN supplier s ON s.id = p.supplier_id JOIN user u ON u.id = p.user_id";

fn read_purchase(r: &Row) -> Result<Purchase, DataError> {
    Ok(Purchase {
        id: r.get(0)?,
        number: r.get(1)?,
        supplier_id: r.get(2)?,
        supplier: r.get(3)?,
        invoice: r.get(4)?,
        business_date: parse_date(&r.get::<_, String>(5)?)?,
        created_at: parse_time(&r.get::<_, String>(6)?)?,
        user: r.get(7)?,
        discount: r.get(8)?,
        freight: Money(r.get(9)?),
        tax: Money(r.get(10)?),
        tax_credited: r.get(11)?,
        total: Money(r.get(12)?),
        changed: Money(r.get(13)?),
        due: parse_date(&r.get::<_, String>(14)?)?,
        voided: r.get(15)?,
        tax_text: r.get(16)?,
    })
}

pub fn get(conn: &Connection, id: &str) -> Result<Purchase, DataError> {
    let mut stmt = conn.prepare(&format!("{PURCHASE} WHERE p.id = ?1"))?;
    let mut rows = stmt.query([id])?;
    read_purchase(rows.next()?.ok_or(DataError::NotFound)?)
}

/// Newest first.
pub fn list(conn: &Connection, range: Range) -> Result<Vec<Purchase>, DataError> {
    let mut stmt = conn.prepare(&format!(
        "{PURCHASE} WHERE p.business_date BETWEEN ?1 AND ?2 ORDER BY p.rowid DESC"
    ))?;
    let mut rows = stmt.query(range.keys())?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(read_purchase(r)?);
    }
    Ok(found)
}

pub fn items(conn: &Connection, purchase_id: &str) -> Result<Vec<Item>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT i.id, u.product_id, i.name, i.unit_name, i.factor_milli, i.qty_milli, i.bonus_milli,
                coalesce((SELECT c.new_price FROM purchase_change c
                          WHERE c.purchase_item_id = i.id ORDER BY c.rowid DESC LIMIT 1), i.price),
                i.discount, i.net,
                i.cost + (SELECT coalesce(sum(c.cost), 0) FROM purchase_change c
                          WHERE c.purchase_item_id = i.id)
         FROM purchase_item i JOIN product_unit u ON u.id = i.product_unit_id
         WHERE i.purchase_id = ?1 ORDER BY i.line_no",
    )?;
    let rows = stmt.query_map([purchase_id], |r| {
        let cost: i64 = r.get(10)?;
        Ok(Item {
            id: r.get(0)?,
            product_id: r.get(1)?,
            name: r.get(2)?,
            unit_name: r.get(3)?,
            factor_milli: r.get(4)?,
            qty: Qty(r.get(5)?),
            bonus: Qty(r.get(6)?),
            price: Money(r.get(7)?),
            discount: r.get(8)?,
            net: Money(r.get(9)?),
            cost: Money(cost),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

struct NewChange<'a> {
    item: Option<(&'a str, Money)>,
    reason: &'a str,
    owed: i64,
    cost: i64,
    business_date: NaiveDate,
}

fn change(
    conn: &Connection,
    purchase: &Purchase,
    new: &NewChange,
    by: By,
) -> Result<(), DataError> {
    let kind = if new.item.is_some() { "price" } else { "void" };
    conn.execute(
        "INSERT INTO purchase_change (id, purchase_id, purchase_item_id, kind, business_date, at,
                                      user_id, reason, new_price, amount, cost)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        (
            Uuid::now_v7().to_string(),
            &purchase.id,
            new.item.map(|i| i.0),
            kind,
            new.business_date.to_string(),
            stamp(by.now),
            by.user_id,
            new.reason,
            new.item.map(|i| i.1.0),
            new.owed,
            new.cost,
        ),
    )?;
    let owed = NewMove {
        supplier_id: &purchase.supplier_id,
        kind: "change",
        amount: new.owed,
        business_date: new.business_date,
        purchase_id: Some(&purchase.id),
        due: Some(purchase.due),
        transfer: None,
        note: new.reason,
    };
    record(conn, &owed, by)?;
    let detail = format!("{} {} {}", purchase.number, new.owed, new.reason);
    let action = format!("purchase.{kind}");
    audit::append(conn, by.now, Some(by.user_id), &action, Some(&detail))
}

/// What a line was really bought for.
pub struct Correction<'a> {
    pub item: &'a Item,
    pub price: Money,
    /// Owed to the supplier on top of what was.
    pub owed: Money,
    /// What the goods cost on top of what was recorded.
    pub cost: Money,
    pub reason: &'a str,
    pub business_date: NaiveDate,
}

/// Notes already sold keep their profit.
pub fn correct_price(
    conn: &Connection,
    purchase_id: &str,
    new: &Correction,
    by: By,
) -> Result<(), DataError> {
    let purchase = get(conn, purchase_id)?;
    if purchase.voided {
        return Err(DataError::Stale);
    }
    let item = new.item;
    stock::correct_purchase(
        conn,
        &item.product_id,
        item.base()?,
        new.cost,
        purchase_id,
        by,
    )?;
    let new = NewChange {
        item: Some((&item.id, new.price)),
        reason: new.reason,
        owed: new.owed.0,
        cost: new.cost.0,
        business_date: new.business_date,
    };
    change(conn, &purchase, &new, by)
}

/// Takes the goods out again and owes nothing for them. Fails with
/// [`DataError::Stale`] when they are no longer all there.
pub fn void(
    conn: &Connection,
    purchase_id: &str,
    reason: &str,
    business_date: NaiveDate,
    by: By,
) -> Result<(), DataError> {
    let purchase = get(conn, purchase_id)?;
    if purchase.voided {
        return Err(DataError::Stale);
    }
    let mut cost = 0;
    for item in items(conn, purchase_id)? {
        cost -= item.cost.0;
        let base = item.base()?;
        stock::send_back(conn, &item.product_id, base, item.cost, purchase_id, by)?;
    }
    let new = NewChange {
        item: None,
        reason,
        owed: -(purchase.total.0 + purchase.changed.0),
        cost,
        business_date,
    };
    change(conn, &purchase, &new, by)
}

/// Net of what was corrected or cancelled in those days, whenever it was bought.
pub fn total(conn: &Connection, range: Range) -> Result<Money, DataError> {
    Ok(conn.query_row(
        "SELECT (SELECT coalesce(sum(total), 0) FROM purchase
                 WHERE business_date BETWEEN ?1 AND ?2)
              + (SELECT coalesce(sum(amount), 0) FROM purchase_change
                 WHERE business_date BETWEEN ?1 AND ?2)",
        range.keys(),
        |r| Ok(Money(r.get(0)?)),
    )?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    Purchase,
    Payment,
    Change,
    /// Owed before the shop began with Tokari, or that taken back.
    Opening,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupplierMove {
    pub at: DateTime<Utc>,
    pub user: String,
    pub kind: MoveKind,
    /// Negative when it lowers the debt.
    pub amount: Money,
    pub balance: Money,
    /// The purchase's number, or how it was paid.
    pub detail: String,
    pub purchase_id: Option<String>,
    pub due: Option<NaiveDate>,
}

/// Newest first, with what was owed after each.
pub fn moves(conn: &Connection, supplier_id: &str) -> Result<Vec<SupplierMove>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT m.at, u.name, m.kind, m.amount, sum(m.amount) OVER (ORDER BY m.rowid),
                p.number, m.method, m.note, m.purchase_id, m.due_date
         FROM supplier_move m JOIN user u ON u.id = m.user_id
         LEFT JOIN purchase p ON p.id = m.purchase_id
         WHERE m.supplier_id = ?1 ORDER BY m.rowid DESC",
    )?;
    let mut rows = stmt.query([supplier_id])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        let number: Option<String> = r.get(5)?;
        let method: Option<String> = r.get(6)?;
        let first = match method.as_deref() {
            Some("transfer") => "Transfer".into(),
            Some(_) => "Tunai".into(),
            None => number.unwrap_or_default(),
        };
        found.push(SupplierMove {
            at: parse_time(&r.get::<_, String>(0)?)?,
            user: r.get(1)?,
            kind: match r.get::<_, String>(2)?.as_str() {
                "purchase" => MoveKind::Purchase,
                "payment" => MoveKind::Payment,
                "opening" => MoveKind::Opening,
                _ => MoveKind::Change,
            },
            amount: Money(r.get(3)?),
            balance: Money(r.get(4)?),
            detail: format!("{first} {}", r.get::<_, String>(7)?)
                .trim_end()
                .into(),
            purchase_id: r.get(8)?,
            due: r
                .get::<_, Option<String>>(9)?
                .map(|d| parse_date(&d))
                .transpose()?,
        });
    }
    Ok(found)
}

/// Debts from before and invoices still owed for, oldest first, and everything
/// paid. A correction belongs to its invoice; a debt from before that was taken
/// back never was.
pub fn debts(conn: &Connection, supplier_id: &str) -> Result<(Vec<Owed>, Money), DataError> {
    let mut stmt = conn.prepare(
        "SELECT business_date, due_date, amount FROM (
           SELECT m.business_date, m.due_date, m.amount, 0 AS late, m.rowid AS at
           FROM supplier_move m
           WHERE m.supplier_id = ?1 AND m.kind = 'opening' AND m.undoes IS NULL
             AND NOT EXISTS (SELECT 1 FROM supplier_move u WHERE u.undoes = m.id)
           UNION ALL
           SELECT p.business_date, p.due_date, sum(m.amount), 1, p.rowid
           FROM supplier_move m JOIN purchase p ON p.id = m.purchase_id
           WHERE m.supplier_id = ?1 GROUP BY p.id HAVING sum(m.amount) > 0)
         ORDER BY late, at",
    )?;
    let mut rows = stmt.query([supplier_id])?;
    let mut owed = Vec::new();
    while let Some(r) = rows.next()? {
        owed.push(Owed {
            since: parse_date(&r.get::<_, String>(0)?)?,
            due: parse_date(&r.get::<_, String>(1)?)?,
            amount: Money(r.get(2)?),
        });
    }
    let paid = conn.query_row(
        "SELECT -coalesce(sum(amount), 0) FROM supplier_move
         WHERE supplier_id = ?1 AND kind = 'payment'",
        [supplier_id],
        |r| r.get(0),
    )?;
    Ok((owed, Money(paid)))
}

/// What a product cost each time it was bought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bought {
    pub at: DateTime<Utc>,
    /// Empty for goods taken in without an invoice.
    pub supplier: String,
    pub qty: Qty,
    pub cost: UnitCost,
}

/// Newest first. Cancelled purchases are left out.
pub fn price_history(
    conn: &Connection,
    product_id: &str,
    limit: usize,
) -> Result<Vec<Bought>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT m.at, coalesce(s.name, ''), m.qty_milli, m.cost_e4
         FROM stock_move m
         LEFT JOIN purchase p ON p.id = m.purchase_id LEFT JOIN supplier s ON s.id = p.supplier_id
         WHERE m.product_id = ?1 AND m.kind IN ('receive','purchase') AND m.cost_e4 IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM purchase_change c
                           WHERE c.purchase_id = m.purchase_id AND c.kind = 'void')
         ORDER BY m.at DESC, m.rowid DESC LIMIT ?2",
    )?;
    let mut rows = stmt.query((product_id, limit as i64))?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(Bought {
            at: parse_time(&r.get::<_, String>(0)?)?,
            supplier: r.get(1)?,
            qty: Qty(r.get(2)?),
            cost: UnitCost(r.get(3)?),
        });
    }
    Ok(found)
}
