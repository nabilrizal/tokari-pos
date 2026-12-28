use crate::{
    Discount, DomainError, MAX_PRICE, MAX_QTY_UNITS, Money, PriceReason, Qty, line_subtotal,
};

/// A product in the unit it is sold by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SellableUnit {
    pub unit_id: String,
    pub name: String,
    pub unit_name: String,
    pub factor_milli: i64,
    pub price: Money,
    /// Sold by weight, so the quantity may have decimals.
    pub weighed: bool,
    /// The cashier types the price each time.
    pub open_price: bool,
    /// No VAT on it, even in a store that charges it.
    pub tax_free: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CartLine {
    /// Holds the price it is sold at.
    pub unit: SellableUnit,
    pub qty: Qty,
    /// The normal price, and why the one in `unit` may be lower.
    pub list_price: Money,
    pub reason: PriceReason,
    pub discount: Discount,
}

/// Whom the note is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buyer {
    pub id: String,
    pub name: String,
}

/// Someone allowed a discount up to a percentage, in hundredths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscountLeave {
    pub by: String,
    pub up_to: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cart {
    lines: Vec<CartLine>,
    /// What was added since the last other change, as unit, price if that was
    /// typed, and quantity.
    added: Vec<(String, Option<Money>, Qty)>,
    /// Off the whole note.
    pub discount: Discount,
    pub buyer: Option<Buyer>,
    pub leave: Option<DiscountLeave>,
}

/// A price typed by hand keeps a product apart from the same one at another.
fn typed_price(unit: &SellableUnit) -> Option<Money> {
    unit.open_price.then_some(unit.price)
}

fn check_qty(unit: &SellableUnit, qty: Qty) -> Result<(), DomainError> {
    if qty.0 <= 0 || qty > Qty::units(MAX_QTY_UNITS) {
        return Err(DomainError::QtyOutOfRange);
    }
    if !unit.weighed && qty.0 % 1000 != 0 {
        return Err(DomainError::QtyNotWhole);
    }
    Ok(())
}

impl Cart {
    /// A note as it was kept.
    pub fn from_lines(lines: Vec<CartLine>) -> Cart {
        Cart {
            lines,
            ..Cart::default()
        }
    }

    pub fn add(&mut self, unit: SellableUnit) -> Result<usize, DomainError> {
        self.add_many(unit, 1)
    }

    pub fn add_many(&mut self, unit: SellableUnit, units: u32) -> Result<usize, DomainError> {
        self.add_qty(unit, Qty::units(units))
    }

    /// Adds to the line with the same unit, or makes one. Returns its index.
    pub fn add_qty(&mut self, unit: SellableUnit, more: Qty) -> Result<usize, DomainError> {
        if !(0..=MAX_PRICE).contains(&unit.price.0) {
            return Err(DomainError::PriceOutOfRange);
        }
        check_qty(&unit, more)?;
        let key = (unit.unit_id.clone(), typed_price(&unit));
        let index = match self.position(&key.0, key.1) {
            Some(i) => {
                let qty = Qty(self.lines[i].qty.0 + more.0);
                check_qty(&unit, qty)?;
                self.lines[i].qty = qty;
                i
            }
            None => {
                self.lines.push(CartLine {
                    list_price: unit.price,
                    reason: match unit.open_price {
                        true => PriceReason::Open,
                        false => PriceReason::Normal,
                    },
                    unit,
                    qty: more,
                    discount: Discount::None,
                });
                self.lines.len() - 1
            }
        };
        self.added.push((key.0, key.1, more));
        Ok(index)
    }

    pub fn undo_last_add(&mut self) {
        let Some((i, qty)) = self
            .added
            .pop()
            .and_then(|(id, price, n)| self.position(&id, price).map(|i| (i, n)))
        else {
            return;
        };
        self.lines[i].qty.0 -= qty.0;
        if self.lines[i].qty.0 <= 0 {
            self.lines.remove(i);
        }
    }

    pub fn remove(&mut self, index: usize) -> Option<CartLine> {
        if index >= self.lines.len() {
            return None;
        }
        self.added.clear();
        Some(self.lines.remove(index))
    }

    pub fn set_qty(&mut self, index: usize, units: u32) -> Result<(), DomainError> {
        self.set_quantity(index, Qty::units(units))
    }

    pub fn set_quantity(&mut self, index: usize, qty: Qty) -> Result<(), DomainError> {
        let line = self.lines.get_mut(index).ok_or(DomainError::NoSuchLine)?;
        check_qty(&line.unit, qty)?;
        line.qty = qty;
        // Undo only reverses the latest action, and that is no longer an add.
        self.added.clear();
        Ok(())
    }

    /// Replaces the product on a line with how it is now, at its normal price.
    pub fn set_unit(&mut self, index: usize, unit: SellableUnit) {
        if let Some(line) = self.lines.get_mut(index) {
            line.list_price = unit.price;
            line.unit = unit;
        }
    }

