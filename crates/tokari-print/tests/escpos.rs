use tokari_print::{Line, escpos};

fn line(text: &str, bold: bool) -> Line {
    Line {
        text: text.into(),
        bold,
    }
}

#[test]
fn starts_with_reset_and_ends_with_cut() {
    let out = escpos(&[line("A", false)]);
    assert!(out.starts_with(&[0x1B, 0x40]));
    assert!(out.ends_with(&[0x1D, 0x56, 0x42, 0x00]));
}

#[test]
fn bold_lines_are_wrapped_in_emphasis_commands() {
    assert_eq!(
        escpos(&[line("A", false), line("B", true)]),
        [
            0x1B, 0x40, b'A', b'\n', 0x1B, 0x45, 0x01, b'B', b'\n', 0x1B, 0x45, 0x00, 0x1D, 0x56,
            0x42, 0x00
        ]
    );
}
