//! Raising and lowering prices.

use crate::{MAX_PRICE, Money};

/// Up when positive, down when negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    /// In hundredths of a percent.
    Percent(i64),
    /// In rupiah.
    Amount(i64),
}

/// The new price, rounded further in the direction of the change to a multiple
/// of `round_to` (0 for none). `None` when nothing sensible is left.
pub fn shifted(price: Money, shift: Shift, round_to: i64) -> Option<Money> {
    let (change, up) = match shift {
        Shift::Percent(n) => {
            let part = price.0.checked_mul(n)?;
            // To the nearest rupiah, the same way up and down.
            ((part.abs() + 5_000) / 10_000 * part.signum(), n > 0)
        }
        Shift::Amount(n) => (n, n > 0),
    };
    let exact = price.0.checked_add(change)?;
    let rounded = match round_to {
        ..=0 => exact,
        step if up => (exact + step - 1).div_euclid(step) * step,
        step => exact.div_euclid(step) * step,
    };
    // Something cheap would round down to nothing.
    let new = if rounded > 0 { rounded } else { exact };
    (1..=MAX_PRICE).contains(&new).then_some(Money(new))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(price: i64, shift: Shift, round_to: i64) -> Option<i64> {
        shifted(Money(price), shift, round_to).map(|m| m.0)
    }

    #[test]
    fn percentages_are_exact_and_rounded_with_the_change() {
        assert_eq!(after(3_500, Shift::Percent(500), 0), Some(3_675));
        assert_eq!(after(3_500, Shift::Percent(500), 100), Some(3_700));
        assert_eq!(after(3_500, Shift::Percent(500), 500), Some(4_000));
        assert_eq!(after(3_500, Shift::Percent(-1_000), 0), Some(3_150));
        assert_eq!(after(3_500, Shift::Percent(-1_000), 500), Some(3_000));
        // 7,5% of 333 is 24,975.
        assert_eq!(after(333, Shift::Percent(750), 0), Some(358));
        assert_eq!(after(333, Shift::Percent(-750), 0), Some(308));
    }

    #[test]
    fn a_price_already_round_stays() {
        assert_eq!(after(10_000, Shift::Percent(1_000), 500), Some(11_000));
        assert_eq!(after(4_000, Shift::Amount(500), 500), Some(4_500));
        assert_eq!(after(4_000, Shift::Amount(-500), 500), Some(3_500));
    }

    #[test]
    fn a_price_is_never_rounded_away_or_out_of_range() {
        assert_eq!(after(400, Shift::Percent(-1_000), 500), Some(360));
        assert_eq!(after(500, Shift::Amount(-500), 0), None);
        assert_eq!(after(500, Shift::Amount(-600), 500), None);
        assert_eq!(after(MAX_PRICE, Shift::Amount(1), 0), None);
        assert_eq!(after(i64::MAX, Shift::Percent(100), 0), None);
        // Goods without a price of their own do not get one.
        assert_eq!(after(0, Shift::Percent(1_000), 500), None);
    }
}
