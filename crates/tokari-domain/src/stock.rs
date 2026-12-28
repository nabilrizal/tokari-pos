use crate::{DomainError, Money, Qty, format_qty};

/// Cost of one base unit, in ten-thousandths of a rupiah.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnitCost(pub i64);

impl UnitCost {
    /// `price` paid for a unit holding `size` base units.
    pub fn per_base(price: Money, size: u32) -> Result<UnitCost, DomainError> {
        let e4 = i128::from(price.0) * 10_000;
        let size = i128::from(size.max(1));
        to_i64((e4 + size / 2) / size).map(UnitCost)
    }

    /// `total` spread over `base` units.
    pub fn of(total: Money, base: Qty) -> Result<UnitCost, DomainError> {
        let e7 = i128::from(total.0) * 10_000_000;
        let base = i128::from(base.0.max(1));
        to_i64((e7 + base / 2) / base).map(UnitCost)
    }

    /// Rounded to whole rupiah, for showing.
    pub fn rupiah(self) -> Money {
        Money((self.0 + 5_000).div_euclid(10_000))
    }
}

fn to_i64(n: i128) -> Result<i64, DomainError> {
    i64::try_from(n).map_err(|_| DomainError::Overflow)
}

/// The average after `received` arrives at `cost`. Nothing on hand, or less,
/// carries no value to average with, so the new cost stands alone.
pub fn moving_average(
    on_hand: Qty,
    average: Option<UnitCost>,
    received: Qty,
    cost: UnitCost,
) -> Result<UnitCost, DomainError> {
    let Some(average) = average.filter(|_| on_hand.0 > 0) else {
        return Ok(cost);
    };
    let units = i128::from(on_hand.0) + i128::from(received.0);
    let value =
        i128::from(on_hand.0) * i128::from(average.0) + i128::from(received.0) * i128::from(cost.0);
    to_i64((value + units / 2) / units).map(UnitCost)
}

/// Cost of `base` units in whole rupiah.
pub fn line_cost(cost: UnitCost, base: Qty) -> Result<Money, DomainError> {
    let e7 = i128::from(cost.0) * i128::from(base.0);
    to_i64((e7 + 5_000_000).div_euclid(10_000_000)).map(Money)
}

/// The part of `whole` that belongs to the `qty` units after the first `before`
/// of `all`. Taking every unit in any number of steps adds up to `whole`.
pub fn share(whole: Money, before: Qty, qty: Qty, all: Qty) -> Money {
    let upto = |n: i64| i128::from(whole.0) * i128::from(n) / i128::from(all.0.max(1));
    // Between zero and `whole`, so it fits.
    Money((upto(before.0 + qty.0) - upto(before.0)) as i64)
}

/// `qty` of a unit holding `factor_milli` thousandths of the base unit.
pub fn base_qty(qty: Qty, factor_milli: i64) -> Result<Qty, DomainError> {
    to_i64(i128::from(qty.0) * i128::from(factor_milli) / 1000).map(Qty)
}

/// `2 dus 39 pcs`, where `base` is the name of the smallest unit. Less than
/// nothing is shown in base units only, since minus one box and five pieces is
/// hard to read.
pub fn format_stock(stock: Qty, base: &str, pack: Option<(&str, u32)>) -> String {
    match pack {
        Some((name, size)) if size > 0 && stock.0 >= i64::from(size) * 1000 => {
            let size = i64::from(size) * 1000;
            let (packs, rest) = (stock.0 / size, stock.0 % size);
            match rest {
                0 => format!("{packs} {name}"),
                _ => format!("{packs} {name} {} {base}", format_qty(Qty(rest))),
            }
        }
        _ => format!("{} {base}", format_qty(stock)),
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn cost_of_a_box_is_spread_over_its_pieces() {
        assert_eq!(
            UnitCost::per_base(Money(110_000), 40),
            Ok(UnitCost(27_500_000))
        );
        assert_eq!(
            UnitCost::per_base(Money(10_000), 3),
            Ok(UnitCost(33_333_333))
        );
        assert_eq!(UnitCost(27_500_000).rupiah(), Money(2_750));
    }

    #[test]
    fn average_weighs_what_was_there() {
        // 10 at 2.000 and 30 at 3.000
        assert_eq!(
            moving_average(
                Qty::units(10),
                Some(UnitCost(20_000_000)),
                Qty::units(30),
                UnitCost(30_000_000)
            ),
            Ok(UnitCost(27_500_000))
        );
    }

    #[test]
    fn nothing_on_hand_takes_the_new_cost() {
        for on_hand in [Qty(0), Qty(-5_000)] {
            assert_eq!(
                moving_average(on_hand, Some(UnitCost(1)), Qty::units(3), UnitCost(7)),
                Ok(UnitCost(7))
            );
        }
        assert_eq!(
            moving_average(Qty::units(9), None, Qty::units(3), UnitCost(7)),
            Ok(UnitCost(7))
        );
    }

    #[test]
    fn line_cost_rounds_to_rupiah_and_reports_overflow() {
        assert_eq!(
            line_cost(UnitCost(33_333_333), Qty::units(3)),
            Ok(Money(10_000))
        );
        assert_eq!(
            line_cost(UnitCost(i64::MAX), Qty(i64::MAX)),
            Err(DomainError::Overflow)
        );
    }

    #[test]
    fn stock_reads_as_boxes_and_pieces() {
        let dus = Some(("dus", 40));
        assert_eq!(format_stock(Qty::units(120), "pcs", dus), "3 dus");
        assert_eq!(format_stock(Qty::units(119), "pcs", dus), "2 dus 39 pcs");
        assert_eq!(format_stock(Qty::units(39), "pcs", dus), "39 pcs");
        assert_eq!(format_stock(Qty(-45_000), "pcs", dus), "-45 pcs");
        assert_eq!(format_stock(Qty(0), "pcs", None), "0 pcs");
    }

    #[test]
    fn shares_add_up_to_the_whole() {
        let all = Qty::units(3);
        let parts: Vec<i64> = (0..3)
            .map(|i| share(Money(10_000), Qty::units(i), Qty::units(1), all).0)
            .collect();
        assert_eq!(parts, [3333, 3333, 3334]);
        assert_eq!(share(Money(10_000), Qty(0), all, all), Money(10_000));
    }

    #[test]
    fn a_box_counts_as_its_pieces() {
        assert_eq!(base_qty(Qty::units(2), 40_000), Ok(Qty::units(80)));
    }
}
