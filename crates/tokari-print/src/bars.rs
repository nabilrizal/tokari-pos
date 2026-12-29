//! Barcodes as rows of dark and light.

/// A barcode without the empty space it needs on both sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bars {
    /// Dark where `true`, all equally wide.
    pub modules: Vec<bool>,
    /// Empty modules needed on each side.
    pub quiet: usize,
}

/// The digits 0 to 9 on the left side of an EAN, dark as 1.
const LEFT: [u8; 10] = [
    0b0001101, 0b0011001, 0b0010011, 0b0111101, 0b0100011, 0b0110001, 0b0101111, 0b0111011,
    0b0110111, 0b0001011,
];
/// Which of the left digits are mirrored, by the first digit of an EAN-13.
const MIRRORED: [u8; 10] = [
    0b000000, 0b001011, 0b001101, 0b001110, 0b010011, 0b011001, 0b011100, 0b010101, 0b010110,
    0b011010,
];

/// Widths of the dark and light bars of each Code 128 symbol, by its value.
const CODE128: [&str; 106] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212",
    "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221",
    "223211", "221132", "221231", "213212", "223112", "312131", "311222", "321122", "321221",
    "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321",
    "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331", "132131",
    "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131",
    "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111",
    "111224", "111422", "121124", "121421", "141122", "141221", "112214", "112412", "122114",
    "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242",
    "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141",
    "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
    "113141", "114131", "311141", "411131", "211412", "211214", "211232",
];
const STOP: &str = "2331112";
const TO_CODE_C: u32 = 99;
const START_B: u32 = 104;
const START_C: u32 = 105;

/// The bars for `code`: EAN-13 or EAN-8 for a valid number, or else Code 128.
/// `None` if it holds what no barcode can.
pub fn bars(code: &str) -> Option<Bars> {
    if tokari_domain::is_gtin(code) {
        match code.len() {
            13 => return Some(ean13(code)),
            // The same bars; a scanner leaves out the zero.
            12 => return Some(ean13(&format!("0{code}"))),
            8 => return Some(ean8(code)),
            _ => {}
        }
    }
    code128(code)
}

fn digits(code: &str) -> Vec<usize> {
    code.bytes().map(|b| usize::from(b - b'0')).collect()
}

fn push(modules: &mut Vec<bool>, pattern: u8, width: u32) {
    modules.extend((0..width).rev().map(|bit| pattern >> bit & 1 == 1));
}

/// The right side is the left side with dark and light exchanged.
fn push_right(modules: &mut Vec<bool>, digit: usize) {
    push(modules, !LEFT[digit] & 0b1111111, 7);
}

fn ean13(code: &str) -> Bars {
    let digits = digits(code);
    let mut modules = Vec::with_capacity(95);
    push(&mut modules, 0b101, 3);
    for (i, digit) in digits[1..7].iter().enumerate() {
        let pattern = if MIRRORED[digits[0]] >> (5 - i) & 1 == 1 {
            // Exchanged, then read from the other end.
            (!LEFT[*digit] & 0b1111111).reverse_bits() >> 1
        } else {
            LEFT[*digit]
        };
        push(&mut modules, pattern, 7);
    }
    push(&mut modules, 0b01010, 5);
    for digit in &digits[7..] {
        push_right(&mut modules, *digit);
    }
    push(&mut modules, 0b101, 3);
    Bars { modules, quiet: 11 }
}

fn ean8(code: &str) -> Bars {
    let digits = digits(code);
    let mut modules = Vec::with_capacity(67);
    push(&mut modules, 0b101, 3);
    for digit in &digits[..4] {
        push(&mut modules, LEFT[*digit], 7);
    }
    push(&mut modules, 0b01010, 5);
    for digit in &digits[4..] {
        push_right(&mut modules, *digit);
    }
    push(&mut modules, 0b101, 3);
    Bars { modules, quiet: 7 }
}

/// The values of the symbols for `code`, without the check symbol.
fn symbols(code: &str) -> Vec<u32> {
    let pairs = |text: &str| -> Vec<u32> {
        text.as_bytes()
            .chunks(2)
            .map(|p| u32::from(p[0] - b'0') * 10 + u32::from(p[1] - b'0'))
            .collect()
    };
    let single = |b: u8| u32::from(b) - 32;
    // Two digits fit in one symbol, which is worth it from four on.
    if code.len() < 4 || !code.bytes().all(|b| b.is_ascii_digit()) {
        let mut found = vec![START_B];
        found.extend(code.bytes().map(single));
        found
    } else if code.len() % 2 == 0 {
        let mut found = vec![START_C];
        found.extend(pairs(code));
        found
    } else {
        let mut found = vec![START_B, single(code.as_bytes()[0]), TO_CODE_C];
        found.extend(pairs(&code[1..]));
        found
    }
}

