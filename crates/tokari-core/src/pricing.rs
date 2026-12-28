//! What a note costs: price rules, discounts and who may give them, and tax.

use chrono::NaiveDate;
use tokari_data::audit;
use tokari_data::customers;
use tokari_data::prices::{self, Level, OfferRow, TaxRate, Who};
use tokari_data::products::{self, Traits, UnitInput, UnitRow};
use tokari_data::sales::Terms;
use tokari_data::stock::By;
use tokari_domain::{
    Cart, DiscountLeave, DomainError, MAX_PRICE, Money, PriceReason, Priced, Qty, SellableUnit,
    TaxRule, Tender, best_price, cash_rounding, format_qty, normalize_barcode, price,
};

use crate::catalog::{sellable_unit, unit_name};
use crate::{Core, CoreError, Right, Session};

const MAX_UNITS: usize = 10;
const MAX_BARCODES: usize = 10;

/// A note added up, with what is to be paid for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Due {
    pub priced: Priced,
    pub rounding: Money,
    pub total: Money,
}

/// A unit as typed. The first barcode is the main one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitForm {
    pub name: String,
    pub size: u32,
    pub price: Money,
    /// Separated by commas or spaces.
    pub barcodes: String,
}

impl Core {
    /// VAT for a sale today, or `None` if the store charges none.
    pub fn tax_rule(&self) -> Result<Option<TaxRule>, CoreError> {
        let store = self.store()?;
        if !store.pkp {
            return Ok(None);
        }
        let rate = prices::tax_on(self.db.read(), self.today())?;
        Ok(rate.map(|r| TaxRule {
            rate: r.rate,
            base_num: r.base_num,
            base_den: r.base_den,
            inclusive: store.tax_inclusive,
        }))
    }

    /// Adds up a note as it would be sold now.
    pub fn quote(&self, cart: &Cart) -> Result<Priced, CoreError> {
        Ok(price(
            cart.lines(),
            cart.discount,
            self.tax_rule()?.as_ref(),
        )?)
    }

    /// What is to be paid, given the payments so far: cash is rounded.
    pub fn due(&self, cart: &Cart, tenders: &[Tender]) -> Result<Due, CoreError> {
        let priced = self.quote(cart)?;
        let rounding = cash_rounding(priced.total, tenders, self.store()?.round_to)?;
        Ok(Due {
            total: Money(priced.total.0 + rounding.0),
            rounding,
            priced,
        })
    }

    /// Gives a line the best price for its quantity and the note's customer.
    pub fn price_line(&self, cart: &mut Cart, index: usize) -> Result<(), CoreError> {
        let Some(line) = cart.lines().get(index) else {
            return Ok(());
        };
        let (now, reason) = if line.unit.open_price {
            (line.list_price, PriceReason::Open)
        } else {
            let buyer = cart.buyer.as_ref().map(|b| b.id.as_str());
            let offers = prices::offers(self.db.read(), &line.unit.unit_id, buyer)?;
            best_price(line.list_price, line.qty, &offers)
        };
        cart.set_price(index, now, reason);
        Ok(())
    }

    /// Like [`Core::price_line`] for the whole note.
    pub fn price_cart(&self, cart: &mut Cart) -> Result<(), CoreError> {
        (0..cart.lines().len()).try_for_each(|index| self.price_line(cart, index))
    }

    /// Brings an open note in line with products and prices changed since.
    /// Returns whether anything on it changed. What is no longer sold stays as
    /// it was.
    pub fn refresh_cart(&self, cart: &mut Cart) -> Result<bool, CoreError> {
        let mut changed = false;
        for index in 0..cart.lines().len() {
            let old = cart.lines()[index].clone();
            let Some((row, unit)) = products::unit(self.db.read(), &old.unit.unit_id)? else {
                continue;
            };
            let mut now = sellable_unit(&row, &unit);
            if now.open_price && old.unit.open_price {
                now.price = old.list_price;
            }
            // What was sold whole cannot become a part of it, and back.
            if !now.weighed && old.qty.0 % 1000 != 0 {
                now.weighed = true;
            }
            cart.set_unit(index, now);
            self.price_line(cart, index)?;
            changed |= cart.lines()[index] != old;
        }
        Ok(changed)
    }

