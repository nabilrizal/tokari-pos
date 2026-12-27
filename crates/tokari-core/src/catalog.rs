use tokari_data::audit;
use tokari_data::products::{self, ProductInput, ProductRow};
use tokari_domain::{DomainError, MAX_PRICE, Money, SellableUnit, normalize_barcode};

use crate::{Core, CoreError, Session};

const SEARCH_LIMIT: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scan {
    Found(SellableUnit),
    /// Holds the normalized code.
    Unknown(String),
    Empty,
}

pub fn sellable(row: ProductRow) -> SellableUnit {
    SellableUnit {
        unit_id: row.unit_id,
        name: row.name,
        unit_name: "pcs".into(),
        factor_milli: 1000,
        price: row.price,
    }
}

fn product_input(name: &str, price: Money, barcode: &str) -> Result<ProductInput, CoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(CoreError::InvalidInput(
            "Isi nama barang, paling banyak 100 huruf.",
        ));
    }
    // A scanner fired while the name field had focus.
    if name.len() >= 8 && name.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CoreError::InvalidInput(
            "Nama terlihat seperti barcode. Ketik nama barang.",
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
        Ok(match products::find_by_barcode(self.db.read(), &code)? {
            Some(row) => Scan::Found(sellable(row)),
            None => Scan::Unknown(code),
        })
    }

    pub fn search(&self, query: &str) -> Result<Vec<ProductRow>, CoreError> {
        Ok(products::search(
            self.db.read(),
            query.trim(),
            SEARCH_LIMIT,
        )?)
    }

    pub fn add_product(
        &mut self,
        s: &Session,
        name: &str,
        price: Money,
        barcode: &str,
    ) -> Result<SellableUnit, CoreError> {
        let input = product_input(name, price, barcode)?;
        let now = self.clock.now();
        let row = self.db.write(|c| {
            let row = products::insert(c, &input, now)?;
            let detail = format!("{} {} price={}", row.product_id, row.name, row.price.0);
            audit::append(c, now, Some(&s.user_id), "product.created", Some(&detail))?;
            Ok(row)
        })?;
        Ok(sellable(row))
    }

    pub fn update_product(
        &mut self,
        s: &Session,
        product_id: &str,
        name: &str,
        price: Money,
        barcode: &str,
    ) -> Result<(), CoreError> {
        let input = product_input(name, price, barcode)?;
        let now = self.clock.now();
        self.db.write(|c| {
            let old = products::price_of(c, product_id)?.0;
            let row = products::update(c, product_id, &input, now)?;
            let detail = format!("{product_id} {} price={old} -> {}", row.name, row.price.0);
            audit::append(c, now, Some(&s.user_id), "product.updated", Some(&detail))
        })?;
        Ok(())
    }

    pub fn archive_product(&mut self, s: &Session, product_id: &str) -> Result<(), CoreError> {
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
