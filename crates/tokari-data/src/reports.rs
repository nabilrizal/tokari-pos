//! What was sold on one business day.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::Connection;
use tokari_domain::{ByMethod, Money, Qty};

use crate::returns::ReturnKind;
use crate::sales::parse_time;
use crate::{DataError, customers, returns, sales};

/// Net of what was cancelled or returned that day, whenever it was sold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaySummary {
    pub total: Money,
    /// Without the cancelled ones.
    pub sales: i64,
    pub qty: Qty,
    /// Turnover less cost, of the lines whose cost is known.
    pub profit: Money,
    /// Turnover of the lines whose cost is not.
    pub without_cost: Money,
    /// Already taken off the total.
    pub refunds: Money,
    pub voids: i64,
    pub returns: i64,
    /// The total by how it was paid.
    pub methods: ByMethod,
    /// Instalments received, which are not turnover.
    pub debts: ByMethod,
    /// Taken off by discounts, less those on goods that came back.
    pub discounts: Money,
    /// VAT held in the total. It is not profit.
    pub tax: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BestSeller {
    pub name: String,
    pub unit_name: String,
    pub qty: Qty,
    pub total: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleHead {
    pub id: String,
    pub number: String,
    pub created_at: DateTime<Utc>,
    pub cashier: String,
    pub total: Money,
    pub voided: bool,
    /// Paid back so far.
    pub refunded: Money,
    /// Money is still awaited.
    pub pending: bool,
    /// Goods brought back without their note; `id` is that of the return.
    pub blind: bool,
}

/// Goods sold, or brought back with a negative quantity and amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoldLine {
    /// `None` for a sale, otherwise the reason it came back.
    pub correction: Option<(ReturnKind, String)>,
    pub number: String,
    pub created_at: DateTime<Utc>,
    pub cashier: String,
    pub name: String,
    pub unit_name: String,
    pub qty: Qty,
    pub unit_price: Money,
    pub subtotal: Money,
    /// The line's own discount and its part of the note's.
    pub discount: Money,
    /// Held in `subtotal`.
    pub tax: Money,
    /// `None` if it was not known when sold. Goods written off keep their cost,
    /// so it is zero for them.
    pub cost: Option<Money>,
}

