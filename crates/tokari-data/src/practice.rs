//! A shop to practise in: the same goods and people, and no money.

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use crate::{DataError, Db};

/// What is copied, and which rows of it.
const COPIED: [(&str, &str); 7] = [
    (
        "setting",
        "WHERE key IN ('store','printer','access','display')",
    ),
    ("user", ""),
    ("product", ""),
    ("product_unit", ""),
    ("product_barcode", ""),
    ("unit_price", "WHERE customer_id IS NULL"),
    ("tax_rate", ""),
];

impl Db {
    /// A copy that lives in memory. Nothing done there reaches this one.
    pub fn practice(&self) -> Result<Db, DataError> {
        let mut copy = Db::open_in_memory()?;
        copy.write(|to| {
            for (table, rows) in COPIED {
                copy_rows(self.read(), to, table, rows)?;
            }
            Ok(())
        })?;
        Ok(copy)
    }
}

fn copy_rows(from: &Connection, to: &Connection, table: &str, rows: &str) -> Result<(), DataError> {
    to.execute(&format!("DELETE FROM {table}"), [])?;
    let mut read = from.prepare(&format!("SELECT * FROM {table} {rows} ORDER BY rowid"))?;
    let columns = read.column_count();
    let marks = vec!["?"; columns].join(",");
    let mut write = to.prepare(&format!("INSERT INTO {table} VALUES ({marks})"))?;
    let mut found = read.query([])?;
    while let Some(row) = found.next()? {
        let values: Vec<Value> = (0..columns).map(|i| row.get(i)).collect::<Result<_, _>>()?;
        write.execute(params_from_iter(values))?;
    }
    Ok(())
}
