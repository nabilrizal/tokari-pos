//! What was sold, and what the goods on hand are worth. Everything is added up
//! from the notes themselves, so that the reports agree with each other.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{Connection, Row};
use tokari_domain::{ByMethod, Method, Money, Qty, UnitCost, line_cost};

use crate::returns::ReturnKind;
use crate::sales::{parse_time, stamp};
use crate::stock::MoveKind;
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

/// Business days, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl From<NaiveDate> for Range {
    fn from(day: NaiveDate) -> Range {
        Range { from: day, to: day }
    }
}

impl Range {
    pub(crate) fn keys(&self) -> (String, String) {
        (self.from.to_string(), self.to.to_string())
    }
}

/// What a set of lines comes to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sums {
    /// Without the cancelled ones; 0 where only lines are grouped.
    pub notes: i64,
    /// In base units.
    pub qty: Qty,
    pub total: Money,
    /// VAT held in the total.
    pub tax: Money,
    /// Of the lines whose cost is known.
    pub cost: Money,
    /// Turnover less tax and cost, of the lines whose cost is known.
    pub profit: Money,
    /// Turnover of the lines whose cost is not.
    pub without_cost: Money,
    pub discounts: Money,
}

impl Sums {
    pub fn add(&mut self, other: &Sums) {
        self.take(other, 1);
    }

    fn take(&mut self, other: &Sums, sign: i64) {
        self.notes += sign * other.notes;
        self.qty.0 += sign * other.qty.0;
        self.total.0 += sign * other.total.0;
        self.tax.0 += sign * other.tax.0;
        self.cost.0 += sign * other.cost.0;
        self.profit.0 += sign * other.profit.0;
        self.without_cost.0 += sign * other.without_cost.0;
        self.discounts.0 += sign * other.discounts.0;
    }
}

/// Columns of [`Sums`] over sale lines `i`, for [`read_lines`].
const SOLD: &str = "coalesce(sum(i.qty_milli * i.factor_milli / 1000), 0),
    coalesce(sum(i.subtotal), 0), coalesce(sum(i.tax), 0), coalesce(sum(i.cost), 0),
    coalesce(sum(i.subtotal - i.tax - i.cost), 0),
    coalesce(sum(CASE WHEN i.cost IS NULL THEN i.subtotal END), 0),
    coalesce(sum(i.discount + i.note_discount), 0)";

/// The same over lines `r` that came back, of the sale line `i` if there is one.
/// Goods written off keep their cost.
const BACK: &str = "coalesce(sum(r.qty_milli * r.factor_milli / 1000), 0),
    coalesce(sum(r.amount), 0), coalesce(sum(r.tax), 0),
    coalesce(sum(CASE WHEN r.restocked THEN r.cost END), 0),
    coalesce(sum(r.amount - r.tax - CASE WHEN r.restocked THEN r.cost
                                    WHEN r.cost IS NOT NULL THEN 0 END), 0),
    coalesce(sum(CASE WHEN r.cost IS NULL THEN r.amount END), 0),
    coalesce(sum((i.discount + i.note_discount) * r.qty_milli / i.qty_milli), 0)";

const SALE_LINES: &str = "FROM sale s JOIN sale_item i ON i.sale_id = s.id
    WHERE s.business_date BETWEEN ?1 AND ?2";
const BACK_LINES: &str = "FROM sale_return s JOIN sale_return_item r ON r.return_id = s.id
    LEFT JOIN sale_item i ON i.id = r.sale_item_id
    WHERE s.business_date BETWEEN ?1 AND ?2";

/// Reads seven columns from `at` on.
fn read_lines(r: &Row, at: usize) -> rusqlite::Result<Sums> {
    Ok(Sums {
        notes: 0,
        qty: Qty(r.get(at)?),
        total: Money(r.get(at + 1)?),
        tax: Money(r.get(at + 2)?),
        cost: Money(r.get(at + 3)?),
        profit: Money(r.get(at + 4)?),
        without_cost: Money(r.get(at + 5)?),
        discounts: Money(r.get(at + 6)?),
    })
}

