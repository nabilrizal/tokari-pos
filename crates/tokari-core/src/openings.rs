//! What the shop had and what was owed on the day it began with Tokari.

use chrono::{Days, NaiveDate};
use tokari_data::customers::{self, CustomerInput};
use tokari_data::openings::{self, NewOpening, Opening, Party};
use tokari_data::products::ProductRow;
use tokari_data::stock::{self, By};
use tokari_data::{DataError, purchases};
use tokari_domain::{MAX_PRICE, Money, Qty};

use crate::purchases::checked_supplier;
use crate::{Core, CoreError, Right, Session};

const SHOWN: usize = 100;

impl Core {
    /// Debts from before: those of customers first, and then those to suppliers
    /// for someone who may see them.
    pub fn openings(&self, s: &Session) -> Result<Vec<Opening>, CoreError> {
        self.allow(s, Right::Manage)?;
        let mut found = openings::list(self.db.read(), Party::Customer)?;
        if self.may(s, Right::Purchase) {
            found.extend(openings::list(self.db.read(), Party::Supplier)?);
        }
        Ok(found)
    }

    /// Writes down what `name` owed, or was owed, since a day. Someone not known
    /// yet is added.
    pub fn add_opening(
        &mut self,
        s: &Session,
        party: Party,
        name: &str,
        amount: Money,
        since: Option<NaiveDate>,
    ) -> Result<(), CoreError> {
        self.allow_opening(s, party)?;
        if !(1..=MAX_PRICE).contains(&amount.0) {
            return Err(CoreError::InvalidInput("Isi jumlah lebih dari 0."));
        }
        let now = self.clock.now();
        let today = self.local_day(now);
        let date = since.unwrap_or(today);
        if date > today {
            return Err(CoreError::InvalidInput(
                "Tanggalnya belum lewat. Isi tanggal utang itu dibuat.",
            ));
        }
        let due = date + Days::new(self.store()?.credit_days.into());
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let known = self.party_named(party, name)?;
        let name = match party {
            Party::Customer => customers_name(name)?,
            Party::Supplier => checked_supplier(name)?,
        };
        self.db.write(|c| {
            let party_id = match (known, party) {
                (Some(id), _) => id,
                (None, Party::Customer) => {
                    let input = CustomerInput {
                        name: name.into(),
                        phone: String::new(),
                        limit: None,
                    };
                    customers::insert(c, &input, by)?.id
                }
                (None, Party::Supplier) => purchases::save_supplier(c, None, name, "", by)?,
            };
            let new = NewOpening {
                party,
                party_id: &party_id,
                amount,
                date,
                due,
            };
            openings::add(c, &new, by)
        })?;
        Ok(())
    }

    pub fn undo_opening(&mut self, s: &Session, party: Party, id: &str) -> Result<(), CoreError> {
        self.allow_opening(s, party)?;
        let now = self.clock.now();
        let today = self.local_day(now);
        let by = By {
            user_id: &s.user_id,
            now,
        };
        match self.db.write(|c| openings::undo(c, party, id, today, by)) {
            Err(DataError::Stale) => Err(CoreError::InvalidInput(
                "Saldo awal ini sudah dibayar sebagian atau sudah dibatalkan.",
            )),
            other => Ok(other?),
        }
    }

    /// Stock and cost of a product that has never moved.
    pub fn open_stock(
        &mut self,
        s: &Session,
        product_id: &str,
        count: Qty,
        price: Option<Money>,
    ) -> Result<ProductRow, CoreError> {
        self.allow(s, Right::Manage)?;
        if stock::level(self.db.read(), product_id)?.tracked {
            return Err(CoreError::InvalidInput(
                "Stok barang ini sudah tercatat. Pakai Barang masuk atau Hitung stok.",
            ));
        }
        self.receive_stock(s, product_id, count, false, price)
    }

    fn allow_opening(&self, s: &Session, party: Party) -> Result<(), CoreError> {
        self.allow(s, Right::Manage)?;
        if party == Party::Supplier {
            self.allow(s, Right::Purchase)?;
        }
        Ok(())
    }

    /// The one with exactly this name, whatever its capitals.
    fn party_named(&self, party: Party, name: &str) -> Result<Option<String>, CoreError> {
        let name = name.trim();
        let c = self.db.read();
        if party == Party::Supplier {
            return Ok(purchases::supplier_named(c, name)?.map(|s| s.id));
        }
        let lower = name.to_lowercase();
        let mut same = customers::search(c, name, SHOWN)?
            .into_iter()
            .filter(|found| found.name.to_lowercase() == lower);
        match (same.next(), same.next()) {
            (Some(_), Some(_)) => Err(CoreError::InvalidInput(
                "Ada lebih dari satu pelanggan bernama itu. Bedakan dulu namanya di Pelanggan.",
            )),
            (found, _) => Ok(found.map(|found| found.id)),
        }
    }
}

fn customers_name(name: &str) -> Result<&str, CoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(CoreError::InvalidInput(
            "Isi nama pelanggan, paling banyak 60 huruf.",
        ));
    }
    Ok(name)
}
