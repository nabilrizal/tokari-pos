//! Buying from suppliers and paying them.

use chrono::{Days, NaiveDate};
use tokari_data::prices::{self, PriceChange};
use tokari_data::purchases::{
    self, Bought, Correction, Item, NewItem, NewPurchase, Purchase, Supplier, SupplierMove,
};
use tokari_data::stock::By;
use tokari_data::{DataError, products};
use tokari_domain::{
    Aging, BuyLine, BuyTerms, Discount, Discounts, DomainError, Landed, MAX_PRICE, Money, Qty,
    aging, format_qty, format_rupiah, land, outstanding,
};

use crate::cash::checked_reason;
use crate::{Core, CoreError, Right, Session};

const SHOWN: usize = 100;
const HISTORY: usize = 50;
const MAX_LINES: usize = 500;
const MAX_PIECES: u32 = 99_999;

/// A line of an invoice as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuyItem {
    pub product_id: String,
    pub unit_id: String,
    pub name: String,
    pub unit_name: String,
    pub factor_milli: i64,
    /// May be bought in parts of one.
    pub weighed: bool,
    pub qty: Qty,
    pub bonus: Qty,
    /// For one of the unit, before discounts.
    pub price: Money,
    /// Such as `10%+5%`.
    pub discounts: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuyForm {
    /// A name not known yet becomes a new supplier.
    pub supplier: String,
    /// The number on the supplier's paper.
    pub invoice: String,
    /// `None` is as many days as customers get.
    pub due: Option<NaiveDate>,
    pub discounts: String,
    pub freight: Money,
    /// Percent or an amount; empty is none.
    pub tax: String,
    pub items: Vec<BuyItem>,
    /// Handed over at once.
    pub paid: Money,
    pub transfer: bool,
}

/// What the shop owes one supplier.
#[derive(Debug, Clone)]
pub struct SupplierAccount {
    pub supplier: Supplier,
    /// Newest first.
    pub moves: Vec<SupplierMove>,
    pub aging: Aging,
    /// When the oldest unpaid invoice is due.
    pub due: Option<NaiveDate>,
}

fn discounts(text: &str) -> Result<Discounts, CoreError> {
    Discounts::parse(text).ok_or(CoreError::InvalidInput(
        "Diskon tidak terbaca. Contoh: 10%+5% atau 5000.",
    ))
}

fn tax_of(text: &str) -> Result<Discount, CoreError> {
    Discount::parse(text).ok_or(CoreError::InvalidInput(
        "PPN tidak terbaca. Contoh: 11% atau 25000.",
    ))
}

pub(crate) fn checked_supplier(name: &str) -> Result<&str, CoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(CoreError::InvalidInput(
            "Isi nama supplier, paling banyak 60 huruf.",
        ));
    }
    Ok(name)
}

fn line_of(item: &BuyItem) -> Result<BuyLine, CoreError> {
    if item.qty.0 < 0 || item.bonus.0 < 0 || item.qty.0 + item.bonus.0 == 0 {
        return Err(CoreError::InvalidInput("Isi jumlah lebih dari 0."));
    }
    if item.qty > Qty::units(MAX_PIECES) || item.bonus > Qty::units(MAX_PIECES) {
        return Err(CoreError::InvalidInput("Jumlah paling banyak 99.999."));
    }
    if !item.weighed && (item.qty.0 % 1000 != 0 || item.bonus.0 % 1000 != 0) {
        return Err(DomainError::QtyNotWhole.into());
    }
    if !(0..=MAX_PRICE).contains(&item.price.0) {
        return Err(DomainError::PriceOutOfRange.into());
    }
    Ok(BuyLine {
        price: item.price,
        qty: item.qty,
        bonus: item.bonus,
        factor_milli: item.factor_milli,
        discounts: discounts(&item.discounts)?,
    })
}

/// A saved line as it was bought.
fn line_again(item: &Item) -> Result<BuyLine, CoreError> {
    Ok(BuyLine {
        price: item.price,
        qty: item.qty,
        bonus: item.bonus,
        factor_milli: item.factor_milli,
        discounts: discounts(&item.discount)?,
    })
}

impl Core {
    /// One of a product's units, to be bought. The first larger one if it has
    /// any, since goods mostly come in boxes.
    pub fn buy_item(&self, product_id: &str, unit_id: Option<&str>) -> Result<BuyItem, CoreError> {
        let row = self.product(product_id)?;
        let units = self.units(product_id)?;
        let unit = match unit_id {
            Some(id) => units.iter().find(|u| u.id == id),
            None => units.iter().find(|u| !u.is_base).or(units.first()),
        };
        let unit = unit.ok_or(DataError::NotFound)?;
        Ok(BuyItem {
            product_id: row.product_id,
            unit_id: unit.id.clone(),
            name: row.name,
            unit_name: unit.name.clone(),
            factor_milli: i64::from(unit.size) * 1000,
            weighed: unit.is_base && row.traits.weighed,
            qty: Qty(0),
            bonus: Qty(0),
            price: Money(0),
            discounts: String::new(),
        })
    }

