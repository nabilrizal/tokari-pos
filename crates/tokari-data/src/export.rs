//! Everything the shop has recorded, as tables another program can read.

use rusqlite::Connection;
use rusqlite::types::ValueRef;

use crate::DataError;

/// A sheet and what is on it. Money is in rupiah, quantities in whole units,
/// and times as the clock on the wall shows them.
#[derive(Debug, Clone, Copy)]
pub struct Sheet {
    pub name: &'static str,
    sql: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value<'a> {
    Empty,
    Number(f64),
    Text(&'a str),
}

const fn sheet(name: &'static str, sql: &'static str) -> Sheet {
    Sheet { name, sql }
}

pub const SHEETS: [Sheet; 27] = [
    sheet(
        "Toko",
        "SELECT json_extract(value, '$.name') AS \"Nama\", json_extract(value, '$.address') AS
           \"Alamat\", json_extract(value, '$.terminal') AS \"Kode kasir\"
         FROM setting WHERE key = 'store'",
    ),
    sheet(
        "Barang",
        "SELECT p.name AS \"Nama\", p.alias AS \"Alias\", p.category AS \"Kategori\",
           p.brand AS \"Merek\", p.shelf AS \"Rak\", u.name AS \"Satuan dasar\",
           u.sell_price AS \"Harga jual\",
           CASE p.track_stock WHEN 1 THEN p.stock_milli / 1000.0 END AS \"Stok\",
           p.min_stock_milli / 1000.0 AS \"Stok minimum\", p.avg_cost_e4 / 10000.0 AS
           \"Modal rata-rata\", p.weighed AS \"Ditimbang\", p.open_price AS \"Harga diketik\",
           p.tax_free AS \"Bebas PPN\", p.archived AS \"Diarsipkan\",
           datetime(p.created_at, 'localtime') AS \"Dibuat\", p.id AS \"ID barang\"
         FROM product p LEFT JOIN product_unit u ON u.product_id = p.id AND u.is_base = 1
         ORDER BY p.rowid",
    ),
    sheet(
        "Satuan dan harga",
        "SELECT p.name AS \"Barang\", u.name AS \"Satuan\", u.factor_milli / 1000.0 AS \"Isi\",
           u.sell_price AS \"Harga jual\", u.archived AS \"Diarsipkan\", p.id AS \"ID barang\"
         FROM product_unit u JOIN product p ON p.id = u.product_id ORDER BY p.rowid, u.rowid",
    ),
    sheet(
        "Barcode",
        "SELECT b.barcode AS \"Barcode\", p.name AS \"Barang\", u.name AS \"Satuan\",
           p.id AS \"ID barang\"
         FROM product_barcode b JOIN product_unit u ON u.id = b.product_unit_id
         JOIN product p ON p.id = u.product_id ORDER BY p.rowid, b.rowid",
    ),
    sheet(
        "Harga khusus",
        "SELECT p.name AS \"Barang\", u.name AS \"Satuan\", x.min_qty_milli / 1000.0 AS
           \"Mulai jumlah\", CASE x.level WHEN 'member' THEN 'Member' WHEN 'wholesale' THEN
           'Grosir' END AS \"Untuk golongan\", c.name AS \"Untuk pelanggan\", x.price AS \"Harga\",
           p.id AS \"ID barang\"
         FROM unit_price x JOIN product_unit u ON u.id = x.product_unit_id
         JOIN product p ON p.id = u.product_id LEFT JOIN customer c ON c.id = x.customer_id
         ORDER BY p.rowid, x.rowid",
    ),
    sheet(
        "Riwayat harga",
        "SELECT datetime(x.at, 'localtime') AS \"Waktu\", p.name AS \"Barang\", u.name AS
           \"Satuan\", x.old AS \"Harga lama\", x.new AS \"Harga baru\", s.name AS \"Oleh\"
         FROM price_change x JOIN product_unit u ON u.id = x.product_unit_id
         JOIN product p ON p.id = u.product_id JOIN user s ON s.id = x.user_id ORDER BY x.rowid",
    ),
    sheet(
        "Mutasi stok",
        "SELECT datetime(m.at, 'localtime') AS \"Waktu\", p.name AS \"Barang\",
           CASE m.kind WHEN 'sale' THEN 'Terjual' WHEN 'receive' THEN 'Barang masuk'
             WHEN 'count' THEN 'Hitung stok' WHEN 'void' THEN 'Nota batal'
             WHEN 'return' THEN 'Retur' WHEN 'purchase' THEN 'Pembelian'
             WHEN 'send_back' THEN 'Faktur batal' WHEN 'adjust' THEN 'Penyesuaian'
             ELSE 'Ubah modal' END AS \"Jenis\",
           m.qty_milli / 1000.0 AS \"Jumlah\", m.balance_milli / 1000.0 AS \"Sisa\",
           m.cost_e4 / 10000.0 AS \"Modal per satuan\", m.average_e4 / 10000.0 AS
           \"Modal rata-rata\", m.reason AS \"Sebab\", s.number AS \"Nota\",
           b.number AS \"Pembelian\", u.name AS \"Oleh\", p.id AS \"ID barang\"
         FROM stock_move m JOIN product p ON p.id = m.product_id JOIN user u ON u.id = m.user_id
         LEFT JOIN sale s ON s.id = m.sale_id LEFT JOIN purchase b ON b.id = m.purchase_id
         ORDER BY m.rowid",
    ),
    sheet(
        "Nota",
        "SELECT s.number AS \"Nomor\", s.business_date AS \"Tanggal\",
           datetime(s.created_at, 'localtime') AS \"Waktu\", u.name AS \"Kasir\",
           c.name AS \"Pelanggan\", s.total AS \"Total\", s.rounding AS \"Pembulatan\",
           s.discount AS \"Diskon nota\", s.tax_rate / 100.0 AS \"PPN %\"
         FROM sale s JOIN user u ON u.id = s.user_id LEFT JOIN customer c ON c.id = s.customer_id
         ORDER BY s.rowid",
    ),
    sheet(
        "Isi nota",
        "SELECT s.number AS \"Nota\", i.line_no AS \"Baris\", i.name AS \"Barang\",
           i.unit_name AS \"Satuan\", i.factor_milli / 1000.0 AS \"Isi satuan\",
           i.qty_milli / 1000.0 AS \"Jumlah\", i.unit_price AS \"Harga\",
           i.discount AS \"Diskon\", i.note_discount AS \"Bagian diskon nota\", i.tax AS \"PPN\",
           i.subtotal AS \"Subtotal\", i.cost AS \"Modal\", u.product_id AS \"ID barang\"
         FROM sale_item i JOIN sale s ON s.id = i.sale_id
         JOIN product_unit u ON u.id = i.product_unit_id ORDER BY i.rowid",
    ),
    sheet(
        "Pembayaran",
        "SELECT s.number AS \"Nota\", p.method AS \"Cara\", p.amount AS \"Jumlah\",
           p.tendered AS \"Diterima\", p.change AS \"Kembali\", p.reference AS \"Referensi\",
           p.pending AS \"Menunggu\"
         FROM payment p JOIN sale s ON s.id = p.sale_id ORDER BY p.rowid",
    ),
    sheet(
        "Retur",
        "SELECT r.number AS \"Nomor\", CASE r.kind WHEN 'void' THEN 'Batal' ELSE 'Retur' END AS
           \"Jenis\", s.number AS \"Nota\", r.business_date AS \"Tanggal\", u.name AS \"Oleh\",
           a.name AS \"Disetujui\", r.reason AS \"Alasan\", r.total AS \"Total\",
           r.rounding AS \"Pembulatan\"
         FROM sale_return r LEFT JOIN sale s ON s.id = r.sale_id JOIN user u ON u.id = r.user_id
         LEFT JOIN user a ON a.id = r.approved_by ORDER BY r.rowid",
    ),
    sheet(
        "Isi retur",
        "SELECT r.number AS \"Retur\", i.name AS \"Barang\", i.unit_name AS \"Satuan\",
           i.qty_milli / 1000.0 AS \"Jumlah\", i.unit_price AS \"Harga\", i.amount AS \"Nilai\",
           i.tax AS \"PPN\", i.cost AS \"Modal\", i.restocked AS \"Kembali ke stok\"
         FROM sale_return_item i JOIN sale_return r ON r.id = i.return_id ORDER BY i.rowid",
    ),
    sheet(
        "Uang retur",
        "SELECT r.number AS \"Retur\", p.method AS \"Cara\", p.amount AS \"Jumlah\",
           p.unpaid AS \"Belum pernah masuk\"
         FROM return_payment p JOIN sale_return r ON r.id = p.return_id ORDER BY p.rowid",
    ),
    sheet(
        "Pelanggan",
        "SELECT c.name AS \"Nama\", c.phone AS \"HP\", CASE c.level WHEN 'member' THEN 'Member'
           WHEN 'wholesale' THEN 'Grosir' END AS \"Golongan\", c.credit_limit AS \"Batas kasbon\",
           (SELECT coalesce(sum(m.amount), 0) FROM debt_move m WHERE m.customer_id = c.id) AS
           \"Kasbon\", c.archived AS \"Dihapus\"
         FROM customer c ORDER BY c.rowid",
    ),
    sheet(
        "Mutasi kasbon",
        "SELECT datetime(m.at, 'localtime') AS \"Waktu\", c.name AS \"Pelanggan\",
           CASE m.kind WHEN 'sale' THEN 'Belanja' WHEN 'payment' THEN 'Bayar'
             WHEN 'opening' THEN 'Saldo awal' ELSE 'Retur' END AS \"Jenis\",
           m.amount AS \"Jumlah\", s.number AS \"Nota\", m.due_date AS \"Jatuh tempo\",
           m.method AS \"Cara\", m.reference AS \"Referensi\", u.name AS \"Oleh\"
         FROM debt_move m JOIN customer c ON c.id = m.customer_id JOIN user u ON u.id = m.user_id
         LEFT JOIN sale s ON s.id = m.sale_id ORDER BY m.rowid",
    ),
    sheet(
        "Supplier",
        "SELECT s.name AS \"Nama\", s.phone AS \"Kontak\",
           (SELECT coalesce(sum(m.amount), 0) FROM supplier_move m WHERE m.supplier_id = s.id) AS
           \"Utang\", s.archived AS \"Diarsipkan\"
         FROM supplier s ORDER BY s.rowid",
    ),
    sheet(
        "Mutasi utang",
        "SELECT datetime(m.at, 'localtime') AS \"Waktu\", s.name AS \"Supplier\",
           CASE m.kind WHEN 'purchase' THEN 'Pembelian' WHEN 'payment' THEN 'Bayar'
             WHEN 'opening' THEN 'Saldo awal' ELSE 'Koreksi' END AS \"Jenis\",
           m.amount AS \"Jumlah\", p.number AS \"Pembelian\", m.due_date AS \"Jatuh tempo\",
           m.method AS \"Cara\", m.note AS \"Catatan\", u.name AS \"Oleh\"
         FROM supplier_move m JOIN supplier s ON s.id = m.supplier_id
         JOIN user u ON u.id = m.user_id LEFT JOIN purchase p ON p.id = m.purchase_id
         ORDER BY m.rowid",
    ),
    sheet(
        "Pembelian",
        "SELECT p.number AS \"Nomor\", s.name AS \"Supplier\", p.invoice AS \"Faktur\",
           p.business_date AS \"Tanggal\", p.due_date AS \"Jatuh tempo\", p.discount AS
           \"Diskon\", p.freight AS \"Ongkir\", p.tax AS \"PPN\", p.total AS \"Total\",
           u.name AS \"Oleh\"
         FROM purchase p JOIN supplier s ON s.id = p.supplier_id JOIN user u ON u.id = p.user_id
         ORDER BY p.rowid",
    ),
    sheet(
        "Isi pembelian",
        "SELECT p.number AS \"Pembelian\", i.name AS \"Barang\", i.unit_name AS \"Satuan\",
           i.factor_milli / 1000.0 AS \"Isi satuan\", i.qty_milli / 1000.0 AS \"Jumlah\",
           i.bonus_milli / 1000.0 AS \"Bonus\", i.price AS \"Harga\", i.discount AS \"Diskon\",
           i.net AS \"Bersih\", i.cost AS \"Modal\", u.product_id AS \"ID barang\"
         FROM purchase_item i JOIN purchase p ON p.id = i.purchase_id
         JOIN product_unit u ON u.id = i.product_unit_id ORDER BY i.rowid",
    ),
    sheet(
        "Koreksi pembelian",
        "SELECT p.number AS \"Pembelian\", CASE c.kind WHEN 'void' THEN 'Batal' ELSE
           'Harga' END AS \"Jenis\", i.name AS \"Barang\", c.new_price AS \"Harga baru\",
           c.amount AS \"Utang berubah\", c.reason AS \"Alasan\", c.business_date AS \"Tanggal\",
           u.name AS \"Oleh\"
         FROM purchase_change c JOIN purchase p ON p.id = c.purchase_id
         JOIN user u ON u.id = c.user_id LEFT JOIN purchase_item i ON i.id = c.purchase_item_id
         ORDER BY c.rowid",
    ),
    sheet(
        "Biaya",
        "SELECT e.business_date AS \"Tanggal\", e.category AS \"Kategori\", e.amount AS
           \"Jumlah\", e.note AS \"Catatan\", e.cash_move_id IS NOT NULL AS \"Dari laci\",
           u.name AS \"Oleh\"
         FROM expense e JOIN user u ON u.id = e.user_id ORDER BY e.rowid",
    ),
    sheet(
        "Kas",
        "SELECT datetime(s.opened_at, 'localtime') AS \"Dibuka\", o.name AS \"Oleh\",
           s.opening AS \"Modal awal\", datetime(s.closed_at, 'localtime') AS \"Ditutup\",
           c.name AS \"Ditutup oleh\", s.expected AS \"Seharusnya\", s.counted AS \"Dihitung\",
           s.counted - s.expected AS \"Selisih\", s.note AS \"Catatan\"
         FROM shift s JOIN user o ON o.id = s.opened_by LEFT JOIN user c ON c.id = s.closed_by
         ORDER BY s.rowid",
    ),
    sheet(
        "Mutasi kas",
        "SELECT datetime(m.at, 'localtime') AS \"Waktu\", CASE m.kind WHEN 'in' THEN 'Masuk'
           WHEN 'out' THEN 'Keluar' ELSE 'Setor' END AS \"Jenis\", m.amount AS \"Jumlah\",
           m.reason AS \"Alasan\", u.name AS \"Oleh\"
         FROM cash_move m JOIN user u ON u.id = m.user_id ORDER BY m.rowid",
    ),
    sheet(
        "Opname",
        "SELECT datetime(t.opened_at, 'localtime') AS \"Dimulai\", t.shelf AS \"Rak\",
           t.cancelled AS \"Dibatalkan\", p.name AS \"Barang\", i.recorded_milli / 1000.0 AS
           \"Tercatat\", i.counted_milli / 1000.0 AS \"Dihitung\", u.name AS \"Oleh\"
         FROM stocktake t JOIN stocktake_item i ON i.stocktake_id = t.id
         JOIN product p ON p.id = i.product_id JOIN user u ON u.id = i.user_id
         ORDER BY t.rowid, i.rowid",
    ),
    sheet(
        "Tarif PPN",
        "SELECT from_date AS \"Mulai\", rate / 100.0 AS \"Tarif %\", base_num AS
           \"Dasar pembilang\", base_den AS \"Dasar penyebut\" FROM tax_rate ORDER BY from_date",
    ),
    sheet(
        "Pengguna",
        "SELECT name AS \"Nama\", CASE role WHEN 'owner' THEN 'Pemilik' WHEN 'admin' THEN 'Admin'
           WHEN 'supervisor' THEN 'Supervisor' WHEN 'stock' THEN 'Gudang' ELSE 'Kasir' END AS
           \"Peran\", active AS \"Aktif\" FROM user ORDER BY rowid",
    ),
    sheet(
        "Log audit",
        "SELECT datetime(a.at, 'localtime') AS \"Waktu\", u.name AS \"Oleh\", a.action AS
           \"Kejadian\", a.detail AS \"Rincian\", a.hash AS \"Hash\"
         FROM audit_log a LEFT JOIN user u ON u.id = a.user_id ORDER BY a.seq",
    ),
];

/// Calls `heading` with the names of the columns and then `row` for each row.
pub fn read<E: From<DataError>>(
    conn: &Connection,
    sheet: &Sheet,
    heading: impl FnOnce(&[&str]) -> Result<(), E>,
    mut row: impl FnMut(&[Value]) -> Result<(), E>,
) -> Result<(), E> {
    let odd = |e: rusqlite::Error| E::from(DataError::from(e));
    let mut stmt = conn.prepare(sheet.sql).map_err(odd)?;
    let names: Vec<&str> = stmt.column_names().collect();
    heading(&names)?;
    let columns = stmt.column_count();
    let mut rows = stmt.query([]).map_err(odd)?;
    while let Some(found) = rows.next().map_err(odd)? {
        let mut cells = Vec::with_capacity(columns);
        for i in 0..columns {
            cells.push(match found.get_ref(i).map_err(odd)? {
                ValueRef::Null | ValueRef::Blob(_) => Value::Empty,
                ValueRef::Integer(n) => Value::Number(n as f64),
                ValueRef::Real(n) => Value::Number(n),
                ValueRef::Text(t) => {
                    let text = std::str::from_utf8(t).map_err(|_| E::from(DataError::Corrupt))?;
                    Value::Text(text)
                }
            });
        }
        row(&cells)?;
    }
    Ok(())
}

/// How many rows a sheet has.
pub fn size(conn: &Connection, sheet: &Sheet) -> Result<i64, DataError> {
    let count = format!("SELECT count(*) FROM ({})", sheet.sql);
    Ok(conn.query_row(&count, [], |r| r.get(0))?)
}

/// How many rows each table of the database has.
pub fn counts(conn: &Connection) -> Result<Vec<(String, i64)>, DataError> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
         ORDER BY name",
    )?;
    let names: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    names
        .into_iter()
        .map(|name| {
            let count = format!("SELECT count(*) FROM \"{name}\"");
            Ok((name, conn.query_row(&count, [], |r| r.get(0))?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn every_table_is_on_a_sheet_or_left_out_on_purpose() {
        // Receipts in the queue, notes not paid yet, and how bulk changes are
        // undone say nothing the other sheets do not.
        let left_out = [
            "print_job",
            "draft",
            "draft_line",
            "bulk_change",
            "bulk_item",
        ];
        let db = Db::open_in_memory().unwrap();
        for (table, _) in counts(db.read()).unwrap() {
            let read = SHEETS.iter().any(|s| {
                s.sql
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .any(|word| word == table)
            });
            assert!(read != left_out.contains(&table.as_str()), "{table}");
        }
    }

    #[test]
    fn no_sheet_holds_a_secret_and_every_one_can_be_read() {
        let db = Db::open_in_memory().unwrap();
        for sheet in &SHEETS {
            assert!(!sheet.sql.contains("pin_hash") && !sheet.sql.contains("recovery"));
            // Excel takes no longer names.
            assert!(sheet.name.chars().count() <= 31);
            let mut names = 0;
            read::<DataError>(
                db.read(),
                sheet,
                |heading| {
                    names = heading.len();
                    Ok(())
                },
                |_| Ok(()),
            )
            .unwrap_or_else(|e| panic!("{}: {e:?}", sheet.name));
            assert!(names > 0);
        }
    }
}
