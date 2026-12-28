//! The cash drawer screen.

use tokari_core::{CoreError, DENOMINATIONS, DrawerCount, Right, Session, signed_rupiah};
use tokari_data::shifts::{CashKind, CashMove, Shift};
use tokari_domain::{Money, format_rupiah};

use super::approval::Asked;
use super::{App, Dialog, Effect, Intent, Screen};

pub(super) struct Drawer {
    shift: Option<Shift>,
    /// Of the open shift, newest first.
    moves: Vec<CashMove>,
    /// Closed ones, latest first.
    history: Vec<Shift>,
    selected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashMoveView {
    pub time: String,
    pub user: String,
    pub reason: String,
    pub amount: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftView {
    pub closed: String,
    pub by: String,
    pub counted: String,
    pub difference: String,
    pub matches: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashView {
    pub open: bool,
    /// When and by whom it was opened, and with how much.
    pub opened: String,
    pub moves: Vec<CashMoveView>,
    pub history: Vec<ShiftView>,
    pub selected: usize,
}

/// How the shifts one person closed came out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceView {
    pub name: String,
    pub shifts: String,
    pub short: String,
    pub over: String,
}

/// Counts as typed, one per denomination. `None` if any is not a number.
pub fn drawer_count(typed: &[String]) -> Option<DrawerCount> {
    let mut count = DrawerCount::default();
    if typed.len() != DENOMINATIONS.len() {
        return None;
    }
    for (n, text) in count.0.iter_mut().zip(typed) {
        *n = App::typed_count(text, "").ok()?.unwrap_or(0);
    }
    Some(count)
}

impl App {
    pub(super) fn load_drawer(&mut self, s: &Session) -> Result<(), CoreError> {
        let shift = self.core.shift()?;
        self.drawer = Some(Drawer {
            moves: match &shift {
                Some(shift) => self.core.cash_moves(&shift.id)?,
                None => Vec::new(),
            },
            shift,
            history: match self.core.may(s, Right::CashReports) {
                true => self.core.shift_history(s)?,
                false => Vec::new(),
            },
            selected: 0,
        });
        Ok(())
    }

    pub(super) fn open_cash(&mut self, s: &Session) -> Result<(), CoreError> {
        self.load_drawer(s)?;
        self.screen = Screen::Cash;
        Ok(())
    }

    /// What a cashier who just signed in should know about the drawer.
    pub(super) fn drawer_notice(&self) -> String {
        match self.core.shift() {
            Ok(Some(shift)) => {
                let opened = self.core.local_day(shift.opened_at);
                if opened < self.core.today() {
                    return format!(
                        "Kas masih terbuka sejak {}. Tekan Ctrl+K untuk menutupnya.",
                        self.core.local_time(shift.opened_at)
                    );
                }
                String::new()
            }
            _ => match self.core.check_drawer() {
                Err(CoreError::InvalidInput(text)) => text.into(),
                _ => String::new(),
            },
        }
    }

    pub(super) fn cash_screen(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        let open = self.core.shift()?.is_some();
        match (self.dialog.clone(), intent) {
            (Dialog::CashDiff { .. }, Intent::Escape) => self.dialog = Dialog::CashCount,
            (Dialog::None, Intent::Escape | Intent::Back) => {
                self.drawer = None;
                self.screen = Screen::Sale;
            }
            (_, Intent::Escape) => {
                self.counted = None;
                self.handing = None;
                self.closer = None;
                self.dialog = Dialog::None;
            }
            (Dialog::None, Intent::OpenDrawer) => {
                self.ask(s, Right::OpenDrawer, Asked::Drawer)?;
            }
            (Dialog::None, Intent::OpenBalances) => {
                self.balances = self
                    .core
                    .cash_balances(s)?
                    .into_iter()
                    .map(|b| BalanceView {
                        name: b.name,
                        shifts: format!("{} dari {}", b.off, b.shifts),
                        short: signed_rupiah(b.short),
                        over: signed_rupiah(b.over),
                    })
                    .collect();
                match self.balances.is_empty() {
                    true => self.notice = "Belum ada kas yang ditutup.".into(),
                    false => self.dialog = Dialog::Balances,
                }
            }
            (Dialog::None, Intent::OpenShift(amount)) if !open => {
                const OPENING: &str = "Isi uang yang ada di laci, 0 bila kosong.";
                let opening = self.typed_amount(&amount, OPENING)?;
                self.core.open_shift(s, Money(opening))?;
                self.load_drawer(s)?;
                self.notice = "Kas dibuka.".into();
            }
            (
                Dialog::None,
                Intent::OpenCashMove {
                    kind: CashKind::Out,
                },
            ) if open => self.ask_form(super::form::Form::cash_out()),
            (Dialog::None, Intent::OpenCashMove { kind }) if open => {
                self.dialog = Dialog::CashMove { kind };
            }
            (Dialog::CashMove { kind }, Intent::CashMove { amount, reason }) => {
                let amount =
                    self.typed_amount(&amount, "Isi nominal dengan angka saja, contoh 50000.")?;
                self.core.move_cash(s, kind, Money(amount), &reason, None)?;
                self.dialog = Dialog::None;
                self.load_drawer(s)?;
                let what = match kind {
                    CashKind::In => "Uang masuk",
                    CashKind::Out => "Uang keluar",
                    CashKind::Drop => "Setoran",
                };
                self.notice = format!("{what} Rp {} dicatat.", format_rupiah(Money(amount)));
            }
            (Dialog::None, Intent::OpenXReport) => {
                if let Some(shift) = self.core.shift()? {
                    self.dialog = Dialog::ShiftReport {
                        shift_id: shift.id,
                        preview: self.core.x_report(s)?,
                    };
                }
            }
            (Dialog::None, intent @ (Intent::OpenCashCount | Intent::OpenHandOver)) if open => {
                if !self.cart.lines().is_empty() {
                    return Err(CoreError::InvalidInput(
                        "Selesaikan atau kosongkan nota dulu.",
                    ));
                }
                self.handing = None;
                if matches!(intent, Intent::OpenHandOver) {
                    self.approvers = self.core.approvers(Right::Sell)?;
                    self.approvers.retain(|(id, _)| *id != s.user_id);
                    if self.approvers.is_empty() {
                        return Err(CoreError::InvalidInput(
                            "Belum ada kasir lain. Tambahkan di Pengaturan, Pengguna.",
                        ));
                    }
                    self.handing = Some(String::new());
                }
                self.dialog = Dialog::CashCount;
            }
            (Dialog::HandOver, Intent::NextApprover) => self.next_approver(),
            (Dialog::HandOver, Intent::HandOver(pin)) => {
                if let (Some(count), Some(note)) = (self.counted.clone(), self.handing.clone()) {
                    let next = self.approver(s);
                    let (next, id) = self.core.hand_over(s, &count, &note, (&next, &pin))?;
                    self.counted = None;
                    self.handing = None;
                    self.show_shift(s, &id)?;
                    self.load_drawer(&next)?;
                    self.notice = format!("Kas diserahkan ke {}.", next.user_name);
                    self.session = Some(next);
                }
            }
            (Dialog::CashCount, Intent::CashCount(typed)) => {
                const COUNT: &str = "Isi jumlah lembar atau keping dengan angka saja.";
                let count = drawer_count(&typed).ok_or(CoreError::InvalidInput(COUNT))?;
                if typed.iter().all(|t| t.trim().is_empty()) {
                    return Err(CoreError::InvalidInput(
                        "Hitung uang di laci dulu. Isi 0 bila laci kosong.",
                    ));
                }
                let expected = self.core.compare_drawer(s, &count)?;
                let counted = count.total();
                if expected == counted && self.handing.is_some() {
                    self.counted = Some(count);
                    self.dialog = Dialog::HandOver;
                } else if expected == counted {
                    self.finish_shift(s, &count, "")?;
                } else {
                    self.dialog = Dialog::CashDiff {
                        expected: format_rupiah(expected),
                        counted: format_rupiah(counted),
                        difference: signed_rupiah(Money(counted.0 - expected.0)),
                    };
                    self.counted = Some(count);
                }
            }
            (Dialog::CashDiff { .. }, Intent::CloseShift(note)) => {
                if self.handing.is_some() {
                    if note.trim().is_empty() {
                        return Err(CoreError::InvalidInput(
                            "Isi alasannya, paling banyak 100 huruf.",
                        ));
                    }
                    self.handing = Some(note);
                    self.dialog = Dialog::HandOver;
                } else if let Some(count) = self.counted.clone() {
                    self.finish_shift(s, &count, &note)?;
                }
            }
            (Dialog::None, Intent::SelectShift(index)) => {
                if let Some(drawer) = &mut self.drawer {
                    drawer.selected = index.min(drawer.history.len().saturating_sub(1));
                }
            }
            (Dialog::None, Intent::MoveShift(step)) => {
                if let Some(drawer) = &mut self.drawer {
                    let last = drawer.history.len().saturating_sub(1);
                    drawer.selected = drawer.selected.saturating_add_signed(step).min(last);
                }
            }
            (Dialog::None, Intent::OpenShiftReport) => {
                let chosen = self.drawer.as_ref();
                if let Some(shift) = chosen.and_then(|d| d.history.get(d.selected)) {
                    let id = shift.id.clone();
                    self.show_shift(s, &id)?;
                }
            }
            (Dialog::ShiftReport { shift_id, .. }, Intent::Reprint) => {
                let who = self.closer.clone().unwrap_or(s.clone());
                match self.core.print_shift(&who, &shift_id)? {
                    Some(job) => return Ok(vec![Effect::Print(job)]),
                    None => self.notice = "Printer belum diatur.".into(),
                }
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    fn finish_shift(
        &mut self,
        s: &Session,
        count: &DrawerCount,
        note: &str,
    ) -> Result<(), CoreError> {
        let id = self.core.close_shift(s, count, note)?;
        self.counted = None;
        self.load_drawer(s)?;
        self.show_shift(s, &id)?;
        self.notice = "Kas ditutup.".into();
        Ok(())
    }

    fn show_shift(&mut self, s: &Session, id: &str) -> Result<(), CoreError> {
        self.dialog = Dialog::ShiftReport {
            shift_id: id.into(),
            preview: self.core.shift_lines(s, id)?,
        };
        self.closer = Some(s.clone());
        Ok(())
    }

    pub(super) fn cash_view(&self) -> Option<CashView> {
        let drawer = self.drawer.as_ref()?;
        let history = drawer.history.iter().filter_map(|shift| {
            let end = shift.closed.as_ref()?;
            Some(ShiftView {
                closed: self.core.local_time(end.at),
                by: end.by.clone(),
                counted: format_rupiah(end.counted),
                difference: signed_rupiah(Money(end.counted.0 - end.expected.0)),
                matches: end.counted == end.expected,
            })
        });
        Some(CashView {
            open: drawer.shift.is_some(),
            opened: drawer.shift.as_ref().map_or(String::new(), |shift| {
                format!(
                    "Dibuka {} oleh {}, modal awal Rp {}",
                    self.core.local_time(shift.opened_at),
                    shift.opened_by,
                    format_rupiah(shift.opening)
                )
            }),
            moves: drawer
                .moves
                .iter()
                .map(|m| CashMoveView {
                    time: self.core.clock_time(m.at),
                    user: m.user.clone(),
                    reason: match m.kind {
                        CashKind::Drop => format!("Setor: {}", m.reason),
                        _ => m.reason.clone(),
                    },
                    amount: signed_rupiah(Money(match m.kind {
                        CashKind::In => m.amount.0,
                        _ => -m.amount.0,
                    })),
                })
                .collect(),
            history: history.collect(),
            selected: drawer.selected,
        })
    }
}
