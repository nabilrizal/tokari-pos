use std::path::Path;

use rust_xlsxwriter::{Format, Workbook, XlsxError};

use crate::SheetError;

/// One more than this many rows would be close to where Excel stops.
const ROWS: u32 = 1_000_000;
/// Excel refuses a cell with more.
const LONGEST: usize = 32_767;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Plain<'a> {
    Empty,
    Number(f64),
    Text(&'a str),
}

/// A workbook written row by row to disk, so that its size does not matter.
pub struct BigBook {
    book: Workbook,
    bold: Format,
    name: String,
    heading: Vec<String>,
    /// Counts the sheets of one name, from 1.
    part: usize,
    at: u32,
    most: u32,
}

fn odd(e: XlsxError) -> SheetError {
    SheetError::Unreadable(e.to_string())
}

impl Default for BigBook {
    fn default() -> BigBook {
        BigBook::splitting_after(ROWS)
    }
}

impl BigBook {
    /// Goes on in another sheet after `most` rows.
    pub fn splitting_after(most: u32) -> BigBook {
        BigBook {
            book: Workbook::new(),
            bold: Format::new().set_bold(),
            name: String::new(),
            heading: Vec::new(),
            part: 0,
            at: 0,
            most,
        }
    }

    pub fn sheet(&mut self, name: &str, heading: &[&str]) -> Result<(), SheetError> {
        self.name = name.into();
        self.heading = heading.iter().map(|h| h.to_string()).collect();
        self.part = 0;
        self.begin().map_err(odd)
    }

    fn begin(&mut self) -> Result<(), XlsxError> {
        self.part += 1;
        self.at = 1;
        let name = match self.part {
            1 => self.name.clone(),
            n => format!("{} {n}", self.name),
        };
        let sheet = self.book.add_worksheet_with_constant_memory()?;
        sheet.set_name(name)?.set_freeze_panes(1, 0)?;
        for (c, text) in self.heading.iter().enumerate() {
            let c = c as u16;
            sheet.set_column_width(c, text.chars().count().max(12) as f64 + 2.0)?;
            sheet.write_with_format(0, c, text, &self.bold)?;
        }
        Ok(())
    }

    /// Adds a row to the sheet begun last.
    pub fn row(&mut self, cells: &[Plain]) -> Result<(), SheetError> {
        if self.at > self.most {
            self.begin().map_err(odd)?;
        }
        self.fill(cells).map_err(odd)
    }

    fn fill(&mut self, cells: &[Plain]) -> Result<(), XlsxError> {
        let last = self.book.worksheets().len() - 1;
        let sheet = self.book.worksheet_from_index(last)?;
        for (c, cell) in cells.iter().enumerate() {
            let c = c as u16;
            match *cell {
                Plain::Empty => continue,
                Plain::Number(n) => sheet.write_number(self.at, c, n)?,
                Plain::Text(text) if text.len() > LONGEST => {
                    let cut: String = text.chars().take(LONGEST).collect();
                    sheet.write_string(self.at, c, cut)?
                }
                // Never as a formula, whatever it begins with.
                Plain::Text(text) => sheet.write_string(self.at, c, text)?,
            };
        }
        self.at += 1;
        Ok(())
    }

    pub fn save(mut self, path: &Path) -> Result<(), SheetError> {
        self.book.save(path).map_err(odd)
    }
}

#[cfg(test)]
mod tests {
    use calamine::{Data, Reader, Xlsx, open_workbook};

    use super::*;

    #[test]
    fn rows_run_on_in_another_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("semua.xlsx");
        let mut book = BigBook::splitting_after(2);
        book.sheet("Nota", &["Nomor", "Total"]).unwrap();
        for n in 1..=3 {
            let name = format!("=N{n}");
            let row = [Plain::Text(&name), Plain::Number(f64::from(n) * 1.5)];
            book.row(&row).unwrap();
        }
        book.sheet("Biaya", &["Catatan"]).unwrap();
        let long = "x".repeat(LONGEST + 9);
        book.row(&[Plain::Text(&long)]).unwrap();
        book.row(&[Plain::Empty]).unwrap();
        book.save(&path).unwrap();

        let mut book: Xlsx<_> = open_workbook(&path).unwrap();
        assert_eq!(book.sheet_names(), ["Nota", "Nota 2", "Biaya"]);
        let second = book.worksheet_range("Nota 2").unwrap();
        let at = |r, c| second.get_value((r, c)).cloned();
        assert_eq!(at(0, 1), Some(Data::String("Total".into())));
        assert_eq!(at(1, 0), Some(Data::String("=N3".into())));
        assert_eq!(at(1, 1), Some(Data::Float(4.5)));
        assert!(book.worksheet_formula("Nota").unwrap().is_empty());
    }
}