/// How notes are put together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Of the day in the shop, which is so many minutes ahead of UTC.
    Hour {
        offset: i32,
    },
    Day,
    Month,
    Cashier,
    All,
}

impl Group {
    /// Of a sale or a return `s`.
    fn key(self) -> String {
        match self {
            Group::Hour { offset } => {
                format!("strftime('%H', s.created_at, '{offset:+} minutes')")
            }
            Group::Day => "s.business_date".into(),
            Group::Month => "substr(s.business_date, 1, 7)".into(),
            Group::Cashier => "s.user_id".into(),
            Group::All => "''".into(),
        }
    }
}

/// By key: two digits of an hour, a date, a month, or the id of a user. Goods
/// that came back count where they came back.
pub fn grouped(
    conn: &Connection,
    range: impl Into<Range>,
    group: Group,
) -> Result<BTreeMap<String, Sums>, DataError> {
    let (keys, by) = (range.into().keys(), group.key());
    let mut found: BTreeMap<String, Sums> = BTreeMap::new();
    for (head, lines, columns, sign) in [
        ("count(*)", SALE_LINES, SOLD, 1),
        (
            "count(CASE WHEN s.kind = 'void' THEN 1 END)",
            BACK_LINES,
            BACK,
            -1,
        ),
    ] {
        let table = if sign > 0 { "sale" } else { "sale_return" };
        // The heads hold what no line does: how many there are, and rounding.
        let mut stmt = conn.prepare(&format!(
            "SELECT {by}, {head}, sum(s.rounding) FROM {table} s
             WHERE s.business_date BETWEEN ?1 AND ?2 GROUP BY 1"
        ))?;
        let mut rows = stmt.query((&keys.0, &keys.1))?;
        while let Some(r) = rows.next()? {
            let rounding = Money(r.get(2)?);
            let head = Sums {
                notes: r.get(1)?,
                total: rounding,
                profit: rounding,
                ..Default::default()
            };
            found.entry(r.get(0)?).or_default().take(&head, sign);
        }
        let mut stmt = conn.prepare(&format!("SELECT {by}, {columns} {lines} GROUP BY 1"))?;
        let mut rows = stmt.query((&keys.0, &keys.1))?;
        while let Some(r) = rows.next()? {
            let sums = read_lines(r, 1)?;
            found.entry(r.get(0)?).or_default().take(&sums, sign);
        }
    }
    Ok(found)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductSums {
    pub product_id: String,
    pub name: String,
    pub unit_name: String,
    pub category: String,
    pub brand: String,
    pub sums: Sums,
}

/// Every product sold or brought back. Cash rounding belongs to no product; see
/// [`rounding`].
pub fn by_product(
    conn: &Connection,
    range: impl Into<Range>,
) -> Result<Vec<ProductSums>, DataError> {
    let keys = range.into().keys();
    let mut units: HashMap<String, Sums> = HashMap::new();
    for (unit, lines, columns, sign) in [
        ("i.product_unit_id", SALE_LINES, SOLD, 1),
        ("r.product_unit_id", BACK_LINES, BACK, -1),
    ] {
        let mut stmt = conn.prepare(&format!("SELECT {unit}, {columns} {lines} GROUP BY 1"))?;
        let mut rows = stmt.query((&keys.0, &keys.1))?;
        while let Some(r) = rows.next()? {
            let sums = read_lines(r, 1)?;
            units.entry(r.get(0)?).or_default().take(&sums, sign);
        }
    }
    let mut stmt = conn.prepare(
        "SELECT p.id, p.name, b.name, p.category, p.brand FROM product_unit u
         JOIN product p ON p.id = u.product_id
         JOIN product_unit b ON b.product_id = p.id AND b.is_base = 1 WHERE u.id = ?1",
    )?;
    let mut found: BTreeMap<String, ProductSums> = BTreeMap::new();
    for (unit, sums) in units {
        let row = stmt.query_row([unit], |r| {
            Ok(ProductSums {
                product_id: r.get(0)?,
                name: r.get(1)?,
                unit_name: r.get(2)?,
                category: r.get(3)?,
                brand: r.get(4)?,
                sums: Sums::default(),
            })
        })?;
        let id = row.product_id.clone();
        found.entry(id).or_insert(row).sums.add(&sums);
    }
    Ok(found.into_values().collect())
}

/// What cash rounding added.
pub fn rounding(conn: &Connection, range: impl Into<Range>) -> Result<Money, DataError> {
    Ok(conn.query_row(
        "SELECT (SELECT coalesce(sum(rounding), 0) FROM sale
                 WHERE business_date BETWEEN ?1 AND ?2)
              - (SELECT coalesce(sum(rounding), 0) FROM sale_return
                 WHERE business_date BETWEEN ?1 AND ?2)",
        range.into().keys(),
        |r| Ok(Money(r.get(0)?)),
    )?)
}

