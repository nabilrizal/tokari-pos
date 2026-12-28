//! Uses a real Windows driver: `cargo test -p tokari-devices -- --ignored`.

use tokari_print::{Line, Paper};

const PDF_PRINTER: &str = "Microsoft Print to PDF";

fn line(text: impl Into<String>) -> Line {
    Line {
        text: text.into(),
        bold: false,
    }
}

#[test]
#[ignore = "needs the Microsoft Print to PDF driver"]
fn a_receipt_becomes_a4_pages() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("struk.pdf");
    let lines: Vec<Line> = (0..100).map(|i| line(format!("Baris{i:03}"))).collect();
    tokari_devices::send_page_to(PDF_PRINTER, &lines, Paper::Mm58, &file).unwrap();
    let doc = lopdf::Document::load(&file).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
    let text = pdf_extract::extract_text(&file).unwrap();
    assert!(
        text.contains("Baris000") && text.contains("Baris099"),
        "{text}"
    );
}

#[test]
fn a_missing_printer_is_an_error() {
    let error = tokari_devices::send_page("Tidak Ada", &[line("a")], Paper::Mm58).unwrap_err();
    assert!(error.to_string().contains("OpenPrinter"), "{error}");
}