    /// Refuses a discount above what `s` may give, unless the note has leave
    /// for it. Returns who gave that, if it was needed.
    pub fn check_discount(&self, s: &Session, cart: &Cart) -> Result<Option<String>, CoreError> {
        if self.may(s, Right::Discount) {
            return Ok(None);
        }
        let priced = self.quote(cart)?;
        if !priced.discount_over(self.store()?.cashier_discount) {
            return Ok(None);
        }
        let given = cart.leave.as_ref().filter(|leave| {
            !priced.discount_over(leave.up_to)
                && self
                    .approvers(Right::Discount)
                    .is_ok_and(|all| all.iter().any(|(id, _)| *id == leave.by))
        });
        match given {
            Some(leave) => Ok(Some(leave.by.clone())),
            None => Err(CoreError::NeedsApproval(Right::Discount)),
        }
    }

    /// Lets the note keep the discounts it has now, if `s` has leave for that.
    pub fn allow_discount(&self, s: &Session, cart: &mut Cart) -> Result<(), CoreError> {
        let up_to = self.quote(cart)?.highest_discount();
        if let Some(by) = self.allow(s, Right::Discount)? {
            cart.leave = Some(DiscountLeave { by, up_to });
        }
        Ok(())
    }

    pub(crate) fn terms<'a>(
        &self,
        cart: &Cart,
        discount_by: Option<&'a str>,
    ) -> Result<Terms<'a>, CoreError> {
        Ok(Terms {
            discount: cart.discount,
            discount_by,
            tax: self.tax_rule()?,
            round_to: self.store()?.round_to,
        })
    }

    /// The units a product is sold by, smallest first of all.
    pub fn units(&self, product_id: &str) -> Result<Vec<UnitRow>, CoreError> {
        Ok(products::units(self.db.read(), product_id)?)
    }

    /// The other units the product on a line is sold by.
    pub fn units_like(&self, unit_id: &str) -> Result<Vec<SellableUnit>, CoreError> {
        let Some((row, _)) = products::unit(self.db.read(), unit_id)? else {
            return Ok(Vec::new());
        };
        Ok(self
            .units(&row.product_id)?
            .iter()
            .map(|unit| sellable_unit(&row, unit))
            .collect())
    }

    /// Adds a larger unit, or changes the one with `unit_id`.
    pub fn save_unit(
        &mut self,
        s: &Session,
        product_id: &str,
        unit_id: Option<&str>,
        form: &UnitForm,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let name = unit_name(&form.name)?;
        let units = self.units(product_id)?;
        let old = units.iter().find(|u| Some(u.id.as_str()) == unit_id);
        let twin = |u: &&UnitRow| {
            Some(u.id.as_str()) != unit_id && u.name.to_lowercase() == name.to_lowercase()
        };
        if units.iter().any(|u| twin(&u)) {
            return Err(CoreError::InvalidInput("Satuan dengan nama itu sudah ada."));
        }
        if unit_id.is_none() && units.len() >= MAX_UNITS {
            return Err(CoreError::InvalidInput("Paling banyak 10 satuan."));
        }
        let is_base = old.is_some_and(|u| u.is_base);
        if !is_base && !(2..=crate::catalog::MAX_PACK_SIZE).contains(&form.size) {
            return Err(CoreError::InvalidInput(
                "Isi satuan 2 sampai 10.000 satuan dasar.",
            ));
        }
        if !(0..=MAX_PRICE).contains(&form.price.0) {
            return Err(DomainError::PriceOutOfRange.into());
        }
        let mut barcodes: Vec<String> = Vec::new();
        for code in form.barcodes.split([',', ' ']) {
            if let Some(code) = normalize_barcode(code)
                && !barcodes.contains(&code)
            {
                barcodes.push(code);
            }
        }
        if barcodes.len() > MAX_BARCODES {
            return Err(CoreError::InvalidInput(
                "Paling banyak 10 barcode per satuan.",
            ));
        }
        let input = UnitInput {
            name: name.into(),
            size: if is_base { 1 } else { form.size },
            price: form.price,
            barcodes,
        };
        let was = old.map_or(String::new(), |u| {
            format!("{}={}x price={} -> ", u.name, u.size, u.price.0)
        });
        let detail = format!(
            "{product_id} {was}{}={}x price={}",
            input.name, input.size, input.price.0
        );
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        self.db.write(|c| {
            prices::tracked(c, product_id, by, || {
                products::save_unit(c, product_id, unit_id, &input)
            })?;
            audit::append(c, now, Some(&s.user_id), "unit.saved", Some(&detail))
        })?;
        Ok(())
    }

    /// Changes how a product is sold.
    pub fn set_traits(
        &mut self,
        s: &Session,
        product_id: &str,
        traits: Traits,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let detail = format!(
            "{product_id} timbang={} harga_kasir={} bebas_ppn={}",
            traits.weighed, traits.open_price, traits.tax_free
        );
        let now = self.clock.now();
        self.db.write(|c| {
            products::set_traits(c, product_id, traits)?;
            audit::append(c, now, Some(&s.user_id), "product.updated", Some(&detail))
        })?;
        Ok(())
    }

    /// Takes a larger unit out of use.
    pub fn remove_unit(&mut self, s: &Session, unit_id: &str) -> Result<(), CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let now = self.clock.now();
        self.db.write(|c| {
            products::archive_unit(c, unit_id)?;
            audit::append(c, now, Some(&s.user_id), "unit.removed", Some(unit_id))
        })?;
        Ok(())
    }

    /// Every price of a product besides the normal ones.
    pub fn offers(&self, product_id: &str) -> Result<Vec<OfferRow>, CoreError> {
        Ok(prices::of_product(self.db.read(), product_id)?)
    }

    /// Sells a unit at `price` to `who`, from `min_qty` of it on.
    pub fn set_offer(
        &mut self,
        s: &Session,
        unit_id: &str,
        min_qty: Qty,
        who: &Who,
        price: Money,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let (row, unit) = products::unit(self.db.read(), unit_id)?
            .ok_or(CoreError::InvalidInput("Satuan ini sudah tidak dipakai."))?;
        if !(0..=MAX_PRICE).contains(&price.0) {
            return Err(DomainError::PriceOutOfRange.into());
        }
        if price >= unit.price {
            return Err(CoreError::InvalidInput(
                "Harga ini tidak lebih murah dari harga normal.",
            ));
        }
        if *who == Who::Level(Level::Normal) && min_qty <= Qty::units(1) {
            return Err(CoreError::InvalidInput(
                "Isi jumlah minimal lebih dari 1, atau pilih untuk siapa.",
            ));
        }
        let detail = format!(
            "{} {} min={} {} price={}",
            row.name,
            unit.name,
            format_qty(min_qty),
            match who {
                Who::Level(level) => level.label(),
                Who::Customer(id) => id,
            },
            price.0
        );
        let now = self.clock.now();
        self.db.write(|c| {
            prices::set(c, unit_id, min_qty, who, price)?;
            audit::append(c, now, Some(&s.user_id), "price.rule", Some(&detail))
        })?;
        Ok(())
    }

    pub fn remove_offer(&mut self, s: &Session, id: &str) -> Result<(), CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let now = self.clock.now();
        self.db.write(|c| {
            prices::remove(c, id)?;
            audit::append(c, now, Some(&s.user_id), "price.rule_removed", Some(id))
        })?;
        Ok(())
    }

    pub fn set_customer_level(
        &mut self,
        s: &Session,
        id: &str,
        level: Level,
    ) -> Result<(), CoreError> {
        if self.customer(id)?.level == level {
            return Ok(());
        }
        self.allow(s, Right::Credit)?;
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        Ok(self.db.write(|c| customers::set_level(c, id, level, by))?)
    }

    /// Newest first.
    pub fn tax_rates(&self) -> Result<Vec<TaxRate>, CoreError> {
        Ok(prices::tax_rates(self.db.read())?)
    }

    /// Sets the VAT from a day on. Notes already made keep theirs, so the day
    /// may not be in the past.
    pub fn set_tax_rate(&mut self, s: &Session, new: TaxRate) -> Result<(), CoreError> {
        self.allow(s, Right::Manage)?;
        let today: NaiveDate = self.today();
        if new.from < today {
            return Err(CoreError::InvalidInput(
                "Tarif baru berlaku mulai hari ini atau sesudahnya.",
            ));
        }
        let part = 1..=1000;
        if new.rate > 10_000
            || !part.contains(&new.base_num)
            || !part.contains(&new.base_den)
            || new.base_num > new.base_den
        {
            return Err(CoreError::InvalidInput(
                "Tarif 0 sampai 100%, dasar pengenaan paling banyak 1, contoh 11/12.",
            ));
        }
        let detail = format!(
            "ppn {} rate={} base={}/{}",
            new.from, new.rate, new.base_num, new.base_den
        );
        let now = self.clock.now();
        self.db.write(|c| {
            prices::set_tax(c, &new)?;
            audit::append(c, now, Some(&s.user_id), "settings.changed", Some(&detail))
        })?;
        Ok(())
    }
}
