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

fn is_upc_a(code: &str) -> bool {
    if code.len() != 12 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let sum: u32 = code
        .bytes()
        .rev()
        .skip(1)
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10 == u32::from(code.as_bytes()[11] - b'0')
}

#[cfg(test)]
mod tests {
    use crate::normalize_barcode;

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
