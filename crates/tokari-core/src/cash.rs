//! Opening, using, and closing the cash drawer.

use tokari_data::audit;
use tokari_data::expenses::{self, NewExpense};
use tokari_data::shifts::{self, Balance, CashKind, CashMove, Count, Shift, Totals};
use tokari_data::stock::By;
use tokari_domain::{ByMethod, MAX_PRICE, Money, format_rupiah};
use tokari_print::{Line, Row, slip};

use crate::expenses::checked_category;
use crate::{Core, CoreError, PrintJob, PrinterConfig, Right, Session};

/// Notes and coins, largest first.
pub const DENOMINATIONS: [i64; 10] = [
    100_000, 50_000, 20_000, 10_000, 5_000, 2_000, 1_000, 500, 200, 100,
];
const HISTORY: usize = 100;
const MAX_REASON: usize = 100;

/// Money counted in the drawer, as pieces of each denomination.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawerCount(pub [u32; DENOMINATIONS.len()]);

impl DrawerCount {
    pub fn total(&self) -> Money {
        // Ten counts of 32 bits times at most 100 000 stay far below the limit.
        Money(self.pieces().map(|(value, n)| value * i64::from(n)).sum())
    }

    fn pieces(&self) -> impl Iterator<Item = (i64, u32)> {
        DENOMINATIONS.into_iter().zip(self.0)
    }

    fn detail(&self) -> String {
        let parts: Vec<String> = self
            .pieces()
            .filter(|(_, n)| *n > 0)
            .map(|(value, n)| format!("{value}x{n}"))
            .collect();
        parts.join(",")
    }
}

/// A trimmed reason that someone can read later.
pub(crate) fn checked_reason(text: &str) -> Result<&str, CoreError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_REASON {
        return Err(CoreError::InvalidInput(
            "Isi alasannya, paling banyak 100 huruf.",
        ));
    }
    Ok(text)
}

/// `-5.000`, `+5.000`, or `0`.
pub fn signed_rupiah(m: Money) -> String {
    match m.0 {
        1.. => format!("+{}", format_rupiah(m)),
        _ => format_rupiah(m),
    }
}

impl Core {
    pub fn shift(&self) -> Result<Option<Shift>, CoreError> {
        Ok(shifts::current(self.db.read())?)
    }

    /// Closed shifts of everyone, the latest first.
    pub fn shift_history(&self, s: &Session) -> Result<Vec<Shift>, CoreError> {
        self.allow(s, Right::CashReports)?;
        Ok(shifts::history(self.db.read(), HISTORY)?)
    }

    /// How the shifts each person closed came out.
    pub fn cash_balances(&self, s: &Session) -> Result<Vec<Balance>, CoreError> {
        self.allow(s, Right::CashReports)?;
        Ok(shifts::balances(self.db.read())?)
    }

    pub fn cash_moves(&self, shift_id: &str) -> Result<Vec<CashMove>, CoreError> {
        Ok(shifts::moves(self.db.read(), shift_id)?)
    }

    /// Refuses when the shop wants the drawer opened first and it is not.
    pub fn check_drawer(&self) -> Result<(), CoreError> {
        if self.store()?.require_shift && self.shift()?.is_none() {
            return Err(CoreError::InvalidInput(
                "Kas belum dibuka. Tekan Ctrl+K untuk membukanya.",
            ));
        }
        Ok(())
    }

    pub fn open_shift(&mut self, s: &Session, opening: Money) -> Result<(), CoreError> {
        self.allow(s, Right::Sell)?;
        if !(0..=MAX_PRICE).contains(&opening.0) {
            return Err(CoreError::InvalidInput("Modal awal terlalu besar."));
        }
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db.write(|c| shifts::open(c, opening, by))?;
        Ok(())
    }

