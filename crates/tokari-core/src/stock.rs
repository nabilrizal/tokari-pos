use std::collections::{HashMap, HashSet};

use tokari_data::audit;
use tokari_data::products::WhenShort;
use tokari_data::products::{self, ProductRow};
use tokari_data::stock::{self, By, Move};
use tokari_data::stocktakes::{self, Counted, Stocktake};
use tokari_domain::{Cart, DomainError, MAX_PRICE, Money, Qty, UnitCost, base_qty, format_qty};

use crate::cash::checked_reason;
use crate::{Core, CoreError, Right, Session};

const MAX_COUNT: u32 = 99_999;
const CARD_LENGTH: usize = 100;
const LOW_LIMIT: usize = 200;

/// Why goods are gone, or turned up, without being sold or bought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Damaged,
    Lost,
    Sample,
    OwnUse,
    Found,
}

impl Reason {
    pub const ALL: [Reason; 5] = [
        Reason::Damaged,
        Reason::Lost,
        Reason::Sample,
        Reason::OwnUse,
        Reason::Found,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Reason::Damaged => "Rusak",
            Reason::Lost => "Hilang",
            Reason::Sample => "Sampel",
            Reason::OwnUse => "Dipakai sendiri",
            Reason::Found => "Ditemukan",
        }
    }
}

