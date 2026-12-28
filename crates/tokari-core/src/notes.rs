//! The note on screen, notes set aside, and goods back without a note.

use tokari_data::drafts::{self, Held};
use tokari_data::returns::{self, BlindReturn, ReturnRecord};
use tokari_data::stock::By;
use tokari_domain::{Cart, format_rupiah};
use tokari_print::{Line, Row, slip};

use crate::cash::checked_reason;
use crate::{Core, CoreError, PrintJob, Right, Session};

const MAX_HELD: i64 = 50;
const MAX_LABEL: usize = 40;

impl Core {
    fn by<'a>(&self, s: &'a Session) -> By<'a> {
        By {
            user_id: &s.user_id,
            now: self.clock.now(),
        }
    }

    /// Writes the note down as it is now, so that a power cut does not lose it.
    pub fn keep_note(&mut self, s: &Session, cart: &Cart) -> Result<(), CoreError> {
        let by = self.by(s);
        Ok(self.db.write(|c| drafts::save_open(c, cart.lines(), by))?)
    }

    /// The note that was on screen when the program stopped.
    pub fn open_note(&self) -> Result<Cart, CoreError> {
        Ok(Cart::from_lines(drafts::open(self.db.read())?))
    }

    pub fn hold_note(&mut self, s: &Session, label: &str, cart: &Cart) -> Result<(), CoreError> {
        self.allow(s, Right::Sell)?;
        let label = label.trim();
        if label.chars().count() > MAX_LABEL {
            return Err(CoreError::InvalidInput("Nama paling banyak 40 huruf."));
        }
        if self.held_count()? >= MAX_HELD {
            return Err(CoreError::InvalidInput(
                "Sudah 50 nota ditahan. Selesaikan sebagian dulu.",
            ));
        }
        let by = self.by(s);
        Ok(self
            .db
            .write(|c| drafts::hold(c, label, cart.lines(), by))?)
    }

    pub fn held_count(&self) -> Result<i64, CoreError> {
        Ok(drafts::held_count(self.db.read())?)
    }

    /// Oldest first.
    pub fn held_notes(&self) -> Result<Vec<Held>, CoreError> {
        Ok(drafts::held(self.db.read())?)
    }

    /// Puts a held note back on screen, at today's prices. Returns whether any
    /// of those changed meanwhile.
    pub fn recall_note(&mut self, s: &Session, id: &str) -> Result<(Cart, bool), CoreError> {
        self.allow(s, Right::Sell)?;
        let by = self.by(s);
        let mut cart = Cart::from_lines(self.db.write(|c| drafts::recall(c, id, by))?);
        let changed = self.refresh_cart(&mut cart)?;
        if changed {
            self.keep_note(s, &cart)?;
        }
        Ok((cart, changed))
    }

    pub fn discard_note(&mut self, s: &Session, id: &str) -> Result<(), CoreError> {
        self.allow(s, Right::Sell)?;
        let by = self.by(s);
        Ok(self.db.write(|c| drafts::discard(c, id, by))?)
    }

    /// Takes back what is in `cart` for cash, at today's prices.
    pub fn return_without_note(
        &mut self,
        s: &Session,
        approver_id: &str,
        pin: &str,
        cart: &Cart,
        reason: &str,
        restocked: bool,
    ) -> Result<ReturnRecord, CoreError> {
        let reason = checked_reason(reason)?;
        self.check_drawer()?;
        let s = self.approve(s, Right::Correct, approver_id, pin)?;
        let approved_by = self.allow(&s, Right::Correct)?;
        let store = self.store()?;
        let new = BlindReturn {
            terminal: &store.terminal,
            business_date: self.today(),
            by: self.by(&s),
            approved_by: approved_by.as_deref(),
            reason,
            lines: cart.lines(),
            restocked,
        };
        Ok(self.db.write(|c| returns::save_blind(c, &new))?)
    }

    /// A return as laid out for the printer.
    pub fn return_lines(&self, return_id: &str) -> Result<Vec<Line>, CoreError> {
        let made = returns::load(self.db.read(), return_id)?;
        let mut rows = vec![
            Row::Center(self.store()?.name, true),
            Row::Center("RETUR TANPA NOTA".into(), true),
            Row::Rule,
            Row::Left(format!("No: {}", made.head.number)),
            Row::Left(self.local_time(made.head.created_at)),
            Row::Left(format!("Kasir: {}", made.cashier)),
        ];
        if let Some(name) = made.approved_by {
            rows.push(Row::Left(format!("Disetujui: {name}")));
        }
        rows.push(Row::Left(format!("Alasan: {}", made.head.reason)));
        rows.push(Row::Rule);
        for item in made.items {
            rows.push(Row::Left(item.name));
            rows.push(Row::Pair(
                format!(
                    "  {} {} x {}",
                    item.qty.0 / 1000,
                    item.unit_name,
                    format_rupiah(item.unit_price)
                ),
                format_rupiah(item.subtotal),
                false,
            ));
        }
        rows.extend([
            Row::Rule,
            Row::Pair(
                "UANG KEMBALI".into(),
                format_rupiah(made.head.paid_back),
                true,
            ),
            Row::Rule,
        ]);
        Ok(slip(&rows, self.paper()?))
    }

    pub fn print_return(&self, return_id: &str) -> Result<Option<PrintJob>, CoreError> {
        self.slip_job("Nota retur", self.return_lines(return_id)?)
    }
}
