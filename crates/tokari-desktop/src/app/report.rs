//! The daily report screen.

use chrono::{Datelike, Days, NaiveDate};
use tokari_core::{CoreError, DayReport, Session};
use tokari_data::reports::DaySummary;
use tokari_domain::{ByMethod, format_qty, format_rupiah};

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
    /// `Batal`, `Retur`, or empty.
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportView {
    pub date: String,
    /// There is no later day to go to.
    pub today: bool,
    /// Turnover is shown, and not only the notes.
    pub full: bool,
    pub show_profit: bool,
    pub total: String,
    pub notes: String,
    pub items: String,
    pub profit: String,
    /// What the figures leave out or have taken off, if anything.
    pub profit_note: String,
    /// How the turnover was paid, and instalments received.
    pub methods: String,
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

/// `Tunai Rp 5.000, QRIS Rp 2.000`
fn listed(sums: &ByMethod) -> String {
    let parts: Vec<String> = sums
        .used()
        .map(|(m, amount)| format!("{} Rp {}", m.label(), format_rupiah(amount)))
        .collect();
    parts.join(", ")
}

fn methods_on(day: &DaySummary) -> String {
    let mut notes = Vec::new();
    if day.methods.used().next().is_some() {
        notes.push(format!("Cara bayar: {}.", listed(&day.methods)));
    }
    if day.debts.used().next().is_some() {
        notes.push(format!("Cicilan kasbon masuk: {}.", listed(&day.debts)));
    }
    notes.join(" ")
}

/// What the figures of the day leave out or have taken off.
fn notes_on(day: &DaySummary, profit: bool) -> String {
    let mut notes = Vec::new();
    if day.voids + day.returns > 0 {
        notes.push(format!(
            "Sudah dikurangi {} pembatalan dan {} retur, Rp {}.",
            day.voids,
            day.returns,
            format_rupiah(day.refunds)
        ));
    }
    if day.discounts.0 > 0 {
        notes.push(format!("Diskon Rp {}.", format_rupiah(day.discounts)));
    }
    if day.tax.0 > 0 {
        notes.push(format!("Termasuk PPN Rp {}.", format_rupiah(day.tax)));
    }
    if profit && day.without_cost.0 > 0 {
        notes.push(format!(
            "Laba kotor belum menghitung penjualan Rp {} yang modalnya belum diisi.",
            format_rupiah(day.without_cost)
        ));
    }
    notes.join(" ")
}

impl App {
    pub(super) fn open_report(&mut self, s: &Session) -> Result<(), CoreError> {
        self.load_report(s, self.core.today())?;
        self.screen = Screen::Report;
        Ok(())
    }

    fn load_report(&mut self, s: &Session, date: NaiveDate) -> Result<(), CoreError> {
        self.report = Some(Opened {
            day: self.core.day_report(s, date)?,
            selected: 0,
        });
        Ok(())
    }

    pub(super) fn report_day(&self) -> Option<NaiveDate> {
        self.report.as_ref().map(|r| r.day.date)
    }

    /// Shows the day with this sale selected, if it is in it.
    pub(super) fn show_sale(
        &mut self,
        s: &Session,
        date: NaiveDate,
        sale_id: &str,
    ) -> Result<(), CoreError> {
        self.load_report(s, date)?;
        if let Some(report) = &mut self.report {
            let found = report.day.sales.iter().position(|n| n.id == sale_id);
            report.selected = found.unwrap_or(0);
        }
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
                Intent::ConfirmPayment => {
                    if self.core.confirm_payment(s, &sale_id)? {
                        if let Some(day) = self.report_day() {
                            self.show_sale(s, day, &sale_id)?;
                        }
                        self.open_receipt(&sale_id)?;
                        self.notice = "Transfer ditandai sudah masuk.".into();
                    }
                }
                Intent::OpenVoid => self.start_correction(s, &sale_id, true)?,
                Intent::OpenReturn => self.start_correction(s, &sale_id, false)?,
                _ => {}
            }
            return Ok(Vec::new());
        }
        if matches!(self.dialog, Dialog::ReturnItems | Dialog::Approve) {
            return self.correction_dialog(s, intent);
        }
        if self.dialog == Dialog::FindNote {
            match intent {
                Intent::FindNote(text) => {
                    let day = self.report_day().unwrap_or(self.core.today());
                    self.find_note(s, &text, day)?;
                }
                Intent::Escape => self.dialog = Dialog::None,
                // Their note cannot be found: scan the goods instead.
                Intent::OpenBlindReturn => {
                    self.dialog = Dialog::None;
                    self.report = None;
                    self.screen = Screen::Sale;
                    return self.open_blind_return(s);
                }
                _ => {}
            }
            return Ok(Vec::new());
        }
        if let Dialog::ReturnSlip { return_id, .. } = &self.dialog {
            match intent {
                Intent::Reprint => match self.core.print_return(return_id)? {
                    Some(job) => return Ok(vec![Effect::Print(job)]),
                    None => self.notice = "Printer belum diatur.".into(),
                },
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
                    self.load_report(s, date.min(self.core.today()))?;
                }
            }
            Intent::SelectSale(index) => report.selected = index.min(last),
            Intent::MoveSale(step) => {
                report.selected = report.selected.saturating_add_signed(step).min(last);
            }
            Intent::OpenSale => {
                if let Some(sale) = report.day.sales.get(report.selected) {
                    let id = sale.id.clone();
                    if sale.blind {
                        self.dialog = Dialog::ReturnSlip {
                            preview: self.core.return_lines(&id)?,
                            return_id: id,
                        };
                    } else {
                        self.open_receipt(&id)?;
                    }
                }
            }
            Intent::OpenOffice => self.open_office(s, super::office::Page::Menu)?,
            Intent::OpenFindNote => self.dialog = Dialog::FindNote,
            Intent::ExportReport => {
                let dir = self.output_dir().join("laporan");
                let date = self.report.as_ref().map(|r| r.day.date);
                if let Some(date) = date {
                    let path = self.core.export_day(s, date, &dir)?;
                    self.notice = format!("Laporan disimpan: {}", path.display());
                }
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub(super) fn report_view(&self) -> Option<ReportView> {
        let Opened { day, selected } = self.report.as_ref()?;
        let figure =
            |f: &dyn Fn(&DaySummary) -> String| day.summary.as_ref().map(f).unwrap_or_default();
        Some(ReportView {
            date: long_date(day.date),
            today: day.date >= self.core.today(),
            full: day.summary.is_some(),
            show_profit: day.profit,
            total: figure(&|d| format_rupiah(d.total)),
            notes: figure(&|d| d.sales.to_string()),
            items: figure(&|d| format_qty(d.qty)),
            profit: match day.profit {
                true => figure(&|d| format_rupiah(d.profit)),
                false => String::new(),
            },
            profit_note: day
                .summary
                .as_ref()
                .map(|d| notes_on(d, day.profit))
                .unwrap_or_default(),
            methods: figure(&methods_on),
            best: day
                .best
                .iter()
                .map(|b| BestView {
                    name: unit_label(&b.name, &b.unit_name),
                    qty: format_qty(b.qty),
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
                    status: match (n.voided, n.refunded.0) {
                        (true, _) => "Batal",
                        _ if n.blind => "Retur",
                        (false, _) if n.pending => "Menunggu",
                        (false, 0) => "",
                        _ => "Retur",
                    }
                    .into(),
                })
                .collect(),
            selected: *selected,
        })
    }
}
