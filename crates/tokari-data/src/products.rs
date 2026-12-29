use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params_from_iter};
use tokari_domain::{Money, Qty, Typed, UnitCost, shop_barcode};
use uuid::Uuid;

use crate::{DataError, settings};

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
    /// Name of the base unit.
    pub unit_name: String,
    pub traits: Traits,
    pub details: Details,
}

/// What happens when more is sold than is on record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WhenShort {
    Allow,
    #[default]
    Warn,
    Block,
}

impl WhenShort {
    pub const ALL: [WhenShort; 3] = [WhenShort::Warn, WhenShort::Allow, WhenShort::Block];

    fn code(self) -> &'static str {
        match self {
            WhenShort::Allow => "allow",
            WhenShort::Warn => "warn",
            WhenShort::Block => "block",
        }
    }

    fn from_code(code: &str) -> WhenShort {
        WhenShort::ALL
            .into_iter()
            .find(|w| w.code() == code)
            .unwrap_or_default()
    }
}

/// Where a product belongs. Empty is nowhere in particular.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    pub category: String,
    pub brand: String,
    pub shelf: String,
    pub when_short: WhenShort,
}

/// How a product is sold.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Traits {
    /// By weight, with decimals.
    pub weighed: bool,
    /// At a price typed each time.
    pub open_price: bool,
    /// Without VAT.
    pub tax_free: bool,
}

/// One unit of a product with all its barcodes, the main one first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitRow {
    pub id: String,
    pub name: String,
    /// Base units in it.
    pub size: u32,
    pub price: Money,
    pub is_base: bool,
    pub barcodes: Vec<String>,
}

/// `barcodes` must already be normalized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitInput {
    pub name: String,
    pub size: u32,
    pub price: Money,
    pub barcodes: Vec<String>,
}

impl ProductRow {
    /// Run out, or at or under the minimum.
    pub fn is_low(&self) -> bool {
        self.tracked && self.stock <= self.min_stock
    }
}

// `k` is the first of the larger units; the others are in `units`.
const SELECT: &str = "SELECT p.id, u.id, p.name, u.sell_price,
           (SELECT barcode FROM product_barcode WHERE product_unit_id = u.id AND extra = 0),
           k.id, k.name, k.factor_milli, k.sell_price,
           (SELECT barcode FROM product_barcode WHERE product_unit_id = k.id AND extra = 0),
           p.track_stock, p.stock_milli, p.min_stock_milli, p.avg_cost_e4,
           p.alias, p.quick_pos IS NOT NULL, u.name, p.weighed, p.open_price, p.tax_free,
           p.category, p.brand, p.shelf, p.when_short
    FROM product p
    JOIN product_unit u ON u.product_id = p.id AND u.is_base = 1
    LEFT JOIN product_unit k ON k.rowid = (SELECT min(x.rowid) FROM product_unit x
      WHERE x.product_id = p.id AND x.is_base = 0 AND x.archived = 0)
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
        unit_name: row.get(16)?,
        traits: Traits {
            weighed: row.get(17)?,
            open_price: row.get(18)?,
            tax_free: row.get(19)?,
        },
        details: Details {
            category: row.get(20)?,
            brand: row.get(21)?,
            shelf: row.get(22)?,
            when_short: WhenShort::from_code(&row.get::<_, String>(23)?),
        },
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

/// Which unit in use has this barcode.
fn owner(conn: &Connection, code: &str) -> Result<Option<String>, DataError> {
    Ok(conn
        .query_row(
            "SELECT u.id FROM product_barcode b
             JOIN product_unit u ON u.id = b.product_unit_id AND u.archived = 0
             JOIN product p ON p.id = u.product_id AND p.archived = 0
             WHERE b.barcode = ?1",
            [code],
            |r| r.get(0),
        )
        .optional()?)
}

fn put_barcode(conn: &Connection, unit_id: &str, code: &str, extra: bool) -> Result<(), DataError> {
    if owner(conn, code)?.is_some_and(|id| id != unit_id) {
        return Err(DataError::DuplicateBarcode);
    }
    conn.execute(
        "INSERT OR REPLACE INTO product_barcode (barcode, product_unit_id, extra)
         VALUES (?1, ?2, ?3)",
        (code, unit_id, extra),
    )?;
    Ok(())
}

/// A barcode in use and what it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code {
    pub barcode: String,
    pub product_id: String,
    /// Of the smallest unit.
    pub is_base: bool,
}

