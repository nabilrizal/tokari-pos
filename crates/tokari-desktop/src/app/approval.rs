//! Actions that someone else may have to allow, with their PIN.

use tokari_core::{CoreError, Right, Session};
use tokari_domain::{Cart, Money, Qty, format_decimal, format_rupiah};

use super::corrections::CorrectionView;
use super::form::OfficeTask;
use super::{App, BeepKind, Dialog, Effect, Intent, Unconfirmed};

/// What waits for a reason or someone's PIN.
pub(super) enum Asked {
    Product(Unconfirmed, Money),
    Count {
        packs: u32,
        pieces: Qty,
    },
    Drawer,
    /// Discounts above the limit. Holds the note without them, or nothing when
    /// it is about to be paid.
    Discount(Option<Cart>),
    Office(OfficeTask),
}

pub(super) struct Asking {
    what: Asked,
    right: Right,
    /// Where Escape leads.
    back: Dialog,
}

impl App {
    /// Finds who could allow `right`, unless `s` may do it alone.
    pub(super) fn find_approvers(&mut self, s: &Session, right: Right) -> Result<(), CoreError> {
        self.approvers = match self.core.may(s, right) {
            true => Vec::new(),
            false => {
                let found = self.core.approvers(right)?;
                if found.is_empty() {
                    return Err(CoreError::NeedsApproval(right));
                }
                found
            }
        };
        Ok(())
    }

    /// The one whose PIN is asked for: `s`, or the first who may.
    pub(super) fn approver(&self, s: &Session) -> String {
        match self.approvers.first() {
            Some((id, _)) => id.clone(),
            None => s.user_id.clone(),
        }
    }

    pub(super) fn ask(&mut self, s: &Session, right: Right, what: Asked) -> Result<(), CoreError> {
        self.find_approvers(s, right)?;
        let title = match &what {
            Asked::Product(p, price) => format!(
                "Tambah barang baru {}, harga Rp {}?",
                p.name.trim(),
                format_rupiah(*price)
            ),
            Asked::Count { .. } => "Ubah stok menjadi hasil hitungan?".into(),
            Asked::Drawer => "Buka laci tanpa penjualan".into(),
            Asked::Office(OfficeTask::Adjust { .. }) => "Sesuaikan stok barang ini?".into(),
            Asked::Office(OfficeTask::Finish { .. }) => "Selesaikan opname?".into(),
            Asked::Discount(_) => {
                let most = self.core.quote(&self.cart)?.highest_discount();
                format!(
                    "Diskon sampai {}% melewati batas kasir. Izinkan?",
                    format_decimal(most.into(), 2)
                )
            }
        };
        let reason = matches!(what, Asked::Drawer);
        let back = std::mem::replace(&mut self.dialog, Dialog::Ask { title, reason });
        self.asking = Some(Asking { what, right, back });
        Ok(())
    }

    pub(super) fn ask_dialog(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        let Some(asking) = self.asking.take() else {
            self.dialog = Dialog::None;
            return Ok(Vec::new());
        };
        match intent {
            Intent::Escape => {
                self.dialog = asking.back;
                if let Asked::Discount(Some(before)) = asking.what {
                    self.cart = before;
                }
                Ok(Vec::new())
            }
            Intent::NextApprover => {
                self.next_approver();
                self.asking = Some(asking);
                Ok(Vec::new())
            }
            Intent::Answer { reason, pin } => {
                let allowed = match self.approvers.is_empty() {
                    true => Ok(s.clone()),
                    false => {
                        let id = self.approver(s);
                        // The reason first, so that a PIN is not typed in vain.
                        match (&asking.what, reason.trim()) {
                            (Asked::Drawer, "") => Err(CoreError::InvalidInput(
                                "Isi alasannya, paling banyak 100 huruf.",
                            )),
                            _ => self.core.approve(s, asking.right, &id, &pin),
                        }
                    }
                };
                let allowed = match allowed {
                    Ok(allowed) => allowed,
                    Err(e) => {
                        self.asking = Some(asking);
                        return Err(e);
                    }
                };
                self.do_asked(s, &allowed, asking, &reason)
            }
            _ => {
                self.asking = Some(asking);
                Ok(Vec::new())
            }
        }
    }

