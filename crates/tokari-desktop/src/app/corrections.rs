//! Cancelling a note and taking goods back, from the report screen.

use chrono::NaiveDate;
use tokari_core::{CoreError, Correction, Right, Session};
use tokari_data::returns::Returnable;
use tokari_domain::{Method, Money, Qty, format_qty, format_rupiah};

use super::stock::unit_label;
use super::{App, Dialog, Effect, Intent};

/// The correction being prepared.
pub(super) struct Correcting {
    sale_id: String,
    void: bool,
    /// Lines that can still come back, and how many do.
    lines: Vec<(Returnable, Qty)>,
    selected: usize,
    restocked: bool,
    /// Ways money can go back, the chosen one first.
    methods: Vec<Method>,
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
                .filter(|(_, n)| n.0 > 0)
                .map(|(line, n)| (line.item_id.clone(), *n))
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
    /// The goods come back without their note.
    pub blind: bool,
    pub rows: Vec<ReturnRow>,
    pub selected: usize,
    pub restocked: bool,
    /// Money handed or sent to the customer.
    pub refund: String,
    /// What happens to a debt or an awaited transfer, if anything.
    pub refund_note: String,
    pub method: String,
    pub methods: usize,
}

impl App {
    pub(super) fn open_receipt(&mut self, sale_id: &str) -> Result<(), CoreError> {
        self.correcting = None;
        self.dialog = Dialog::Receipt {
            sale_id: sale_id.into(),
            preview: self.core.receipt_lines(sale_id, false)?,
            can: self.core.correctable(sale_id)?,
            pending: self.core.awaits_payment(sale_id)?,
        };
        Ok(())
    }

    pub(super) fn find_note(
        &mut self,
        s: &Session,
        text: &str,
        day: NaiveDate,
    ) -> Result<(), CoreError> {
        let Some((sale_id, date)) = self.core.find_sale(text, day)? else {
            return Err(CoreError::InvalidInput(
                "Nota tidak ditemukan. Ketik nomor lengkap di struk, contoh K01-261229-0001.",
            ));
        };
        self.show_sale(s, date, &sale_id)?;
        self.open_receipt(&sale_id)
    }

    pub(super) fn start_correction(
        &mut self,
        s: &Session,
        sale_id: &str,
        void: bool,
    ) -> Result<(), CoreError> {
        let can = self.core.correctable(sale_id)?;
        if !(if void { can.void } else { can.returns }) {
            return Err(CoreError::InvalidInput(if void {
                "Hanya nota hari ini yang belum diretur bisa dibatalkan. Pakai retur."
            } else {
                "Semua barang di nota ini sudah kembali."
            }));
        }
        self.find_approvers(s, Right::Correct)?;
        let lines: Vec<(Returnable, Qty)> = self
            .core
            .returnable(sale_id)?
            .into_iter()
            .filter(|l| l.left().0 > 0)
            .map(|l| (l, Qty(0)))
            .collect();
        self.correcting = Some(Correcting {
            sale_id: sale_id.into(),
            void,
            lines,
            selected: 0,
            restocked: true,
            methods: self.core.refund_methods(sale_id)?,
        });
        self.dialog = if void {
            Dialog::Approve
        } else {
            Dialog::ReturnItems
        };
        Ok(())
    }

    /// The sale and what is chosen to go back of it.
    pub(super) fn correction(&self) -> Option<(String, Correction)> {
        let c = self.correcting.as_ref()?;
        Some((c.sale_id.clone(), c.what()))
    }

    pub(super) fn end_correction(&mut self) {
        self.correcting = None;
        self.report = None;
    }

    /// The dialogs that lead to a correction.
    pub(super) fn correction_dialog(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        if matches!(intent, Intent::NextApprover) {
            self.next_approver();
            return Ok(Vec::new());
        }
        let by = self.approver(s);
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
                    let more = i64::from(step) * 1000;
                    *n = Qty((n.0 + more).clamp(0, line.left().0));
                }
            }
            Intent::ReturnAll if choosing => {
                if let Some((line, n)) = current {
                    *n = match *n == line.left() {
                        true => Qty(0),
                        false => line.left(),
                    };
                }
            }
            Intent::ToggleRestock if choosing => c.restocked = !c.restocked,
            Intent::ReturnNext if choosing => {
                if c.lines.iter().all(|(_, n)| n.0 == 0) {
                    return Err(CoreError::InvalidInput(
                        "Pilih dulu barang yang diretur dengan tombol panah kanan.",
                    ));
                }
                self.dialog = Dialog::Approve;
            }
            Intent::Exchange { reason, pin } if !choosing && !c.void => {
                self.start_exchange(s, (&by, &pin), &reason)?;
            }
            Intent::NextRefundMethod if !choosing => c.methods.rotate_left(1),
            Intent::Approve { reason, pin } if !choosing => {
                let (sale_id, what) = (c.sale_id.clone(), c.what());
                let method = c.methods.first().copied().unwrap_or(Method::Cash);
                let made =
                    self.core
                        .correct_by(s, (&by, &pin), &sale_id, &what, &reason, method)?;
                // Saved: what follows only shows it.
                if let Some(day) = self.report_day() {
                    self.show_sale(s, day, &sale_id)?;
                }
                self.open_receipt(&sale_id)?;
                self.notice = match (made.paid_back.0, method) {
                    (0, _) => format!(
                        "{} tersimpan. Tidak ada uang yang dikembalikan.",
                        made.number
                    ),
                    (_, Method::Cash) => format!(
                        "{} tersimpan. Kembalikan uang Rp {} ke pembeli.",
                        made.number,
                        format_rupiah(made.paid_back)
                    ),
                    _ => format!(
                        "{} tersimpan. Kembalikan Rp {} ke pembeli lewat {}.",
                        made.number,
                        format_rupiah(made.paid_back),
                        method.label()
                    ),
                };
                let job = self.core.print_correction(s, &sale_id, &what, &made)?;
                return Ok(job.map(Effect::Print).into_iter().collect());
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub(super) fn correction_view(&self) -> Option<CorrectionView> {
        if self.blind.is_some() {
            return self.blind_view();
        }
        let c = self.correcting.as_ref()?;
        let total = self.core.refund(&c.sale_id, &c.what()).unwrap_or(Money(0));
        let refund = self.core.split_refund(&c.sale_id, total).ok()?;
        let mut notes = Vec::new();
        if refund.credit.0 > 0 {
            notes.push(format!(
                "Kasbon berkurang Rp {}.",
                format_rupiah(refund.credit)
            ));
        }
        if refund.unpaid.0 > 0 {
            notes.push(format!(
                "Transfer Rp {} yang belum masuk tidak ditunggu lagi.",
                format_rupiah(refund.unpaid)
            ));
        }
        Some(CorrectionView {
            void: c.void,
            blind: false,
            rows: c
                .lines
                .iter()
                .map(|(line, n)| ReturnRow {
                    name: unit_label(&line.name, &line.unit_name),
                    price: format_rupiah(line.unit_price),
                    left: format_qty(line.left()),
                    qty: format_qty(*n),
                })
                .collect(),
            selected: c.selected,
            restocked: c.restocked,
            refund: format_rupiah(refund.money),
            refund_note: notes.join(" "),
            method: c.methods.first().map_or("", |m| m.label()).into(),
            methods: c.methods.len(),
        })
    }
}