    /// Refuses a line that cannot be saved.
    pub fn check_buy_item(&self, item: &BuyItem) -> Result<(), CoreError> {
        line_of(item).map(|_| ())
    }

    fn buy_terms(&self, form: &BuyForm) -> Result<BuyTerms, CoreError> {
        if !(0..=MAX_PRICE).contains(&form.freight.0) {
            return Err(CoreError::InvalidInput("Ongkir terlalu besar."));
        }
        Ok(BuyTerms {
            discounts: discounts(&form.discounts)?,
            freight: form.freight,
            tax: tax_of(&form.tax)?,
            tax_credited: self.store()?.pkp,
        })
    }

    /// What the invoice comes to so far.
    pub fn landed(&self, form: &BuyForm) -> Result<Landed, CoreError> {
        let lines: Vec<BuyLine> = form.items.iter().map(line_of).collect::<Result<_, _>>()?;
        Ok(land(&lines, &self.buy_terms(form)?)?)
    }

    /// Takes the goods in and owes the supplier for what is not paid at once.
    /// Returns the id of the purchase.
    pub fn save_purchase(&mut self, s: &Session, form: &BuyForm) -> Result<String, CoreError> {
        self.allow(s, Right::Purchase)?;
        let name = checked_supplier(&form.supplier)?;
        if form.items.is_empty() {
            return Err(CoreError::InvalidInput("Belum ada barang di faktur ini."));
        }
        if form.items.len() > MAX_LINES {
            return Err(CoreError::InvalidInput("Paling banyak 500 baris."));
        }
        let invoice = form.invoice.trim();
        if invoice.chars().count() > 40 {
            return Err(CoreError::InvalidInput(
                "Nomor faktur paling banyak 40 huruf.",
            ));
        }
        let landed = self.landed(form)?;
        if form.paid > landed.total || form.paid.0 < 0 {
            return Err(CoreError::Refused(format!(
                "Faktur ini Rp {}. Yang dibayar tidak boleh lebih.",
                format_rupiah(landed.total)
            )));
        }
        if form.paid.0 > 0 && !form.transfer {
            self.check_drawer()?;
        }
        let terms = self.buy_terms(form)?;
        let business_date = self.today();
        let due = match form.due {
            Some(due) => due,
            None => business_date + Days::new(self.store()?.credit_days.into()),
        };
        let items: Vec<NewItem> = form
            .items
            .iter()
            .map(|item| {
                Ok(NewItem {
                    unit_id: &item.unit_id,
                    product_id: &item.product_id,
                    name: &item.name,
                    unit_name: &item.unit_name,
                    line: line_of(item)?,
                })
            })
            .collect::<Result<_, CoreError>>()?;
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        Ok(self.db.write(|c| {
            let supplier_id = match purchases::supplier_named(c, name)? {
                Some(known) => known.id,
                None => purchases::save_supplier(c, None, name, "", by)?,
            };
            let new = NewPurchase {
                supplier_id: &supplier_id,
                invoice,
                business_date,
                due,
                items: &items,
                terms: &terms,
            };
            let id = purchases::insert(c, &new, by)?;
            if form.paid.0 > 0 {
                // Paid for this invoice, even if the supplier owes the shop.
                purchases::pay_at_once(c, &id, form.paid, form.transfer, by)?;
            }
            Ok(id)
        })?)
    }

    pub fn purchase(&self, s: &Session, id: &str) -> Result<(Purchase, Vec<Item>), CoreError> {
        self.allow(s, Right::Purchase)?;
        let conn = self.db.read();
        Ok((purchases::get(conn, id)?, purchases::items(conn, id)?))
    }

    /// The line at `index` cost `price` each. What that changes is spread over
    /// what is left on the shelf and what is sold; old notes stay as they are.
    pub fn correct_purchase(
        &mut self,
        s: &Session,
        purchase_id: &str,
        index: usize,
        price: Money,
        reason: &str,
    ) -> Result<(), CoreError> {
        let (purchase, items) = self.purchase(s, purchase_id)?;
        let reason = checked_reason(reason)?;
        let item = items.get(index).ok_or(DomainError::NoSuchLine)?;
        if !(0..=MAX_PRICE).contains(&price.0) {
            return Err(DomainError::PriceOutOfRange.into());
        }
        if price == item.price {
            return Err(CoreError::InvalidInput("Harganya sama dengan sebelumnya."));
        }
        let terms = BuyTerms {
            discounts: discounts(&purchase.discount)?,
            freight: purchase.freight,
            tax: tax_of(&purchase.tax_text)?,
            tax_credited: purchase.tax_credited,
        };
        let mut lines: Vec<BuyLine> = items.iter().map(line_again).collect::<Result<_, _>>()?;
        let before = land(&lines, &terms)?;
        lines[index].price = price;
        let after = land(&lines, &terms)?;
        let owed = after.total.0 - before.total.0;
        let tax = match purchase.tax_credited {
            true => after.tax.0 - before.tax.0,
            false => 0,
        };
        let new = Correction {
            item,
            price,
            owed: Money(owed),
            cost: Money(owed - tax),
            reason,
            business_date: self.today(),
        };
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db
            .write(|c| purchases::correct_price(c, purchase_id, &new, by))?;
        Ok(())
    }