/// Net turnover by how it was paid.
pub fn methods(conn: &Connection, range: impl Into<Range>) -> Result<ByMethod, DataError> {
    let (from, to) = range.into().keys();
    let mut sums = sales::by_method(conn, "business_date", (&from, &to))?;
    for (method, amount) in returns::by_method(conn, "business_date", (&from, &to))?.used() {
        sums.add(method, Money(-amount.0));
    }
    Ok(sums)
}

pub fn summary(conn: &Connection, range: impl Into<Range>) -> Result<DaySummary, DataError> {
    let range = range.into();
    let (from, to) = range.keys();
    let all = grouped(conn, range, Group::All)?;
    let sums = all.into_values().next().unwrap_or_default();
    let (refunds, voids, returns) = conn.query_row(
        "SELECT coalesce(sum(total), 0), count(CASE WHEN kind = 'void' THEN 1 END),
                count(CASE WHEN kind = 'return' THEN 1 END)
         FROM sale_return WHERE business_date BETWEEN ?1 AND ?2",
        [&from, &to],
        |r| Ok((Money(r.get(0)?), r.get(1)?, r.get(2)?)),
    )?;
    Ok(DaySummary {
        total: sums.total,
        sales: sums.notes,
        qty: sums.qty,
        profit: sums.profit,
        discounts: sums.discounts,
        tax: sums.tax,
        without_cost: sums.without_cost,
        refunds,
        voids,
        returns,
        methods: methods(conn, range)?,
        debts: customers::paid_by_method(conn, "business_date", (&from, &to))?,
    })
}

/// Which notes make up a figure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    All,
    Hour {
        hour: String,
        offset: i32,
    },
    Cashier(String),
    Method(Method),
    Product(String),
    Category(String),
    Brand(String),
    /// Cancelled, returned, or discounted by this user.
    Watched(String),
}

/// A note, or goods that came back, with its part of the figure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// `None` for a sale.
    pub kind: Option<ReturnKind>,
    /// The sale it is or came from.
    pub sale_id: Option<String>,
    pub number: String,
    pub at: DateTime<Utc>,
    pub cashier: String,
    /// Negative for what came back.
    pub amount: Money,
    /// `None` when it cannot be told for this part, or no cost was known.
    pub profit: Option<Money>,
}

