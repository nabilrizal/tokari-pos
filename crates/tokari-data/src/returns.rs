//! Corrections to a saved sale. The sale itself is never changed.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension};
use tokari_domain::{
    ByMethod, CartLine, Method, Money, Priced, Qty, SellableUnit, base_qty, line_cost, share,
};
use uuid::Uuid;

use crate::customers::{self, NewMove};
use crate::sales::{SaleItem, next_number, parse_time, stamp};
use crate::stock::{self, By};
use crate::{DataError, audit, drafts, shifts};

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
    /// What was paid for all of the line, and the tax in it.
    pub paid: Money,
    pub tax: Money,
}

impl Returnable {
    pub fn left(&self) -> Qty {
        Qty(self.sold.0 - self.returned.0)
    }

    /// What was paid for the next `qty` to come back.
    pub fn value(&self, qty: Qty) -> Money {
        share(self.paid, self.returned, qty, self.sold)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnHead {
    pub number: String,
    pub kind: ReturnKind,
    pub created_at: DateTime<Utc>,
    pub reason: String,
    pub total: Money,
    /// The part the customer is handed or sent, after debts and money that
    /// never arrived.
    pub paid_back: Money,
}

pub struct NewReturn<'a> {
    pub terminal: &'a str,
    pub business_date: NaiveDate,
    pub by: By<'a>,
    /// Who allowed it, if someone else did.
    pub approved_by: Option<&'a str>,
    pub sale_id: &'a str,
    pub reason: &'a str,
    pub goods: Goods<'a>,
    /// How money goes back once the debt is settled. Not [`Method::Credit`].
    pub method: Method,
    /// How much of that money goes into other goods instead.
    pub exchange: Money,
}

/// Goods brought back without the note they were sold on, paid back in cash.
pub struct BlindReturn<'a> {
    pub terminal: &'a str,
    pub business_date: NaiveDate,
    pub by: By<'a>,
    pub approved_by: Option<&'a str>,
    pub reason: &'a str,
    pub lines: &'a [CartLine],
    pub priced: &'a Priced,
    pub restocked: bool,
}

/// What came back on one return, whether or not it had a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnRecord {
    pub id: String,
    pub head: ReturnHead,
    pub cashier: String,
    pub approved_by: Option<String>,
    pub items: Vec<SaleItem>,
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
                 WHERE r.sale_item_id = i.id),
                i.subtotal, i.tax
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
            paid: Money(r.get(6)?),
            tax: Money(r.get(7)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Oldest first.
pub fn of_sale(conn: &Connection, sale_id: &str) -> Result<Vec<ReturnHead>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT number, kind = 'void', created_at, reason, total,
                (SELECT coalesce(sum(p.amount), 0) FROM return_payment p
                 WHERE p.return_id = sale_return.id AND p.unpaid = 0 AND p.method NOT IN ('credit', 'exchange'))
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
            paid_back: Money(r.get(5)?),
        });
    }
    Ok(found)
}

