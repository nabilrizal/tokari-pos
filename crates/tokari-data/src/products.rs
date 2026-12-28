use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, Row};
use tokari_domain::Money;
use uuid::Uuid;

use crate::DataError;

/// `barcode` must already be normalized.
#[derive(Debug, Clone)]
pub struct ProductInput {
    pub name: String,
    pub price: Money,
    pub barcode: Option<String>,
}

/// A product with its base unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductRow {
    pub product_id: String,
    pub unit_id: String,
    pub name: String,
    pub price: Money,
    pub barcode: Option<String>,
}

const SELECT: &str = "SELECT p.id, u.id, p.name, u.sell_price, b.barcode
    FROM product p
    JOIN product_unit u ON u.product_id = p.id AND u.is_base = 1
    LEFT JOIN product_barcode b ON b.product_unit_id = u.id
    WHERE p.archived = 0";

fn from_row(row: &Row) -> rusqlite::Result<ProductRow> {
    Ok(ProductRow {
        product_id: row.get(0)?,
        unit_id: row.get(1)?,
        name: row.get(2)?,
        price: Money(row.get(3)?),
        barcode: row.get(4)?,
    })
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn get(conn: &Connection, product_id: &str) -> Result<ProductRow, DataError> {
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

pub fn find_by_barcode(conn: &Connection, code: &str) -> Result<Option<ProductRow>, DataError> {
    Ok(conn
        .query_row(&format!("{SELECT} AND b.barcode = ?1"), [code], from_row)
        .optional()?)
}

pub fn search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<ProductRow>, DataError> {
    let escaped = query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let pattern = format!("%{escaped}%");
    let mut stmt = conn.prepare(&format!(
        "{SELECT} AND (p.name LIKE ?1 ESCAPE '\\' OR b.barcode LIKE ?1 ESCAPE '\\')
         ORDER BY p.name COLLATE NOCASE LIMIT ?2"
    ))?;
    let rows = stmt.query_map((pattern, limit as i64), from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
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
