//! Discounts, whom a note is for, typed prices, exchanges, and the units and
//! prices of a product.

use chrono::NaiveDate;
use tokari_core::{CoreError, Right, Session, UnitForm};
use tokari_data::customers::{Customer, CustomerInput};
use tokari_data::prices::{Level, OfferRow, TaxRate, Who};
use tokari_data::products::{Traits, UnitRow};
use tokari_domain::*;

use super::approval::Asked;
use super::{App, BeepKind, Dialog, Effect, Intent, Screen};

/// Units or prices of the product being edited.
#[derive(Default)]
pub(super) struct Terms {
    units: Vec<UnitRow>,
    offers: Vec<OfferRow>,
    /// Past the end while a new one is typed.
    selected: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermRow {
    pub name: String,
    pub detail: String,
    pub price: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermsView {
    pub rows: Vec<TermRow>,
    pub selected: usize,
    /// The unit on the form.
    pub name: String,
    pub size: String,
    pub price: String,
    pub barcodes: String,
    pub is_base: bool,
    pub is_new: bool,
    /// Names of the units, to pick one for a price.
    pub units: Vec<String>,
    pub traits: [bool; 3],
}

/// A quantity such as `3` or `0,75`.
pub fn typed_qty(text: &str) -> Option<Qty> {
    let whole = text.trim().split([',', '.']).next().unwrap_or("");
    parse_decimal(text, 3).filter(|_| whole.len() <= 5).map(Qty)
}

/// What a line's price and discount are about.
pub(super) fn line_info(line: &CartLine, off: Money) -> String {
    let mut parts = Vec::new();
    if !line.reason.label().is_empty() {
        parts.push(line.reason.label().to_string());
    }
    if off.0 > 0 {
        let label = format!("diskon {}", line.discount.label());
        parts.push(format!("{} -{}", label.trim_end(), format_rupiah(off)));
    }
    parts.join(", ")
}

pub(super) fn customer_name(c: &Customer) -> String {
    match c.level {
        Level::Normal => c.name.clone(),
        level => format!("{} ({})", c.name, level.label()),
    }
}

impl App {
    /// Puts a product on the note, or asks for its price first.
    pub(super) fn add(&mut self, unit: SellableUnit) -> Effect {
        if unit.open_price {
            self.unpriced = Some(unit);
            self.dialog = Dialog::OpenPrice;
            return Effect::Beep(BeepKind::Ok);
        }
        self.add_now(unit)
    }

    fn add_now(&mut self, unit: SellableUnit) -> Effect {
        let qty = self.times.take().unwrap_or(Qty::units(1));
        let added = self
            .cart
            .add_qty(unit, qty)
            .map_err(CoreError::from)
            .and_then(|index| {
                self.selected = index;
                self.core.price_line(&mut self.cart, index)
            });
        match added {
            Ok(()) => Effect::Beep(BeepKind::Ok),
            Err(e) => {
                self.notice = super::message(&e);
                Effect::Beep(BeepKind::Refused)
            }
        }
    }

    /// Sells the selected line by the next unit of its product.
    pub(super) fn next_unit(&mut self) -> Result<(), CoreError> {
        let Some(line) = self.cart.lines().get(self.selected) else {
            return Ok(());
        };
        let units = self.core.units_like(&line.unit.unit_id)?;
        let now = units.iter().position(|u| u.unit_id == line.unit.unit_id);
        let Some(now) = now.filter(|_| units.len() > 1) else {
            self.notice = "Barang ini hanya punya satu satuan.".into();
            return Ok(());
        };
        let next = units[(now + 1) % units.len()].clone();
        if next.open_price {
            self.notice = "Harga barang ini diketik, jadi satuannya tidak bisa ditukar.".into();
            return Ok(());
        }
        self.selected = self.cart.change_unit(self.selected, next)?;
        self.core.price_line(&mut self.cart, self.selected)
    }

    fn set_discount(&mut self, s: &Session, note: bool, text: &str) -> Result<(), CoreError> {
        const HINT: &str = "Ketik 10% atau nominal seperti 5000. Kosongkan untuk menghapus.";
        let text = text.trim();
        let discount = if text.is_empty() || text.ends_with('%') {
            Discount::parse(text).ok_or(CoreError::InvalidInput(HINT))?
        } else {
            match self.typed_amount(text, HINT)? {
                0 => Discount::None,
                n => Discount::Amount(Money(n)),
            }
        };
        let priced = self.core.quote(&self.cart)?;
        let most = match note {
            true => priced.goods,
            false => priced
                .lines
                .get(self.selected)
                .map_or(Money(0), |l| l.gross),
        };
        if matches!(discount, Discount::Amount(m) if m > most) {
            return Err(CoreError::InvalidInput("Diskon lebih besar dari harganya."));
        }
        let before = self.cart.clone();
        if note {
            self.cart.discount = discount;
        } else {
            self.cart.set_discount(self.selected, discount)?;
        }
        self.dialog = Dialog::None;
        self.need_leave(s, Some(before)).map(drop)
    }

    /// Asks someone to allow the discounts, if they need it. `before` is the
    /// note to go back to if nobody does.
    pub(super) fn need_leave(
        &mut self,
        s: &Session,
        before: Option<Cart>,
    ) -> Result<bool, CoreError> {
        match self.core.check_discount(s, &self.cart) {
            Err(CoreError::NeedsApproval(right)) => {
                let asked = self.ask(s, right, Asked::Discount(before.clone()));
                if asked.is_err()
                    && let Some(before) = before
                {
                    self.cart = before;
                }
                asked.map(|()| true)
            }
            other => other.map(|_| false),
        }
    }

    fn for_buyer(&mut self, customer: Option<Customer>) -> Result<(), CoreError> {
        self.cart.buyer = customer.map(|c| Buyer {
            id: c.id,
            name: c.name,
        });
        self.dialog = Dialog::None;
        self.core.price_cart(&mut self.cart)
    }

    /// The dialogs on the sale screen that change what the note costs.
    pub(super) fn pricing_dialog(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        match (self.dialog.clone(), intent) {
            (Dialog::NewBuyer, Intent::Escape) => self.dialog = Dialog::Buyer,
            (_, Intent::Escape) => {
                self.unpriced = None;
                self.dialog = Dialog::None;
            }
            (Dialog::Discount { note }, Intent::ToggleDiscount) => {
                self.dialog = Dialog::Discount { note: !note };
            }
            (Dialog::Discount { note }, Intent::SetDiscount(text)) => {
                self.set_discount(s, note, &text)?;
            }
            (Dialog::OpenPrice, Intent::SetPrice(text)) => {
                let price =
                    self.typed_amount(&text, "Isi harga dengan angka saja, contoh 5000.")?;
                if price == 0 {
                    return Err(CoreError::InvalidInput("Isi harga lebih dari 0."));
                }
                if let Some(mut unit) = self.unpriced.take() {
                    unit.price = Money(price);
                    self.dialog = Dialog::None;
                    return Ok(vec![self.add_now(unit)]);
                }
            }
            (Dialog::Buyer, Intent::SearchCustomer(text)) => {
                self.paying.found = self.core.customers(&text)?;
            }
            (Dialog::Buyer, Intent::PickCustomer(index)) => {
                if let Some(customer) = self.paying.found.get(index).cloned() {
                    self.for_buyer(Some(customer))?;
                }
            }
            (Dialog::Buyer, Intent::RemoveBuyer) => self.for_buyer(None)?,
            (Dialog::Buyer, Intent::OpenNewCustomer) => self.dialog = Dialog::NewBuyer,
            (Dialog::NewBuyer, Intent::NewCustomer { name, phone }) => {
                let input = CustomerInput {
                    name,
                    phone,
                    limit: None,
                };
                let customer = self.core.save_customer(s, None, &input)?;
                self.for_buyer(Some(customer))?;
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub(super) fn open_buyer(&mut self) -> Result<(), CoreError> {
        self.paying.found = self.core.customers("")?;
        self.dialog = Dialog::Buyer;
        Ok(())
    }

    /// Goods chosen on the return dialog go back for others, picked next.
    pub(super) fn start_exchange(
        &mut self,
        s: &Session,
        approver: (&str, &str),
        reason: &str,
    ) -> Result<(), CoreError> {
        if !self.cart.lines().is_empty() {
            return Err(CoreError::InvalidInput(
                "Masih ada nota terbuka di layar jual. Selesaikan atau tahan dulu.",
            ));
        }
        let Some((sale_id, what)) = self.correction() else {
            return Ok(());
        };
        let exchange = self
            .core
            .begin_exchange(s, approver, &sale_id, &what, reason)?;
        self.notice = format!(
            "Barang dari {} bernilai Rp {}. Scan penggantinya, lalu F12.",
            exchange.number,
            format_rupiah(exchange.worth)
        );
        self.end_correction();
        self.exchange = Some(exchange);
        self.dialog = Dialog::None;
        self.screen = Screen::Sale;
        Ok(())
    }

    /// What of the goods brought back is not used up and goes back in cash.
    pub(super) fn unused_exchange(&self) -> Money {
        let used = self
            .core
            .exchange_tender(&self.cart, self.exchange.as_ref());
        match (&self.exchange, used) {
            (Some(e), Ok(used)) => Money(e.worth.0 - used.map_or(0, |t| t.amount.0)),
            _ => Money(0),
        }
    }

    /// What the total is made of, for the strip next to it.
    pub(super) fn cart_summary(&self, priced: &Priced) -> String {
        let mut parts = Vec::new();
        if let Some(buyer) = &self.cart.buyer {
            parts.push(buyer.name.clone());
        }
        if let Some(e) = &self.exchange {
            parts.push(format!("tukar {} -{}", e.number, format_rupiah(e.worth)));
        }
        if priced.note_discount.0 > 0 {
            let label = format!("diskon {}", self.cart.discount.label());
            let off = format_rupiah(priced.note_discount);
            parts.push(format!("{} -{off}", label.trim_end()));
        }
        if priced.tax.0 > 0 {
            parts.push(format!("PPN {}", format_rupiah(priced.tax)));
        }
        parts.join(", ")
    }

    // The settings screen.

    pub(super) fn tax_view(&self) -> String {
        let today = self.core.today();
        let rates = self.core.tax_rates().unwrap_or_default();
        let current = rates
            .iter()
            .filter(|r| r.from <= today)
            .max_by_key(|r| r.from);
        let coming = rates.iter().filter(|r| r.from > today);
        current
            .into_iter()
            .chain(coming)
            .map(|r| {
                let base = match (r.base_num, r.base_den) {
                    (n, d) if n == d => String::new(),
                    (n, d) => format!(" dari {n}/{d} harga"),
                };
                let when = match r.from <= today {
                    true => "sekarang".to_string(),
                    false => format!("mulai {}", r.from.format("%d/%m/%Y")),
                };
                let rate = format_decimal(r.rate.into(), 2);
                format!("Tarif PPN {when}: {rate}%{base}.")
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub(super) fn add_tax_rate(
        &mut self,
        s: &Session,
        from: &str,
        rate: &str,
        base: &str,
    ) -> Result<(), CoreError> {
        let from = from.trim();
        let from = NaiveDate::parse_from_str(from, "%Y-%m-%d")
            .or_else(|_| NaiveDate::parse_from_str(from, "%d/%m/%Y"))
            .map_err(|_| CoreError::InvalidInput("Isi tanggal mulai, contoh 2027-01-01."))?;
        let rate = parse_decimal(rate.trim().trim_end_matches('%'), 2)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(CoreError::InvalidInput("Isi tarif PPN, contoh 12."))?;
        let (num, den) = base.trim().split_once('/').unwrap_or(("1", "1"));
        let whole = matches!(base.trim(), "" | "1") || base.contains('/');
        let (Ok(base_num), Ok(base_den), true) =
            (num.trim().parse::<u32>(), den.trim().parse::<u32>(), whole)
        else {
            return Err(CoreError::InvalidInput(
                "Isi dasar pengenaan seperti 11/12, atau 1 untuk seluruh harga.",
            ));
        };
        let new = TaxRate {
            from,
            rate,
            base_num,
            base_den,
        };
        self.core.set_tax_rate(s, new)?;
        self.notice = "Tarif PPN disimpan. Nota lama tidak berubah.".into();
        Ok(())
    }

    // The products screen.

    fn load_terms(&mut self, keep: Option<&str>) -> Result<(), CoreError> {
        let Some(id) = self.editing.as_ref().map(|p| p.product_id.clone()) else {
            return Ok(());
        };
        self.terms.units = self.core.units(&id)?;
        self.terms.offers = self.core.offers(&id)?;
        let units = matches!(self.dialog, Dialog::Units);
        let found = keep.and_then(|name| self.terms.units.iter().position(|u| u.name == name));
        self.terms.selected = match units {
            true => found.unwrap_or(0),
            false => self.terms.offers.len(),
        };
        self.term_loads += 1;
        Ok(())
    }

    pub(super) fn open_terms(&mut self, id: &str, dialog: Dialog) -> Result<(), CoreError> {
        if self.editing.as_ref().is_none_or(|p| p.product_id != id) {
            return Err(CoreError::InvalidInput("Pilih barang dari daftar dulu."));
        }
        if !self.rights().price {
            return Err(CoreError::NeedsApproval(Right::ChangePrice));
        }
        self.dialog = dialog;
        self.load_terms(None)
    }

    /// The form behind shows the product as it is now.
    fn reload_product(&mut self) -> Result<(), CoreError> {
        if let Some(id) = self.editing.as_ref().map(|p| p.product_id.clone()) {
            self.editing = Some(self.core.product(&id)?);
            self.edits += 1;
        }
        self.core.refresh_cart(&mut self.cart)?;
        self.refresh_products()
    }

    pub(super) fn terms_dialog(&mut self, s: &Session, intent: Intent) -> Result<(), CoreError> {
        let Some(product) = self.editing.clone() else {
            self.dialog = Dialog::None;
            return Ok(());
        };
        let units = matches!(self.dialog, Dialog::Units);
        let rows = match units {
            true => self.terms.units.len(),
            false => self.terms.offers.len(),
        };
        match intent {
            Intent::Escape => self.dialog = Dialog::None,
            Intent::MoveTerm(step) => {
                let last = rows.saturating_sub(1);
                self.terms.selected = self.terms.selected.saturating_add_signed(step).min(last);
                self.term_loads += u32::from(units);
            }
            Intent::PickTerm(index) => {
                self.terms.selected = index.min(rows.saturating_sub(1));
                self.term_loads += u32::from(units);
            }
            Intent::NewTerm => {
                self.terms.selected = rows;
                self.term_loads += 1;
            }
            Intent::RemoveTerm if units => {
                if let Some(unit) = self.terms.units.get(self.terms.selected) {
                    if unit.is_base {
                        return Err(CoreError::InvalidInput(
                            "Satuan dasar tidak bisa dihapus. Arsipkan barangnya bila tidak dijual lagi.",
                        ));
                    }
                    self.core.remove_unit(s, &unit.id)?;
                    self.notice = "Satuan dihapus. Nota lama tidak berubah.".into();
                    self.load_terms(None)?;
                    self.reload_product()?;
                }
            }
            Intent::RemoveTerm => {
                if let Some(offer) = self.terms.offers.get(self.terms.selected) {
                    self.core.remove_offer(s, &offer.id)?;
                    self.notice = "Harga khusus dihapus.".into();
                    self.load_terms(None)?;
                    self.core.price_cart(&mut self.cart)?;
                }
            }
            Intent::SaveUnit {
                name,
                size,
                price,
                barcodes,
            } if units => {
                const SIZE: &str = "Isi berapa satuan dasar di dalamnya, contoh 40.";
                let old = self.terms.units.get(self.terms.selected);
                let price =
                    self.typed_amount(&price, "Isi harga dengan angka saja, contoh 3500.")?;
                let form = UnitForm {
                    size: Self::typed_count(&size, SIZE)?.unwrap_or(1),
                    price: Money(price),
                    barcodes,
                    name: name.trim().into(),
                };
                let id = old.map(|u| u.id.clone());
                self.core
                    .save_unit(s, &product.product_id, id.as_deref(), &form)?;
                self.notice = format!("Satuan {} disimpan.", form.name);
                self.load_terms(Some(&form.name))?;
                self.reload_product()?;
            }
            Intent::ToggleTrait(index) if units => {
                let mut traits = product.traits;
                match index {
                    0 => traits.weighed = !traits.weighed,
                    1 => traits.open_price = !traits.open_price,
                    _ => traits.tax_free = !traits.tax_free,
                }
                self.core.set_traits(s, &product.product_id, traits)?;
                self.reload_product()?;
            }
            Intent::SaveOffer {
                unit,
                min_qty,
                who,
                customer,
                price,
            } if !units => {
                let Some(unit) = self.terms.units.get(unit) else {
                    return Ok(());
                };
                let min_qty = match min_qty.trim() {
                    "" => Qty(0),
                    text => typed_qty(text).ok_or(CoreError::InvalidInput(
                        "Isi jumlah minimal dengan angka saja, contoh 12.",
                    ))?,
                };
                let who = match Level::ALL.get(who) {
                    Some(level) => Who::Level(*level),
                    None => Who::Customer(self.the_customer(&customer)?),
                };
                let price =
                    self.typed_amount(&price, "Isi harga dengan angka saja, contoh 3200.")?;
                self.core
                    .set_offer(s, &unit.id, min_qty, &who, Money(price))?;
                self.notice = "Harga khusus disimpan.".into();
                self.load_terms(None)?;
                self.core.price_cart(&mut self.cart)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// The one customer with this name or part of it.
    fn the_customer(&self, text: &str) -> Result<String, CoreError> {
        if text.trim().is_empty() {
            return Err(CoreError::InvalidInput("Ketik nama pelanggannya."));
        }
        let found = self.core.customers(text)?;
        let name = text.trim().to_lowercase();
        let exact = found.iter().find(|c| c.name.to_lowercase() == name);
        match (exact, found.as_slice()) {
            (Some(c), _) | (None, [c]) => Ok(c.id.clone()),
            (None, []) => Err(CoreError::InvalidInput("Pelanggan tidak ditemukan.")),
            _ => Err(CoreError::InvalidInput(
                "Ada beberapa pelanggan dengan nama itu. Ketik lebih lengkap.",
            )),
        }
    }

    pub(super) fn terms_view(&self) -> Option<TermsView> {
        let product = self.editing.as_ref()?;
        let units = matches!(self.dialog, Dialog::Units);
        if !units && self.dialog != Dialog::Offers {
            return None;
        }
        let rows = match units {
            true => self
                .terms
                .units
                .iter()
                .map(|u| TermRow {
                    name: match u.is_base {
                        true => format!("{} (dasar)", u.name),
                        false => format!("{} isi {}", u.name, u.size),
                    },
                    detail: u.barcodes.join(", "),
                    price: format_rupiah(u.price),
                })
                .collect(),
            false => self
                .terms
                .offers
                .iter()
                .map(|o| TermRow {
                    name: match &o.who {
                        Who::Level(Level::Normal) => "Semua pembeli".into(),
                        Who::Level(level) => level.label().into(),
                        Who::Customer(_) => o.customer.clone(),
                    },
                    detail: match o.min_qty.0 {
                        0 => format!("per {}", o.unit_name),
                        _ => format!("mulai {} {}", format_qty(o.min_qty), o.unit_name),
                    },
                    price: format_rupiah(o.price),
                })
                .collect(),
        };
        let unit = self.terms.units.get(self.terms.selected).filter(|_| units);
        let Traits {
            weighed,
            open_price,
            tax_free,
        } = product.traits;
        Some(TermsView {
            rows,
            selected: self.terms.selected,
            name: unit.map(|u| u.name.clone()).unwrap_or_default(),
            size: unit.map(|u| u.size.to_string()).unwrap_or_default(),
            price: unit.map(|u| format_rupiah(u.price)).unwrap_or_default(),
            barcodes: unit.map(|u| u.barcodes.join(", ")).unwrap_or_default(),
            is_base: unit.is_some_and(|u| u.is_base),
            is_new: unit.is_none(),
            units: self.terms.units.iter().map(|u| u.name.clone()).collect(),
            traits: [weighed, open_price, tax_free],
        })
    }
}
