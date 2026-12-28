use rust_xlsxwriter::{Format, FormatAlign, Workbook, XlsxError};
use tokari_domain::{Cell, Table};

use crate::{SheetError, csv_bytes};

/// Longer text runs on in its cell instead of pushing the rest off the screen.
const WIDEST: usize = 45;

/// A workbook with figures as numbers, so that they can be added up.
pub fn table_xlsx(table: &Table) -> Result<Vec<u8>, SheetError> {
    build(table).map_err(|e| SheetError::Unreadable(e.to_string()))
}

fn build(table: &Table) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name("Laporan")?;
    let bold = Format::new().set_bold();
    let right = bold.clone().set_align(FormatAlign::Right);
    sheet.write_with_format(0, 0, &table.title, &bold)?;
    sheet.write(1, 0, &table.period)?;
    let head = 3;
    for (c, name) in table.columns.iter().enumerate() {
        let format = if table.is_figure(c) { &right } else { &bold };
        sheet.write_with_format(head, c as u16, name, format)?;
        let widest = table
            .rows
            .iter()
            .chain(&table.total)
            .filter_map(|row| row.get(c))
            .map(|cell| cell.shown().chars().count())
            .max()
            .unwrap_or(0);
        let width = widest.max(name.chars().count()).min(WIDEST) + 2;
        sheet.set_column_width(c as u16, width as f64)?;
    }
    sheet.set_freeze_panes(head + 1, 0)?;
    let rows = table.rows.iter().map(|row| (row, false));
    let total = table.total.iter().map(|row| (row, true));
    let mut at = head + 1;
    for (row, strong) in rows.chain(total) {
        for (c, cell) in row.iter().enumerate() {
            let format = Format::new();
            let format = if strong { format.set_bold() } else { format };
            let c = c as u16;
            // Rupiah and thousandths stay exact as a double far beyond any shop.
            match cell {
                Cell::Text(text) => sheet.write_with_format(at, c, text, &format)?,
                Cell::Money(m) => {
                    let format = format.set_num_format("#,##0");
                    sheet.write_with_format(at, c, m.0 as f64, &format)?
                }
                Cell::Count(n) => {
                    let format = format.set_num_format("#,##0");
                    sheet.write_with_format(at, c, *n as f64, &format)?
                }
                Cell::Qty(q) => {
                    let format = format.set_num_format("#,##0.###");
                    sheet.write_with_format(at, c, q.0 as f64 / 1000.0, &format)?
                }
                Cell::Empty => continue,
            };
        }
        at += 1;
    }
    if !table.note.is_empty() {
        sheet.write(at + 1, 0, &table.note)?;
    }
    book.save_to_buffer()
}

/// The columns and rows alone, for other programs.
pub fn table_csv(table: &Table) -> Vec<u8> {
    let mut rows = vec![table.columns.clone()];
    for row in table.rows.iter().chain(&table.total) {
        rows.push(row.iter().map(Cell::plain).collect());
    }
    csv_bytes(&rows)
}

#[cfg(test)]
mod tests {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    use tokari_domain::{Cell, Money, Qty, Table};

    fn table() -> Table {
        Table {
            title: "Per produk".into(),
            period: "Desember".into(),
            columns: vec!["Barang".into(), "Jumlah".into(), "Omzet".into()],
            rows: vec![vec![
                Cell::text("=Teh; manis"),
                Cell::Qty(Qty(1_500)),
                Cell::Money(Money(-12_000)),
            ]],
            total: Some(vec![
                Cell::text("Jumlah"),
                Cell::Empty,
                Cell::Money(Money(-12_000)),
            ]),
            note: "Catatan".into(),
        }
    }

    #[test]
    fn a_workbook_holds_numbers_and_never_formulas() {
        let bytes = super::table_xlsx(&table()).unwrap();
        let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
        let sheet = book.worksheet_range("Laporan").unwrap();
        let at = |r, c| sheet.get_value((r, c)).cloned();
        assert_eq!(at(0, 0), Some(Data::String("Per produk".into())));
        assert_eq!(at(4, 0), Some(Data::String("=Teh; manis".into())));
        assert_eq!(at(4, 1), Some(Data::Float(1.5)));
        assert_eq!(at(5, 2), Some(Data::Float(-12_000.0)));
        assert_eq!(at(7, 0), Some(Data::String("Catatan".into())));
        assert!(book.worksheet_formula("Laporan").unwrap().is_empty());
    }

    #[test]
    fn csv_is_plain_and_defused() {
        let text = String::from_utf8(super::table_csv(&table())).unwrap();
        assert!(
            text.contains("\"'=Teh; manis\";\"1,5\";-12000\r\n"),
            "{text}"
        );
    }
}
