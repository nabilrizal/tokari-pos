use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use tokari_data::reports::{self, BestSeller, DaySummary, SaleHead};
use tokari_data::returns::ReturnKind;
use tokari_data::shifts;
use tokari_domain::Qty;
use tokari_sheet::csv_bytes;

use crate::files::write_new;
use crate::{Core, CoreError, Right, Session};

const BEST_SELLERS: usize = 50;
/// A shift open longer than this was forgotten, and no longer sets the date.
const SHIFT_HOURS: i64 = 20;

#[derive(Debug, Clone)]
pub struct DayReport {
    pub date: NaiveDate,
    /// `None` for those who only look up notes.
    pub summary: Option<DaySummary>,
    /// Whether the profit in it may be shown.
    pub profit: bool,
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
    /// The business day: the one the open shift began on, so that sales after
    /// midnight stay with it, or else the calendar's.
    pub fn today(&self) -> NaiveDate {
        let now = self.clock.now();
        let began = match shifts::current(self.db.read()) {
            Ok(Some(shift)) => shift.opened_at,
            _ => now,
        };
        let recent = began <= now && now - began < Duration::hours(SHIFT_HOURS);
        self.local_day(if recent { began } else { now })
    }

    /// The calendar day of `at` in the shop.
    pub fn local_day(&self, at: DateTime<Utc>) -> NaiveDate {
        self.clock.local(at).date()
    }

    /// The time of day of `at` in the shop.
    pub fn clock_time(&self, at: DateTime<Utc>) -> String {
        self.clock.local(at).format("%H:%M").to_string()
    }

    pub fn day_report(&self, s: &Session, date: NaiveDate) -> Result<DayReport, CoreError> {
        let conn = self.db.read();
        let all = self.may(s, Right::Reports);
        Ok(DayReport {
            date,
            summary: match all {
                true => Some(reports::summary(conn, date)?),
                false => None,
            },
            profit: all && self.may(s, Right::SeeCost),
            best: match all {
                true => reports::best_sellers(conn, date, BEST_SELLERS)?,
                false => Vec::new(),
            },
            sales: reports::sales_on(conn, date)?,
        })
    }

    /// Writes one row per item sold that day as CSV. Costs are left empty for
    /// those who may not see them.
    pub fn export_day(
        &self,
        s: &Session,
        date: NaiveDate,
        dir: &Path,
    ) -> Result<PathBuf, CoreError> {
        self.allow(s, Right::Reports)?;
        let costs = self.may(s, Right::SeeCost);
        let header = [
            "nomor", "tanggal", "jam", "kasir", "nama", "satuan", "qty", "harga", "subtotal",
            "modal", "laba", "jenis", "alasan",
        ];
        let mut rows = vec![header.map(String::from).to_vec()];
        // Corrections come last, with negative amounts, so that columns add up.
        for line in reports::lines_on(self.db.read(), date)? {
            let cost = line.cost.filter(|_| costs);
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
                cost.map(|c| c.0.to_string()).unwrap_or_default(),
                cost.map(|c| (line.subtotal.0 - c.0).to_string())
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