/// Every barcode in use.
pub fn codes(conn: &Connection) -> Result<Vec<Code>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT b.barcode, u.product_id, u.is_base FROM product_barcode b
         JOIN product_unit u ON u.id = b.product_unit_id AND u.archived = 0
         JOIN product p ON p.id = u.product_id AND p.archived = 0",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Code {
            barcode: r.get(0)?,
            product_id: r.get(1)?,
            is_base: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Replaces the main barcode and leaves the others.
fn set_barcode(conn: &Connection, unit_id: &str, barcode: Option<&str>) -> Result<(), DataError> {
    if let Some(code) = barcode
        && owner(conn, code)?.is_some_and(|id| id != unit_id)
    {
        return Err(DataError::DuplicateBarcode);
    }
    conn.execute(
        "DELETE FROM product_barcode WHERE product_unit_id = ?1 AND extra = 0",
        [unit_id],
    )?;
    barcode.map_or(Ok(()), |code| put_barcode(conn, unit_id, code, false))
}

/// Every unit in use, the base unit first.
pub fn units(conn: &Connection, product_id: &str) -> Result<Vec<UnitRow>, DataError> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, factor_milli, sell_price, is_base FROM product_unit
         WHERE product_id = ?1 AND archived = 0 ORDER BY is_base DESC, factor_milli, rowid",
    )?;
    let mut codes = conn.prepare_cached(
        "SELECT barcode FROM product_barcode WHERE product_unit_id = ?1 ORDER BY extra, rowid",
    )?;
    let mut rows = stmt.query([product_id])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        found.push(UnitRow {
            barcodes: codes
                .query_map([&id], |r| r.get(0))?
                .collect::<Result<_, _>>()?,
            id,
            name: r.get(1)?,
            size: (r.get::<_, i64>(2)? / 1000) as u32,
            price: Money(r.get(3)?),
            is_base: r.get(4)?,
        });
    }
    Ok(found)
}

/// Adds a larger unit, or changes the unit with `unit_id`. The base unit keeps
/// its size. The first barcode becomes the main one.
pub fn save_unit(
    conn: &Connection,
    product_id: &str,
    unit_id: Option<&str>,
    input: &UnitInput,
) -> Result<String, DataError> {
    let id = match unit_id {
        Some(id) => {
            let changed = conn.execute(
                "UPDATE product_unit SET name = ?3, sell_price = ?5,
                        factor_milli = CASE is_base WHEN 1 THEN factor_milli ELSE ?4 END
                 WHERE id = ?1 AND product_id = ?2 AND archived = 0",
                (
                    id,
                    product_id,
                    &input.name,
                    i64::from(input.size) * 1000,
                    input.price.0,
                ),
            )?;
            if changed == 0 {
                return Err(DataError::NotFound);
            }
            id.to_string()
        }
        None => insert_unit(conn, product_id, &input.name, input.size, input.price)?,
    };
    conn.execute(
        "DELETE FROM product_barcode WHERE product_unit_id = ?1",
        [&id],
    )?;
    for (n, code) in input.barcodes.iter().enumerate() {
        put_barcode(conn, &id, code, n > 0)?;
    }
    Ok(id)
}

fn insert_unit(
    conn: &Connection,
    product_id: &str,
    name: &str,
    size: u32,
    price: Money,
) -> Result<String, DataError> {
    let id = Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO product_unit (id, product_id, name, factor_milli, is_base, sell_price)
         VALUES (?1, ?2, ?3, ?4, 0, ?5)",
        (&id, product_id, name, i64::from(size) * 1000, price.0),
    )?;
    Ok(id)
}

/// Takes a larger unit out of use with its barcodes and prices. It is kept, so
/// that old notes stay whole.
pub fn archive_unit(conn: &Connection, unit_id: &str) -> Result<(), DataError> {
    let changed = conn.execute(
        "UPDATE product_unit SET archived = 1 WHERE id = ?1 AND is_base = 0 AND archived = 0",
        [unit_id],
    )?;
    if changed == 0 {
        return Err(DataError::NotFound);
    }
    conn.execute(
        "DELETE FROM product_barcode WHERE product_unit_id = ?1",
        [unit_id],
    )?;
    conn.execute(
        "DELETE FROM unit_price WHERE product_unit_id = ?1",
        [unit_id],
    )?;
    Ok(())
}

pub fn set_traits(conn: &Connection, product_id: &str, traits: Traits) -> Result<(), DataError> {
    conn.execute(
        "UPDATE product SET weighed = ?2, open_price = ?3, tax_free = ?4 WHERE id = ?1",
        (
            product_id,
            traits.weighed,
            traits.open_price,
            traits.tax_free,
        ),
    )?;
    Ok(())
}

