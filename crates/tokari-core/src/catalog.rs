use tokari_data::audit;
use tokari_data::prices;
use tokari_data::products::{self, Details, Label, PackInput, ProductInput, ProductRow, UnitRow};
use tokari_data::stock::By;
use tokari_domain::{DomainError, MAX_PRICE, Money, Qty, SellableUnit, normalize_barcode};

use crate::{Core, CoreError, Right, Session};

const SEARCH_LIMIT: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scan {
    Found(SellableUnit),
    /// Holds the normalized code.
    Unknown(String),
    Empty,
}

/// The product sold by its smallest unit.
pub fn sellable(row: ProductRow) -> SellableUnit {
    SellableUnit {
        unit_id: row.unit_id,
        name: row.name,
        unit_name: row.unit_name,
        factor_milli: 1000,
        price: row.price,
        weighed: row.traits.weighed,
        open_price: row.traits.open_price,
        tax_free: row.traits.tax_free,
    }
}

/// The product sold by its first larger unit, if it has one.
pub fn sellable_pack(row: ProductRow) -> Option<SellableUnit> {
    let pack = row.pack?;
    Some(SellableUnit {
        unit_id: pack.unit_id,
        name: row.name,
        unit_name: pack.name,
        factor_milli: i64::from(pack.size) * 1000,
        price: pack.price,
        // Boxes are counted, whatever is in them.
        weighed: false,
        open_price: row.traits.open_price,
        tax_free: row.traits.tax_free,
    })
}

/// The product sold by any of its units.
pub(crate) fn sellable_unit(row: &ProductRow, unit: &UnitRow) -> SellableUnit {
    SellableUnit {
        unit_id: unit.id.clone(),
        name: row.name.clone(),
        unit_name: unit.name.clone(),
        factor_milli: i64::from(unit.size) * 1000,
        price: unit.price,
        weighed: unit.is_base && row.traits.weighed,
        open_price: row.traits.open_price,
        tax_free: row.traits.tax_free,
    }
}

/// A larger unit as typed on the products screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackForm {
    pub name: String,
    pub size: u32,
    pub price: Money,
    pub barcode: String,
}

/// A product as typed on the products screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProductForm {
    pub name: String,
    pub price: Money,
    pub barcode: String,
    pub pack: Option<PackForm>,
    /// In pieces; 0 for no minimum.
    pub min_stock: u32,
    /// Other names for it, separated by commas.
    pub alias: String,
    /// Has a button on the sale screen.
    pub quick: bool,
}

pub(crate) const MAX_PACK_SIZE: u32 = 10_000;
/// Buttons on the sale screen.
const MAX_QUICK: usize = 20;

pub(crate) fn unit_name(name: &str) -> Result<&str, CoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 12 {
        return Err(CoreError::InvalidInput(
            "Isi nama satuan, contoh dus, paling banyak 12 huruf.",
        ));
    }
    if holds_barcode(name) {
        return Err(CoreError::InvalidInput(
            "Nama satuan memuat barcode. Ketik namanya saja, contoh dus.",
        ));
    }
    Ok(name)
}

fn pack_input(pack: &PackForm, base: &str) -> Result<PackInput, CoreError> {
    let name = unit_name(&pack.name)?;
    if name.eq_ignore_ascii_case(base) {
        return Err(CoreError::InvalidInput(
            "Satuan besar tidak boleh bernama sama dengan satuan dasar.",
        ));
    }
    if !(2..=MAX_PACK_SIZE).contains(&pack.size) {
        return Err(CoreError::InvalidInput(
            "Isi satuan besar 2 sampai 10.000 pcs.",
        ));
    }
    if !(0..=MAX_PRICE).contains(&pack.price.0) {
        return Err(DomainError::PriceOutOfRange.into());
    }
    Ok(PackInput {
        name: name.to_string(),
        size: pack.size,
        price: pack.price,
        barcode: normalize_barcode(&pack.barcode),
    })
}

/// A scanner fired while a name field had focus.
pub(crate) fn holds_barcode(name: &str) -> bool {
    name.split(|c: char| !c.is_ascii_digit())
        .any(|digits| digits.len() >= 8)
}

