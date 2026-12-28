use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, Utc};
use tokari_data::reports::{self, BestSeller, DaySummary, SaleHead};
use tokari_data::returns::ReturnKind;
use tokari_domain::Qty;
use tokari_sheet::csv_bytes;

use crate::files::write_new;
use crate::{Core, CoreError};

const BEST_SELLERS: usize = 50;

#[derive(Debug, Clone)]
pub struct DayReport {
    pub date: NaiveDate,
    pub summary: DaySummary,
    pub best: Vec<BestSeller>,
    /// Newest first.
    pub sales: Vec<SaleHead>,
}

/// Without grouping, so a spreadsheet reads it as a number.
fn plain_qty(qty: Qty) -> String {
    match qty.0 % 1000 {
        0 => (qty.0 / 1000).to_string(),
        part => format!("{},{:03}", qty.0 / 1000, part.abs()),
    }
}

impl Core {
    pub fn today(&self) -> NaiveDate {
        self.clock.local(self.clock.now()).date()
    }

    /// The calendar day of `at` in the shop.
    pub fn local_day(&self, at: DateTime<Utc>) -> NaiveDate {
        self.clock.local(at).date()
    }

    /// The time of day of `at` in the shop.
    pub fn clock_time(&self, at: DateTime<Utc>) -> String {
        self.clock.local(at).format("%H:%M").to_string()
    }

    pub fn day_report(&self, date: NaiveDate) -> Result<DayReport, CoreError> {
        let conn = self.db.read();
        Ok(DayReport {
            date,
            summary: reports::summary(conn, date)?,
            best: reports::best_sellers(conn, date, BEST_SELLERS)?,
            sales: reports::sales_on(conn, date)?,
        })
    }

    /// Writes one row per item sold that day as CSV.
    pub fn export_day(&self, date: NaiveDate, dir: &Path) -> Result<PathBuf, CoreError> {
        let header = [
            "nomor", "tanggal", "jam", "kasir", "nama", "satuan", "qty", "harga", "subtotal",
            "modal", "laba", "jenis", "alasan",
        ];
        let mut rows = vec![header.map(String::from).to_vec()];
        // Corrections come last, with negative amounts, so that columns add up.
        for line in reports::lines_on(self.db.read(), date)? {
            rows.push(vec![
                line.number,
                date.to_string(),
                self.clock_time(line.created_at),
                line.cashier,
                line.name,
                line.unit_name,
                plain_qty(line.qty),
                line.unit_price.0.to_string(),
                line.subtotal.0.to_string(),
                line.cost.map(|c| c.0.to_string()).unwrap_or_default(),
                line.cost
                    .map(|c| (line.subtotal.0 - c.0).to_string())
                    .unwrap_or_default(),
                match &line.correction {
                    None => "jual",
                    Some((ReturnKind::Void, _)) => "batal",
                    Some((ReturnKind::Return, _)) => "retur",
                }
                .into(),
                line.correction.map(|(_, why)| why).unwrap_or_default(),
            ]);
        }
        write_new(dir, &format!("penjualan-{date}"), "csv", &csv_bytes(&rows))
    }
}