pub fn set_details(
    conn: &Connection,
    product_id: &str,
    details: &Details,
) -> Result<(), DataError> {
    conn.execute(
        "UPDATE product SET category = ?2, brand = ?3, shelf = ?4, when_short = ?5 WHERE id = ?1",
        (
            product_id,
            &details.category,
            &details.brand,
            &details.shelf,
            details.when_short.code(),
        ),
    )?;
    Ok(())
}

pub fn when_short(conn: &Connection, product_id: &str) -> Result<WhenShort, DataError> {
    Ok(conn.query_row(
        "SELECT when_short FROM product WHERE id = ?1",
        [product_id],
        |r| Ok(WhenShort::from_code(&r.get::<_, String>(0)?)),
    )?)
}

/// A column of [`Details`] that products are grouped by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    Category,
    Brand,
    Shelf,
}

impl Label {
    pub(crate) fn column(self) -> &'static str {
        match self {
            Label::Category => "category",
            Label::Brand => "brand",
            Label::Shelf => "shelf",
        }
    }
}

/// Moves a product that is still at `old`. `false` if it is not.
pub fn set_label(
    conn: &Connection,
    product_id: &str,
    label: Label,
    old: &str,
    new: &str,
) -> Result<bool, DataError> {
    let column = label.column();
    let changed = conn
        .prepare_cached(&format!(
            "UPDATE product SET {column} = ?3 WHERE id = ?1 AND {column} = ?2 AND archived = 0"
        ))?
        .execute((product_id, old, new))?;
    Ok(changed > 0)
}

/// Which goods are meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goods {
    All,
    In(Label, String),
    /// New, or with a new price, since then.
    ChangedSince(DateTime<Utc>),
    Unit(String),
}

/// One unit of a product, for work on many at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoodsRow {
    pub product_id: String,
    pub unit_id: String,
    pub name: String,
    pub unit_name: String,
    pub is_base: bool,
    /// Base units in it.
    pub size: u32,
    pub price: Money,
    /// Of a base unit.
    pub average: Option<UnitCost>,
    pub category: String,
    pub brand: String,
    pub shelf: String,
    pub barcode: Option<String>,
    /// Has other prices, by quantity or customer.
    pub offers: bool,
}

