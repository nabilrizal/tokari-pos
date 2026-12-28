use chrono::Days;
use tokari_data::audit;
use tokari_data::returns;
use tokari_data::sales::{self, NewSale, SaleRecord};
use tokari_data::stock::By;
use tokari_domain::{Cart, Method, Money, Tender, settle};

use crate::customers::{checked_reference, looks_like_card};
use crate::{Core, CoreError, Exchange, PrinterConfig, Right, Session};

const CURRENCY: &str = "IDR";

#[derive(Debug, Clone)]
pub struct Checkout {
    pub sale: SaleRecord,
    /// The PC clock is earlier than the previous sale.
    pub clock_rolled_back: bool,
}

/// Tenders with their references trimmed and checked.
fn checked(tenders: &[Tender]) -> Result<Vec<Tender>, CoreError> {
    tenders
        .iter()
        .map(|t| {
            let reference = checked_reference(&t.reference)?;
            if t.method == Method::Card && looks_like_card(reference) {
                return Err(CoreError::InvalidInput(
                    "Jangan simpan nomor kartu. Isi nomor struk EDC saja.",
                ));
            }
            Ok(Tender {
                reference: reference.into(),
                pending: t.pending && t.method == Method::Transfer,
                ..t.clone()
            })
        })
        .collect()
}

impl Core {
    /// Sells for cash.
    pub fn checkout(
        &mut self,
        s: &Session,
        cart: &Cart,
        tendered: Money,
    ) -> Result<Checkout, CoreError> {
        self.checkout_with(s, cart, &[Tender::cash(tendered)], None)
    }

    /// Sells for any mix of payments. A part on credit needs a customer.
    pub fn checkout_with(
        &mut self,
        s: &Session,
        cart: &Cart,
        tenders: &[Tender],
        customer_id: Option<&str>,
    ) -> Result<Checkout, CoreError> {
        self.sell(s, cart, tenders, customer_id, None)
    }

    /// Sells goods for those of `exchange`, which come back with it. What they
    /// were worth and is not used is handed over in cash.
    pub fn checkout_exchange(
        &mut self,
        s: &Session,
        cart: &Cart,
        tenders: &[Tender],
        customer_id: Option<&str>,
        exchange: &Exchange,
    ) -> Result<Checkout, CoreError> {
        self.sell(s, cart, tenders, customer_id, Some(exchange))
    }

    fn sell(
        &mut self,
        s: &Session,
        cart: &Cart,
        tenders: &[Tender],
        customer_id: Option<&str>,
        exchange: Option<&Exchange>,
    ) -> Result<Checkout, CoreError> {
        self.allow(s, Right::Sell)?;
        self.check_drawer()?;
        // Goods coming back in an exchange may be what is sold again.
        if exchange.is_none() {
            self.check_stock(cart)?;
        }
        let store = self.store()?;
        let discount_by = self.check_discount(s, cart)?;
        let mut tenders = checked(tenders)?;
        if tenders.iter().any(|t| t.method == Method::Exchange) {
            return Err(CoreError::InvalidInput(
                "Tukar barang dimulai dari nota asalnya.",
            ));
        }
        let swapped = self.exchange_tender(cart, exchange)?;
        let used = swapped.as_ref().map_or(Money(0), |t| t.amount);
        tenders.extend(swapped);
        let customer_id = customer_id.or(cart.buyer.as_ref().map(|b| b.id.as_str()));
        let owed: i64 = settle(self.due(cart, &tenders)?.total, &tenders)?
            .iter()
            .filter(|p| p.tender.method == Method::Credit)
            .map(|p| p.amount.0)
            .sum();
        if owed > 0 {
            let id = customer_id.ok_or(CoreError::InvalidInput(
                "Pilih pelanggan dulu untuk kasbon.",
            ))?;
            self.check_limit(&self.customer(id)?, Money(owed))?;
        }
        let business_date = self.today();
        let due = business_date + Days::new(store.credit_days.into());
        let queue_print = self.printer()? != PrinterConfig::None;
        let now = self.clock.now();
        let clock_rolled_back = sales::last(self.db.read())?.is_some_and(|l| l.created_at > now);
        let new = NewSale {
            terminal: &store.terminal,
            business_date,
            created_at: now,
            user_id: &s.user_id,
            currency: CURRENCY,
            lines: cart.lines(),
            tenders: &tenders,
            terms: self.terms(cart, discount_by.as_deref())?,
            customer: customer_id.map(|id| (id, due)),
            queue_print,
        };
        let id = self.db.write(|c| {
            if let Some(exchange) = exchange {
                let by = By {
                    user_id: &s.user_id,
                    now,
                };
                returns::save(c, &exchange.to_return(&store, business_date, by, used))?;
            }
            sales::insert(c, &new)
        })?;
        let sale = sales::load(self.db.read(), &id)?;
        if clock_rolled_back {
            // The sale is already saved; a failed log entry must not undo that.
            let _ = self.log(s, "clock.rollback", &sale.number);
        }
        Ok(Checkout {
            sale,
            clock_rolled_back,
        })
    }

    /// Refuses a part whose reference may not be kept.
    pub fn check_tender(&self, tender: &Tender) -> Result<(), CoreError> {
        checked(std::slice::from_ref(tender)).map(|_| ())
    }

    pub fn awaits_payment(&self, sale_id: &str) -> Result<bool, CoreError> {
        let sale = sales::load(self.db.read(), sale_id)?;
        Ok(sale.payments.iter().any(|p| p.pending))
    }

    /// Marks an awaited transfer as arrived.
    pub fn confirm_payment(&mut self, s: &Session, sale_id: &str) -> Result<bool, CoreError> {
        self.allow(s, Right::Sell)?;
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        Ok(self.db.write(|c| sales::confirm_payment(c, sale_id, by))?)
    }

    /// Records a cashier action in the audit log.
    pub fn log(&mut self, s: &Session, action: &str, detail: &str) -> Result<(), CoreError> {
        let now = self.clock.now();
        self.db
            .write(|c| audit::append(c, now, Some(&s.user_id), action, Some(detail)))?;
        Ok(())
    }
}