    /// Sells a line at `price`, next to its normal price.
    pub fn set_price(&mut self, index: usize, price: Money, reason: PriceReason) {
        if let Some(line) = self.lines.get_mut(index) {
            line.unit.price = price;
            line.reason = reason;
        }
    }

    /// Sells as many of another unit. A line that already has it takes them in.
    /// Returns the index of the line they are on now.
    pub fn change_unit(&mut self, index: usize, unit: SellableUnit) -> Result<usize, DomainError> {
        let line = self.lines.get(index).ok_or(DomainError::NoSuchLine)?;
        let qty = line.qty;
        let other = self
            .position(&unit.unit_id, typed_price(&unit))
            .filter(|i| *i != index);
        let all = Qty(qty.0 + other.map_or(0, |i| self.lines[i].qty.0));
        check_qty(&unit, all)?;
        self.added.clear();
        self.set_unit(index, unit);
        self.lines[index].qty = all;
        self.lines[index].reason = PriceReason::Normal;
        if let Some(other) = other {
            self.lines.remove(other);
            return Ok(index - usize::from(other < index));
        }
        Ok(index)
    }

    pub fn set_discount(&mut self, index: usize, discount: Discount) -> Result<(), DomainError> {
        let line = self.lines.get_mut(index).ok_or(DomainError::NoSuchLine)?;
        line.discount = discount;
        Ok(())
    }

    /// The next customer starts with nothing of this one.
    pub fn clear(&mut self) {
        *self = Cart::default();
    }

    pub fn lines(&self) -> &[CartLine] {
        &self.lines
    }

    /// Before discounts and tax.
    pub fn total(&self) -> Result<Money, DomainError> {
        self.lines.iter().try_fold(Money(0), |sum, line| {
            let sub = line_subtotal(line.unit.price, line.qty)?;
            sum.0
                .checked_add(sub.0)
                .map(Money)
                .ok_or(DomainError::Overflow)
        })
    }

    /// Goods on the note; whatever is weighed counts as one.
    pub fn qty_units(&self) -> i64 {
        self.lines
            .iter()
            .map(|l| if l.unit.weighed { 1 } else { l.qty.0 / 1000 })
            .sum()
    }