/// Every unit in use of the goods, by name.
pub fn goods(conn: &Connection, wanted: &Goods) -> Result<Vec<GoodsRow>, DataError> {
    let (filter, value) = match wanted {
        Goods::All => ("?1 = ?1".into(), String::new()),
        Goods::In(label, text) => (format!("p.{} = ?1", label.column()), text.clone()),
        Goods::ChangedSince(at) => (
            "(p.created_at >= ?1 OR u.id IN
              (SELECT product_unit_id FROM price_change WHERE at >= ?1))"
                .into(),
            stamp(*at),
        ),
        Goods::Unit(id) => ("u.id = ?1".into(), id.clone()),
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT p.id, u.id, p.name, u.name, u.is_base, u.factor_milli, u.sell_price,
                p.avg_cost_e4, p.category, p.brand, p.shelf,
                (SELECT barcode FROM product_barcode WHERE product_unit_id = u.id
                 ORDER BY extra, rowid LIMIT 1),
                EXISTS (SELECT 1 FROM unit_price WHERE product_unit_id = u.id)
         FROM product_unit u JOIN product p ON p.id = u.product_id
         WHERE p.archived = 0 AND u.archived = 0 AND {filter}
         ORDER BY p.name COLLATE NOCASE, p.id, u.is_base DESC, u.factor_milli, u.rowid"
    ))?;
    let rows = stmt.query_map([value], |r| {
        Ok(GoodsRow {
            product_id: r.get(0)?,
            unit_id: r.get(1)?,
            name: r.get(2)?,
            unit_name: r.get(3)?,
            is_base: r.get(4)?,
            size: (r.get::<_, i64>(5)? / 1000) as u32,
            price: Money(r.get(6)?),
            average: r.get::<_, Option<i64>>(7)?.map(UnitCost),
            category: r.get(8)?,
            brand: r.get(9)?,
            shelf: r.get(10)?,
            barcode: r.get(11)?,
            offers: r.get(12)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Gives a unit without a barcode a number of the shop's own.
pub fn give_shop_barcode(conn: &Connection, unit_id: &str) -> Result<String, DataError> {
    // Counted here and not by what is in use: the number of something that is
    // gone may still be on a shelf.
    const LAST: &str = "shop_barcode";
    let mut n: u32 = settings::get(conn, LAST)?
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let code = loop {
        n = n.checked_add(1).ok_or(DataError::NotFound)?;
        let code = shop_barcode(n);
        if owner(conn, &code)?.is_none() {
            break code;
        }
    };
    settings::set(conn, LAST, &n.to_string())?;
    set_barcode(conn, unit_id, Some(&code))?;
    Ok(code)
}

/// Those in use, by name.
pub fn labels(conn: &Connection, label: Label) -> Result<Vec<String>, DataError> {
    let column = label.column();
    let mut stmt = conn.prepare(&format!(
        "SELECT DISTINCT {column} FROM product WHERE archived = 0 AND {column} <> ''
         ORDER BY {column} COLLATE NOCASE"
    ))?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn set_unit_name(conn: &Connection, product_id: &str, name: &str) -> Result<(), DataError> {
    conn.execute(
        "UPDATE product_unit SET name = ?2 WHERE product_id = ?1 AND is_base = 1",
        (product_id, name),
    )?;
    Ok(())
}

/// How many are on offer.
pub fn count(conn: &Connection) -> Result<usize, DataError> {
    let n: i64 = conn.query_row("SELECT count(*) FROM product WHERE archived = 0", [], |r| {
        r.get(0)
    })?;
    Ok(n as usize)
}

pub fn insert(
    conn: &Connection,
    input: &ProductInput,
    now: DateTime<Utc>,
) -> Result<ProductRow, DataError> {
    let product_id = Uuid::now_v7().to_string();
    let unit_id = Uuid::now_v7().to_string();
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

/// Sets, replaces, or removes the first larger unit. A unit that has been sold is
/// kept, so old notes stay whole.
pub fn set_pack(
    conn: &Connection,
    product_id: &str,
    pack: Option<&PackInput>,
) -> Result<(), DataError> {
    let current = get(conn, product_id)?;
    let Some(pack) = pack else {
        return current
            .pack
            .map_or(Ok(()), |old| archive_unit(conn, &old.unit_id));
    };
    let unit_id = match current.pack {
        Some(old) => {
            conn.execute(
                "UPDATE product_unit SET name = ?2, factor_milli = ?3, sell_price = ?4
                 WHERE id = ?1",
                (
                    &old.unit_id,
                    &pack.name,
                    i64::from(pack.size) * 1000,
                    pack.price.0,
                ),
            )?;
            old.unit_id
        }
        None => insert_unit(conn, product_id, &pack.name, pack.size, pack.price)?,
    };
    set_barcode(conn, &unit_id, pack.barcode.as_deref())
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

/// The product a barcode belongs to, and in which unit.
pub fn find_unit(
    conn: &Connection,
    code: &str,
) -> Result<Option<(ProductRow, UnitRow)>, DataError> {
    owner(conn, code)?
        .map(|id| unit(conn, &id))
        .transpose()
        .map(Option::flatten)
}

/// A unit in use and its product.
pub fn unit(conn: &Connection, unit_id: &str) -> Result<Option<(ProductRow, UnitRow)>, DataError> {
    let product: Option<String> = conn
        .query_row(
            "SELECT p.id FROM product_unit u JOIN product p ON p.id = u.product_id
             WHERE u.id = ?1 AND u.archived = 0 AND p.archived = 0",
            [unit_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(product) = product else {
        return Ok(None);
    };
    let unit = units(conn, &product)?.into_iter().find(|u| u.id == unit_id);
    let row = get(conn, &product)?;
    Ok(unit.map(|unit| (row, unit)))
}

pub fn find_by_barcode(conn: &Connection, code: &str) -> Result<Option<ProductRow>, DataError> {
    Ok(find_unit(conn, code)?.map(|(row, _)| row))
}

/// Goods at or below the stock they should have.
const IS_LOW: &str = "p.track_stock = 1 AND p.stock_milli <= p.min_stock_milli";

pub fn low_count(conn: &Connection) -> Result<usize, DataError> {
    let sql = format!("SELECT count(*) FROM product p WHERE p.archived = 0 AND {IS_LOW}");
    Ok(conn.query_row(&sql, [], |r| r.get::<_, i64>(0))? as usize)
}

/// Tracked products that need buying, the shortest first.
pub fn low_stock(conn: &Connection, limit: usize) -> Result<Vec<ProductRow>, DataError> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT} AND {IS_LOW}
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
        "{SELECT} AND (p.id IN (SELECT y.product_id FROM product_barcode x
             JOIN product_unit y ON y.id = x.product_unit_id WHERE x.barcode LIKE ?1 ESCAPE '\\')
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
