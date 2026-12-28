//! Discounts, tax, and rounding. [`price`] is the only place a note is added up.

use crate::{CartLine, DomainError, Money, Qty, line_subtotal};

/// Taken off an amount.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Discount {
    #[default]
    None,
    /// In hundredths of a percent.
    Percent(u32),
    Amount(Money),
}

impl Discount {
    /// `10%`, `2,5%`, or rupiah such as `5.000`. Empty is no discount.
    pub fn parse(text: &str) -> Option<Discount> {
        let text = text.trim();
        if text.is_empty() {
            return Some(Discount::None);
        }
        let Some(percent) = text.strip_suffix('%') else {
            return Some(match crate::parse_amount(text)? {
                0 => Discount::None,
                n => Discount::Amount(Money(n)),
            });
        };
        let hundredths = parse_decimal(percent, 2).filter(|n| *n <= 10_000)?;
        Some(match hundredths {
            0 => Discount::None,
            n => Discount::Percent(n as u32),
        })
    }

    /// What comes off `amount`. A percentage is rounded to whole rupiah, half
    /// up; nothing takes off more than there is.
    pub fn of(self, amount: Money) -> Money {
        let off = match self {
            Discount::None => 0,
            Discount::Percent(p) => {
                ((i128::from(amount.0) * i128::from(p) + 5_000) / 10_000) as i64
            }
            Discount::Amount(m) => m.0,
        };
        Money(off.clamp(0, amount.0.max(0)))
    }

    /// `10%`, or empty for an amount, which speaks for itself.
    pub fn label(self) -> String {
        match self {
            Discount::Percent(p) => format!("{}%", format_decimal(p.into(), 2)),
            _ => String::new(),
        }
    }

    /// As typed: `10%` or `5000`.
    pub fn text(self) -> String {
        match self {
            Discount::None => String::new(),
            Discount::Percent(_) => self.label(),
            Discount::Amount(m) => m.0.to_string(),
        }
    }
}

/// Digits with at most `places` after a comma, in units of the last place.
/// `1,5` with 3 places is 1500.
pub fn parse_decimal(text: &str, places: u32) -> Option<i64> {
    let text = text.trim();
    let (whole, part) = text.split_once([',', '.']).unwrap_or((text, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let nothing = whole.is_empty() && part.is_empty();
    if nothing || !digits(whole) || !digits(part) || part.len() > places as usize {
        return None;
    }
    let scale = 10i64.pow(places);
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let width = places as usize;
    let part: i64 = match width {
        0 => 0,
        _ => format!("{part:0<width$}").parse().ok()?,
    };
    whole.checked_mul(scale)?.checked_add(part)
}

/// The reverse of [`parse_decimal`], without zeros at the end.
pub fn format_decimal(value: i64, places: u32) -> String {
    let scale = 10i64.pow(places);
    let sign = if value < 0 { "-" } else { "" };
    let (whole, part) = (value.abs() / scale, value.abs() % scale);
    let width = places as usize;
    let part = format!("{part:0width$}");
    match part.trim_end_matches('0') {
        "" => format!("{sign}{whole}"),
        part => format!("{sign}{whole},{part}"),
    }
}

/// `3`, or `1,25` for goods sold by weight.
pub fn format_qty(qty: Qty) -> String {
    format_decimal(qty.0, 3)
}

/// Why a line has the price it has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PriceReason {
    #[default]
    Normal,
    /// Enough of it was bought.
    Tier,
    Member,
    Wholesale,
    /// Agreed with this customer.
    Customer,
    /// Typed by the cashier.
    Open,
}

impl PriceReason {
    const ALL: [PriceReason; 6] = [
        PriceReason::Normal,
        PriceReason::Tier,
        PriceReason::Member,
        PriceReason::Wholesale,
        PriceReason::Customer,
        PriceReason::Open,
    ];

    pub fn code(self) -> &'static str {
        match self {
            PriceReason::Normal => "normal",
            PriceReason::Tier => "tier",
            PriceReason::Member => "member",
            PriceReason::Wholesale => "wholesale",
            PriceReason::Customer => "customer",
            PriceReason::Open => "open",
        }
    }

    pub fn from_code(code: &str) -> Option<PriceReason> {
        PriceReason::ALL.into_iter().find(|r| r.code() == code)
    }

    pub fn label(self) -> &'static str {
        match self {
            PriceReason::Normal | PriceReason::Open => "",
            PriceReason::Tier => "harga jumlah",
            PriceReason::Member => "harga member",
            PriceReason::Wholesale => "harga grosir",
            PriceReason::Customer => "harga khusus",
        }
    }
}

/// Another price for a unit, for those it applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    /// From this many on.
    pub min_qty: Qty,
    pub price: Money,
    pub reason: PriceReason,
}