/// Newest first, at most `limit`.
pub fn entries(
    conn: &Connection,
    range: impl Into<Range>,
    filter: &Filter,
    limit: usize,
) -> Result<Vec<Entry>, DataError> {
    let (from, to) = range.into().keys();
    let products = |column: &str| {
        format!(
            "{{}}.product_unit_id IN (SELECT u.id FROM product_unit u
             JOIN product p ON p.id = u.product_id WHERE p.{column} = ?3)"
        )
    };
    // What a note has to be, and which of its lines count.
    let (note, line, value) = match filter {
        Filter::All => ("?3 = ''".into(), None, String::new()),
        Filter::Hour { hour, offset } => (
            format!("{} = ?3", Group::Hour { offset: *offset }.key()),
            None,
            hour.clone(),
        ),
        Filter::Cashier(id) => ("s.user_id = ?3".into(), None, id.clone()),
        Filter::Watched(id) => ("s.user_id = ?3 AND {watched}".into(), None, id.clone()),
        Filter::Method(m) => ("1".into(), None, m.code().to_string()),
        Filter::Product(id) => ("1".into(), Some(products("id")), id.clone()),
        Filter::Category(name) => ("1".into(), Some(products("category")), name.clone()),
        Filter::Brand(name) => ("1".into(), Some(products("brand")), name.clone()),
    };
    let by_method = matches!(filter, Filter::Method(_));
    let mut found = Vec::new();
    for sold in [true, false] {
        let (table, items, head, i, sums, pays) = match sold {
            true => (
                "sale",
                "sale_item i",
                "i.sale_id",
                "i",
                "sum(i.subtotal), sum(i.subtotal - i.tax - i.cost)",
                "payment p WHERE p.sale_id",
            ),
            false => (
                "sale_return",
                "sale_return_item r",
                "r.return_id",
                "r",
                "sum(r.amount), sum(r.amount - r.tax - CASE WHEN r.restocked THEN r.cost
                                               WHEN r.cost IS NOT NULL THEN 0 END)",
                "return_payment p WHERE p.return_id",
            ),
        };
        let watched = match sold {
            true => {
                "EXISTS (SELECT 1 FROM sale_item i WHERE i.sale_id = s.id
                          AND i.discount + i.note_discount > 0)"
            }
            false => "1",
        };
        let counts = line
            .as_ref()
            .map_or("1".to_string(), |l| l.replace("{}", i));
        let (amount, profit) = sums.split_once(", ").unwrap_or_default();
        let of_lines =
            |sum: &str| format!("(SELECT {sum} FROM {items} WHERE {head} = s.id AND {counts})");
        let paid = format!("(SELECT sum(p.amount) FROM {pays} = s.id AND p.method = ?3)");
        let (amount, profit) = match (&line, by_method) {
            (Some(_), _) => (of_lines(amount), of_lines(profit)),
            (None, true) => (paid.clone(), "NULL".into()),
            (None, false) => (
                "s.total".into(),
                format!("s.rounding + {}", of_lines(profit)),
            ),
        };
        let kind = if sold {
            "NULL, s.id"
        } else {
            "s.kind, s.sale_id"
        };
        let note = note.replace("{watched}", watched);
        let mut stmt = conn.prepare(&format!(
            "SELECT * FROM (
               SELECT s.id, {kind}, s.number, s.created_at, w.name, {amount} AS amount, {profit}
               FROM {table} s JOIN user w ON w.id = s.user_id
               WHERE s.business_date BETWEEN ?1 AND ?2 AND {note}
               ORDER BY s.business_date DESC, s.rowid DESC)
             WHERE amount IS NOT NULL LIMIT ?4"
        ))?;
        let mut rows = stmt.query((&from, &to, &value, limit.min(i64::MAX as usize) as i64))?;
        let sign = if sold { 1 } else { -1 };
        while let Some(r) = rows.next()? {
            found.push(Entry {
                id: r.get(0)?,
                kind: r.get::<_, Option<String>>(1)?.map(|k| match k.as_str() {
                    "void" => ReturnKind::Void,
                    _ => ReturnKind::Return,
                }),
                sale_id: r.get(2)?,
                number: r.get(3)?,
                at: parse_time(&r.get::<_, String>(4)?)?,
                cashier: r.get(5)?,
                amount: Money(sign * r.get::<_, i64>(6)?),
                profit: r.get::<_, Option<i64>>(7)?.map(|n| Money(sign * n)),
            });
        }
    }
    found.sort_by(|a, b| b.id.cmp(&a.id));
    found.truncate(limit);
    Ok(found)
}

/// What is on hand of a product and what it is worth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worth {
    pub product_id: String,
    pub name: String,
    pub category: String,
    pub unit_name: String,
    pub qty: Qty,
    /// `None` if it was not known.
    pub average: Option<UnitCost>,
}

impl Worth {
    pub fn value(&self) -> Result<Option<Money>, DataError> {
        Ok(self
            .average
            .map(|cost| line_cost(cost, self.qty))
            .transpose()?)
    }
}