    fn do_asked(
        &mut self,
        asker: &Session,
        s: &Session,
        asking: Asking,
        reason: &str,
    ) -> Result<Vec<Effect>, CoreError> {
        // Back first, so that an error is shown where it can be mended.
        self.dialog = asking.back;
        match asking.what {
            Asked::Product(product, price) => self.store_product(s, product, price),
            Asked::Count { packs, pieces } => {
                let Some(id) = self.editing.as_ref().map(|p| p.product_id.clone()) else {
                    return Ok(Vec::new());
                };
                let row = self.core.count_stock(s, &id, packs, pieces)?;
                self.stock_changed(row)?;
                Ok(Vec::new())
            }
            Asked::Discount(before) => {
                self.core.allow_discount(s, &mut self.cart)?;
                if before.is_none() {
                    self.dialog = Dialog::Pay;
                }
                Ok(Vec::new())
            }
            Asked::Office(task) => {
                self.do_office_task(asker, s, task)?;
                Ok(Vec::new())
            }
            Asked::Drawer => {
                let job = self.core.open_drawer(s, reason)?;
                self.notice = "Laci dibuka dan dicatat.".into();
                Ok(vec![Effect::Print(job)])
            }
        }
    }

    pub(super) fn next_approver(&mut self) {
        if !self.approvers.is_empty() {
            self.approvers.rotate_left(1);
        }
    }

    /// Asks to take back what is on the note, for want of the one it was sold on.
    pub(super) fn open_blind_return(&mut self, s: &Session) -> Result<Vec<Effect>, CoreError> {
        if self.cart.lines().is_empty() {
            self.notice = "Scan barang yang dikembalikan, lalu tekan Ctrl+J.".into();
            return Ok(Vec::new());
        }
        let ready = self
            .core
            .check_drawer()
            .and_then(|()| self.find_approvers(s, Right::Correct));
        if let Err(e) = ready {
            self.notice = super::message(&e);
            return Ok(vec![Effect::Beep(BeepKind::Refused)]);
        }
        self.blind = Some(true);
        self.dialog = Dialog::Approve;
        Ok(Vec::new())
    }

    pub(super) fn blind_dialog(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        let Some(restocked) = self.blind else {
            self.dialog = Dialog::None;
            return Ok(Vec::new());
        };
        match intent {
            Intent::Escape => {
                self.blind = None;
                self.dialog = Dialog::None;
            }
            Intent::NextApprover => self.next_approver(),
            Intent::ToggleRestock => self.blind = Some(!restocked),
            Intent::Approve { reason, pin } => {
                let by = self.approver(s);
                let made = self
                    .core
                    .return_without_note(s, &by, &pin, &self.cart, &reason, restocked)?;
                self.empty_note();
                self.blind = None;
                self.dialog = Dialog::None;
                self.notice = format!(
                    "{} tersimpan. Kembalikan uang Rp {} ke pembeli.",
                    made.head.number,
                    format_rupiah(made.head.paid_back)
                );
                let job = self.core.print_return(&made.id)?;
                return Ok(job.map(Effect::Print).into_iter().collect());
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub(super) fn blind_view(&self) -> Option<CorrectionView> {
        Some(CorrectionView {
            void: false,
            blind: true,
            rows: Vec::new(),
            selected: 0,
            restocked: self.blind?,
            refund: self
                .core
                .quote(&self.cart)
                .map(|p| format_rupiah(p.total))
                .unwrap_or_default(),
            refund_note: String::new(),
            method: "Tunai".into(),
            methods: 1,
        })
    }
}