/// The lowest of the normal price and the offers `qty` is enough for.
pub fn best_price(normal: Money, qty: Qty, offers: &[Offer]) -> (Money, PriceReason) {
    offers
        .iter()
        .filter(|o| qty >= o.min_qty)
        .map(|o| (o.price, o.reason))
        .fold((normal, PriceReason::Normal), |best, offer| {
            if offer.0 < best.0 { offer } else { best }
        })
}

/// VAT as set by law: a rate over a part of the price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxRule {
    /// In hundredths of a percent.
    pub rate: u32,
    /// The part of the price that is taxed, such as 11/12.
    pub base_num: u32,
    pub base_den: u32,
    /// Prices already hold the tax.
    pub inclusive: bool,
}

impl TaxRule {
    fn parts(&self) -> (i128, i128) {
        (
            i128::from(self.rate) * i128::from(self.base_num),
            10_000 * i128::from(self.base_den.max(1)),
        )
    }

    /// The tax on goods that come to `amount`, in whole rupiah, half up.
    pub fn tax(&self, amount: Money) -> Money {
        let (num, den) = self.parts();
        let den = if self.inclusive { den + num } else { den };
        Money(((i128::from(amount.0) * num * 2 + den) / (den * 2)) as i64)
    }

    /// The taxed part of `net`, in hundredths of a rupiah.
    pub fn base(&self, net: Money) -> i64 {
        let den = i128::from(self.base_den.max(1));
        let e2 = i128::from(net.0) * 100 * i128::from(self.base_num);
        ((e2 * 2 + den) / (den * 2)) as i64
    }

    /// Whether only a part of the price is taxed.
    pub fn is_partial(&self) -> bool {
        self.base_num != self.base_den
    }
}

