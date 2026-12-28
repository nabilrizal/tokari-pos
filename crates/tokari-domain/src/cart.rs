use crate::{DomainError, MAX_PRICE, MAX_QTY_UNITS, Money, Qty, line_subtotal};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellableUnit {
    pub unit_id: String,
    pub name: String,
    pub unit_name: String,
    pub factor_milli: i64,
    pub price: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartLine {
    pub unit: SellableUnit,
    pub qty: Qty,
}

#[derive(Debug, Clone, Default)]
pub struct Cart {
    lines: Vec<CartLine>,
    /// Unit ids and how many were added, in order, for undo.
    added: Vec<(String, u32)>,
}

impl Cart {
    /// A note put away earlier.
    pub fn from_lines(lines: Vec<CartLine>) -> Cart {
        Cart {
            lines,
            added: Vec::new(),
        }
    }

    /// Adds one of `unit` and returns the index of its line.
    pub fn add(&mut self, unit: SellableUnit) -> Result<usize, DomainError> {
        self.add_many(unit, 1)
    }

    /// Adds `units` of `unit` at once and returns the index of their line.
    pub fn add_many(&mut self, unit: SellableUnit, units: u32) -> Result<usize, DomainError> {
        if !(0..=MAX_PRICE).contains(&unit.price.0) {
            return Err(DomainError::PriceOutOfRange);
        }
        if !(1..=MAX_QTY_UNITS).contains(&units) {
            return Err(DomainError::QtyOutOfRange);
        }
        let more = Qty::units(units);
        let id = unit.unit_id.clone();
        let index = match self.position(&id) {
            Some(i) => {
                let qty = Qty(self.lines[i].qty.0 + more.0);
                if qty > Qty::units(MAX_QTY_UNITS) {
                    return Err(DomainError::QtyOutOfRange);
                }
                self.lines[i].qty = qty;
                i
            }
            None => {
                self.lines.push(CartLine { unit, qty: more });
                self.lines.len() - 1
            }
        };
        self.added.push((id, units));
        Ok(index)
    }

    pub fn undo_last_add(&mut self) {
        let Some((i, units)) = self
            .added
            .pop()
            .and_then(|(id, n)| self.position(&id).map(|i| (i, n)))
        else {
            return;
        };
        self.lines[i].qty.0 -= Qty::units(units).0;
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
        if !(1..=MAX_QTY_UNITS).contains(&units) {
            return Err(DomainError::QtyOutOfRange);
        }
        let line = self.lines.get_mut(index).ok_or(DomainError::NoSuchLine)?;
        line.qty = Qty::units(units);
        // Undo only reverses the latest action, and that is no longer an add.
        self.added.clear();
        Ok(())
    }

    /// Replaces what a line sells, keeping its quantity.
    pub fn set_unit(&mut self, index: usize, unit: SellableUnit) {
        if let Some(line) = self.lines.get_mut(index) {
            line.unit = unit;
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.added.clear();
    }

    pub fn lines(&self) -> &[CartLine] {
        &self.lines
    }

    pub fn total(&self) -> Result<Money, DomainError> {
        self.lines.iter().try_fold(Money(0), |sum, line| {
            let sub = line_subtotal(line.unit.price, line.qty)?;
            sum.0
                .checked_add(sub.0)
                .map(Money)
                .ok_or(DomainError::Overflow)
        })
    }

    pub fn qty_units(&self) -> i64 {
        self.lines.iter().map(|l| l.qty.0).sum::<i64>() / 1000
    }

    fn position(&self, unit_id: &str) -> Option<usize> {
        self.lines.iter().position(|l| l.unit.unit_id == unit_id)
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
}
