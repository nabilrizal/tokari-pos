use std::collections::HashMap;

use tokari_data::audit;
use tokari_data::products::{self, ProductRow};
use tokari_data::stock::{self, By, Move};
use tokari_domain::{Cart, DomainError, MAX_PRICE, Money, Qty, UnitCost, base_qty, format_qty};

use crate::{Core, CoreError, Right, Session};

const MAX_COUNT: u32 = 99_999;
const CARD_LENGTH: usize = 100;
const LOW_LIMIT: usize = 200;

impl Core {
    /// Goods that came in: `count` pieces, or larger units when `in_pack`, with
    /// what each of those cost if known.
    pub fn receive_stock(
        &mut self,
        s: &Session,
        product_id: &str,
        count: Qty,
        in_pack: bool,
        price: Option<Money>,
    ) -> Result<ProductRow, CoreError> {
        self.allow(s, Right::Receive)?;
        if count.0 <= 0 || count > Qty::units(MAX_COUNT) {
            return Err(CoreError::InvalidInput("Jumlah harus 1 sampai 99.999."));
        }
        if price.is_some_and(|p| !(0..=MAX_PRICE).contains(&p.0)) {
            return Err(DomainError::PriceOutOfRange.into());
        }
        let row = products::get(self.db.read(), product_id)?;
        let size = match (&row.pack, in_pack) {
            (Some(pack), true) => pack.size,
            _ => 1,
        };
        if (size > 1 || !row.traits.weighed) && count.0 % 1000 != 0 {
            return Err(DomainError::QtyNotWhole.into());
        }
        let qty = base_qty(count, i64::from(size) * 1000)?;
        let cost = price.map(|p| UnitCost::per_base(p, size)).transpose()?;
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let row = self.db.write(|c| {
            let balance = stock::receive(c, product_id, qty, cost, by)?;
            let paid = price.map_or("?".into(), |p| p.0.to_string());
            let detail = format!(
                "{product_id} {} +{} at {paid}/{size} balance={}",
                row.name,
                format_qty(qty),
                format_qty(balance)
            );
            audit::append(c, now, Some(&s.user_id), "stock.received", Some(&detail))?;
            products::get(c, product_id)
        })?;
        Ok(row)
    }

    /// What was counted on the shelf, in larger units and loose pieces.
    pub fn count_stock(
        &mut self,
        s: &Session,
        product_id: &str,
        packs: u32,
        pieces: Qty,
    ) -> Result<ProductRow, CoreError> {
        let approver = self.allow(s, Right::Count)?;
        if packs > MAX_COUNT || !(Qty(0)..=Qty::units(MAX_COUNT)).contains(&pieces) {
            return Err(CoreError::InvalidInput("Jumlah paling banyak 99.999."));
        }
        let row = products::get(self.db.read(), product_id)?;
        if !row.traits.weighed && pieces.0 % 1000 != 0 {
            return Err(DomainError::QtyNotWhole.into());
        }
        let size = row.pack.as_ref().map_or(0, |p| i64::from(p.size));
        let actual = Qty(i64::from(packs) * size * 1000 + pieces.0);
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let row = self.db.write(|c| {
            stock::count(c, product_id, actual, by)?;
            let detail = format!(
                "{product_id} {} {} -> {}{}",
                row.name,
                format_qty(row.stock),
                format_qty(actual),
                approver.map_or(String::new(), |id| format!(" disetujui={id}"))
            );
            audit::append(c, now, Some(&s.user_id), "stock.counted", Some(&detail))?;
            products::get(c, product_id)
        })?;
        Ok(row)
    }

    /// The latest moves of a product, newest first.
    pub fn stock_card(&self, product_id: &str) -> Result<Vec<Move>, CoreError> {
        Ok(stock::history(self.db.read(), product_id, CARD_LENGTH)?)
    }

    pub fn low_stock(&self) -> Result<Vec<ProductRow>, CoreError> {
        Ok(products::low_stock(self.db.read(), LOW_LIMIT)?)
    }

    /// For each line, what is left on record if the note asks for more of that
    /// product than there is, counting all its lines together.
    pub fn short_lines(&self, cart: &Cart) -> Result<Vec<Option<Qty>>, CoreError> {
        let mut asked: HashMap<String, i64> = HashMap::new();
        let mut lines = Vec::new();
        for line in cart.lines() {
            let found = stock::on_hand(self.db.read(), &line.unit.unit_id)?;
            if let Some((product, _)) = &found {
                *asked.entry(product.clone()).or_default() +=
                    base_qty(line.qty, line.unit.factor_milli)?.0;
            }
            lines.push(found);
        }
        Ok(lines
            .into_iter()
            .map(|found| {
                let (product, level) = found?;
                (level.tracked && asked[&product] > level.stock.0).then_some(level.stock)
            })
            .collect())
    }
}
