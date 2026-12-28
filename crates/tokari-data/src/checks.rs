//! Whether what is stored in two places still agrees.

use std::collections::HashMap;

use rusqlite::Connection;

use crate::{DataError, shifts};

/// Drawers closed longer ago are not added up again.
const SHIFTS: usize = 60;
/// Nor are notes older than this many days before the last one.
const DAYS: u32 = 60;

/// Each finding in words, with an example; empty when all is well.
pub fn run(conn: &Connection) -> Result<Vec<String>, DataError> {
    let mut found: Vec<String> = stock(conn)?.into_iter().collect();
    let recent = format!("(SELECT date(max(business_date), '-{DAYS} days') FROM sale)");
    for (what, sql) in [
        (
            "Pembayaran berbeda dari total nota",
            "SELECT s.number FROM sale s
             WHERE s.business_date >= {recent}
               AND s.total <> (SELECT sum(p.amount) FROM payment p WHERE p.sale_id = s.id)",
        ),
        (
            "Kasbon berbeda dari notanya",
            "SELECT s.number FROM sale s JOIN payment p ON p.sale_id = s.id
             WHERE s.business_date >= {recent} AND p.method = 'credit'
             GROUP BY s.id
             HAVING sum(p.amount) <> coalesce(
               (SELECT sum(d.amount) FROM debt_move d
                WHERE d.customer_id = s.customer_id AND d.sale_id = s.id AND d.kind = 'sale'), 0)",
        ),
        (
            "Utang berbeda dari faktur pembeliannya",
            "SELECT p.number FROM purchase p
             LEFT JOIN supplier_move m ON m.purchase_id = p.id
             GROUP BY p.id
             HAVING coalesce(sum(m.amount), 0) <> p.total +
               (SELECT coalesce(sum(c.amount), 0) FROM purchase_change c
                WHERE c.purchase_id = p.id)",
        ),
    ] {
        let mut stmt = conn.prepare(&sql.replace("{recent}", &recent))?;
        let names: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        if let Some(first) = names.first() {
            found.push(format!("{what}: {} data, contoh {first}.", names.len()));
        }
    }
    let mut off = 0;
    for shift in shifts::history(conn, SHIFTS)? {
        let expected = shifts::expected(conn, &shift)?;
        off += usize::from(shift.closed.is_some_and(|c| c.expected != expected));
    }
    if off > 0 {
        found.push(format!("Kas berbeda dari mutasinya: {off} shift."));
    }
    Ok(found)
}

/// Reads the moves in the order they lie on the disk, which is many times faster
/// than product by product.
fn stock(conn: &Connection) -> Result<Option<String>, DataError> {
    let mut moved: HashMap<String, i64> = HashMap::new();
    let mut stmt = conn.prepare("SELECT product_id, qty_milli FROM stock_move NOT INDEXED")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let id = r.get_ref(0)?.as_str().map_err(|_| DataError::Corrupt)?;
        let qty: i64 = r.get(1)?;
        match moved.get_mut(id) {
            Some(sum) => *sum += qty,
            None => {
                moved.insert(id.into(), qty);
            }
        }
    }
    let mut wrong = Vec::new();
    let mut stmt = conn.prepare("SELECT id, name, stock_milli FROM product ORDER BY rowid")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        if r.get::<_, i64>(2)? != moved.get(&id).copied().unwrap_or(0) {
            wrong.push(r.get::<_, String>(1)?);
        }
    }
    Ok(wrong.first().map(|first| {
        let n = wrong.len();
        format!("Stok berbeda dari jumlah mutasinya: {n} data, contoh {first}.")
    }))
}
