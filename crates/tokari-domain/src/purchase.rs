//! What goods cost once discounts, freight, tax, and free pieces are counted.

use crate::{
    Discount, DomainError, Money, Qty, UnitCost, allot, base_qty, line_cost, line_subtotal,
};

/// Discounts taken one after another, such as `10%+5%`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discounts(pub Vec<Discount>);

const MOST_STEPS: usize = 5;

impl Discounts {
    /// Empty is no discount. `None` if any step cannot be read.
    pub fn parse(text: &str) -> Option<Discounts> {
        if text.trim().is_empty() {
            return Some(Discounts::default());
        }
        let steps: Vec<Discount> = text
            .split('+')
            .map(|step| Discount::parse(step).filter(|_| !step.trim().is_empty()))
            .collect::<Option<_>>()?;
        (steps.len() <= MOST_STEPS).then_some(Discounts(steps))
    }

    pub fn of(&self, amount: Money) -> Money {
        let left = self
            .0
            .iter()
            .fold(amount.0, |left, step| left - step.of(Money(left)).0);
        Money(amount.0 - left)
    }

    /// As typed: `10%+5%`.
    pub fn text(&self) -> String {
        let steps: Vec<String> = self.0.iter().map(|d| d.text()).collect();
        steps.join("+")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuyLine {
    /// For one of the unit bought.
    pub price: Money,
    pub qty: Qty,
    /// Free pieces of the same unit.
    pub bonus: Qty,
    pub factor_milli: i64,
    pub discounts: Discounts,
}

impl BuyLine {
    /// Everything that arrives, in base units.
    pub fn base(&self) -> Result<Qty, DomainError> {
        let all = self.qty.0.checked_add(self.bonus.0);
        base_qty(Qty(all.ok_or(DomainError::Overflow)?), self.factor_milli)
    }
}

/// What applies to the whole invoice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuyTerms {
    pub discounts: Discounts,
    pub freight: Money,
    /// Percent of the goods after discounts, or an amount.
    pub tax: Discount,
    /// The shop gets the tax back, so it is not a cost.
    pub tax_credited: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LandedLine {
    /// After its own discounts and its part of the invoice's.
    pub net: Money,
    /// `net` with freight, and tax if that is a cost.
    pub cost: Money,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Landed {
    pub lines: Vec<LandedLine>,
    pub goods: Money,
    pub tax: Money,
    /// What the supplier is owed.
    pub total: Money,
}

pub fn land(lines: &[BuyLine], terms: &BuyTerms) -> Result<Landed, DomainError> {
    let mut own = Vec::new();
    let mut pieces = Vec::new();
    for line in lines {
        let gross = line_subtotal(line.price, line.qty)?;
        own.push(gross.0 - line.discounts.of(gross).0);
        pieces.push(line.base()?.0);
    }
    let sum = |values: &[i64]| {
        values
            .iter()
            .try_fold(0i64, |a, b| a.checked_add(*b))
            .ok_or(DomainError::Overflow)
    };
    let before = sum(&own)?;
    let off = allot(terms.discounts.of(Money(before)), &own);
    let net: Vec<i64> = own.iter().zip(&off).map(|(a, b)| a - b.0).collect();
    let goods = sum(&net)?;
    let tax = match terms.tax {
        // A typed amount stands, whatever the goods came to.
        Discount::Amount(m) => m,
        percent => percent.of(Money(goods)),
    };
    // Free goods carry freight by number instead.
    let weights = if goods > 0 { &net } else { &pieces };
    let freight = allot(terms.freight, weights);
    let taxes = allot(tax, weights);
    let lines = net
        .iter()
        .zip(freight.iter().zip(&taxes))
        .map(|(net, (freight, tax))| {
            let tax = if terms.tax_credited { 0 } else { tax.0 };
            LandedLine {
                net: Money(*net),
                cost: Money(net + freight.0 + tax),
            }
        })
        .collect();
    Ok(Landed {
        lines,
        goods: Money(goods),
        tax,
        total: Money(sum(&[goods, tax.0, terms.freight.0])?),
    })
}

/// The average cost after a change, and what went straight to profit because the
/// goods it concerns are gone. Negative is a loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    pub average: UnitCost,
    pub adjust: Money,
}

/// Goods that arrive while less than nothing is on hand were sold at the old
/// average; the difference is a loss or a gain now.
pub fn oversold(
    on_hand: Qty,
    average: Option<UnitCost>,
    received: Qty,
    cost: UnitCost,
) -> Result<Money, DomainError> {
    let Some(old) = average.filter(|_| on_hand.0 < 0) else {
        return Ok(Money(0));
    };
    let covered = Qty(on_hand
        .0
        .checked_neg()
        .ok_or(DomainError::Overflow)?
        .min(received.0));
    Ok(Money(
        line_cost(old, covered)?.0 - line_cost(cost, covered)?.0,
    ))
}

/// `bought` pieces turn out to have cost `more` than was recorded.
pub fn corrected(
    on_hand: Qty,
    average: UnitCost,
    bought: Qty,
    more: Money,
) -> Result<Effect, DomainError> {
    let kept = on_hand.0.clamp(0, bought.0.max(0));
    let to_stock = i128::from(more.0) * i128::from(kept) / i128::from(bought.0.max(1));
    let to_stock = Money(i64::try_from(to_stock).map_err(|_| DomainError::Overflow)?);
    let worth = line_cost(average, Qty(on_hand.0.max(0)))?.0 + to_stock.0;
    let new = match on_hand.0 {
        1.. if worth >= 0 => UnitCost::of(Money(worth), on_hand)?,
        _ => average,
    };
    let taken = match new == average {
        true => 0,
        false => to_stock.0,
    };
    Ok(Effect {
        average: new,
        adjust: Money(taken - more.0),
    })
}

/// `qty` pieces go back to the supplier for what they had `cost`.
pub fn sent_back(
    on_hand: Qty,
    average: UnitCost,
    qty: Qty,
    cost: Money,
) -> Result<Effect, DomainError> {
    let left = Qty(on_hand.0 - qty.0);
    let worth = line_cost(average, on_hand)?.0 - cost.0;
    if left.0 > 0 && worth >= 0 {
        return Ok(Effect {
            average: UnitCost::of(Money(worth), left)?,
            adjust: Money(0),
        });
    }
    Ok(Effect {
        average,
        adjust: Money(cost.0 - line_cost(average, qty)?.0),
    })
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn line(price: i64, qty: u32, bonus: u32, off: &str) -> BuyLine {
        BuyLine {
            price: Money(price),
            qty: Qty::units(qty),
            bonus: Qty::units(bonus),
            factor_milli: 1000,
            discounts: Discounts::parse(off).unwrap(),
        }
    }

    #[test]
    fn discounts_are_taken_one_after_another() {
        let d = Discounts::parse(" 10% + 5% ").unwrap();
        // 100.000 - 10.000 = 90.000, - 4.500
        assert_eq!(d.of(Money(100_000)), Money(14_500));
        assert_eq!(d.text(), "10%+5%");
        assert_eq!(
            Discounts::parse("10%+2.000").unwrap().of(Money(100_000)),
            Money(12_000)
        );
        assert_eq!(Discounts::parse("").unwrap().of(Money(9)), Money(0));
        for bad in ["10%+", "+", "x", "10%5%", "1%+1%+1%+1%+1%+1%"] {
            assert_eq!(Discounts::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn freight_and_free_pieces_go_into_the_cost() {
        // 100.000 and 300.000; freight 20.000 by value
        let lines = [line(10_000, 10, 2, ""), line(30_000, 10, 0, "")];
        let terms = BuyTerms {
            freight: Money(20_000),
            ..Default::default()
        };
        let landed = land(&lines, &terms).unwrap();
        assert_eq!(landed.total, Money(420_000));
        assert_eq!(landed.lines[0].cost, Money(105_000));
        assert_eq!(landed.lines[1].cost, Money(315_000));
        // 105.000 over twelve pieces
        assert_eq!(
            UnitCost::of(landed.lines[0].cost, lines[0].base().unwrap()),
            Ok(UnitCost(87_500_000))
        );
    }

    #[test]
    fn tax_is_a_cost_only_when_it_is_not_credited() {
        let lines = [line(100_000, 1, 0, "10%+5%")];
        let mut terms = BuyTerms {
            discounts: Discounts::parse("500").unwrap(),
            tax: Discount::Percent(1_100),
            ..Default::default()
        };
        // 85.500 - 500 = 85.000; tax 9.350
        let landed = land(&lines, &terms).unwrap();
        assert_eq!((landed.goods, landed.tax), (Money(85_000), Money(9_350)));
        assert_eq!(landed.lines[0].cost, Money(94_350));
        terms.tax_credited = true;
        let landed = land(&lines, &terms).unwrap();
        assert_eq!(landed.lines[0].cost, Money(85_000));
        assert_eq!(landed.total, Money(94_350));
    }

    #[test]
    fn parts_add_up_to_the_invoice() {
        let lines = [
            line(3_333, 7, 1, "3%"),
            line(777, 13, 0, ""),
            line(1, 1, 0, ""),
        ];
        let terms = BuyTerms {
            discounts: Discounts::parse("7%").unwrap(),
            freight: Money(10_001),
            tax: Discount::Percent(1_100),
            tax_credited: false,
        };
        let landed = land(&lines, &terms).unwrap();
        let costs: i64 = landed.lines.iter().map(|l| l.cost.0).sum();
        assert_eq!(costs, landed.total.0);
    }

    #[test]
    fn free_goods_still_carry_freight() {
        let lines = [line(0, 1, 0, ""), line(0, 3, 0, "")];
        let terms = BuyTerms {
            freight: Money(4_000),
            ..Default::default()
        };
        let landed = land(&lines, &terms).unwrap();
        assert_eq!(landed.lines[1].cost, Money(3_000));
        assert_eq!(landed.total, Money(4_000));
    }

    #[test]
    fn goods_sold_before_they_arrived_are_settled() {
        let (old, new) = (Some(UnitCost(20_000_000)), UnitCost(25_000_000));
        // five sold at 2.000 that cost 2.500
        assert_eq!(
            oversold(Qty(-5_000), old, Qty::units(10), new),
            Ok(Money(-2_500))
        );
        // only three of them arrived
        assert_eq!(
            oversold(Qty(-5_000), old, Qty::units(3), new),
            Ok(Money(-1_500))
        );
        assert_eq!(
            oversold(Qty::units(5), old, Qty::units(3), new),
            Ok(Money(0))
        );
        assert_eq!(
            oversold(Qty(-5_000), None, Qty::units(3), new),
            Ok(Money(0))
        );
    }

    #[test]
    fn a_wrong_price_is_split_between_shelf_and_sold() {
        // 100 bought at 2.000, really 2.500; 40 sold
        let e = corrected(
            Qty::units(60),
            UnitCost(20_000_000),
            Qty::units(100),
            Money(50_000),
        )
        .unwrap();
        assert_eq!(e.average, UnitCost(25_000_000));
        assert_eq!(e.adjust, Money(-20_000));
        // all sold
        let e = corrected(Qty(0), UnitCost(20_000_000), Qty::units(100), Money(50_000)).unwrap();
        assert_eq!(
            (e.average, e.adjust),
            (UnitCost(20_000_000), Money(-50_000))
        );
        // too high before
        let e = corrected(
            Qty::units(100),
            UnitCost(25_000_000),
            Qty::units(100),
            Money(-50_000),
        )
        .unwrap();
        assert_eq!((e.average, e.adjust), (UnitCost(20_000_000), Money(0)));
    }

    #[test]
    fn goods_sent_back_leave_the_rest_at_their_own_cost() {
        // 10 at 2.000 and 10 at 3.000 average 2.500; the dear ones go back
        let e = sent_back(
            Qty::units(20),
            UnitCost(25_000_000),
            Qty::units(10),
            Money(30_000),
        )
        .unwrap();
        assert_eq!((e.average, e.adjust), (UnitCost(20_000_000), Money(0)));
        let e = sent_back(
            Qty::units(10),
            UnitCost(25_000_000),
            Qty::units(10),
            Money(30_000),
        )
        .unwrap();
        assert_eq!((e.average, e.adjust), (UnitCost(25_000_000), Money(5_000)));
    }
}
