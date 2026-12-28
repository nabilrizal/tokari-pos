//! Prices besides the normal one, and the VAT rate by date.

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row};
use tokari_domain::{Money, Offer, PriceReason, Qty};
use uuid::Uuid;

use crate::DataError;
use crate::sales::parse_date;

/// What kind of customer someone is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Normal,
    Member,
    Wholesale,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Normal, Level::Member, Level::Wholesale];

    pub fn code(self) -> &'static str {
        match self {
            Level::Normal => "",
            Level::Member => "member",
            Level::Wholesale => "wholesale",
        }
    }

    pub fn from_code(code: &str) -> Level {
        Level::ALL
            .into_iter()
            .find(|l| l.code() == code)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Level::Normal => "Umum",
            Level::Member => "Member",
            Level::Wholesale => "Grosir",
        }
    }
}

/// Whom a price is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    Level(Level),
    /// One customer, by id.
    Customer(String),
}

/// A price as listed for a product.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferRow {
    pub id: String,
    pub unit_name: String,
    pub min_qty: Qty,
    pub who: Who,
    /// Of the one customer it is for, or empty.
    pub customer: String,
    pub price: Money,
}

/// What `customer_id`, or anyone, may buy this unit for.
pub fn offers(
    conn: &Connection,
    unit_id: &str,
    customer_id: Option<&str>,
) -> Result<Vec<Offer>, DataError> {
    let mut stmt = conn.prepare_cached(
        "SELECT min_qty_milli, price, level, customer_id IS NOT NULL FROM unit_price
         WHERE product_unit_id = ?1
           AND (level IS NULL AND customer_id IS NULL OR customer_id = ?2
                OR level = (SELECT level FROM customer WHERE id = ?2))",
    )?;
    let rows = stmt.query_map((unit_id, customer_id), |r| {
        let level: Option<String> = r.get(2)?;
        Ok(Offer {
            min_qty: Qty(r.get(0)?),
            price: Money(r.get(1)?),
            reason: match (level.as_deref(), r.get(3)?) {
                (_, true) => PriceReason::Customer,
                (Some("member"), _) => PriceReason::Member,
                (Some(_), _) => PriceReason::Wholesale,
                (None, _) => PriceReason::Tier,
            },
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Every other price of a product, by unit and then by quantity.
pub fn of_product(conn: &Connection, product_id: &str) -> Result<Vec<OfferRow>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT o.id, u.name, o.min_qty_milli, o.level, o.customer_id, coalesce(c.name, ''),
                o.price
         FROM unit_price o
         JOIN product_unit u ON u.id = o.product_unit_id AND u.archived = 0
         LEFT JOIN customer c ON c.id = o.customer_id
         WHERE u.product_id = ?1
         ORDER BY u.is_base DESC, u.rowid, o.min_qty_milli, o.price DESC",
    )?;
    let rows = stmt.query_map([product_id], |r| {
        let level: Option<String> = r.get(3)?;
        Ok(OfferRow {
            id: r.get(0)?,
            unit_name: r.get(1)?,
            min_qty: Qty(r.get(2)?),
            who: match r.get(4)? {
                Some(id) => Who::Customer(id),
                None => Who::Level(Level::from_code(&level.unwrap_or_default())),
            },
            customer: r.get(5)?,
            price: Money(r.get(6)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Adds a price, or replaces the one for the same unit, quantity, and people.
pub fn set(
    conn: &Connection,
    unit_id: &str,
    min_qty: Qty,
    who: &Who,
    price: Money,
) -> Result<(), DataError> {
    let (level, customer) = match who {
        Who::Level(Level::Normal) => (None, None),
        Who::Level(level) => (Some(level.code()), None),
        Who::Customer(id) => (None, Some(id.as_str())),
    };
    let changed = conn.execute(
        "UPDATE unit_price SET price = ?5 WHERE product_unit_id = ?1 AND min_qty_milli = ?2
           AND level IS ?3 AND customer_id IS ?4",
        (unit_id, min_qty.0, level, customer, price.0),
    )?;
    if changed == 0 {
        conn.execute(
            "INSERT INTO unit_price (id, product_unit_id, min_qty_milli, level, customer_id, price)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (
                Uuid::now_v7().to_string(),
                unit_id,
                min_qty.0,
                level,
                customer,
                price.0,
            ),
        )?;
    }
    Ok(())
}

pub fn remove(conn: &Connection, id: &str) -> Result<(), DataError> {
    match conn.execute("DELETE FROM unit_price WHERE id = ?1", [id])? {
        0 => Err(DataError::NotFound),
        _ => Ok(()),
    }
}

/// VAT from a day on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxRate {
    pub from: NaiveDate,
    /// In hundredths of a percent, over `base_num / base_den` of the price.
    pub rate: u32,
    pub base_num: u32,
    pub base_den: u32,
}

const RATE: &str = "SELECT from_date, rate, base_num, base_den FROM tax_rate";

fn rate(r: &Row) -> rusqlite::Result<(String, u32, u32, u32)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
}

fn checked(
    (from, rate, base_num, base_den): (String, u32, u32, u32),
) -> Result<TaxRate, DataError> {
    Ok(TaxRate {
        from: parse_date(&from)?,
        rate,
        base_num,
        base_den,
    })
}

/// The rate in force on `date`.
pub fn tax_on(conn: &Connection, date: NaiveDate) -> Result<Option<TaxRate>, DataError> {
    conn.query_row(
        &format!("{RATE} WHERE from_date <= ?1 ORDER BY from_date DESC LIMIT 1"),
        [date.format("%Y-%m-%d").to_string()],
        rate,
    )
    .optional()?
    .map(checked)
    .transpose()
}

/// Newest first.
pub fn tax_rates(conn: &Connection) -> Result<Vec<TaxRate>, DataError> {
    let mut stmt = conn.prepare(&format!("{RATE} ORDER BY from_date DESC"))?;
    let rows = stmt.query_map([], rate)?;
    rows.map(|r| checked(r?)).collect()
}

/// Adds a rate, or replaces the one from the same day.
pub fn set_tax(conn: &Connection, new: &TaxRate) -> Result<(), DataError> {
    conn.execute(
        "INSERT OR REPLACE INTO tax_rate (from_date, rate, base_num, base_den)
         VALUES (?1, ?2, ?3, ?4)",
        (
            new.from.format("%Y-%m-%d").to_string(),
            new.rate,
            new.base_num,
            new.base_den,
        ),
    )?;
    Ok(())
}
