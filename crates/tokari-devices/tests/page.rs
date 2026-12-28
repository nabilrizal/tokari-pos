//! Uses a real Windows driver: `cargo test -p tokari-devices -- --ignored`.

use std::sync::Mutex;

use tokari_print::{Line, Paper};

/// The driver tests take turns, since one of them counts Windows objects.
static TURN: Mutex<()> = Mutex::new(());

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
    let _turn = TURN.lock();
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
#[ignore = "needs the Microsoft Print to PDF driver"]
fn printing_all_day_leaves_no_windows_objects_behind() {
    let _turn = TURN.lock();
    use windows_sys::Win32::System::Threading::{
        GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources,
    };
    // SAFETY: asks about this process.
    let objects = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
    let dir = tempfile::tempdir().unwrap();
    let print = |i: u32| {
        let file = dir.path().join(format!("{i}.pdf"));
        tokari_devices::send_page_to(PDF_PRINTER, &[line("a")], Paper::Mm58, &file).unwrap();
    };
    print(0);
    let before = objects();
    (1..4).for_each(print);
    assert_eq!(objects(), before);
}

#[test]
fn a_missing_printer_is_an_error() {
    let error = tokari_devices::send_page("Tidak Ada", &[line("a")], Paper::Mm58).unwrap_err();
    assert!(error.to_string().contains("OpenPrinter"), "{error}");
}