fn key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn summary(conn: &Connection, date: NaiveDate) -> Result<DaySummary, DataError> {
    let mut methods = sales::by_method(conn, "business_date", &key(date))?;
    for (method, amount) in returns::by_method(conn, "business_date", &key(date))?.used() {
        methods.add(method, Money(-amount.0));
    }
    let (total, sales, rounding): (i64, i64, i64) = conn.query_row(
        "SELECT coalesce(sum(total), 0), count(*), coalesce(sum(rounding), 0)
         FROM sale WHERE business_date = ?1",
        [key(date)],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let (qty, profit, without_cost, tax, discounts): (i64, i64, i64, i64, i64) = conn.query_row(
        "SELECT coalesce(sum(i.qty_milli * i.factor_milli / 1000), 0),
                coalesce(sum(i.subtotal - i.tax - i.cost), 0),
                coalesce(sum(CASE WHEN i.cost IS NULL THEN i.subtotal END), 0),
                coalesce(sum(i.tax), 0), coalesce(sum(i.discount + i.note_discount), 0)
         FROM sale s
         JOIN sale_item i ON i.sale_id = s.id WHERE s.business_date = ?1",
        [key(date)],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let (refunds, voids, taken_back, rounding_back) = conn.query_row(
        "SELECT coalesce(sum(total), 0), count(CASE WHEN kind = 'void' THEN 1 END),
                count(CASE WHEN kind = 'return' THEN 1 END), coalesce(sum(rounding), 0)
         FROM sale_return WHERE business_date = ?1",
        [key(date)],
        |r| {
            Ok((
                Money(r.get(0)?),
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        },
    )?;
    let (qty_back, profit_back, without_cost_back, tax_back, off_back): (i64, i64, i64, i64, i64) =
        conn.query_row(
            "SELECT coalesce(sum(r.qty_milli * r.factor_milli / 1000), 0),
                coalesce(sum(r.amount - r.tax - CASE WHEN r.restocked THEN r.cost
                                             WHEN r.cost IS NOT NULL THEN 0 END), 0),
                coalesce(sum(CASE WHEN r.cost IS NULL THEN r.amount END), 0),
                coalesce(sum(r.tax), 0),
                coalesce(sum((i.discount + i.note_discount) * r.qty_milli / i.qty_milli), 0)
         FROM sale_return b
         JOIN sale_return_item r ON r.return_id = b.id
         LEFT JOIN sale_item i ON i.id = r.sale_item_id WHERE b.business_date = ?1",
            [key(date)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
    Ok(DaySummary {
        total: Money(total - refunds.0),
        sales: sales - voids,
        qty: Qty(qty - qty_back),
        profit: Money(profit - profit_back + rounding - rounding_back),
        discounts: Money(discounts - off_back),
        tax: Money(tax - tax_back),
        without_cost: Money(without_cost - without_cost_back),
        refunds,
        voids,
        returns: taken_back,
        methods,
        debts: customers::paid_by_method(conn, "business_date", &key(date))?,
    })
}

/// Most pieces sold first; the larger turnover wins a tie.
pub fn best_sellers(
    conn: &Connection,
    date: NaiveDate,
    limit: usize,
) -> Result<Vec<BestSeller>, DataError> {
    // With max(), SQLite takes the other columns from the row holding it, which
    // here is the latest sale and so the latest name.
    let mut stmt = conn.prepare(
        "SELECT name, unit_name, sum(qty), sum(amount), max(latest) FROM (
           SELECT i.product_unit_id AS unit, i.name, i.unit_name, i.qty_milli AS qty,
                  i.qty_milli * i.factor_milli AS pieces, i.subtotal AS amount, s.rowid AS latest
           FROM sale s JOIN sale_item i ON i.sale_id = s.id
           WHERE s.business_date = ?1
           UNION ALL
           SELECT r.product_unit_id, r.name, r.unit_name, -r.qty_milli,
                  -r.qty_milli * r.factor_milli, -r.amount, 0
           FROM sale_return b
           JOIN sale_return_item r ON r.return_id = b.id
           WHERE b.business_date = ?1)
         GROUP BY unit HAVING sum(qty) > 0
         ORDER BY sum(pieces) DESC, sum(amount) DESC, name LIMIT ?2",
    )?;
    let rows = stmt.query_map((key(date), limit as i64), |r| {
        Ok(BestSeller {
            name: r.get(0)?,
            unit_name: r.get(1)?,
            qty: Qty(r.get(2)?),
            total: Money(r.get(3)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Newest first, in the order they were saved whatever the PC clock said.
pub fn sales_on(conn: &Connection, date: NaiveDate) -> Result<Vec<SaleHead>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.number, s.created_at, u.name, s.total,
                EXISTS (SELECT 1 FROM sale_return b WHERE b.sale_id = s.id AND b.kind = 'void'),
                (SELECT coalesce(sum(b.total), 0) FROM sale_return b WHERE b.sale_id = s.id),
                EXISTS (SELECT 1 FROM payment p WHERE p.sale_id = s.id AND p.pending = 1)
         FROM sale s JOIN user u ON u.id = s.user_id
         WHERE s.business_date = ?1 ORDER BY s.rowid DESC",
    )?;
    let mut rows = stmt.query([key(date)])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(SaleHead {
            id: r.get(0)?,
            number: r.get(1)?,
            created_at: parse_time(&r.get::<_, String>(2)?)?,
            cashier: r.get(3)?,
            total: Money(r.get(4)?),
            voided: r.get(5)?,
            refunded: Money(r.get(6)?),
            pending: r.get(7)?,
            blind: false,
        });
    }
    let mut stmt = conn.prepare(
        "SELECT b.id, b.number, b.created_at, u.name, b.total
         FROM sale_return b JOIN user u ON u.id = b.user_id
         WHERE b.business_date = ?1 AND b.sale_id IS NULL",
    )?;
    let mut rows = stmt.query([key(date)])?;
    let sales = found.len();
    while let Some(r) = rows.next()? {
        found.push(SaleHead {
            id: r.get(0)?,
            number: r.get(1)?,
            created_at: parse_time(&r.get::<_, String>(2)?)?,
            cashier: r.get(3)?,
            total: Money(-r.get::<_, i64>(4)?),
            voided: false,
            refunded: Money(0),
            pending: false,
            blind: true,
        });
    }
    if found.len() > sales {
        // Ids are made in order of time, so they place the two kinds together.
        found.sort_by(|a, b| b.id.cmp(&a.id));
    }
    Ok(found)
}

/// Goods sold, then goods that came back.
pub fn lines_on(conn: &Connection, date: NaiveDate) -> Result<Vec<SoldLine>, DataError> {
    let mut found = Vec::new();
    for query in [
        "SELECT s.number, s.created_at, u.name, i.name, i.unit_name, i.qty_milli,
                i.unit_price, i.subtotal, i.cost, NULL, NULL,
                i.discount + i.note_discount, i.tax
         FROM sale s JOIN user u ON u.id = s.user_id JOIN sale_item i ON i.sale_id = s.id
         WHERE s.business_date = ?1 ORDER BY s.rowid, i.line_no",
        "SELECT b.number, b.created_at, u.name, r.name, r.unit_name, -r.qty_milli,
                r.unit_price, -r.amount,
                CASE WHEN r.restocked THEN -r.cost WHEN r.cost IS NOT NULL THEN 0 END,
                b.kind, b.reason,
                -coalesce((i.discount + i.note_discount) * r.qty_milli / i.qty_milli, 0), -r.tax
         FROM sale_return b
         JOIN user u ON u.id = b.user_id
         JOIN sale_return_item r ON r.return_id = b.id
         LEFT JOIN sale_item i ON i.id = r.sale_item_id
         WHERE b.business_date = ?1 ORDER BY b.rowid, r.rowid",
    ] {
        let mut stmt = conn.prepare(query)?;
        let mut rows = stmt.query([key(date)])?;
        while let Some(r) = rows.next()? {
            let kind: Option<String> = r.get(9)?;
            found.push(SoldLine {
                correction: match kind.as_deref() {
                    None => None,
                    Some("void") => Some((ReturnKind::Void, r.get(10)?)),
                    Some(_) => Some((ReturnKind::Return, r.get(10)?)),
                },
                number: r.get(0)?,
                created_at: parse_time(&r.get::<_, String>(1)?)?,
                cashier: r.get(2)?,
                name: r.get(3)?,
                unit_name: r.get(4)?,
                qty: Qty(r.get(5)?),
                unit_price: Money(r.get(6)?),
                subtotal: Money(r.get(7)?),
                cost: r.get::<_, Option<i64>>(8)?.map(Money),
                discount: Money(r.get(11)?),
                tax: Money(r.get(12)?),
            });
        }
    }
    Ok(found)
}
