//! Cancelling a note and taking goods back, from the report screen.

use chrono::NaiveDate;
use tokari_core::{CoreError, Correction, Session};
use tokari_data::returns::Returnable;
use tokari_domain::{Money, Qty, format_rupiah};

use super::stock::unit_label;
use super::{App, Dialog, Effect, Intent};

/// The correction being prepared.
pub(super) struct Correcting {
    sale_id: String,
    void: bool,
    /// Lines that can still come back, and how many do.
    lines: Vec<(Returnable, u32)>,
    selected: usize,
    restocked: bool,
}

impl Correcting {
    fn what(&self) -> Correction {
        if self.void {
            return Correction::Void;
        }
        Correction::Return {
            lines: self
                .lines
                .iter()
                .filter(|(_, n)| *n > 0)
                .map(|(line, n)| (line.item_id.clone(), Qty::units(*n)))
                .collect(),
            restocked: self.restocked,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnRow {
    pub name: String,
    pub price: String,
    pub left: String,
    pub qty: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectionView {
    pub void: bool,
    pub rows: Vec<ReturnRow>,
    pub selected: usize,
    pub restocked: bool,
    pub refund: String,
}

fn left(line: &Returnable) -> u32 {
    u32::try_from(line.left().0 / 1000).unwrap_or(0)
}

impl App {
    pub(super) fn open_receipt(&mut self, sale_id: &str) -> Result<(), CoreError> {
        self.correcting = None;
        self.dialog = Dialog::Receipt {
            sale_id: sale_id.into(),
            preview: self.core.receipt_lines(sale_id, false)?,
            can: self.core.correctable(sale_id)?,
        };
        Ok(())
    }

    pub(super) fn find_note(&mut self, text: &str, day: NaiveDate) -> Result<(), CoreError> {
        let Some((sale_id, date)) = self.core.find_sale(text, day)? else {
            return Err(CoreError::InvalidInput(
                "Nota tidak ditemukan. Ketik nomor lengkap di struk, contoh K01-261229-0001.",
            ));
        };
        self.show_sale(date, &sale_id)?;
        self.open_receipt(&sale_id)
    }

    pub(super) fn start_correction(&mut self, sale_id: &str, void: bool) -> Result<(), CoreError> {
        let can = self.core.correctable(sale_id)?;
        if !(if void { can.void } else { can.returns }) {
            return Err(CoreError::InvalidInput(if void {
                "Hanya nota hari ini yang belum diretur bisa dibatalkan. Pakai retur."
            } else {
                "Semua barang di nota ini sudah kembali."
            }));
        }
        let lines: Vec<(Returnable, u32)> = self
            .core
            .returnable(sale_id)?
            .into_iter()
            .filter(|l| left(l) > 0)
            .map(|l| (l, 0))
            .collect();
        self.correcting = Some(Correcting {
            sale_id: sale_id.into(),
            void,
            lines,
            selected: 0,
            restocked: true,
        });
        self.dialog = if void {
            Dialog::Approve
        } else {
            Dialog::ReturnItems
        };
        Ok(())
    }

    /// The dialogs that lead to a correction.
    pub(super) fn correction_dialog(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        let Some(c) = &mut self.correcting else {
            self.dialog = Dialog::None;
            return Ok(Vec::new());
        };
        let choosing = self.dialog == Dialog::ReturnItems;
        let last = c.lines.len().saturating_sub(1);
        let current = c.lines.get_mut(c.selected);
        match intent {
            Intent::Escape if !choosing && !c.void => self.dialog = Dialog::ReturnItems,
            Intent::Escape => {
                let sale_id = c.sale_id.clone();
                self.open_receipt(&sale_id)?;
            }
            Intent::MoveReturn(step) if choosing => {
                c.selected = c.selected.saturating_add_signed(step).min(last);
            }
            Intent::ReturnQty { line, step } if choosing => {
                c.selected = line.unwrap_or(c.selected).min(last);
                if let Some((line, n)) = c.lines.get_mut(c.selected) {
                    *n = n.saturating_add_signed(step).min(left(line));
                }
            }
            Intent::ReturnAll if choosing => {
                if let Some((line, n)) = current {
                    *n = if *n == left(line) { 0 } else { left(line) };
                }
            }
            Intent::ToggleRestock if choosing => c.restocked = !c.restocked,
            Intent::ReturnNext if choosing => {
                if c.lines.iter().all(|(_, n)| *n == 0) {
                    return Err(CoreError::InvalidInput(
                        "Pilih dulu barang yang diretur dengan tombol panah kanan.",
                    ));
                }
                self.dialog = Dialog::Approve;
            }
            Intent::Approve { reason, pin } if !choosing => {
                let (sale_id, what) = (c.sale_id.clone(), c.what());
                let made = self.core.correct(s, &pin, &sale_id, &what, &reason)?;
                // Saved: what follows only shows it.
                if let Some(day) = self.report_day() {
                    self.show_sale(day, &sale_id)?;
                }
                self.open_receipt(&sale_id)?;
                self.notice = format!(
                    "{} tersimpan. Kembalikan uang Rp {} ke pembeli.",
                    made.number,
                    format_rupiah(made.total)
                );
                let job = self.core.print_correction(s, &sale_id, &what, &made)?;
                return Ok(job.map(Effect::Print).into_iter().collect());
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub(super) fn correction_view(&self) -> Option<CorrectionView> {
        let c = self.correcting.as_ref()?;
        let refund = self.core.refund(&c.sale_id, &c.what()).unwrap_or(Money(0));
        Some(CorrectionView {
            void: c.void,
            rows: c
                .lines
                .iter()
                .map(|(line, n)| ReturnRow {
                    name: unit_label(&line.name, &line.unit_name),
                    price: format_rupiah(line.unit_price),
                    left: left(line).to_string(),
                    qty: n.to_string(),
                })
                .collect(),
            selected: c.selected,
            restocked: c.restocked,
            refund: format_rupiah(refund),
        })
    }
}
