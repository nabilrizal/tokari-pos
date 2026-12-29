use rust_xlsxwriter::{Format, Workbook, XlsxError};
use tokari_domain::Cell;

use crate::{Field, SheetError};

/// An empty workbook with the columns an import expects.
pub fn template_bytes() -> Result<Vec<u8>, SheetError> {
    products_bytes(&[])
}

/// Products under the headings that an import expects, one cell for each
/// [`Field`]. Barcode columns are text, so Excel keeps long numbers and leading
/// zeros.
pub fn products_bytes(rows: &[[Cell; Field::ALL.len()]]) -> Result<Vec<u8>, SheetError> {
    build(rows).map_err(|e| SheetError::Unreadable(e.to_string()))
}

fn build(rows: &[[Cell; Field::ALL.len()]]) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name("Barang")?;
    let heading = Format::new().set_bold();
    let text = Format::new().set_num_format("@");
    for (column, field) in Field::ALL.into_iter().enumerate() {
        let column = column as u16;
        let width = match field {
            Field::Name => 40,
            Field::Barcode | Field::PackBarcode | Field::PackPrice => 20,
            Field::Category | Field::Brand | Field::Alias => 18,
            Field::Stock | Field::PackSize | Field::Shelf => 10,
            _ => 14,
        };
        sheet.write_with_format(0, column, field.heading(), &heading)?;
        sheet.set_column_width(column, width)?;
        if matches!(field, Field::Barcode | Field::PackBarcode) {
            sheet.set_column_format(column, &text)?;
        }
    }
    sheet.set_freeze_panes(1, 0)?;
    for (at, row) in (1..).zip(rows) {
        for (column, cell) in row.iter().enumerate() {
            let column = column as u16;
            match cell {
                Cell::Empty => continue,
                // Kept as text, whatever it looks like.
                Cell::Text(t) => sheet.write_with_format(at, column, t, &text)?,
                Cell::Money(m) => sheet.write(at, column, m.0 as f64)?,
                Cell::Count(n) => sheet.write(at, column, *n as f64)?,
                Cell::Qty(q) => sheet.write(at, column, q.0 as f64 / 1000.0)?,
            };
        }
    }
    book.save_to_buffer()
}
