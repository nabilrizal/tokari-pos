use std::path::{Path, PathBuf};

use rust_xlsxwriter::Workbook;
use tokari_sheet::{Cell, MAX_ROWS, Row, SheetError, read_products, template_bytes};

fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn csv(text: &str) -> Result<Vec<Row>, SheetError> {
    let dir = tempfile::tempdir().unwrap();
    read_products(&file(dir.path(), "a.csv", text.as_bytes()))
}

fn text(s: &str) -> Cell {
    Cell::Text(s.into())
}

fn row(number: u32, name: &str, price: &str, barcode: Cell) -> Row {
    Row {
        number,
        name: text(name),
        price: text(price),
        barcode,
        ..Default::default()
    }
}

#[test]
fn xlsx_keeps_text_barcodes_and_reports_numbers_as_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsx");
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    for (i, h) in ["nama", "harga", "barcode"].iter().enumerate() {
        sheet.write(0, i as u16, *h).unwrap();
    }
    sheet.write(1, 0, "Indomie").unwrap();
    sheet.write(1, 1, 3500).unwrap();
    sheet.write(1, 2, "0089686010947").unwrap();
    sheet.write(2, 0, "Teh").unwrap();
    sheet.write(2, 1, 6000).unwrap();
    sheet.write(2, 2, 8_992_761_002_015_f64).unwrap();
    book.save(&path).unwrap();
    let rows = read_products(&path).unwrap();
    assert_eq!(rows[0].barcode, text("0089686010947"));
    assert_eq!(rows[0].price, Cell::Number(3500.0));
    assert_eq!(rows[1].barcode, Cell::Number(8_992_761_002_015.0));
    assert_eq!((rows[0].number, rows[1].number), (2, 3));
}

#[test]
fn the_template_has_the_expected_columns_and_no_products() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "t.xlsx", &template_bytes().unwrap());
    assert!(read_products(&path).unwrap().is_empty());
}

#[test]
fn csv_with_commas_and_with_semicolons() {
    let expected = vec![row(2, "Teh, manis", "3.500", text("123"))];
    assert_eq!(
        csv("nama,harga,barcode\n\"Teh, manis\",3.500,123\n").unwrap(),
        expected
    );
    assert_eq!(
        csv("\u{feff}nama;harga;barcode\r\nTeh, manis;3.500;123\r\n").unwrap(),
        expected
    );
}

#[test]
fn csv_in_windows_1252() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.csv", b"nama;harga\nCaf\xE9;5000\n");
    assert_eq!(
        read_products(&path).unwrap(),
        [row(2, "Café", "5000", Cell::Empty)]
    );
}

#[test]
fn headers_in_any_order_case_and_spacing_with_extra_columns() {
    assert_eq!(
        csv("Kategori; BARCODE ;Harga; Nama\nmie;1;2000;Mie\n").unwrap(),
        [row(2, "Mie", "2000", text("1"))]
    );
}

#[test]
fn blank_rows_are_skipped_and_row_numbers_kept() {
    let rows = csv("nama;harga;barcode\nA;1;\n;;\n\n ; ;\nB;2;\n;;\n").unwrap();
    let got: Vec<u32> = rows.iter().map(|r| r.number).collect();
    assert_eq!(got, [2, 6]);
}

#[test]
fn short_rows_have_empty_cells() {
    assert_eq!(
        csv("nama;harga;barcode\nTeh\n").unwrap()[0].price,
        Cell::Empty
    );
}

#[test]
fn missing_columns_are_named() {
    assert_eq!(
        csv("nama;barcode\nA;1\n"),
        Err(SheetError::MissingColumns(vec!["harga"]))
    );
    assert_eq!(
        csv(""),
        Err(SheetError::MissingColumns(vec!["nama", "harga"]))
    );
}

#[test]
fn a_file_that_is_not_a_spreadsheet_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.xlsx", b"not a zip");
    assert!(matches!(
        read_products(&path),
        Err(SheetError::Unreadable(_))
    ));
    assert!(matches!(
        read_products(&dir.path().join("none.csv")),
        Err(SheetError::Unreadable(_))
    ));
}

#[cfg(windows)]
#[test]
fn a_file_locked_by_another_program_is_unreadable() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.csv", b"nama;harga\nA;1\n");
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert!(matches!(
        read_products(&path),
        Err(SheetError::Unreadable(_))
    ));
}

#[test]
fn too_many_rows() {
    let mut text = String::from("nama;harga\n");
    text.push_str(&"A;1\n".repeat(MAX_ROWS));
    assert_eq!(csv(&text).unwrap().len(), MAX_ROWS);
    text.push_str("A;1\n");
    assert_eq!(csv(&text), Err(SheetError::TooManyRows));
}

#[test]
fn cells_beyond_the_headings_are_flagged() {
    let rows = csv("nama,harga,barcode\nTeh,3,500,899\nKopi,1000,1,,\n").unwrap();
    assert_eq!((rows[0].extra, rows[1].extra), (true, false));
}

#[test]
fn a_blank_first_line_or_a_sep_line_is_not_the_heading() {
    for text in [
        "\nnama,harga\nTeh,1000\n",
        "sep=,\r\nnama,harga\r\nTeh,1000\r\n",
        "sep=;\nnama;harga\nTeh;1000\n",
    ] {
        assert_eq!(
            csv(text).unwrap(),
            [row(3, "Teh", "1000", Cell::Empty)],
            "{text}"
        );
    }
}

#[test]
fn stock_and_cost_are_optional_columns() {
    let rows = csv("nama;harga;barcode;stok;modal\nTeh;6000;;12;4500\nKopi;1000;;;\n").unwrap();
    assert_eq!(
        (&rows[0].stock, &rows[0].cost),
        (&text("12"), &text("4500"))
    );
    assert_eq!(
        (&rows[1].stock, &rows[1].cost),
        (&Cell::Empty, &Cell::Empty)
    );
    assert!(!rows[0].extra);
}