fn code128(code: &str) -> Option<Bars> {
    let printable = |b: u8| (b' '..=b'~').contains(&b);
    if code.is_empty() || !code.bytes().all(printable) {
        return None;
    }
    let mut symbols = symbols(code);
    let sum: u32 = symbols
        .iter()
        .enumerate()
        .map(|(i, value)| value * (i.max(1) as u32))
        .sum();
    symbols.push(sum % 103);
    let widths = symbols.iter().map(|s| CODE128[*s as usize]).chain([STOP]);
    let mut modules = Vec::new();
    for symbol in widths {
        for (i, width) in symbol.bytes().enumerate() {
            modules.extend(std::iter::repeat_n(i % 2 == 0, usize::from(width - b'0')));
        }
    }
    Some(Bars { modules, quiet: 10 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(code: &str) -> String {
        let bars = bars(code).unwrap();
        bars.modules
            .iter()
            .map(|dark| if *dark { '1' } else { '0' })
            .collect()
    }

    #[test]
    fn an_ean_13_has_the_bars_of_the_standard() {
        // 4 003994 155486, worked out by hand from the tables of the standard.
        assert_eq!(
            shown("4003994155486"),
            [
                "101", "0001101", "0100111", "0111101", "0001011", "0010111", "0011101", "01010",
                "1100110", "1001110", "1001110", "1011100", "1001000", "1010000", "101",
            ]
            .concat()
        );
    }

    #[test]
    fn an_ean_8_has_the_bars_of_the_standard() {
        assert_eq!(
            shown("96385074"),
            [
                "101", "0001011", "0101111", "0111101", "0110111", "01010", "1001110", "1110010",
                "1000100", "1011100", "101",
            ]
            .concat()
        );
    }

    #[test]
    fn a_upc_and_its_thirteen_digits_look_the_same() {
        assert_eq!(bars("089686386219"), bars("0089686386219"));
    }

    #[test]
    fn each_code_128_symbol_is_eleven_wide_and_unlike_the_others() {
        for (i, symbol) in CODE128.iter().enumerate() {
            assert_eq!(symbol.bytes().map(|b| b - b'0').sum::<u8>(), 11, "{symbol}");
            // An even number of dark modules is how a scanner checks a symbol.
            let dark: u8 = symbol.bytes().step_by(2).map(|b| b - b'0').sum();
            assert_eq!(dark % 2, 0, "{symbol}");
            assert!(!CODE128[..i].contains(symbol), "{symbol}");
        }
    }

    /// Reads the bars back, for what only this file could get wrong.
    fn read128(code: &str) -> String {
        let shown = shown(code);
        let body = shown.strip_suffix("1100011101011").unwrap();
        let values: Vec<u32> = (0..body.len() / 11)
            .map(|i| {
                let part = &body[i * 11..(i + 1) * 11];
                let mut widths = String::new();
                let mut run = 0;
                let mut last = '1';
                for c in part.chars() {
                    if c != last {
                        widths.push_str(&run.to_string());
                        run = 0;
                        last = c;
                    }
                    run += 1;
                }
                widths.push_str(&run.to_string());
                CODE128.iter().position(|s| *s == widths).unwrap() as u32
            })
            .collect();
        let (check, data) = values.split_last().unwrap();
        let sum: u32 = data[0] + (1..).zip(&data[1..]).map(|(i, v)| i * v).sum::<u32>();
        assert_eq!(sum % 103, *check);
        let mut pairs = data[0] == START_C;
        let mut text = String::new();
        for value in &data[1..] {
            match (pairs, *value) {
                (false, TO_CODE_C) => pairs = true,
                (true, v) => text.push_str(&format!("{v:02}")),
                (false, v) => text.push((v as u8 + 32) as char),
            }
        }
        text
    }

    #[test]
    fn anything_else_is_a_code_128_that_reads_back() {
        for code in [
            "TK-01",
            "a b~",
            "7",
            "123",
            "1234",
            "12345",
            "18886008101050",
            "8886008101054",
        ] {
            assert_eq!(read128(code), code);
        }
        // Digits in pairs take half the room.
        assert!(shown("18886008101050").len() < shown("TOKO-000000001").len());
    }

    #[test]
    fn what_no_barcode_can_hold_is_refused() {
        assert_eq!(bars(""), None);
        assert_eq!(bars("Kopi é"), None);
    }
}
