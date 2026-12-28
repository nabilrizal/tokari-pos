/// Price limit per unit, in rupiah.
pub const MAX_PRICE: i64 = 1_000_000_000;
/// Cash above the total beyond this is treated as a mistake, such as a barcode
/// scanned into the payment field.
pub const MAX_OVERPAY: i64 = 10_000_000;
pub const MAX_QTY_UNITS: u32 = 9_999;

/// Rupiah, whole units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Money(pub i64);

/// Quantity in thousandths of a unit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Qty(pub i64);

impl Qty {
    pub fn units(n: u32) -> Qty {
        Qty(i64::from(n) * 1000)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainError {
    Overflow,
    PriceOutOfRange,
    QtyOutOfRange,
    /// Goods sold by the piece do not come in parts.
    QtyNotWhole,
    NoSuchLine,
    NotEnoughCash,
    TooMuchCash,
    /// More than is due, by something that gives no change.
    TooMuchPaid,
}

pub fn line_subtotal(price: Money, qty: Qty) -> Result<Money, DomainError> {
    let raw = i128::from(price.0) * i128::from(qty.0) / 1000;
    i64::try_from(raw)
        .map(Money)
        .map_err(|_| DomainError::Overflow)
}

/// Returns the change.
pub fn check_cash(total: Money, tendered: Money) -> Result<Money, DomainError> {
    if tendered < total {
        return Err(DomainError::NotEnoughCash);
    }
    let change = tendered
        .0
        .checked_sub(total.0)
        .ok_or(DomainError::Overflow)?;
    if change > MAX_OVERPAY {
        return Err(DomainError::TooMuchCash);
    }
    Ok(Money(change))
}

pub fn format_rupiah(m: Money) -> String {
    let digits = m.0.unsigned_abs().to_string();
    let mut out = String::from(if m.0 < 0 { "-" } else { "" });
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Rupiah typed by a person: digits, optionally grouped with dots.
pub fn parse_amount(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut groups = text.split('.');
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    let grouped_right =
        rest.is_empty() || first.len() <= 3 && rest.iter().all(|g| g.len() == 3 && digits(g));
    if !digits(first) || !grouped_right {
        return None;
    }
    text.replace('.', "").parse().ok()
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn subtotal_multiplies_price_by_quantity() {
        assert_eq!(line_subtotal(Money(3500), Qty::units(5)), Ok(Money(17_500)));
    }

    #[test]
    fn subtotal_overflow_is_an_error() {
        assert_eq!(
            line_subtotal(Money(i64::MAX), Qty::units(2)),
            Err(DomainError::Overflow)
        );
    }

    #[test]
    fn cash_returns_change() {
        assert_eq!(check_cash(Money(25_500), Money(30_000)), Ok(Money(4_500)));
    }

    #[test]
    fn cash_below_total_is_rejected() {
        assert_eq!(
            check_cash(Money(25_500), Money(25_000)),
            Err(DomainError::NotEnoughCash)
        );
    }

    #[test]
    fn cash_far_above_total_is_rejected() {
        for tendered in [10_025_501, 89_912_345, 89_686_386_219] {
            assert_eq!(
                check_cash(Money(25_500), Money(tendered)),
                Err(DomainError::TooMuchCash)
            );
        }
    }

    #[test]
    fn rupiah_uses_dot_separators() {
        assert_eq!(format_rupiah(Money(0)), "0");
        assert_eq!(format_rupiah(Money(500)), "500");
        assert_eq!(format_rupiah(Money(25_500)), "25.500");
        assert_eq!(format_rupiah(Money(1_234_567)), "1.234.567");
        assert_eq!(format_rupiah(Money(-4_500)), "-4.500");
    }
}
