/// Trims input and stores a valid UPC-A as its 13-digit form, so that scanners
/// sending 12 or 13 digits find the same product.
pub fn normalize_barcode(input: &str) -> Option<String> {
    let code = input.trim();
    if code.is_empty() {
        None
    } else if is_upc_a(code) {
        Some(format!("0{code}"))
    } else {
        Some(code.to_string())
    }
}

/// Whether text typed where money belongs is more likely a scanned code: it
/// starts with a zero, or is a long number with a valid GTIN check digit.
pub fn looks_like_barcode(input: &str) -> bool {
    let code = input.trim();
    let digits = !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit());
    digits && (code.len() > 1 && code.starts_with('0') || code.len() >= 8 && check_digit_ok(code))
}

fn is_upc_a(code: &str) -> bool {
    code.len() == 12 && code.bytes().all(|b| b.is_ascii_digit()) && check_digit_ok(code)
}

/// `code` must be ASCII digits.
fn check_digit_ok(code: &str) -> bool {
    let sum: u32 = code
        .bytes()
        .rev()
        .skip(1)
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10 == u32::from(code.as_bytes()[code.len() - 1] - b'0')
}

#[cfg(test)]
mod tests {
    use crate::{looks_like_barcode, normalize_barcode};

    #[test]
    fn scanned_codes_are_told_apart_from_typed_amounts() {
        // EAN-8, UPC-E with leading zero, EAN-13
        for code in [
            "96385074",
            "01234565",
            "8886008101053",
            "0089686010947",
            "05000",
        ] {
            assert!(looks_like_barcode(code), "{code}");
        }
        for amount in [
            "0",
            "3500",
            "50000",
            "1000000",
            "10000000",
            "3.500",
            "1.000.000",
        ] {
            assert!(!looks_like_barcode(amount), "{amount}");
        }
    }

    #[test]
    fn valid_upc_a_gains_a_leading_zero() {
        assert_eq!(
            normalize_barcode("089686386219"),
            Some("0089686386219".into())
        );
    }

    #[test]
    fn twelve_digits_with_wrong_check_digit_stay_as_typed() {
        assert_eq!(
            normalize_barcode("089686386210"),
            Some("089686386210".into())
        );
    }

    #[test]
    fn internal_codes_are_trimmed_and_kept() {
        assert_eq!(normalize_barcode(" TK-01 "), Some("TK-01".into()));
    }

    #[test]
    fn blank_input_is_no_barcode() {
        assert_eq!(normalize_barcode("  "), None);
    }
}