    /// Cancels a purchase whose goods are all still there.
    pub fn void_purchase(
        &mut self,
        s: &Session,
        purchase_id: &str,
        reason: &str,
    ) -> Result<(), CoreError> {
        let (purchase, items) = self.purchase(s, purchase_id)?;
        let reason = checked_reason(reason)?;
        if purchase.voided {
            return Err(CoreError::InvalidInput("Pembelian ini sudah dibatalkan."));
        }
        let mut wanted: Vec<(&str, &str, i64)> = Vec::new();
        for item in &items {
            let base = item.base()?.0;
            match wanted.iter_mut().find(|w| w.0 == item.product_id) {
                Some(w) => w.2 += base,
                None => wanted.push((&item.product_id, &item.name, base)),
            }
        }
        for (id, name, base) in wanted {
            let stock = products::get(self.db.read(), id)?.stock;
            if stock.0 < base {
                return Err(CoreError::Refused(format!(
                    "{name} tinggal {}, padahal yang dibeli {}. Sebagian sudah terjual, jadi \
                     perbaiki harganya atau sesuaikan stoknya saja.",
                    format_qty(stock),
                    format_qty(Qty(base))
                )));
            }
        }
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        let today = self.today();
        self.db
            .write(|c| purchases::void(c, purchase_id, reason, today, by))?;
        Ok(())
    }

    pub fn suppliers(&self, s: &Session, text: &str) -> Result<Vec<Supplier>, CoreError> {
        self.allow(s, Right::Purchase)?;
        Ok(purchases::suppliers(self.db.read(), text, SHOWN)?)
    }

    /// Adds a supplier, or changes the one with `id`. Returns the id.
    pub fn save_supplier(
        &mut self,
        s: &Session,
        id: Option<&str>,
        name: &str,
        phone: &str,
    ) -> Result<String, CoreError> {
        self.allow(s, Right::Purchase)?;
        let name = checked_supplier(name)?;
        let phone = phone.trim();
        if phone.chars().count() > 40 {
            return Err(CoreError::InvalidInput("Kontak paling banyak 40 huruf."));
        }
        let twin = purchases::supplier_named(self.db.read(), name)?;
        if twin.is_some_and(|t| Some(t.id.as_str()) != id) {
            return Err(CoreError::InvalidInput(
                "Supplier dengan nama itu sudah ada.",
            ));
        }
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        Ok(self
            .db
            .write(|c| purchases::save_supplier(c, id, name, phone, by))?)
    }

    pub fn supplier_account(&self, s: &Session, id: &str) -> Result<SupplierAccount, CoreError> {
        self.allow(s, Right::Purchase)?;
        let conn = self.db.read();
        let (owed, paid) = purchases::debts(conn, id)?;
        let left = outstanding(&owed, paid);
        Ok(SupplierAccount {
            supplier: purchases::supplier(conn, id)?,
            moves: purchases::moves(conn, id)?,
            aging: aging(&left, self.today()),
            due: left.iter().map(|d| d.due).min(),
        })
    }

    /// Pays a supplier, or takes money back from one who owes the shop. Returns
    /// what is still owed.
    pub fn pay_supplier(
        &mut self,
        s: &Session,
        id: &str,
        amount: Money,
        transfer: bool,
        note: &str,
    ) -> Result<Money, CoreError> {
        let account = self.supplier_account(s, id)?;
        let debt = account.supplier.debt;
        if amount.0 <= 0 {
            return Err(CoreError::InvalidInput("Isi nominal lebih dari 0."));
        }
        if amount.0 > debt.0.abs() {
            return Err(CoreError::Refused(match debt.0 {
                0 => format!("Tidak ada utang ke {}.", account.supplier.name),
                n => format!("Utangnya hanya Rp {}.", format_rupiah(Money(n.abs()))),
            }));
        }
        let note = note.trim();
        if note.chars().count() > 100 {
            return Err(CoreError::InvalidInput("Catatan paling banyak 100 huruf."));
        }
        if !transfer {
            self.check_drawer()?;
        }
        let today = self.today();
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db
            .write(|c| purchases::pay(c, id, amount, transfer, note, today, by))?;
        Ok(Money(debt.0 - amount.0 * debt.0.signum()))
    }

    /// What a product was bought for and sold at before, newest first.
    pub fn price_history(
        &self,
        s: &Session,
        product_id: &str,
    ) -> Result<(Vec<Bought>, Vec<PriceChange>), CoreError> {
        let conn = self.db.read();
        let bought = match self.may(s, Right::SeeCost) {
            true => purchases::price_history(conn, product_id, HISTORY)?,
            false => Vec::new(),
        };
        Ok((bought, prices::changes(conn, product_id, HISTORY)?))
    }
}
