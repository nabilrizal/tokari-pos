use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params_from_iter};
use tokari_domain::{Money, Qty, Typed, UnitCost};
use uuid::Uuid;

use crate::DataError;

/// `barcode` must already be normalized.
#[derive(Debug, Clone)]
pub struct ProductInput {
    pub name: String,
    pub price: Money,
    pub barcode: Option<String>,
}

/// A larger unit holding `size` base units, such as a box of 40.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInput {
    pub name: String,
    pub size: u32,
    pub price: Money,
    pub barcode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRow {
    pub unit_id: String,
    pub name: String,
    pub size: u32,
    pub price: Money,
    pub barcode: Option<String>,
}

/// A product with its base unit, its larger unit if any, and its stock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductRow {
    pub product_id: String,
    pub unit_id: String,
    pub name: String,
    pub price: Money,
    pub barcode: Option<String>,
    pub pack: Option<PackRow>,
    /// Whether stock is being counted; until then `stock` means nothing.
    pub tracked: bool,
    pub stock: Qty,
    pub min_stock: Qty,
    pub average: Option<UnitCost>,
    /// Other names people use for it, separated by commas.
    pub alias: String,
    /// Has a button on the sale screen.
    pub quick: bool,
}

impl ProductRow {
    /// Run out, or at or under the minimum.
    pub fn is_low(&self) -> bool {
        self.tracked && self.stock <= self.min_stock
    }
}

const SELECT: &str = "SELECT p.id, u.id, p.name, u.sell_price, b.barcode,
           k.id, k.name, k.factor_milli, k.sell_price, kb.barcode,
           p.track_stock, p.stock_milli, p.min_stock_milli, p.avg_cost_e4,
           p.alias, p.quick_pos IS NOT NULL
    FROM product p
    JOIN product_unit u ON u.product_id = p.id AND u.is_base = 1
    LEFT JOIN product_barcode b ON b.product_unit_id = u.id
    LEFT JOIN product_unit k ON k.product_id = p.id AND k.is_base = 0 AND k.archived = 0
    LEFT JOIN product_barcode kb ON kb.product_unit_id = k.id
    WHERE p.archived = 0";