pub(crate) fn product_input(
    name: &str,
    price: Money,
    barcode: &str,
) -> Result<ProductInput, CoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(CoreError::InvalidInput(
            "Isi nama barang, paling banyak 100 huruf.",
        ));
    }
    if holds_barcode(name) {
        return Err(CoreError::InvalidInput(
            "Nama memuat barcode. Ketik nama barang saja.",
        ));
    }
    if !(0..=MAX_PRICE).contains(&price.0) {
        return Err(DomainError::PriceOutOfRange.into());
    }
    Ok(ProductInput {
        name: name.to_string(),
        price,
        barcode: normalize_barcode(barcode),
    })
}

impl Core {
    pub fn scan(&self, input: &str) -> Result<Scan, CoreError> {
        let Some(code) = normalize_barcode(input) else {
            return Ok(Scan::Empty);
        };
        Ok(match products::find_unit(self.db.read(), &code)? {
            Some((row, unit)) => Scan::Found(sellable_unit(&row, &unit)),
            None => Scan::Unknown(code),
        })
    }

    pub fn search(&self, query: &str) -> Result<Vec<ProductRow>, CoreError> {
        let mut rows = products::search(self.db.read(), query.trim(), SEARCH_LIMIT)?;
        // A scanned code must not pick a product that merely contains it.
        if let Some(code) = normalize_barcode(query)
            && let Some(exact) = products::find_by_barcode(self.db.read(), &code)?
        {
            rows.retain(|r| r.product_id != exact.product_id);
            rows.insert(0, exact);
            rows.truncate(SEARCH_LIMIT);
        }
        Ok(rows)
    }

    pub fn product(&self, id: &str) -> Result<ProductRow, CoreError> {
        Ok(products::get(self.db.read(), id)?)
    }

    /// Products with a button on the sale screen.
    pub fn quick_products(&self) -> Result<Vec<ProductRow>, CoreError> {
        Ok(products::quick(self.db.read())?)
    }

