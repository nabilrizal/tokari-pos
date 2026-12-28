//! Customers and what they owe.

use chrono::NaiveDate;
use tokari_data::customers::{self, Customer, CustomerInput, DebtMove, DebtPayment};
use tokari_data::stock::By;
use tokari_domain::{Aging, MAX_PRICE, Method, Money, aging, format_rupiah, outstanding};
use tokari_print::{Row, slip};

use crate::{Core, CoreError, PrintJob, Right, Session};

const SHOWN: usize = 100;
const MAX_REFERENCE: usize = 40;

/// A customer's account on one day.
#[derive(Debug, Clone)]
pub struct Account {
    pub customer: Customer,
    /// Newest first.
    pub moves: Vec<DebtMove>,
    pub aging: Aging,
    /// When the oldest unpaid debt is due.
    pub due: Option<NaiveDate>,
}

/// A trimmed reference that cannot be a card number.
pub(crate) fn checked_reference(text: &str) -> Result<&str, CoreError> {
    let text = text.trim();
    if text.chars().count() > MAX_REFERENCE {
        return Err(CoreError::InvalidInput(
            "Nomor referensi paling banyak 40 huruf.",
        ));
    }
    Ok(text)
}

/// Card numbers have 13 to 19 digits, often in groups.
pub(crate) fn looks_like_card(text: &str) -> bool {
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    let only = text
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b' ' || b == b'-');
    only && (13..=19).contains(&digits)
}

fn checked(input: &CustomerInput) -> Result<CustomerInput, CoreError> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(CoreError::InvalidInput(
            "Isi nama pelanggan, paling banyak 60 huruf.",
        ));
    }
    let phone = input.phone.trim();
    let allowed = |c: char| c.is_ascii_digit() || " +-".contains(c);
    if phone.len() > 20 || !phone.chars().all(allowed) {
        return Err(CoreError::InvalidInput(
            "Nomor HP hanya angka, paling banyak 20.",
        ));
    }
    if input.limit.is_some_and(|l| !(0..=MAX_PRICE).contains(&l.0)) {
        return Err(CoreError::InvalidInput("Batas kasbon terlalu besar."));
    }
    Ok(CustomerInput {
        name: name.into(),
        phone: phone.into(),
        limit: input.limit,
    })
}

impl Core {
    pub fn customers(&self, text: &str) -> Result<Vec<Customer>, CoreError> {
        Ok(customers::search(self.db.read(), text, SHOWN)?)
    }

    pub fn customer(&self, id: &str) -> Result<Customer, CoreError> {
        Ok(customers::get(self.db.read(), id)?)
    }

    /// Adds a customer, or changes the one with `id`.
    pub fn save_customer(
        &mut self,
        s: &Session,
        id: Option<&str>,
        input: &CustomerInput,
    ) -> Result<Customer, CoreError> {
        self.allow(s, Right::Sell)?;
        let input = checked(input)?;
        let old = id.map(|id| self.customer(id)).transpose()?;
        if old.and_then(|c| c.limit) != input.limit {
            self.allow(s, Right::Credit)?;
        }
        let twin = |c: &Customer| {
            Some(c.id.as_str()) != id && c.name == input.name && c.phone == input.phone
        };
        if self.customers(&input.name)?.iter().any(twin) {
            return Err(CoreError::InvalidInput(
                "Pelanggan dengan nama dan nomor HP itu sudah ada.",
            ));
        }
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        Ok(self.db.write(|c| match id {
            None => customers::insert(c, &input, by),
            Some(id) => {
                customers::update(c, id, &input, by)?;
                customers::get(c, id)
            }
        })?)
    }

    /// Removes name and phone number. Notes stay, without them.
    pub fn erase_customer(&mut self, s: &Session, id: &str) -> Result<(), CoreError> {
        self.allow(s, Right::Credit)?;
        if self.customer(id)?.debt.0 != 0 {
            return Err(CoreError::InvalidInput(
                "Pelanggan ini masih punya kasbon. Lunasi dulu sebelum dihapus.",
            ));
        }
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db.write(|c| customers::erase(c, id, by))?;
        Ok(())
    }