/// A stocktake as far as it has come.
#[derive(Debug, Clone)]
pub struct StocktakeSheet {
    pub take: Stocktake,
    /// Counted ones first, the latest on top.
    pub rows: Vec<Counted>,
    pub counted: usize,
    /// How many of those are off, and what that is worth.
    pub off: usize,
    pub worth: Money,
}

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

    /// How many there are in all; the list may stop sooner.
    pub fn low_count(&self) -> Result<usize, CoreError> {
        Ok(products::low_count(self.db.read())?)
    }

    /// For each line, what is left on record if the note asks for more of that
    /// product than there is, counting all its lines together.
    pub fn short_lines(&self, cart: &Cart) -> Result<Vec<Option<Qty>>, CoreError> {
        let mut asked: HashMap<String, i64> = HashMap::new();
        // Products the shop does not mind selling below zero.
        let mut ignored = HashSet::new();
        let mut lines = Vec::new();
        for line in cart.lines() {
            let found = stock::on_hand(self.db.read(), &line.unit.unit_id)?;
            if let Some((product, _)) = &found {
                *asked.entry(product.clone()).or_default() +=
                    base_qty(line.qty, line.unit.factor_milli)?.0;
                if products::when_short(self.db.read(), product)? == WhenShort::Allow {
                    ignored.insert(product.clone());
                }
            }
            lines.push(found);
        }
        Ok(lines
            .into_iter()
            .map(|found| {
                let (product, level) = found?;
                let short = level.tracked && asked[&product] > level.stock.0;
                (short && !ignored.contains(&product)).then_some(level.stock)
            })
            .collect())
    }

    /// Refuses a note that sells more than there is of a product for which the
    /// shop does not want that.
    pub fn check_stock(&self, cart: &Cart) -> Result<(), CoreError> {
        for (line, short) in cart.lines().iter().zip(self.short_lines(cart)?) {
            let Some(left) = short else {
                continue;
            };
            let Some((id, _)) = stock::on_hand(self.db.read(), &line.unit.unit_id)? else {
                continue;
            };
            let row = products::get(self.db.read(), &id)?;
            if row.details.when_short == WhenShort::Block {
                return Err(CoreError::Refused(format!(
                    "Stok {} tinggal {} {} dan tidak boleh minus. Kurangi jumlahnya.",
                    row.name,
                    format_qty(left),
                    row.unit_name
                )));
            }
        }
        Ok(())
    }

    /// Takes goods off the shelf that were not sold, or adds those that turned
    /// up. In base units.
    pub fn adjust_stock(
        &mut self,
        s: &Session,
        product_id: &str,
        qty: Qty,
        reason: Reason,
        note: &str,
    ) -> Result<ProductRow, CoreError> {
        let approver = self.allow(s, Right::Count)?;
        if qty.0 <= 0 || qty > Qty::units(MAX_COUNT) {
            return Err(CoreError::InvalidInput("Isi jumlah lebih dari 0."));
        }
        let row = products::get(self.db.read(), product_id)?;
        if !row.traits.weighed && qty.0 % 1000 != 0 {
            return Err(DomainError::QtyNotWhole.into());
        }
        if !row.tracked {
            return Err(CoreError::InvalidInput(
                "Stok barang ini belum dicatat. Hitung stoknya dulu.",
            ));
        }
        let note = note.trim();
        if note.chars().count() > 100 {
            return Err(CoreError::InvalidInput("Catatan paling banyak 100 huruf."));
        }
        let change = match reason {
            Reason::Found => qty,
            _ => Qty(-qty.0),
        };
        if row.stock.0 + change.0 < 0 {
            return Err(CoreError::Refused(format!(
                "Stok {} di catatan tinggal {}.",
                row.name,
                format_qty(row.stock)
            )));
        }
        let why = match note {
            "" => reason.label().to_string(),
            _ => format!("{}: {note}", reason.label()),
        };
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let row = self.db.write(|c| {
            stock::adjust(c, product_id, change, &why, by)?;
            let detail = format!(
                "{product_id} {} {} {why}{}",
                row.name,
                format_qty(change),
                approver.map_or(String::new(), |id| format!(" disetujui={id}"))
            );
            audit::append(c, now, Some(&s.user_id), "stock.adjusted", Some(&detail))?;
            products::get(c, product_id)
        })?;
        Ok(row)
    }

    /// Sets what one base unit costs. Goods on hand change in worth; notes
    /// already sold do not.
    pub fn set_cost(
        &mut self,
        s: &Session,
        product_id: &str,
        cost: Money,
        reason: &str,
    ) -> Result<ProductRow, CoreError> {
        self.allow(s, Right::Purchase)?;
        if !(0..=MAX_PRICE).contains(&cost.0) {
            return Err(DomainError::PriceOutOfRange.into());
        }
        let reason = checked_reason(reason)?;
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let new = UnitCost::per_base(cost, 1)?;
        let row = self.db.write(|c| {
            stock::set_cost(c, product_id, new, reason, by)?;
            let detail = format!("{product_id} {} {reason}", cost.0);
            audit::append(c, now, Some(&s.user_id), "stock.cost_set", Some(&detail))?;
            products::get(c, product_id)
        })?;
        Ok(row)
    }

    /// The stocktake going on, if there is one.
    pub fn stocktake(&self) -> Result<Option<StocktakeSheet>, CoreError> {
        let conn = self.db.read();
        let Some(take) = stocktakes::current(conn)? else {
            return Ok(None);
        };
        let rows = stocktakes::sheet(conn, &take)?;
        let counted = rows.iter().filter(|r| r.counted.is_some()).count();
        let off = rows.iter().filter(|r| r.off().0 != 0).count();
        let mut worth = 0;
        for row in &rows {
            worth += row.worth()?.0;
        }
        Ok(Some(StocktakeSheet {
            take,
            rows,
            counted,
            off,
            worth: Money(worth),
        }))
    }

    /// Begins counting one shelf, or everything if `shelf` is empty.
    pub fn start_stocktake(&mut self, s: &Session, shelf: &str) -> Result<(), CoreError> {
        self.allow(s, Right::Receive)?;
        if self.stocktake()?.is_some() {
            return Err(CoreError::InvalidInput("Masih ada opname yang berjalan."));
        }
        let shelf = shelf.trim();
        let known = self.labels(products::Label::Shelf)?;
        if !shelf.is_empty()
            && !known
                .iter()
                .any(|k| k.to_lowercase() == shelf.to_lowercase())
        {
            return Err(CoreError::Refused(format!(
                "Belum ada barang di rak {shelf}. Isi raknya di Produk (Ctrl+L)."
            )));
        }
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db.write(|c| stocktakes::start(c, shelf, by))?;
        Ok(())
    }

    /// Notes what was counted of a product, or what more of it is on another
    /// shelf when `add`. In base units.
    pub fn put_counted(
        &mut self,
        s: &Session,
        product_id: &str,
        counted: Qty,
        add: bool,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::Receive)?;
        if !(Qty(0)..=Qty::units(MAX_COUNT)).contains(&counted) {
            return Err(CoreError::InvalidInput("Jumlah paling banyak 99.999."));
        }
        let row = products::get(self.db.read(), product_id)?;
        if !row.traits.weighed && counted.0 % 1000 != 0 {
            return Err(DomainError::QtyNotWhole.into());
        }
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db
            .write(|c| stocktakes::put(c, product_id, counted, add, by))?;
        Ok(())
    }

    /// Forgets the count of a product.
    pub fn forget_counted(&mut self, s: &Session, product_id: &str) -> Result<(), CoreError> {
        self.allow(s, Right::Receive)?;
        self.db.write(|c| stocktakes::remove(c, product_id))?;
        Ok(())
    }

    /// Puts the stock right. What was not counted stays, or is taken to be gone
    /// when `empty_rest`.
    pub fn finish_stocktake(&mut self, s: &Session, empty_rest: bool) -> Result<(), CoreError> {
        self.allow(s, Right::Count)?;
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db.write(|c| stocktakes::finish(c, empty_rest, by))?;
        Ok(())
    }

    /// Ends the stocktake and changes nothing.
    pub fn cancel_stocktake(&mut self, s: &Session) -> Result<(), CoreError> {
        self.allow(s, Right::Receive)?;
        let by = By {
            user_id: &s.user_id,
            now: self.clock.now(),
        };
        self.db.write(|c| stocktakes::cancel(c, by))?;
        Ok(())
    }
}