    /// `expense` is the kind of expense money taken out was for, if it was one.
    pub fn move_cash(
        &mut self,
        s: &Session,
        kind: CashKind,
        amount: Money,
        reason: &str,
        expense: Option<&str>,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::Sell)?;
        if !(1..=MAX_PRICE).contains(&amount.0) {
            return Err(CoreError::InvalidInput("Isi nominal lebih dari 0."));
        }
        let category = expense
            .filter(|_| kind == CashKind::Out)
            .map(checked_category)
            .transpose()?;
        let reason = match (reason.trim(), category) {
            ("", Some(category)) => category,
            _ => checked_reason(reason)?,
        };
        let business_date = self.today();
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db.write(|c| {
            let id = shifts::move_cash(c, kind, amount, reason, by)?;
            let Some(category) = category else {
                return Ok(());
            };
            let new = NewExpense {
                category,
                amount,
                note: if reason == category { "" } else { reason },
                business_date,
                cash_move_id: Some(&id),
                undoes: None,
            };
            expenses::insert(c, &new, by)
        })?;
        Ok(())
    }

    /// What should be in the drawer. Logged with the count, so that counting
    /// again after seeing the answer leaves a trace.
    pub fn compare_drawer(&mut self, s: &Session, count: &DrawerCount) -> Result<Money, CoreError> {
        self.allow(s, Right::Sell)?;
        let Some(shift) = self.shift()? else {
            return Err(CoreError::InvalidInput("Kas sudah ditutup."));
        };
        let expected = shifts::expected(self.db.read(), &shift)?;
        let detail = format!("counted={} expected={}", count.total().0, expected.0);
        let now = self.clock.now();
        self.db
            .write(|c| audit::append(c, now, Some(&s.user_id), "shift.counted", Some(&detail)))?;
        Ok(expected)
    }

    /// Closes the drawer and returns the id of the shift. A difference needs a
    /// `note`.
    pub fn close_shift(
        &mut self,
        s: &Session,
        count: &DrawerCount,
        note: &str,
    ) -> Result<String, CoreError> {
        if self.held_count()? > 0 {
            return Err(CoreError::InvalidInput(
                "Masih ada nota yang ditahan. Selesaikan atau hapus dulu lewat Ctrl+H.",
            ));
        }
        self.end_shift(s, count, note, None)
    }

    /// Closes the drawer and opens it again for the next cashier, with what is
    /// in it. Returns their session and the id of the closed shift.
    pub fn hand_over(
        &mut self,
        s: &Session,
        count: &DrawerCount,
        note: &str,
        next: (&str, &str),
    ) -> Result<(Session, String), CoreError> {
        let (next_id, pin) = next;
        if next_id == s.user_id {
            return Err(CoreError::InvalidInput("Pilih kasir yang menggantikan."));
        }
        if !self
            .approvers(Right::Sell)?
            .iter()
            .any(|(id, _)| id == next_id)
        {
            return Err(CoreError::InvalidInput(
                "Pengguna itu tidak bisa berjualan.",
            ));
        }
        // Said before their PIN is asked for in vain.
        self.checked_close(s, count, note)?;
        let next = self.login(next_id, pin)?;
        let id = self.end_shift(s, count, note, Some(&next))?;
        Ok((next, id))
    }

    /// The open shift and the note to close it with.
    fn checked_close<'a>(
        &self,
        s: &Session,
        count: &DrawerCount,
        note: &'a str,
    ) -> Result<(Shift, &'a str), CoreError> {
        self.allow(s, Right::Sell)?;
        let Some(shift) = self.shift()? else {
            return Err(CoreError::InvalidInput("Kas sudah ditutup."));
        };
        let expected = shifts::expected(self.db.read(), &shift)?;
        let note = match note.trim() {
            "" if expected == count.total() => "",
            _ => checked_reason(note)?,
        };
        Ok((shift, note))
    }

    fn end_shift(
        &mut self,
        s: &Session,
        count: &DrawerCount,
        note: &str,
        next: Option<&Session>,
    ) -> Result<String, CoreError> {
        let (shift, note) = self.checked_close(s, count, note)?;
        let now = self.clock.now();
        let detail = count.detail();
        let count = Count {
            counted: count.total(),
            detail: &detail,
            note,
        };
        self.db.write(|c| {
            let user_id = &s.user_id;
            shifts::close(c, &count, By { user_id, now })?;
            next.map_or(Ok(()), |next| {
                let user_id = &next.user_id;
                shifts::open(c, count.counted, By { user_id, now })
            })
        })?;
        Ok(shift.id)
    }

    /// Opens the drawer without a sale.
    pub fn open_drawer(&mut self, s: &Session, reason: &str) -> Result<PrintJob, CoreError> {
        let reason = checked_reason(reason)?;
        let target = self.printer()?;
        if !matches!(
            target,
            PrinterConfig::Windows { .. } | PrinterConfig::Lan { .. }
        ) {
            return Err(CoreError::InvalidInput(
                "Laci dibuka lewat printer struk. Atur printernya di Pengaturan dulu.",
            ));
        }
        self.not_in_practice()?;
        let approver = self.allow(s, Right::OpenDrawer)?;
        let detail = match approver {
            Some(id) => format!("{reason} disetujui={id}"),
            None => reason.to_string(),
        };
        self.log(s, "drawer.opened", &detail)?;
        Ok(PrintJob {
            title: "Buka laci",
            job_id: String::new(),
            sale_id: String::new(),
            target,
            open_drawer: true,
            lines: Vec::new(),
        })
    }

    /// Records that the running totals were looked at, then lays them out.
    pub fn x_report(&mut self, s: &Session) -> Result<Vec<Line>, CoreError> {
        self.allow(s, Right::CashReports)?;
        let Some(shift) = self.shift()? else {
            return Err(CoreError::InvalidInput("Kas sudah ditutup."));
        };
        self.log(s, "shift.x_report", &shift.id)?;
        self.shift_lines(s, &shift.id)
    }

    /// The report of a shift, laid out for the printer. While it is open what
    /// should be in the drawer is left out, so that it is counted unseen.
    /// Whoever closed it may see it too.
    pub fn shift_lines(&self, s: &Session, shift_id: &str) -> Result<Vec<Line>, CoreError> {
        let conn = self.db.read();
        let shift = shifts::get(conn, shift_id)?;
        if !matches!(&shift.closed, Some(end) if end.by_id == s.user_id) {
            self.allow(s, Right::CashReports)?;
        }
        let Totals {
            sales,
            notes,
            refunds,
            returns,
            debts,
            cash_in,
            cash_out,
            drops,
            suppliers,
        } = shifts::totals(conn, shift_id)?;
        let store = self.store()?;
        let title = match shift.closed {
            Some(_) => "TUTUP KAS",
            None => "LAPORAN X",
        };
        let pair = |label: &str, amount: String| Row::Pair(label.into(), amount, false);
        let mut rows = vec![
            Row::Center(store.name, true),
            Row::Center(title.into(), true),
            Row::Rule,
            Row::Left(format!("Terminal: {}", store.terminal)),
            Row::Left(format!("Buka : {}", self.local_time(shift.opened_at))),
            Row::Left(format!("Oleh : {}", shift.opened_by)),
        ];
        if let Some(end) = &shift.closed {
            rows.push(Row::Left(format!("Tutup: {}", self.local_time(end.at))));
            rows.push(Row::Left(format!("Oleh : {}", end.by)));
        }
        rows.extend([
            Row::Rule,
            pair("Modal awal", format_rupiah(shift.opening)),
            pair(
                &format!("Penjualan ({notes} nota)"),
                format_rupiah(sales.total()),
            ),
        ]);
        let by_method = |sums: &ByMethod, sign: i64| -> Vec<Row> {
            sums.used()
                .map(|(m, amount)| {
                    let amount = Money(amount.0 * sign);
                    pair(&format!("  {}", m.label()), format_rupiah(amount))
                })
                .collect()
        };
        rows.extend(by_method(&sales, 1));
        rows.push(pair(
            &format!("Retur ({returns})"),
            signed_rupiah(Money(-refunds.total().0)),
        ));
        rows.extend(by_method(&refunds, -1));
        rows.push(pair("Bayar kasbon", format_rupiah(debts.total())));
        rows.extend(by_method(&debts, 1));
        rows.extend([
            pair("Uang masuk", format_rupiah(cash_in)),
            pair("Uang keluar", signed_rupiah(Money(-cash_out.0))),
            pair("Setoran", signed_rupiah(Money(-drops.0))),
        ]);
        if suppliers.0 != 0 {
            rows.push(pair("Bayar supplier", signed_rupiah(Money(-suppliers.0))));
        }
        if let Some(end) = &shift.closed {
            rows.extend([
                Row::Rule,
                pair("Tunai seharusnya", format_rupiah(end.expected)),
                pair("Dihitung", format_rupiah(end.counted)),
                Row::Pair(
                    "SELISIH".into(),
                    signed_rupiah(Money(end.counted.0 - end.expected.0)),
                    true,
                ),
            ]);
            if !end.note.is_empty() {
                rows.push(Row::Left(format!("Alasan: {}", end.note)));
            }
            if !end.detail.is_empty() {
                rows.push(Row::Rule);
            }
            for part in end.detail.split(',') {
                let Some((value, n)) = part.split_once('x') else {
                    continue;
                };
                let (Ok(value), Ok(n)) = (value.parse::<i64>(), n.parse::<i64>()) else {
                    continue;
                };
                rows.push(pair(
                    &format!("{} x {n}", format_rupiah(Money(value))),
                    format_rupiah(Money(value * n)),
                ));
            }
        }
        let moves = shifts::moves(conn, shift_id)?;
        if !moves.is_empty() {
            rows.push(Row::Rule);
        }
        for m in moves.iter().rev() {
            let (label, amount) = match m.kind {
                CashKind::In => (m.reason.clone(), m.amount.0),
                CashKind::Out => (m.reason.clone(), -m.amount.0),
                CashKind::Drop => (format!("Setor: {}", m.reason), -m.amount.0),
            };
            rows.push(pair(&label, signed_rupiah(Money(amount))));
        }
        rows.push(Row::Rule);
        Ok(slip(&rows, self.paper()?))
    }

    /// The closing report for the printer, or `None` without one.
    pub fn print_shift(&self, s: &Session, shift_id: &str) -> Result<Option<PrintJob>, CoreError> {
        self.slip_job("Laporan kas", self.shift_lines(s, shift_id)?)
    }
}
