use rust_xlsxwriter::{Format, Workbook, XlsxError};

use crate::SheetError;

/// An empty workbook with the columns an import expects. The barcode column is
/// text, so Excel keeps long numbers and leading zeros.
pub fn template_bytes() -> Result<Vec<u8>, SheetError> {
    build().map_err(|e| SheetError::Unreadable(e.to_string()))
}

fn build() -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name("Barang")?;
    let heading = Format::new().set_bold();
    for (column, (title, width)) in [
        ("nama", 40),
        ("harga", 14),
        ("barcode", 20),
        ("stok", 10),
        ("modal", 14),
    ]
    .into_iter()
    .enumerate()
    {
        sheet.write_with_format(0, column as u16, title, &heading)?;
        sheet.set_column_width(column as u16, width)?;
    }
    sheet.set_column_format(2, &Format::new().set_num_format("@"))?;
    book.save_to_buffer()
}
