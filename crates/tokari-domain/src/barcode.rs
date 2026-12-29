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

/// Whether it is a whole EAN-8, UPC-A, EAN-13, or GTIN-14 number.
pub fn is_gtin(code: &str) -> bool {
    [8, 12, 13, 14].contains(&code.len())
        && code.bytes().all(|b| b.is_ascii_digit())
        && check_digit_ok(code)
}

/// Whether a shop made the number up for itself. Those start with a 2 and mean
/// something else in every shop.
pub fn is_shop_barcode(code: &str) -> bool {
    is_gtin(code) && code.len() == 13 && code.starts_with('2')
}

/// The `n`th number for goods that came without one. It starts with 29: 20 to
/// 28 are left for the labels of weighing scales.
pub fn shop_barcode(n: u32) -> String {
    let digits = format!("29{n:010}");
    let check = check_digit(&digits);
    format!("{digits}{check}")
}

/// `code` must be ASCII digits.
fn check_digit_ok(code: &str) -> bool {
    let (digits, last) = code.split_at(code.len() - 1);
    last == check_digit(digits).to_string()
}

/// What follows `digits` in an EAN, UPC, or GTIN number.
fn check_digit(digits: &str) -> u32 {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10
}

#[cfg(test)]
mod tests {
    use crate::{is_gtin, is_shop_barcode, looks_like_barcode, normalize_barcode, shop_barcode};

    #[test]
    fn a_shop_number_is_a_valid_ean_13_of_its_own() {
        let codes: Vec<String> = [1, 2, 999, u32::MAX].map(shop_barcode).into();
        for code in &codes {
            assert!(
                code.starts_with("29") && is_gtin(code) && is_shop_barcode(code),
                "{code}"
            );
            // Read back as it was printed.
            assert_eq!(normalize_barcode(code).as_ref(), Some(code));
        }
        assert_eq!(codes[0], "2900000000018");
        assert!(codes[0] != codes[1]);
    }

    #[test]
    fn only_whole_numbers_with_the_right_check_digit_are_gtins() {
        for code in [
            "96385074",
            "089686386219",
            "8886008101053",
            "18886008101050",
        ] {
            assert!(is_gtin(code), "{code}");
            assert!(!is_shop_barcode(code), "{code}");
        }
        for code in ["", "8886008101054", "888600810105", "TK-01", "123456789"] {
            assert!(!is_gtin(code), "{code}");
        }
    }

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
