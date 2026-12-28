use tokari_data::audit;
use tokari_data::sales::{self, NewSale, SaleRecord};
use tokari_domain::{Cart, Money};

use crate::{Core, CoreError, PrinterConfig, Session};

const CURRENCY: &str = "IDR";

#[derive(Debug, Clone)]
pub struct Checkout {
    pub sale: SaleRecord,
    /// The PC clock is earlier than the previous sale.
    pub clock_rolled_back: bool,
}

impl Core {
    pub fn checkout(
        &mut self,
        s: &Session,
        cart: &Cart,
        tendered: Money,
    ) -> Result<Checkout, CoreError> {
        self.check_drawer()?;
        let store = self.store()?;
        let queue_print = self.printer()? != PrinterConfig::None;
        let now = self.clock.now();
        let clock_rolled_back = sales::last(self.db.read())?.is_some_and(|l| l.created_at > now);
        let sale = sales::save(
            &mut self.db,
            &NewSale {
                terminal: &store.terminal,
                business_date: self.clock.local(now).date(),
                created_at: now,
                user_id: &s.user_id,
                currency: CURRENCY,
                lines: cart.lines(),
                tendered,
                queue_print,
            },
        )?;
        if clock_rolled_back {
            // The sale is already saved; a failed log entry must not undo that.
            let _ = self.log(s, "clock.rollback", &sale.number);
        }
        Ok(Checkout {
            sale,
            clock_rolled_back,
        })
    }

    /// Records a cashier action in the audit log.
    pub fn log(&mut self, s: &Session, action: &str, detail: &str) -> Result<(), CoreError> {
        let now = self.clock.now();
        self.db
            .write(|c| audit::append(c, now, Some(&s.user_id), action, Some(detail)))?;
        Ok(())
    }
}
