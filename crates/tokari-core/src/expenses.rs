//! What running the shop costs.

use tokari_data::expenses::{self, Expense, NewExpense};
use tokari_data::reports::Range;
use tokari_data::shifts::{self, CashKind};
use tokari_data::stock::By;
use tokari_domain::{MAX_PRICE, Money};

use crate::{Core, CoreError, Right, Session};

/// Offered first; another may be typed.
pub const EXPENSES: [&str; 8] = [
    "Listrik dan air",
    "Gaji",
    "Sewa",
    "Transportasi",
    "Perlengkapan",
    "Perbaikan",
    "Pajak dan iuran",
    "Lain-lain",
];

pub(crate) fn checked_category(text: &str) -> Result<&str, CoreError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 40 {
        return Err(CoreError::InvalidInput(
            "Isi kategori biaya, paling banyak 40 huruf.",
        ));
    }
    Ok(EXPENSES
        .into_iter()
        .find(|known| known.eq_ignore_ascii_case(text))
        .unwrap_or(text))
}

impl Core {
    /// Notes an expense that was not paid from the drawer. One that was is noted
    /// by [`Core::move_cash`].
    pub fn add_expense(
        &mut self,
        s: &Session,
        category: &str,
        amount: Money,
        note: &str,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::Purchase)?;
        let category = checked_category(category)?;
        if !(1..=MAX_PRICE).contains(&amount.0) {
            return Err(CoreError::InvalidInput("Isi nominal lebih dari 0."));
        }
        let note = note.trim();
        if note.chars().count() > 100 {
            return Err(CoreError::InvalidInput("Catatan paling banyak 100 huruf."));
        }
        let new = NewExpense {
            category,
            amount,
            note,
            business_date: self.today(),
            cash_move_id: None,
            undoes: None,
        };
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db.write(|c| expenses::insert(c, &new, by))?;
        Ok(())
    }

    /// Newest first.
    pub fn expenses(&self, s: &Session, range: Range) -> Result<Vec<Expense>, CoreError> {
        self.allow(s, Right::Purchase)?;
        Ok(expenses::list(self.db.read(), range)?)
    }

    /// Undoes an expense noted by mistake. What was taken from the drawer still
    /// open goes back into it; one that is closed has been counted.
    pub fn undo_expense(&mut self, s: &Session, expense: &Expense) -> Result<(), CoreError> {
        self.allow(s, Right::Purchase)?;
        if expense.undone || expense.amount.0 < 0 {
            return Err(CoreError::InvalidInput("Biaya ini sudah dibatalkan."));
        }
        let business_date = self.today();
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        let same_drawer = expense.from_drawer
            && self
                .shift()?
                .is_some_and(|open| open.opened_at <= expense.at);
        self.db.write(|c| {
            let back = match same_drawer {
                true => {
                    let reason = format!("Batal: {}", expense.category);
                    let id = shifts::move_cash(c, CashKind::In, expense.amount, &reason, by)?;
                    Some(id)
                }
                false => None,
            };
            let new = NewExpense {
                category: &expense.category,
                amount: Money(-expense.amount.0),
                note: &expense.note,
                business_date,
                cash_move_id: back.as_deref(),
                undoes: Some(&expense.id),
            };
            expenses::insert(c, &new, by)
        })?;
        Ok(())
    }
}