/// Now, or as it was just before `end`.
pub fn stock_worth(conn: &Connection, end: Option<DateTime<Utc>>) -> Result<Vec<Worth>, DataError> {
    let (qty, average, join) = match end {
        None => ("p.stock_milli", "p.avg_cost_e4", "AND ?1 = ''"),
        Some(_) => (
            "m.balance_milli",
            "m.average_e4",
            "JOIN stock_move m ON m.rowid = (SELECT x.rowid FROM stock_move x
               WHERE x.product_id = p.id AND x.at < ?1 ORDER BY x.at DESC, x.rowid DESC LIMIT 1)",
        ),
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT p.id, p.name, p.category, u.name, {qty}, {average}
         FROM product p JOIN product_unit u ON u.product_id = p.id AND u.is_base = 1 {join}
         WHERE {qty} <> 0 ORDER BY p.name COLLATE NOCASE"
    ))?;
    let rows = stmt.query_map([end.map(stamp).unwrap_or_default()], |r| {
        Ok(Worth {
            product_id: r.get(0)?,
            name: r.get(1)?,
            category: r.get(2)?,
            unit_name: r.get(3)?,
            qty: Qty(r.get(4)?),
            average: r.get::<_, Option<i64>>(5)?.map(UnitCost),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A stock move that went straight to profit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adjustment {
    pub at: DateTime<Utc>,
    pub product_id: String,
    pub name: String,
    pub kind: MoveKind,
    pub reason: String,
    pub qty: Qty,
    /// Negative is a loss.
    pub amount: Money,
    pub user: String,
}

/// From `start` until just before `end`, newest first.
pub fn adjustments(
    conn: &Connection,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Vec<Adjustment>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT m.at, p.id, p.name, m.kind, m.reason, m.qty_milli, m.adjust, u.name
         FROM stock_move m JOIN product p ON p.id = m.product_id JOIN user u ON u.id = m.user_id
         WHERE m.adjust <> 0 AND m.at >= ?1 AND m.at < ?2 ORDER BY m.at DESC, m.rowid DESC",
    )?;
    let mut rows = stmt.query([stamp(start), stamp(end)])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        found.push(Adjustment {
            at: parse_time(&r.get::<_, String>(0)?)?,
            product_id: r.get(1)?,
            name: r.get(2)?,
            kind: MoveKind::from_code(&r.get::<_, String>(3)?),
            reason: r.get(4)?,
            qty: Qty(r.get(5)?),
            amount: Money(r.get(6)?),
            user: r.get(7)?,
        });
    }
    Ok(found)
}

/// What one user cancelled and took back, and how often they opened the drawer
/// without a sale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Watch {
    pub voids: i64,
    pub voided: Money,
    pub returns: i64,
    pub returned: Money,
    pub drawer: i64,
}

/// By user id. The drawer is counted from `start` until just before `end`.
pub fn watch(
    conn: &Connection,
    range: impl Into<Range>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<BTreeMap<String, Watch>, DataError> {
    let mut found: BTreeMap<String, Watch> = BTreeMap::new();
    let mut stmt = conn.prepare(
        "SELECT user_id, kind, count(*), sum(total) FROM sale_return
         WHERE business_date BETWEEN ?1 AND ?2 GROUP BY 1, 2",
    )?;
    let mut rows = stmt.query(range.into().keys())?;
    while let Some(r) = rows.next()? {
        let user = found.entry(r.get(0)?).or_default();
        let (n, amount) = (r.get(2)?, Money(r.get(3)?));
        match r.get::<_, String>(1)?.as_str() {
            "void" => (user.voids, user.voided) = (n, amount),
            _ => (user.returns, user.returned) = (n, amount),
        }
    }
    let mut stmt = conn.prepare(
        "SELECT user_id, count(*) FROM audit_log
         WHERE action = 'drawer.opened' AND at >= ?1 AND at < ?2 AND user_id IS NOT NULL
         GROUP BY 1",
    )?;
    let mut rows = stmt.query([stamp(start), stamp(end)])?;
    while let Some(r) = rows.next()? {
        found.entry(r.get(0)?).or_default().drawer = r.get(1)?;
    }
    Ok(found)
}

/// Most pieces sold first; the larger turnover wins a tie.
pub fn best_sellers(
    conn: &Connection,
    range: impl Into<Range>,
    limit: usize,
) -> Result<Vec<BestSeller>, DataError> {
    // With max(), SQLite takes the other columns from the row holding it, which
    // here is the latest sale and so the latest name.
    let mut stmt = conn.prepare(
        "SELECT name, unit_name, sum(qty), sum(amount), max(latest) FROM (
           SELECT i.product_unit_id AS unit, i.name, i.unit_name, i.qty_milli AS qty,
                  i.qty_milli * i.factor_milli AS pieces, i.subtotal AS amount, s.rowid AS latest
           FROM sale s JOIN sale_item i ON i.sale_id = s.id
           WHERE s.business_date BETWEEN ?1 AND ?2
           UNION ALL
           SELECT r.product_unit_id, r.name, r.unit_name, -r.qty_milli,
                  -r.qty_milli * r.factor_milli, -r.amount, 0
           FROM sale_return b
           JOIN sale_return_item r ON r.return_id = b.id
           WHERE b.business_date BETWEEN ?1 AND ?2)
         GROUP BY unit HAVING sum(qty) > 0
         ORDER BY sum(pieces) DESC, sum(amount) DESC, name LIMIT ?3",
    )?;
    let (from, to) = range.into().keys();
    let rows = stmt.query_map((from, to, limit as i64), |r| {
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
pub fn sales_on(conn: &Connection, range: impl Into<Range>) -> Result<Vec<SaleHead>, DataError> {
    let keys = range.into().keys();
    let mut stmt = conn.prepare(
        "SELECT s.id, s.number, s.created_at, u.name, s.total,
                EXISTS (SELECT 1 FROM sale_return b WHERE b.sale_id = s.id AND b.kind = 'void'),
                (SELECT coalesce(sum(b.total), 0) FROM sale_return b WHERE b.sale_id = s.id),
                EXISTS (SELECT 1 FROM payment p WHERE p.sale_id = s.id AND p.pending = 1)
         FROM sale s JOIN user u ON u.id = s.user_id
         WHERE s.business_date BETWEEN ?1 AND ?2 ORDER BY s.rowid DESC",
    )?;
    let mut rows = stmt.query((&keys.0, &keys.1))?;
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
         WHERE b.business_date BETWEEN ?1 AND ?2 AND b.sale_id IS NULL",
    )?;
    let mut rows = stmt.query((&keys.0, &keys.1))?;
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
pub fn lines_on(conn: &Connection, range: impl Into<Range>) -> Result<Vec<SoldLine>, DataError> {
    let keys = range.into().keys();
    let mut found = Vec::new();
    for query in [
        "SELECT s.number, s.created_at, u.name, i.name, i.unit_name, i.qty_milli,
                i.unit_price, i.subtotal, i.cost, NULL, NULL,
                i.discount + i.note_discount, i.tax
         FROM sale s JOIN user u ON u.id = s.user_id JOIN sale_item i ON i.sale_id = s.id
         WHERE s.business_date BETWEEN ?1 AND ?2 ORDER BY s.rowid, i.line_no",
        "SELECT b.number, b.created_at, u.name, r.name, r.unit_name, -r.qty_milli,
                r.unit_price, -r.amount,
                CASE WHEN r.restocked THEN -r.cost WHEN r.cost IS NOT NULL THEN 0 END,
                b.kind, b.reason,
                -coalesce((i.discount + i.note_discount) * r.qty_milli / i.qty_milli, 0), -r.tax
         FROM sale_return b
         JOIN user u ON u.id = b.user_id
         JOIN sale_return_item r ON r.return_id = b.id
         LEFT JOIN sale_item i ON i.id = r.sale_item_id
         WHERE b.business_date BETWEEN ?1 AND ?2 ORDER BY b.rowid, r.rowid",
    ] {
        let mut stmt = conn.prepare(query)?;
        let mut rows = stmt.query((&keys.0, &keys.1))?;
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