    fn position(&self, unit_id: &str, typed: Option<Money>) -> Option<usize> {
        self.lines
            .iter()
            .position(|l| l.unit.unit_id == unit_id && typed_price(&l.unit) == typed)
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn unit(id: &str, price: i64) -> SellableUnit {
        SellableUnit {
            unit_id: id.into(),
            name: id.into(),
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: Money(price),
            ..Default::default()
        }
    }

    fn quantities(cart: &Cart) -> Vec<(String, i64)> {
        cart.lines()
            .iter()
            .map(|l| (l.unit.unit_id.clone(), l.qty.0 / 1000))
            .collect()
    }

    #[test]
    fn add_same_unit_merges() {
        let mut cart = Cart::default();
        assert_eq!(cart.add(unit("a", 3500)), Ok(0));
        assert_eq!(cart.add(unit("a", 3500)), Ok(0));
        assert_eq!(quantities(&cart), [("a".to_string(), 2)]);
        assert_eq!(cart.total(), Ok(Money(7000)));
        assert_eq!(cart.qty_units(), 2);
    }

    #[test]
    fn many_are_added_and_undone_at_once() {
        let mut cart = Cart::default();
        cart.add(unit("a", 100)).unwrap();
        assert_eq!(cart.add_many(unit("a", 100), 12), Ok(0));
        assert_eq!(cart.qty_units(), 13);
        cart.undo_last_add();
        assert_eq!(cart.qty_units(), 1);
        assert_eq!(
            cart.add_many(unit("a", 100), 0),
            Err(DomainError::QtyOutOfRange)
        );
        assert_eq!(
            cart.add_many(unit("a", 100), 9_999),
            Err(DomainError::QtyOutOfRange)
        );
        assert_eq!(cart.qty_units(), 1);
    }

    #[test]
    fn undo_reverses_last_add_only() {
        let mut cart = Cart::default();
        for id in ["a", "b", "a"] {
            cart.add(unit(id, 1000)).unwrap();
        }
        cart.undo_last_add();
        assert_eq!(
            quantities(&cart),
            [("a".to_string(), 1), ("b".to_string(), 1)]
        );
        cart.undo_last_add();
        assert_eq!(quantities(&cart), [("a".to_string(), 1)]);
    }

    #[test]
    fn undo_after_remove_does_nothing() {
        let mut cart = Cart::default();
        cart.add(unit("a", 1000)).unwrap();
        cart.add(unit("b", 1000)).unwrap();
        assert_eq!(cart.remove(1).unwrap().unit.unit_id, "b");
        cart.undo_last_add();
        assert_eq!(cart.lines().len(), 1);
    }

    #[test]
    fn undo_after_set_qty_does_nothing() {
        let mut cart = Cart::default();
        cart.add(unit("a", 1000)).unwrap();
        cart.add(unit("b", 1000)).unwrap();
        cart.set_qty(1, 5).unwrap();
        cart.undo_last_add();
        assert_eq!((cart.lines().len(), cart.qty_units()), (2, 6));
    }

    #[test]
    fn remove_out_of_range_does_nothing() {
        assert!(Cart::default().remove(0).is_none());
    }

    #[test]
    fn set_qty_rejects_0_and_10000() {
        let mut cart = Cart::default();
        cart.add(unit("a", 1000)).unwrap();
        assert_eq!(cart.set_qty(0, 0), Err(DomainError::QtyOutOfRange));
        assert_eq!(cart.set_qty(0, 10_000), Err(DomainError::QtyOutOfRange));
        assert_eq!(cart.set_qty(0, 9_999), Ok(()));
        assert_eq!(cart.set_qty(5, 1), Err(DomainError::NoSuchLine));
    }

    #[test]
    fn add_beyond_9999_fails_and_keeps_qty() {
        let mut cart = Cart::default();
        cart.add(unit("a", 1000)).unwrap();
        cart.set_qty(0, 9_999).unwrap();
        assert_eq!(cart.add(unit("a", 1000)), Err(DomainError::QtyOutOfRange));
        assert_eq!(cart.qty_units(), 9_999);
    }

    #[test]
    fn price_outside_range_is_rejected() {
        let mut cart = Cart::default();
        assert_eq!(cart.add(unit("a", -1)), Err(DomainError::PriceOutOfRange));
        assert_eq!(
            cart.add(unit("a", MAX_PRICE + 1)),
            Err(DomainError::PriceOutOfRange)
        );
        assert!(cart.lines().is_empty());
    }

    #[test]
    fn clear_empties_lines_and_history() {
        let mut cart = Cart::default();
        cart.add(unit("a", 1000)).unwrap();
        cart.clear();
        cart.undo_last_add();
        assert!(cart.lines().is_empty());
    }

    #[test]
    fn only_goods_sold_by_weight_take_decimals() {
        let mut cart = Cart::default();
        let rice = SellableUnit {
            weighed: true,
            ..unit("beras", 12_000)
        };
        assert_eq!(cart.add_qty(rice.clone(), Qty(1_250)), Ok(0));
        assert_eq!(cart.total(), Ok(Money(15_000)));
        assert_eq!(cart.set_quantity(0, Qty(750)), Ok(()));
        assert_eq!(
            cart.add_qty(unit("a", 1000), Qty(1_500)),
            Err(DomainError::QtyNotWhole)
        );
        cart.add(unit("a", 1000)).unwrap();
        assert_eq!(
            cart.set_quantity(1, Qty(500)),
            Err(DomainError::QtyNotWhole)
        );
        assert_eq!(
            cart.set_quantity(0, Qty(0)),
            Err(DomainError::QtyOutOfRange)
        );
    }

    #[test]
    fn typed_prices_stay_on_lines_of_their_own() {
        let mut cart = Cart::default();
        let fee = |price| SellableUnit {
            open_price: true,
            ..unit("jasa", price)
        };
        cart.add(fee(5_000)).unwrap();
        cart.add(fee(7_000)).unwrap();
        cart.add(fee(5_000)).unwrap();
        assert_eq!(cart.lines().len(), 2);
        assert_eq!(cart.lines()[0].reason, PriceReason::Open);
        cart.undo_last_add();
        assert_eq!(cart.total(), Ok(Money(12_000)));
        cart.undo_last_add();
        assert_eq!(cart.total(), Ok(Money(5_000)));
    }

    #[test]
    fn changing_the_unit_joins_a_line_that_has_it() {
        let mut cart = Cart::default();
        cart.add_many(unit("pcs", 1000), 2).unwrap();
        cart.add(unit("dus", 9000)).unwrap();
        cart.lines[0].discount = Discount::Percent(1000);
        assert_eq!(cart.change_unit(0, unit("dus", 9000)), Ok(0));
        assert_eq!(quantities(&cart), [("dus".to_string(), 3)]);
    }

    #[test]
    fn a_new_price_keeps_the_normal_one_beside_it() {
        let mut cart = Cart::default();
        cart.add(unit("a", 1000)).unwrap();
        cart.set_price(0, Money(900), PriceReason::Member);
        let line = &cart.lines()[0];
        assert_eq!(
            (line.unit.price, line.list_price),
            (Money(900), Money(1000))
        );
        // The same product joins the line although its normal price differs.
        cart.add(unit("a", 1000)).unwrap();
        assert_eq!(cart.lines().len(), 1);
    }
}