    /// Refuses when `amount` more would pass the customer's limit.
    pub fn check_limit(&self, customer: &Customer, amount: Money) -> Result<(), CoreError> {
        match customer.limit {
            Some(Money(0)) => Err(CoreError::Refused(format!(
                "{} tidak boleh kasbon. Ubah batasnya di Pelanggan (Ctrl+B).",
                customer.name
            ))),
            Some(limit) if customer.debt.0.saturating_add(amount.0) > limit.0 => {
                Err(CoreError::Refused(format!(
                    "Melewati batas kasbon {}. Batas Rp {}, sudah kasbon Rp {}.",
                    customer.name,
                    format_rupiah(limit),
                    format_rupiah(customer.debt)
                )))
            }
            _ => Ok(()),
        }
    }

    pub fn account(&self, id: &str) -> Result<Account, CoreError> {
        let conn = self.db.read();
        let (owed, paid) = customers::debts(conn, id)?;
        let left = outstanding(&owed, paid);
        Ok(Account {
            customer: customers::get(conn, id)?,
            moves: customers::moves(conn, id)?,
            aging: aging(&left, self.today()),
            due: left.iter().map(|d| d.due).min(),
        })
    }

    /// Takes an instalment and returns what is still owed.
    pub fn pay_debt(
        &mut self,
        s: &Session,
        id: &str,
        amount: Money,
        method: Method,
        reference: &str,
    ) -> Result<Money, CoreError> {
        self.allow(s, Right::Sell)?;
        self.check_drawer()?;
        if amount.0 <= 0 {
            return Err(CoreError::InvalidInput("Isi nominal lebih dari 0."));
        }
        if method == Method::Credit {
            return Err(CoreError::InvalidInput("Pilih cara bayar selain kasbon."));
        }
        let reference = checked_reference(reference)?;
        if looks_like_card(reference) {
            return Err(CoreError::InvalidInput(
                "Jangan simpan nomor kartu. Isi nomor struk EDC saja.",
            ));
        }
        let customer = self.customer(id)?;
        if amount > customer.debt {
            return Err(CoreError::Refused(format!(
                "Kasbonnya hanya Rp {}.",
                format_rupiah(customer.debt)
            )));
        }
        let new = DebtPayment {
            customer_id: id,
            amount,
            method,
            reference,
            business_date: self.today(),
        };
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db.write(|c| customers::pay(c, &new, by))?;
        Ok(Money(customer.debt.0 - amount.0))
    }

    /// Proof of the latest instalment, or `None` without a printer.
    pub fn print_debt_payment(&self, s: &Session, id: &str) -> Result<Option<PrintJob>, CoreError> {
        let account = self.account(id)?;
        let Some(last) = account
            .moves
            .iter()
            .find(|m| m.kind == customers::DebtKind::Payment)
        else {
            return Ok(None);
        };
        let pair = |label: &str, amount: i64, bold| {
            Row::Pair(label.into(), format_rupiah(Money(amount)), bold)
        };
        let rows = [
            Row::Center(self.store()?.name, true),
            Row::Center("BAYAR KASBON".into(), true),
            Row::Rule,
            Row::Left(self.local_time(last.at)),
            Row::Left(format!("Kasir: {}", s.user_name)),
            Row::Left(format!("Pelanggan: {}", account.customer.name)),
            Row::Left(format!("Lewat: {}", last.detail)),
            Row::Rule,
            pair("Kasbon", last.balance.0 - last.amount.0, false),
            pair("Dibayar", -last.amount.0, true),
            pair("Sisa kasbon", last.balance.0, true),
            Row::Rule,
        ];
        self.slip_job("Bukti bayar", slip(&rows, self.paper()?))
    }
}
