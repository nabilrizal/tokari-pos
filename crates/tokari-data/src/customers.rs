//! Customers and what they owe.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, Row};
use tokari_domain::{ByMethod, Method, Money, Owed};
use uuid::Uuid;

use crate::prices::Level;
use crate::sales::{parse_date, parse_time, stamp};
use crate::stock::By;
use crate::{DataError, audit, shifts};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub phone: String,
    /// `None` is no limit, 0 is no credit.
    pub limit: Option<Money>,
    pub level: Level,
    pub debt: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomerInput {
    pub name: String,
    pub phone: String,
    pub limit: Option<Money>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebtKind {
    Sale,
    Payment,
    Return,
    /// Owed before the shop began with Tokari, or that taken back.
    Opening,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebtMove {
    pub at: DateTime<Utc>,
    pub user: String,
    pub kind: DebtKind,
    /// Negative when it lowers the debt.
    pub amount: Money,
    pub balance: Money,
    /// The note's number, or how a payment was made.
    pub detail: String,
    pub due: Option<NaiveDate>,
}

pub struct DebtPayment<'a> {
    pub customer_id: &'a str,
    pub amount: Money,
    pub method: Method,
    pub reference: &'a str,
    pub business_date: NaiveDate,
}

/// Name given to a customer whose details were erased.
pub const ERASED: &str = "Pelanggan dihapus";

const COLUMNS: &str = "SELECT c.id, c.name, c.phone, c.credit_limit,
        (SELECT coalesce(sum(m.amount), 0) FROM debt_move m WHERE m.customer_id = c.id), c.level
     FROM customer c";

fn read(r: &Row) -> rusqlite::Result<Customer> {
    Ok(Customer {
        id: r.get(0)?,
        name: r.get(1)?,
        phone: r.get(2)?,
        limit: r.get::<_, Option<i64>>(3)?.map(Money),
        debt: Money(r.get(4)?),
        level: Level::from_code(&r.get::<_, String>(5)?),
    })
}

pub fn get(conn: &Connection, id: &str) -> Result<Customer, DataError> {
    conn.query_row(
        &format!("{COLUMNS} WHERE c.id = ?1 AND c.archived = 0"),
        [id],
        read,
    )
    .optional()?
    .ok_or(DataError::NotFound)
}

/// By part of a name or phone number; those who owe the most come first when
/// nothing is asked for.
pub fn search(conn: &Connection, text: &str, limit: usize) -> Result<Vec<Customer>, DataError> {
    let order = if text.trim().is_empty() {
        "5 DESC, c.name"
    } else {
        "c.name"
    };
    let mut stmt = conn.prepare(&format!(
        "{COLUMNS} WHERE c.archived = 0
           AND (instr(lower(c.name), lower(?1)) > 0 OR instr(c.phone, ?1) > 0)
         ORDER BY {order} LIMIT ?2"
    ))?;
    let rows = stmt.query_map((text.trim(), limit as i64), read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn insert(conn: &Connection, input: &CustomerInput, by: By) -> Result<Customer, DataError> {
    let id = Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO customer (id, name, phone, credit_limit, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        (
            &id,
            &input.name,
            &input.phone,
            input.limit.map(|l| l.0),
            stamp(by.now),
        ),
    )?;
    // The log cannot be erased, so it holds no name.
    audit::append(conn, by.now, Some(by.user_id), "customer.added", Some(&id))?;
    get(conn, &id)
}

pub fn update(conn: &Connection, id: &str, input: &CustomerInput, by: By) -> Result<(), DataError> {
    let changed = conn.execute(
        "UPDATE customer SET name = ?2, phone = ?3, credit_limit = ?4
         WHERE id = ?1 AND archived = 0",
        (id, &input.name, &input.phone, input.limit.map(|l| l.0)),
    )?;
    if changed == 0 {
        return Err(DataError::NotFound);
    }
    let limit = input.limit.map_or("none".into(), |l| l.0.to_string());
    let detail = format!("{id} limit={limit}");
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "customer.changed",
        Some(&detail),
    )
}

pub fn set_level(conn: &Connection, id: &str, level: Level, by: By) -> Result<(), DataError> {
    if get(conn, id)?.level == level {
        return Ok(());
    }
    conn.execute(
        "UPDATE customer SET level = ?2 WHERE id = ?1",
        (id, level.code()),
    )?;
    let detail = format!("{id} level={}", level.label());
    audit::append(
        conn,
        by.now,
        Some(by.user_id),
        "customer.changed",
        Some(&detail),
    )
}

/// Removes the personal details of a customer who owes nothing.
pub fn erase(conn: &Connection, id: &str, by: By) -> Result<(), DataError> {
    if get(conn, id)?.debt.0 != 0 {
        return Err(DataError::Stale);
    }
    conn.execute(
        "UPDATE customer SET name = ?2, phone = '', credit_limit = 0, level = '',
                archived = 1 WHERE id = ?1",
        (id, ERASED),
    )?;
    conn.execute("DELETE FROM unit_price WHERE customer_id = ?1", [id])?;
    audit::append(conn, by.now, Some(by.user_id), "customer.erased", Some(id))
}

pub(crate) struct NewMove<'a> {
    pub customer_id: &'a str,
    pub kind: &'a str,
    pub amount: i64,
    pub sale_id: Option<&'a str>,
    pub business_date: NaiveDate,
    pub due: Option<NaiveDate>,
    pub method: Option<Method>,
    pub reference: &'a str,
}

pub(crate) fn record(conn: &Connection, new: &NewMove, by: By) -> Result<(), DataError> {
    conn.execute(
        "INSERT INTO debt_move (id, customer_id, at, business_date, user_id, kind, amount, sale_id,
                                due_date, method, reference, shift_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        (
            Uuid::now_v7().to_string(),
            new.customer_id,
            stamp(by.now),
            new.business_date.to_string(),
            by.user_id,
            new.kind,
            new.amount,
            new.sale_id,
            new.due.map(|d| d.to_string()),
            new.method.map(Method::code),
            new.reference,
            shifts::open_id(conn)?,
        ),
    )?;
    Ok(())
}

/// Fails with [`DataError::Stale`] when more is paid than is owed.
pub fn pay(conn: &Connection, new: &DebtPayment, by: By) -> Result<(), DataError> {
    if new.amount.0 <= 0 || new.amount > get(conn, new.customer_id)?.debt {
        return Err(DataError::Stale);
    }
    record(
        conn,
        &NewMove {
            customer_id: new.customer_id,
            kind: "payment",
            amount: -new.amount.0,
            sale_id: None,
            business_date: new.business_date,
            due: None,
            method: Some(new.method),
            reference: new.reference,
        },
        by,
    )?;
    let detail = format!("{} {} {}", new.customer_id, new.amount.0, new.method.code());
    audit::append(conn, by.now, Some(by.user_id), "debt.paid", Some(&detail))
}

/// Instalments whose `column` is within `keys`.
pub(crate) fn paid_by_method(
    conn: &Connection,
    column: &str,
    keys: (&str, &str),
) -> Result<ByMethod, DataError> {
    crate::sales::sum_by_method(
        conn,
        &format!(
            "SELECT method, -sum(amount) FROM debt_move
             WHERE {column} BETWEEN ?1 AND ?2 AND kind = 'payment' GROUP BY 1"
        ),
        keys,
    )
}

/// Newest first, with what was owed after each.
pub fn moves(conn: &Connection, id: &str) -> Result<Vec<DebtMove>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT m.at, u.name, m.kind, m.amount, sum(m.amount) OVER (ORDER BY m.rowid),
                coalesce(s.number, ''), m.due_date, m.method, m.reference
         FROM debt_move m JOIN user u ON u.id = m.user_id LEFT JOIN sale s ON s.id = m.sale_id
         WHERE m.customer_id = ?1 ORDER BY m.rowid DESC",
    )?;
    let mut rows = stmt.query([id])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        let method: Option<String> = r.get(7)?;
        let number: String = r.get(5)?;
        found.push(DebtMove {
            at: parse_time(&r.get::<_, String>(0)?)?,
            user: r.get(1)?,
            kind: match r.get::<_, String>(2)?.as_str() {
                "sale" => DebtKind::Sale,
                "payment" => DebtKind::Payment,
                "opening" => DebtKind::Opening,
                _ => DebtKind::Return,
            },
            amount: Money(r.get(3)?),
            balance: Money(r.get(4)?),
            detail: match method.as_deref().and_then(Method::from_code) {
                Some(m) => format!("{} {}", m.label(), r.get::<_, String>(8)?)
                    .trim_end()
                    .into(),
                None => number,
            },
            due: r
                .get::<_, Option<String>>(6)?
                .map(|d| parse_date(&d))
                .transpose()?,
        });
    }
    Ok(found)
}

/// Goods taken on credit and debts from before, oldest first, and everything
/// paid or brought back. A debt from before that was taken back never was.
pub fn debts(conn: &Connection, id: &str) -> Result<(Vec<Owed>, Money), DataError> {
    let mut stmt = conn.prepare(
        "SELECT m.business_date, m.due_date, m.amount FROM debt_move m
         WHERE m.customer_id = ?1 AND m.undoes IS NULL
           AND NOT EXISTS (SELECT 1 FROM debt_move u WHERE u.undoes = m.id)
         ORDER BY m.rowid",
    )?;
    let mut rows = stmt.query([id])?;
    let (mut owed, mut paid) = (Vec::new(), 0);
    while let Some(r) = rows.next()? {
        let amount: i64 = r.get(2)?;
        if amount < 0 {
            paid -= amount;
            continue;
        }
        let since = parse_date(&r.get::<_, String>(0)?)?;
        let due: Option<String> = r.get(1)?;
        owed.push(Owed {
            since,
            due: due.map(|d| parse_date(&d)).transpose()?.unwrap_or(since),
            amount: Money(amount),
        });
    }
    Ok((owed, Money(paid)))
}
