//! The daily report screen.

use chrono::{Datelike, Days, NaiveDate};
use tokari_core::{CoreError, DayReport, Session};
use tokari_domain::format_rupiah;

use super::stock::unit_label;
use super::{App, Dialog, Effect, Intent, Screen};

pub(super) struct Opened {
    day: DayReport,
    selected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BestView {
    pub name: String,
    pub qty: String,
    pub total: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteView {
    pub number: String,
    pub time: String,
    pub cashier: String,
    pub total: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportView {
    pub date: String,
    /// There is no later day to go to.
    pub today: bool,
    pub total: String,
    pub notes: String,
    pub items: String,
    pub profit: String,
    /// What the profit leaves out, if anything.
    pub profit_note: String,
    pub best: Vec<BestView>,
    pub sales: Vec<NoteView>,
    pub selected: usize,
}

fn long_date(date: NaiveDate) -> String {
    let day = [
        "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu",
    ][date.weekday().num_days_from_monday() as usize];
    format!("{day}, {}", date.format("%d/%m/%Y"))
}

impl App {
    pub(super) fn open_report(&mut self) -> Result<(), CoreError> {
        self.load_report(self.core.today())?;
        self.screen = Screen::Report;
        Ok(())
    }

    fn load_report(&mut self, date: NaiveDate) -> Result<(), CoreError> {
        self.report = Some(Opened {
            day: self.core.day_report(date)?,
            selected: 0,
        });
        Ok(())
    }

    pub(super) fn report_screen(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        if let Dialog::Receipt { sale_id, .. } = &self.dialog {
            let sale_id = sale_id.clone();
            match intent {
                Intent::Reprint => return self.reprint(s, &sale_id),
                Intent::SavePdf => self.save_pdf(&sale_id)?,
                Intent::Escape => self.dialog = Dialog::None,
                _ => {}
            }
            return Ok(Vec::new());
        }
        let Some(report) = &mut self.report else {
            self.screen = Screen::Sale;
            return Ok(Vec::new());
        };
        let last = report.day.sales.len().saturating_sub(1);
        match intent {
            Intent::Escape | Intent::Back => {
                self.report = None;
                self.screen = Screen::Sale;
            }
            Intent::ReportDay(days) => {
                let step = Days::new(days.unsigned_abs());
                let date = if days < 0 {
                    report.day.date.checked_sub_days(step)
                } else {
                    report.day.date.checked_add_days(step)
                };
                if let Some(date) = date {
                    self.load_report(date.min(self.core.today()))?;
                }
            }
            Intent::SelectSale(index) => report.selected = index.min(last),
            Intent::MoveSale(step) => {
                report.selected = report.selected.saturating_add_signed(step).min(last);
            }
            Intent::OpenSale => {
                if let Some(sale) = report.day.sales.get(report.selected) {
                    self.dialog = Dialog::Receipt {
                        sale_id: sale.id.clone(),
                        preview: self.core.receipt_lines(&sale.id, false)?,
                    };
                }
            }
            Intent::ExportReport => {
                let dir = self.output_dir().join("laporan");
                let date = self.report.as_ref().map(|r| r.day.date);
                if let Some(date) = date {
                    let path = self.core.export_day(date, &dir)?;
                    self.notice = format!("Laporan disimpan: {}", path.display());
                }
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub(super) fn report_view(&self) -> Option<ReportView> {
        let Opened { day, selected } = self.report.as_ref()?;
        let whole = |milli: i64| (milli / 1000).to_string();
        Some(ReportView {
            date: long_date(day.date),
            today: day.date >= self.core.today(),
            total: format_rupiah(day.summary.total),
            notes: day.summary.sales.to_string(),
            items: whole(day.summary.qty.0),
            profit: format_rupiah(day.summary.profit),
            profit_note: match day.summary.without_cost.0 {
                0 => String::new(),
                _ => format!(
                    "Laba kotor belum menghitung penjualan Rp {} yang modalnya belum diisi.",
                    format_rupiah(day.summary.without_cost)
                ),
            },
            best: day
                .best
                .iter()
                .map(|b| BestView {
                    name: unit_label(&b.name, &b.unit_name),
                    qty: whole(b.qty.0),
                    total: format_rupiah(b.total),
                })
                .collect(),
            sales: day
                .sales
                .iter()
                .map(|n| NoteView {
                    number: n.number.clone(),
                    time: self.core.clock_time(n.created_at),
                    cashier: n.cashier.clone(),
                    total: format_rupiah(n.total),
                })
                .collect(),
            selected: *selected,
        })
    }
}