/// What `chosen` is worth: the goods themselves, and the rounding that goes
/// with them. Everything that ever comes back of a sale adds up to no more than
/// was paid for it, and to exactly that once nothing is left.
pub fn worth(
    conn: &Connection,
    sale_id: &str,
    chosen: &[(&Returnable, Qty)],
) -> Result<(Money, Money), DataError> {
    let goods: i64 = chosen.iter().map(|(l, qty)| l.value(*qty).0).sum();
    let (paid, given, goods_before): (i64, i64, i64) = conn.query_row(
        "SELECT s.total,
                (SELECT coalesce(sum(b.total), 0) FROM sale_return b WHERE b.sale_id = s.id),
                (SELECT coalesce(sum(r.amount), 0) FROM sale_return b
                 JOIN sale_return_item r ON r.return_id = b.id WHERE b.sale_id = s.id)
         FROM sale s WHERE s.id = ?1",
        [sale_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let last = lines(conn, sale_id)?.iter().all(|l| {
        let now = chosen.iter().find(|(c, _)| c.item_id == l.item_id);
        l.left().0 == now.map_or(0, |(_, qty)| qty.0)
    });
    let due = match last {
        true => paid,
        false => paid.min(goods_before + goods),
    };
    Ok((Money(goods), Money(due - given - goods)))
}

/// How a refund is divided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refund {
    /// Off what the customer owes.
    pub credit: Money,
    /// Transfers that are no longer awaited.
    pub unpaid: Money,
    /// Handed or sent to the customer.
    pub money: Money,
}

/// Divides `total` for a sale: its debt first, then money that never arrived.
pub fn split_refund(conn: &Connection, sale_id: &str, total: Money) -> Result<Refund, DataError> {
    let sum = |sql: &str| conn.query_row(sql, [sale_id], |r| r.get::<_, i64>(0));
    let credit = sum("SELECT coalesce(sum(amount), 0) FROM payment
                      WHERE sale_id = ?1 AND method = 'credit'")?
        - sum("SELECT coalesce(sum(p.amount), 0) FROM return_payment p
               JOIN sale_return b ON b.id = p.return_id
               WHERE b.sale_id = ?1 AND p.method = 'credit'")?;
    // Instalments may have paid it off already.
    let owed = sum("SELECT coalesce(sum(m.amount), 0) FROM debt_move m
                    JOIN sale s ON s.customer_id = m.customer_id WHERE s.id = ?1")?;
    let awaited = sum("SELECT coalesce(sum(amount), 0) FROM payment
                       WHERE sale_id = ?1 AND pending = 1")?
        - sum("SELECT coalesce(sum(p.amount), 0) FROM return_payment p
               JOIN sale_return b ON b.id = p.return_id
               WHERE b.sale_id = ?1 AND p.unpaid = 1")?;
    let credit = credit.min(owed).clamp(0, total.0);
    let unpaid = awaited.clamp(0, total.0 - credit);
    Ok(Refund {
        credit: Money(credit),
        unpaid: Money(unpaid),
        money: Money(total.0 - credit - unpaid),
    })
}

/// Paid back between days or in a shift, by method.
pub(crate) fn by_method(
    conn: &Connection,
    column: &str,
    keys: (&str, &str),
) -> Result<ByMethod, DataError> {
    crate::sales::sum_by_method(
        conn,
        &format!(
            "SELECT p.method, sum(p.amount) FROM sale_return b
             JOIN return_payment p ON p.return_id = b.id WHERE b.{column} BETWEEN ?1 AND ?2
             GROUP BY 1"
        ),
        keys,
    )
}

struct Head<'a> {
    terminal: &'a str,
    business_date: NaiveDate,
    by: By<'a>,
    approved_by: Option<&'a str>,
    sale_id: Option<&'a str>,
    word: &'a str,
    reason: &'a str,
    total: Money,
    /// Held in `total`.
    rounding: Money,
}

/// Returns the id and number of the new return.
fn insert_head(conn: &Connection, new: &Head) -> Result<(String, String), DataError> {
    let id = Uuid::now_v7().to_string();
    let number = next_number(
        conn,
        "sale_return",
        &format!("{}-{}-R", new.terminal, new.business_date.format("%y%m%d")),
        3,
    )?;
    conn.execute(
        "INSERT INTO sale_return (id, number, sale_id, kind, business_date, created_at, user_id,
                                  approved_by, reason, total, shift_id, rounding)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        (
            &id,
            &number,
            new.sale_id,
            new.word,
            new.business_date.format("%Y-%m-%d").to_string(),
            stamp(new.by.now),
            new.by.user_id,
            new.approved_by,
            new.reason,
            new.total.0,
            shifts::open_id(conn)?,
            new.rounding.0,
        ),
    )?;
    Ok((id, number))
}

fn insert_payment(
    conn: &Connection,
    return_id: &str,
    method: Method,
    amount: Money,
    unpaid: bool,
) -> Result<(), DataError> {
    if amount.0 > 0 {
        conn.execute(
            "INSERT INTO return_payment (id, return_id, method, amount, unpaid)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            (
                Uuid::now_v7().to_string(),
                return_id,
                method.code(),
                amount.0,
                unpaid,
            ),
        )?;
    }
    Ok(())
}

struct Item<'a> {
    return_id: &'a str,
    sale_item: Option<&'a str>,
    unit: &'a SellableUnit,
    qty: Qty,
    amount: Money,
    tax: Money,
    cost: Option<Money>,
    restocked: bool,
}

fn insert_item(conn: &Connection, item: &Item) -> Result<(), DataError> {
    conn.execute(
        "INSERT INTO sale_return_item (id, return_id, sale_item_id, product_unit_id, name,
                                       unit_name, factor_milli, unit_price, qty_milli, amount,
                                       cost, restocked, tax)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        (
            Uuid::now_v7().to_string(),
            item.return_id,
            item.sale_item,
            &item.unit.unit_id,
            &item.unit.name,
            &item.unit.unit_name,
            item.unit.factor_milli,
            item.unit.price.0,
            item.qty.0,
            item.amount.0,
            item.cost.map(|c| c.0),
            item.restocked,
            item.tax.0,
        ),
    )?;
    Ok(())
}

/// Writes a return without a note. The goods go back at what stock costs now.
pub fn save_blind(conn: &Connection, new: &BlindReturn) -> Result<ReturnRecord, DataError> {
    if new.lines.is_empty() {
        return Err(DataError::EmptySale);
    }
    let total = new.priced.total;
    let head = Head {
        terminal: new.terminal,
        business_date: new.business_date,
        by: new.by,
        approved_by: new.approved_by,
        sale_id: None,
        word: "return",
        reason: new.reason,
        total,
        rounding: Money(0),
    };
    let (id, number) = insert_head(conn, &head)?;
    insert_payment(conn, &id, Method::Cash, total, false)?;
    for (line, sums) in new.lines.iter().zip(&new.priced.lines) {
        let base = base_qty(line.qty, line.unit.factor_milli)?;
        let (_, level) = stock::on_hand(conn, &line.unit.unit_id)?.ok_or(DataError::NotFound)?;
        let item = Item {
            return_id: &id,
            sale_item: None,
            unit: &line.unit,
            qty: line.qty,
            amount: sums.total,
            tax: sums.tax,
            cost: level.average.map(|c| line_cost(c, base)).transpose()?,
            restocked: new.restocked,
        };
        insert_item(conn, &item)?;
        if new.restocked {
            stock::put_back(conn, &line.unit.unit_id, base, None, "return", new.by)?;
        }
    }
    // The goods were on screen as if to be sold.
    drafts::clear_open(conn)?;
    let detail = format!("{number} tanpa nota total={} {}", total.0, new.reason);
    audit::append(
        conn,
        new.by.now,
        Some(new.by.user_id),
        "sale.returned",
        Some(&detail),
    )?;
    load(conn, &id)
}

pub fn load(conn: &Connection, id: &str) -> Result<ReturnRecord, DataError> {
    let found = conn
        .query_row(
            "SELECT b.number, b.kind = 'void', b.created_at, b.reason, b.total,
                    (SELECT coalesce(sum(p.amount), 0) FROM return_payment p
                     WHERE p.return_id = b.id AND p.unpaid = 0 AND p.method NOT IN ('credit', 'exchange')),
                    u.name, a.name
             FROM sale_return b JOIN user u ON u.id = b.user_id
             LEFT JOIN user a ON a.id = b.approved_by WHERE b.id = ?1",
            [id],
            |r| {
                let at: String = r.get(2)?;
                let head = ReturnHead {
                    number: r.get(0)?,
                    kind: match r.get(1)? {
                        true => ReturnKind::Void,
                        false => ReturnKind::Return,
                    },
                    created_at: DateTime::UNIX_EPOCH,
                    reason: r.get(3)?,
                    total: Money(r.get(4)?),
                    paid_back: Money(r.get(5)?),
                };
                Ok((head, at, r.get(6)?, r.get(7)?))
            },
        )
        .optional()?;
    let (mut head, at, cashier, approved_by) = found.ok_or(DataError::NotFound)?;
    head.created_at = parse_time(&at)?;
    let mut stmt = conn.prepare(
        "SELECT name, unit_name, qty_milli, unit_price, amount FROM sale_return_item
         WHERE return_id = ?1 ORDER BY rowid",
    )?;
    let items = stmt
        .query_map([id], |r| {
            Ok(SaleItem {
                name: r.get(0)?,
                unit_name: r.get(1)?,
                qty: Qty(r.get(2)?),
                unit_price: Money(r.get(3)?),
                subtotal: Money(r.get(4)?),
                ..SaleItem::default()
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(ReturnRecord {
        id: id.into(),
        head,
        cashier,
        approved_by,
        items,
    })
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
    let (goods, rounding) = worth(conn, new.sale_id, &chosen)?;
    let total = Money(goods.0 + rounding.0);
    let refund = split_refund(conn, new.sale_id, total)?;
    if new.exchange > refund.money {
        return Err(DataError::Stale);
    }
    let (word, action) = match kind {
        ReturnKind::Void => ("void", "sale.voided"),
        ReturnKind::Return => ("return", "sale.returned"),
    };
    let head = Head {
        terminal: new.terminal,
        business_date: new.business_date,
        by: new.by,
        approved_by: new.approved_by,
        sale_id: Some(new.sale_id),
        word,
        reason: new.reason,
        total,
        rounding,
    };
    let (id, number) = insert_head(conn, &head)?;
    for (method, amount, unpaid) in [
        (Method::Credit, refund.credit, false),
        (Method::Transfer, refund.unpaid, true),
        (Method::Exchange, new.exchange, false),
        (new.method, Money(refund.money.0 - new.exchange.0), false),
    ] {
        insert_payment(conn, &id, method, amount, unpaid)?;
    }
    if refund.credit.0 > 0 {
        let customer_id: String = conn.query_row(
            "SELECT customer_id FROM sale WHERE id = ?1",
            [new.sale_id],
            |r| r.get(0),
        )?;
        let back = NewMove {
            customer_id: &customer_id,
            kind: "return",
            amount: -refund.credit.0,
            sale_id: Some(new.sale_id),
            business_date: new.business_date,
            due: None,
            method: None,
            reference: "",
        };
        customers::record(conn, &back, new.by)?;
    }
    for (line, qty) in &chosen {
        let (unit_id, factor_milli, cost): (String, i64, Option<i64>) = conn.query_row(
            "SELECT product_unit_id, factor_milli, cost FROM sale_item WHERE id = ?1",
            [&line.item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let unit = SellableUnit {
            unit_id,
            name: line.name.clone(),
            unit_name: line.unit_name.clone(),
            factor_milli,
            price: line.unit_price,
            ..SellableUnit::default()
        };
        let back = Item {
            return_id: &id,
            sale_item: Some(&line.item_id),
            unit: &unit,
            qty: *qty,
            amount: line.value(*qty),
            tax: share(line.tax, line.returned, *qty, line.sold),
            cost: cost.map(|c| share(Money(c), line.returned, *qty, line.sold)),
            restocked,
        };
        insert_item(conn, &back)?;
        if restocked {
            stock::put_back(
                conn,
                &unit.unit_id,
                base_qty(*qty, factor_milli)?,
                Some(new.sale_id),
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
        paid_back: Money(refund.money.0 - new.exchange.0),
    })
}