    /// Saves a new product, or changes the one with `id`, larger unit and all.
    pub fn save_product(
        &mut self,
        s: &Session,
        id: Option<&str>,
        form: &ProductForm,
    ) -> Result<ProductRow, CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let input = product_input(&form.name, form.price, &form.barcode)?;
        let alias = form.alias.trim();
        if alias.chars().count() > 100 {
            return Err(CoreError::InvalidInput("Alias paling banyak 100 huruf."));
        }
        if holds_barcode(alias) {
            return Err(CoreError::InvalidInput(
                "Alias memuat barcode. Ketik nama lain barangnya saja.",
            ));
        }
        let others = self.quick_products()?;
        let others = others.iter().filter(|p| Some(p.product_id.as_str()) != id);
        if form.quick && others.count() >= MAX_QUICK {
            return Err(CoreError::InvalidInput(
                "Tombol cepat sudah 20. Lepas salah satu dulu.",
            ));
        }
        let base = match id {
            Some(id) => products::get(self.db.read(), id)?.unit_name,
            None => "pcs".into(),
        };
        let pack = form.pack.as_ref();
        let pack = pack.map(|p| pack_input(p, &base)).transpose()?;
        // What else is known about something new, for a barcode in the catalog.
        let known = match (id, &input.barcode) {
            (None, Some(code)) => self.catalog_entry(code),
            _ => None,
        };
        let known = known
            .map(|e| -> Result<_, CoreError> {
                let details = Details {
                    category: self.tidy_label(&e.category, Label::Category)?,
                    brand: self.tidy_label(&e.brand, Label::Brand)?,
                    ..Details::default()
                };
                let taken = |p: &PackInput| p.name.eq_ignore_ascii_case(&e.unit);
                let free = !pack.as_ref().is_some_and(taken);
                Ok((details, Some(e.unit).filter(|_| free)))
            })
            .transpose()?;
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let row = self.db.write(|c| {
            let (action, id, old) = match id {
                Some(id) => {
                    let old = products::price_of(c, id)?.0;
                    prices::tracked(c, id, by, || {
                        // Out of the way first, so the two barcodes can be swapped.
                        let bare = ProductInput {
                            barcode: None,
                            ..input.clone()
                        };
                        products::update(c, id, &bare, now)?;
                        products::set_pack(c, id, pack.as_ref())?;
                        products::update(c, id, &input, now)
                    })?;
                    ("product.updated", id.to_string(), format!("{old} -> "))
                }
                None => {
                    let row = products::insert(c, &input, now)?;
                    products::set_pack(c, &row.product_id, pack.as_ref())?;
                    if let Some((details, unit)) = &known {
                        products::set_details(c, &row.product_id, details)?;
                        if let Some(unit) = unit {
                            products::set_unit_name(c, &row.product_id, unit)?;
                        }
                    }
                    ("product.created", row.product_id, String::new())
                }
            };
            products::set_min_stock(c, &id, Qty::units(form.min_stock))?;
            products::set_alias(c, &id, alias)?;
            products::set_quick(c, &id, form.quick)?;
            let row = products::get(c, &id)?;
            let pack = row.pack.as_ref().map_or(String::new(), |p| {
                format!(" {}={}x price={}", p.name, p.size, p.price.0)
            });
            let detail = format!("{id} {} price={old}{}{pack}", row.name, row.price.0);
            audit::append(c, now, Some(&s.user_id), action, Some(&detail))?;
            Ok(row)
        })?;
        Ok(row)
    }

    pub fn add_product(
        &mut self,
        s: &Session,
        name: &str,
        price: Money,
        barcode: &str,
    ) -> Result<SellableUnit, CoreError> {
        let form = ProductForm {
            name: name.into(),
            price,
            barcode: barcode.into(),
            ..ProductForm::default()
        };
        Ok(sellable(self.save_product(s, None, &form)?))
    }

    pub fn update_product(
        &mut self,
        s: &Session,
        product_id: &str,
        name: &str,
        price: Money,
        barcode: &str,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let input = product_input(name, price, barcode)?;
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        self.db.write(|c| {
            let old = products::price_of(c, product_id)?.0;
            let row = prices::tracked(c, product_id, by, || {
                products::update(c, product_id, &input, now)
            })?;
            let detail = format!("{product_id} {} price={old} -> {}", row.name, row.price.0);
            audit::append(c, now, Some(&s.user_id), "product.updated", Some(&detail))
        })?;
        Ok(())
    }

    /// Categories, brands, or shelves in use.
    pub fn labels(&self, label: Label) -> Result<Vec<String>, CoreError> {
        Ok(products::labels(self.db.read(), label)?)
    }

    /// A label as it is already spelled in the shop.
    pub(crate) fn tidy_label(&self, text: &str, label: Label) -> Result<String, CoreError> {
        let text = text.trim();
        if text.chars().count() > 40 {
            return Err(CoreError::InvalidInput(
                "Kategori, merek, dan rak paling banyak 40 huruf.",
            ));
        }
        let same = |known: &String| known.to_lowercase() == text.to_lowercase();
        Ok(self
            .labels(label)?
            .into_iter()
            .find(same)
            .unwrap_or(text.into()))
    }

    /// Changes where a product belongs. A label already in use keeps its
    /// spelling.
    pub fn set_details(
        &mut self,
        s: &Session,
        product_id: &str,
        details: &Details,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let details = Details {
            category: self.tidy_label(&details.category, Label::Category)?,
            brand: self.tidy_label(&details.brand, Label::Brand)?,
            shelf: self.tidy_label(&details.shelf, Label::Shelf)?,
            when_short: details.when_short,
        };
        let text = format!(
            "{product_id} kategori={} merek={} rak={} minus={:?}",
            details.category, details.brand, details.shelf, details.when_short
        );
        let now = self.clock.now();
        self.db.write(|c| {
            products::set_details(c, product_id, &details)?;
            audit::append(c, now, Some(&s.user_id), "product.updated", Some(&text))
        })?;
        Ok(())
    }

    pub fn archive_product(&mut self, s: &Session, product_id: &str) -> Result<(), CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let now = self.clock.now();
        self.db.write(|c| {
            products::archive(c, product_id, now)?;
            audit::append(
                c,
                now,
                Some(&s.user_id),
                "product.archived",
                Some(product_id),
            )
        })?;
        Ok(())
    }
}