fn from_row(row: &Row) -> rusqlite::Result<ProductRow> {
    let pack = match row.get::<_, Option<String>>(5)? {
        Some(unit_id) => Some(PackRow {
            unit_id,
            name: row.get(6)?,
            size: (row.get::<_, i64>(7)? / 1000) as u32,
            price: Money(row.get(8)?),
            barcode: row.get(9)?,
        }),
        None => None,
    };
    Ok(ProductRow {
        product_id: row.get(0)?,
        unit_id: row.get(1)?,
        name: row.get(2)?,
        price: Money(row.get(3)?),
        barcode: row.get(4)?,
        pack,
        tracked: row.get(10)?,
        stock: Qty(row.get(11)?),
        min_stock: Qty(row.get(12)?),
        average: row.get::<_, Option<i64>>(13)?.map(UnitCost),
        alias: row.get(14)?,
        quick: row.get(15)?,
    })
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn get(conn: &Connection, product_id: &str) -> Result<ProductRow, DataError> {
    conn.query_row(&format!("{SELECT} AND p.id = ?1"), [product_id], from_row)
        .optional()?
        .ok_or(DataError::NotFound)
}

fn ensure_barcode_free(
    conn: &Connection,
    barcode: Option<&str>,
    product_id: &str,
) -> Result<(), DataError> {
    if let Some(code) = barcode
        && find_by_barcode(conn, code)?.is_some_and(|p| p.product_id != product_id)
    {
        return Err(DataError::DuplicateBarcode);
    }
    Ok(())
}

fn set_barcode(conn: &Connection, unit_id: &str, barcode: Option<&str>) -> Result<(), DataError> {
    conn.execute(
        "DELETE FROM product_barcode WHERE product_unit_id = ?1",
        [unit_id],
    )?;
    if let Some(code) = barcode {
        conn.execute(
            "INSERT INTO product_barcode (barcode, product_unit_id) VALUES (?1, ?2)",
            [code, unit_id],
        )?;
    }
    Ok(())
}

pub fn insert(
    conn: &Connection,
    input: &ProductInput,
    now: DateTime<Utc>,
) -> Result<ProductRow, DataError> {
    let product_id = Uuid::now_v7().to_string();
    let unit_id = Uuid::now_v7().to_string();
    ensure_barcode_free(conn, input.barcode.as_deref(), &product_id)?;
    conn.execute(
        "INSERT INTO product (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
        (&product_id, &input.name, stamp(now)),
    )?;
    conn.execute(
        "INSERT INTO product_unit (id, product_id, name, factor_milli, is_base, sell_price)
         VALUES (?1, ?2, 'pcs', 1000, 1, ?3)",
        (&unit_id, &product_id, input.price.0),
    )?;
    set_barcode(conn, &unit_id, input.barcode.as_deref())?;
    get(conn, &product_id)
}

pub fn update(
    conn: &Connection,
    product_id: &str,
    input: &ProductInput,
    now: DateTime<Utc>,
) -> Result<ProductRow, DataError> {
    let current = get(conn, product_id)?;
    ensure_barcode_free(conn, input.barcode.as_deref(), product_id)?;
    if let Some(pack) = &current.pack
        && input.barcode.is_some()
        && input.barcode == pack.barcode
    {
        return Err(DataError::DuplicateBarcode);
    }
    conn.execute(
        "UPDATE product SET name = ?2, updated_at = ?3 WHERE id = ?1",
        (product_id, &input.name, stamp(now)),
    )?;
    conn.execute(
        "UPDATE product_unit SET sell_price = ?2 WHERE id = ?1",
        (&current.unit_id, input.price.0),
    )?;
    set_barcode(conn, &current.unit_id, input.barcode.as_deref())?;
    get(conn, product_id)
}

pub fn archive(conn: &Connection, product_id: &str, now: DateTime<Utc>) -> Result<(), DataError> {
    let changed = conn.execute(
        "UPDATE product SET archived = 1, updated_at = ?2 WHERE id = ?1 AND archived = 0",
        (product_id, stamp(now)),
    )?;
    if changed == 0 {
        return Err(DataError::NotFound);
    }
    Ok(())
}

/// Sets, replaces, or removes the larger unit. A unit that has been sold is
/// kept, so old notes stay whole.
pub fn set_pack(
    conn: &Connection,
    product_id: &str,
    pack: Option<&PackInput>,
) -> Result<(), DataError> {
    let current = get(conn, product_id)?;
    let Some(pack) = pack else {
        if let Some(old) = &current.pack {
            set_barcode(conn, &old.unit_id, None)?;
            conn.execute(
                "UPDATE product_unit SET archived = 1 WHERE id = ?1",
                [&old.unit_id],
            )?;
        }
        return Ok(());
    };
    let code = pack.barcode.as_deref();
    ensure_barcode_free(conn, code, product_id)?;
    if code.is_some() && code == current.barcode.as_deref() {
        return Err(DataError::DuplicateBarcode);
    }
    let factor = i64::from(pack.size) * 1000;
    let unit_id = match current.pack {
        Some(old) => {
            conn.execute(
                "UPDATE product_unit SET name = ?2, factor_milli = ?3, sell_price = ?4
                 WHERE id = ?1",
                (&old.unit_id, &pack.name, factor, pack.price.0),
            )?;
            old.unit_id
        }
        None => {
            let id = Uuid::now_v7().to_string();
            conn.execute(
                "INSERT INTO product_unit (id, product_id, name, factor_milli, is_base, sell_price)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                (&id, product_id, &pack.name, factor, pack.price.0),
            )?;
            id
        }
    };
    set_barcode(conn, &unit_id, code)
}

pub fn set_min_stock(conn: &Connection, product_id: &str, min: Qty) -> Result<(), DataError> {
    conn.execute(
        "UPDATE product SET min_stock_milli = ?2 WHERE id = ?1",
        (product_id, min.0),
    )?;
    Ok(())
}

pub fn set_alias(conn: &Connection, product_id: &str, alias: &str) -> Result<(), DataError> {
    conn.execute(
        "UPDATE product SET alias = ?2 WHERE id = ?1",
        (product_id, alias),
    )?;
    Ok(())
}

/// Gives the product a button after the others, or takes it away.
pub fn set_quick(conn: &Connection, product_id: &str, quick: bool) -> Result<(), DataError> {
    conn.execute(
        "UPDATE product SET quick_pos = CASE WHEN ?2 THEN
           coalesce(quick_pos, (SELECT coalesce(max(quick_pos), 0) + 1 FROM product)) END
         WHERE id = ?1",
        (product_id, quick),
    )?;
    Ok(())
}

/// Products with a button, in the order they were given one.
pub fn quick(conn: &Connection) -> Result<Vec<ProductRow>, DataError> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT} AND p.quick_pos IS NOT NULL ORDER BY p.quick_pos"
    ))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The product a barcode belongs to, and whether it is that of the larger unit.
