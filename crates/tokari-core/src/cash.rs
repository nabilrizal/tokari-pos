//! Opening, using, and closing the cash drawer.

use tokari_data::audit;
use tokari_data::shifts::{self, CashKind, CashMove, Count, Shift, Totals};
use tokari_data::stock::By;
use tokari_domain::{ByMethod, MAX_PRICE, Money, format_rupiah};
use tokari_print::{Line, Row, slip};

use crate::{Core, CoreError, PrintJob, Session};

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

    pub fn shift_history(&self) -> Result<Vec<Shift>, CoreError> {
        Ok(shifts::history(self.db.read(), HISTORY)?)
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

    pub fn move_cash(
        &mut self,
        s: &Session,
        kind: CashKind,
        amount: Money,
        reason: &str,
    ) -> Result<(), CoreError> {
        if !(1..=MAX_PRICE).contains(&amount.0) {
            return Err(CoreError::InvalidInput("Isi nominal lebih dari 0."));
        }
        let reason = checked_reason(reason)?;
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db
            .write(|c| shifts::move_cash(c, kind, amount, reason, by))?;
        Ok(())
    }

    /// What should be in the drawer. Logged with the count, so that counting
    /// again after seeing the answer leaves a trace.
    pub fn compare_drawer(&mut self, s: &Session, count: &DrawerCount) -> Result<Money, CoreError> {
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
        let Some(shift) = self.shift()? else {
            return Err(CoreError::InvalidInput("Kas sudah ditutup."));
        };
        let expected = shifts::expected(self.db.read(), &shift)?;
        let note = match note.trim() {
            "" if expected == count.total() => "",
            _ => checked_reason(note)?,
        };
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        let detail = count.detail();
        let count = Count {
            counted: count.total(),
            detail: &detail,
            note,
        };
        self.db.write(|c| shifts::close(c, &count, by))?;
        Ok(shift.id)
    }

    /// Records that the running totals were looked at, then lays them out.
    pub fn x_report(&mut self, s: &Session) -> Result<Vec<Line>, CoreError> {
        let Some(shift) = self.shift()? else {
            return Err(CoreError::InvalidInput("Kas sudah ditutup."));
        };
        self.log(s, "shift.x_report", &shift.id)?;
        self.shift_lines(&shift.id)
    }

    /// The report of a shift, laid out for the printer. While it is open what
    /// should be in the drawer is left out, so that it is counted unseen.
    pub fn shift_lines(&self, shift_id: &str) -> Result<Vec<Line>, CoreError> {
        let conn = self.db.read();
        let shift = shifts::get(conn, shift_id)?;
        let Totals {
            sales,
            notes,
            refunds,
            returns,
            debts,
            cash_in,
            cash_out,
            drops,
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
    pub fn print_shift(&self, shift_id: &str) -> Result<Option<PrintJob>, CoreError> {
        self.slip_job("Laporan kas", self.shift_lines(shift_id)?)
    }
}
