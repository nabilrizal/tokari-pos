//! Practising on a copy of the shop, and what is left to do in a new one.

use tokari_data::products::{self, ProductInput};
use tokari_data::stock::{self, By};
use tokari_data::{Db, customers, sales, settings, users};
use tokari_domain::{Money, Qty, UnitCost};

use crate::config::to_json;
use crate::{Core, CoreError, PrinterConfig};

const PRACTISED: &str = "practised";
/// Starts the numbers of receipts made while practising.
const TERMINAL: &str = "LAT";

/// Goods for a shop that has none yet: name, code, price, and cost.
const SAMPLES: [(&str, &str, i64, i64); 3] = [
    ("Contoh: Teh Botol", "111", 5_000, 4_000),
    ("Contoh: Mi Instan", "222", 3_500, 2_900),
    ("Contoh: Sabun Mandi", "333", 4_500, 3_600),
];

/// How far a new shop has come.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub products: usize,
    /// Debts from before that were written down.
    pub openings: usize,
    pub folder: bool,
    pub printer: bool,
    pub users: usize,
    pub practised: bool,
    pub sold: bool,
}

impl Core {
    /// A core of its own to practise with. It holds the shop's goods and people,
    /// lives in memory, and is gone with everything done in it when dropped.
    pub fn practice(&self) -> Result<Core, CoreError> {
        let mut store = self.store()?;
        store.terminal = TERMINAL.into();
        store.auto_drawer = false;
        let store = to_json(&store)?;
        let now = self.clock.now();
        let mut db: Db = self.db.practice()?;
        db.write(|c| {
            settings::set(c, "store", &store)?;
            let who = users::list_active(c)?;
            let Some(who) = who.first() else {
                return Ok(());
            };
            if products::count(c)? > 0 {
                return Ok(());
            }
            let by = By {
                user_id: &who.id,
                now,
            };
            for (name, code, price, cost) in SAMPLES {
                let input = ProductInput {
                    name: name.into(),
                    price: Money(price),
                    barcode: Some(code.into()),
                };
                let row = products::insert(c, &input, now)?;
                let cost = Some(UnitCost(cost * 10_000));
                stock::receive(c, &row.product_id, Qty::units(24), cost, by)?;
            }
            Ok(())
        })?;
        Ok(Core {
            db,
            clock: self.clock.clone(),
            catalog: None,
            practice: true,
        })
    }

    pub fn is_practice(&self) -> bool {
        self.practice
    }

    pub(crate) fn not_in_practice(&self) -> Result<(), CoreError> {
        match self.practice {
            true => Err(CoreError::InvalidInput(
                "Tidak tersedia saat latihan. Selesaikan latihan dulu.",
            )),
            false => Ok(()),
        }
    }

    /// Counts wrong PINs given while practising with `copy`, so that starting
    /// over does not give anyone more guesses.
    pub fn share_locks(&mut self, copy: &Core) -> Result<(), CoreError> {
        let who = users::list_active(copy.db.read())?;
        Ok(self.db.write(|c| {
            who.iter()
                .try_for_each(|u| users::set_failures(c, &u.id, u.failed_count, u.locked_until))
        })?)
    }

    /// Remembers that a sale was practised.
    pub fn note_practice(&mut self) -> Result<(), CoreError> {
        Ok(self.db.write(|c| settings::set(c, PRACTISED, "1"))?)
    }

    pub fn progress(&self) -> Result<Progress, CoreError> {
        use tokari_data::openings::{Party, list};
        let c = self.db.read();
        Ok(Progress {
            products: products::count(c)?,
            openings: list(c, Party::Customer)?.len() + list(c, Party::Supplier)?.len(),
            folder: self.backup_folder()?.is_some(),
            printer: self.printer()? != PrinterConfig::None,
            users: users::list_active(c)?.len(),
            practised: settings::get(c, PRACTISED)?.is_some(),
            sold: sales::count(c)? > 0,
        })
    }

    /// Whether anyone has been written down as a customer.
    pub fn has_customers(&self) -> Result<bool, CoreError> {
        Ok(!customers::search(self.db.read(), "", 1)?.is_empty())
    }
}