/// Divides `whole` by weight. The parts add up to it exactly, and none exceeds
/// its weight unless `whole` exceeds them all.
pub fn allot(whole: Money, weights: &[i64]) -> Vec<Money> {
    let all: i128 = weights.iter().map(|w| i128::from(*w)).sum();
    if all <= 0 {
        return vec![Money(0); weights.len()];
    }
    let upto = |sum: i128| i128::from(whole.0) * sum / all;
    let mut sum = 0i128;
    weights
        .iter()
        .map(|w| {
            let before = upto(sum);
            sum += i128::from(*w);
            Money((upto(sum) - before) as i64)
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PricedLine {
    /// Price times quantity.
    pub gross: Money,
    pub discount: Money,
    /// This line's part of the discount on the note.
    pub note_discount: Money,
    /// Held in `total` either way.
    pub tax: Money,
    /// What the customer pays for the line.
    pub total: Money,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Priced {
    pub lines: Vec<PricedLine>,
    /// After the discounts on lines.
    pub goods: Money,
    pub note_discount: Money,
    pub tax: Money,
    /// The sum of the lines, before rounding for cash.
    pub total: Money,
}

/// Prices a note: line discounts, then the note's, then tax.
pub fn price(
    lines: &[CartLine],
    note: Discount,
    tax: Option<&TaxRule>,
) -> Result<Priced, DomainError> {
    let add = |sum: Money, n: Money| {
        sum.0
            .checked_add(n.0)
            .map(Money)
            .ok_or(DomainError::Overflow)
    };
    let mut out = Vec::with_capacity(lines.len());
    let mut goods = Money(0);
    for line in lines {
        let gross = line_subtotal(line.unit.price, line.qty)?;
        let discount = line.discount.of(gross);
        goods = add(goods, Money(gross.0 - discount.0))?;
        out.push(PricedLine {
            gross,
            discount,
            total: Money(gross.0 - discount.0),
            ..PricedLine::default()
        });
    }
    let note_discount = note.of(goods);
    let weights: Vec<i64> = out.iter().map(|l| l.total.0).collect();
    for (line, part) in out.iter_mut().zip(allot(note_discount, &weights)) {
        line.note_discount = part;
        line.total.0 -= part.0;
    }
    let mut priced = Priced {
        goods,
        note_discount,
        total: Money(goods.0 - note_discount.0),
        tax: Money(0),
        lines: out,
    };
    if let Some(rule) = tax {
        let weights: Vec<i64> = lines
            .iter()
            .zip(&priced.lines)
            .map(|(line, p)| if line.unit.tax_free { 0 } else { p.total.0 })
            .collect();
        priced.tax = rule.tax(Money(weights.iter().sum()));
        for (line, part) in priced.lines.iter_mut().zip(allot(priced.tax, &weights)) {
            line.tax = part;
            if !rule.inclusive {
                line.total = add(line.total, part)?;
            }
        }
        if !rule.inclusive {
            priced.total = add(priced.total, priced.tax)?;
        }
    }
    Ok(priced)
}

impl Priced {
    fn discounted(&self) -> impl Iterator<Item = (i128, i128)> {
        self.lines
            .iter()
            .filter(|l| l.gross.0 > 0)
            .map(|l| (l.discount.0 + l.note_discount.0, l.gross.0))
            .map(|(off, gross)| (off.into(), gross.into()))
    }

    /// The highest share taken off any line, in hundredths of a percent.
    pub fn highest_discount(&self) -> u32 {
        self.discounted()
            .map(|(off, gross)| ((off * 10_000 + gross - 1) / gross) as u32)
            .max()
            .unwrap_or(0)
    }

    /// Whether more than `limit` came off a line. Two rupiah may be owed to
    /// rounding: one for the line's discount, one for its part of the note's.
    pub fn discount_over(&self, limit: u32) -> bool {
        self.discounted()
            .any(|(off, gross)| (off - 2) * 10_000 > i128::from(limit) * gross)
    }
}

/// What to add to `due` to reach the nearest multiple of `unit`; exactly in
/// between goes down. 0 or 1 is no rounding.
pub fn rounding(due: Money, unit: i64) -> Money {
    if unit <= 1 || due.0 <= 0 {
        return Money(0);
    }
    let over = due.0 % unit;
    Money(if over * 2 > unit { unit - over } else { -over })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SellableUnit, share};

    /// A small generator, so that a failure can be repeated.
    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: u64) -> i64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n) as i64
        }
    }

    fn line(price: i64, qty_milli: i64) -> CartLine {
        CartLine {
            unit: SellableUnit {
                price: Money(price),
                ..Default::default()
            },
            qty: Qty(qty_milli),
            ..Default::default()
        }
    }

    const NOW: TaxRule = TaxRule {
        rate: 1200,
        base_num: 11,
        base_den: 12,
        inclusive: true,
    };

    #[test]
    fn the_example_of_the_brief_comes_out_the_same() {
        let note = price(&[line(11_100, 1000)], Discount::None, Some(&NOW)).unwrap();
        assert_eq!((note.total, note.tax), (Money(11_100), Money(1_100)));
        let net = Money(note.total.0 - note.tax.0);
        assert_eq!((net, NOW.base(net)), (Money(10_000), 916_667));

        let on_top = TaxRule {
            inclusive: false,
            ..NOW
        };
        let note = price(&[line(10_000, 1000)], Discount::None, Some(&on_top)).unwrap();
        assert_eq!((note.total, note.tax), (Money(11_100), Money(1_100)));
    }

    #[test]
    fn discounts_come_off_the_line_then_the_note_then_tax_is_added() {
        let mut lines = [line(10_000, 2000), line(5_000, 1000)];
        lines[0].discount = Discount::Percent(1000);
        let on_top = TaxRule {
            inclusive: false,
            ..NOW
        };
        let note = price(&lines, Discount::Amount(Money(2_300)), Some(&on_top)).unwrap();
        // 18.000 + 5.000 = 23.000, less 2.300 is 20.700, and 11% of it 2.277.
        assert_eq!(note.goods, Money(23_000));
        assert_eq!(note.lines[0].note_discount, Money(1_800));
        assert_eq!(note.lines[1].note_discount, Money(500));
        assert_eq!((note.tax, note.total), (Money(2_277), Money(22_977)));
    }

    #[test]
    fn goods_free_of_tax_carry_none() {
        let mut lines = [line(11_100, 1000), line(7_000, 1000)];
        lines[1].unit.tax_free = true;
        let note = price(&lines, Discount::None, Some(&NOW)).unwrap();
        assert_eq!(note.lines[0].tax, Money(1_100));
        assert_eq!(note.lines[1].tax, Money(0));
    }

    /// Lines always add up to the note, no line is below zero, and returning a
    /// note bit by bit gives back what was paid for it.
    #[test]
    fn lines_add_up_on_random_notes() {
        let mut rng = Rng(20_261_229);
        for round in 0..20_000 {
            let count = rng.below(12) + 1;
            let mut lines = Vec::new();
            for _ in 0..count {
                let qty = match rng.below(3) {
                    0 => rng.below(5_000) + 1,
                    _ => (rng.below(20) + 1) * 1000,
                };
                let mut one = line(rng.below(200_000), qty);
                one.unit.tax_free = rng.below(4) == 0;
                one.discount = some_discount(&mut rng, 100_000);
                lines.push(one);
            }
            let note = some_discount(&mut rng, 500_000);
            let rule = TaxRule {
                inclusive: rng.below(2) == 0,
                ..NOW
            };
            let tax = (rng.below(3) > 0).then_some(&rule);
            let priced = price(&lines, note, tax).unwrap();
            let sum = |f: fn(&PricedLine) -> i64| priced.lines.iter().map(f).sum::<i64>();
            assert_eq!(sum(|l| l.total.0), priced.total.0, "round {round}");
            assert_eq!(sum(|l| l.note_discount.0), priced.note_discount.0);
            assert_eq!(sum(|l| l.tax.0), priced.tax.0);
            for (l, sold) in priced.lines.iter().zip(&lines) {
                assert!(l.total.0 >= 0 && l.tax.0 >= 0 && l.note_discount.0 >= 0);
                assert!(l.discount.0 + l.note_discount.0 <= l.gross.0);
                let first = Qty(rng.below(sold.qty.0 as u64 + 1));
                let rest = Qty(sold.qty.0 - first.0);
                let back = share(l.total, Qty(0), first, sold.qty).0
                    + share(l.total, first, rest, sold.qty).0;
                assert_eq!(back, l.total.0);
            }
        }
    }

    fn some_discount(rng: &mut Rng, most: u64) -> Discount {
        match rng.below(3) {
            0 => Discount::None,
            1 => Discount::Percent(rng.below(10_001) as u32),
            _ => Discount::Amount(Money(rng.below(most))),
        }
    }

    #[test]
    fn a_discount_is_typed_as_percent_or_rupiah() {
        assert_eq!(Discount::parse("10%"), Some(Discount::Percent(1000)));
        assert_eq!(Discount::parse(" 2,5 %"), Some(Discount::Percent(250)));
        assert_eq!(
            Discount::parse("5.000"),
            Some(Discount::Amount(Money(5_000)))
        );
        assert_eq!(Discount::parse(""), Some(Discount::None));
        assert_eq!(Discount::parse("0%"), Some(Discount::None));
        for bad in ["101%", "%", "-5", "2,555%", "abc", "10 ribu"] {
            assert_eq!(Discount::parse(bad), None, "{bad}");
        }
        assert_eq!(Discount::Percent(250).label(), "2,5%");
        assert_eq!(Discount::Percent(1000).text(), "10%");
        assert_eq!(
            Discount::Amount(Money(9_000)).of(Money(5_000)),
            Money(5_000)
        );
    }

    #[test]
    fn quantities_have_up_to_three_decimals() {
        assert_eq!(parse_decimal("1,5", 3), Some(1_500));
        assert_eq!(parse_decimal("0.75", 3), Some(750));
        assert_eq!(parse_decimal(",25", 3), Some(250));
        assert_eq!(parse_decimal("12", 3), Some(12_000));
        assert_eq!(parse_decimal("1,2345", 3), None);
        assert_eq!(parse_decimal(",", 3), None);
        assert_eq!(parse_decimal("99999999999999999999", 3), None);
        assert_eq!(format_qty(Qty(1_250)), "1,25");
        assert_eq!(format_qty(Qty(3_000)), "3");
        assert_eq!(format_qty(Qty(-500)), "-0,5");
    }

    #[test]
    fn the_lowest_price_that_applies_wins() {
        let offer = |min, price, reason| Offer {
            min_qty: Qty::units(min),
            price: Money(price),
            reason,
        };
        let offers = [
            offer(12, 9_000, PriceReason::Tier),
            offer(0, 9_500, PriceReason::Member),
            offer(48, 8_000, PriceReason::Tier),
        ];
        let at = |n| best_price(Money(10_000), Qty::units(n), &offers);
        assert_eq!(at(1), (Money(9_500), PriceReason::Member));
        assert_eq!(at(12), (Money(9_000), PriceReason::Tier));
        assert_eq!(at(48), (Money(8_000), PriceReason::Tier));
        // An offer above the normal price is no offer.
        assert_eq!(
            best_price(Money(5_000), Qty::units(12), &offers),
            (Money(5_000), PriceReason::Normal)
        );
    }

    #[test]
    fn cash_is_rounded_to_the_nearest_and_half_goes_down() {
        for (due, want) in [(10_049, -49), (10_050, -50), (10_051, 49), (10_100, 0)] {
            assert_eq!(rounding(Money(due), 100), Money(want), "{due}");
        }
        assert_eq!(rounding(Money(10_049), 0), Money(0));
    }

    #[test]
    fn the_highest_discount_counts_line_and_note_together() {
        let mut lines = [line(10_000, 1000), line(10_000, 1000)];
        lines[0].discount = Discount::Percent(500);
        let note = price(&lines, Discount::Percent(500), None).unwrap();
        assert_eq!(note.highest_discount(), 975);
        let odd = price(&[line(333, 1000)], Discount::Percent(500), None).unwrap();
        assert!(!odd.discount_over(500));
        assert!(note.discount_over(900) && !note.discount_over(975));
    }
}