pub fn find_unit(conn: &Connection, code: &str) -> Result<Option<(ProductRow, bool)>, DataError> {
    let found: Option<(String, bool)> = conn
        .query_row(
            "SELECT p.id, u.is_base = 0 FROM product_barcode b
             JOIN product_unit u ON u.id = b.product_unit_id AND u.archived = 0
             JOIN product p ON p.id = u.product_id AND p.archived = 0
             WHERE b.barcode = ?1",
            [code],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    found
        .map(|(id, is_pack)| get(conn, &id).map(|row| (row, is_pack)))
        .transpose()
}

pub fn find_by_barcode(conn: &Connection, code: &str) -> Result<Option<ProductRow>, DataError> {
    Ok(find_unit(conn, code)?.map(|(row, _)| row))
}

/// Tracked products that need buying, the shortest first.
pub fn low_stock(conn: &Connection, limit: usize) -> Result<Vec<ProductRow>, DataError> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT} AND p.track_stock = 1 AND p.stock_milli <= p.min_stock_milli
         ORDER BY p.stock_milli, p.name COLLATE NOCASE LIMIT ?1"
    ))?;
    let rows = stmt.query_map([limit as i64], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Products whose name or other names hold every word, in any order, or whose
/// barcode holds all that was typed. If none do, those with a name like it.
pub fn search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<ProductRow>, DataError> {
    let pattern = |text: &str| {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    };
    let words: Vec<String> = query.split_whitespace().map(pattern).collect();
    let named = |n: usize| {
        let n = n + 3;
        format!("(p.name LIKE ?{n} ESCAPE '\\' OR p.alias LIKE ?{n} ESCAPE '\\')")
    };
    let all_words = match words.len() {
        0 => "1".into(),
        n => (0..n).map(named).collect::<Vec<_>>().join(" AND "),
    };
    let mut stmt = conn.prepare(&format!(
        "{SELECT} AND (b.barcode LIKE ?1 ESCAPE '\\' OR kb.barcode LIKE ?1 ESCAPE '\\'
           OR ({all_words}))
         ORDER BY p.name COLLATE NOCASE LIMIT ?2"
    ))?;
    let mut args: Vec<Box<dyn ToSql>> = vec![Box::new(pattern(query)), Box::new(limit as i64)];
    args.extend(words.into_iter().map(|w| Box::new(w) as Box<dyn ToSql>));
    let rows = stmt.query_map(params_from_iter(args), from_row)?;
    let found: Vec<ProductRow> = rows.collect::<Result<_, _>>()?;
    match Typed::new(query).filter(|_| found.is_empty()) {
        Some(typed) => alike(conn, &typed, limit),
        None => Ok(found),
    }
}

/// The closest names first.
fn alike(conn: &Connection, typed: &Typed, limit: usize) -> Result<Vec<ProductRow>, DataError> {
    let mut stmt = conn.prepare("SELECT id, name, alias FROM product WHERE archived = 0")?;
    let mut rows = stmt.query([])?;
    let mut near: Vec<(usize, String, String)> = Vec::new();
    while let Some(r) = rows.next()? {
        let (name, alias): (String, String) = (r.get(1)?, r.get(2)?);
        if let Some(n) = typed.distance(&format!("{name} {alias}")) {
            near.push((n, name, r.get(0)?));
        }
    }
    near.sort();
    near.truncate(limit);
    near.iter().map(|(_, _, id)| get(conn, id)).collect()
}

/// Current price of a product that has not been archived.
pub fn price_of(conn: &Connection, product_id: &str) -> Result<Money, DataError> {
    Ok(get(conn, product_id)?.price)
}

/// Every product that has not been archived.
pub fn all(conn: &Connection) -> Result<Vec<ProductRow>, DataError> {
    let mut stmt = conn.prepare(SELECT)?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}
