use std::path::Path;

use calamine::{Data, Reader, open_workbook_auto};

pub const MAX_ROWS: usize = 50_000;

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Cell {
    #[default]
    Empty,
    Text(String),
    Number(f64),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// Row in the file, counted from 1, so the user can find it.
    pub number: u32,
    pub name: Cell,
    pub price: Cell,
    pub barcode: Cell,
    /// Opening stock.
    pub stock: Cell,
    /// What one piece cost to buy.
    pub cost: Cell,
    /// The row has cells beyond the last heading, so its columns have probably
    /// shifted, as in `Teh,3,500,899`.
    pub extra: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SheetError {
    /// Holds the cause as the system gave it.
    Unreadable(String),
    MissingColumns(Vec<&'static str>),
    TooManyRows,
}

/// Where each column is, from the headings.
struct Columns {
    name: usize,
    price: usize,
    barcode: Option<usize>,
    stock: Option<usize>,
    cost: Option<usize>,
    count: usize,
}

impl Columns {
    fn find(headings: &[Cell]) -> Result<Columns, SheetError> {
        let position = |wanted: &str| {
            headings
                .iter()
                .position(|c| matches!(c, Cell::Text(t) if t.to_lowercase() == wanted))
        };
        match (position("nama"), position("harga")) {
            (Some(name), Some(price)) => Ok(Columns {
                name,
                price,
                barcode: position("barcode"),
                stock: position("stok"),
                cost: position("modal"),
                count: headings.len(),
            }),
            (name, price) => {
                let missing = [("nama", name), ("harga", price)];
                Err(SheetError::MissingColumns(
                    missing
                        .into_iter()
                        .filter(|(_, at)| at.is_none())
                        .map(|(title, _)| title)
                        .collect(),
                ))
            }
        }
    }
}

/// Reads the first sheet of a workbook, or a CSV file. The first row holds the
/// headings `nama`, `harga`, and optionally `barcode`, `stok`, and `modal`.
pub fn read_products(path: &Path) -> Result<Vec<Row>, SheetError> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ["xlsx", "xlsm", "xls"].contains(&extension.as_str()) {
        read_workbook(path)
    } else {
        read_csv(path)
    }
}

fn unreadable(e: impl ToString) -> SheetError {
    SheetError::Unreadable(e.to_string())
}

fn text_cell(text: &str) -> Cell {
    match text.trim() {
        "" => Cell::Empty,
        t => Cell::Text(t.to_string()),
    }
}

fn collect(
    rows: impl Iterator<Item = Result<(u32, Vec<Cell>), SheetError>>,
) -> Result<Vec<Row>, SheetError> {
    let mut columns = None;
    let mut found = Vec::new();
    for row in rows {
        let (number, cells) = row?;
        let Some(columns) = &columns else {
            columns = Some(Columns::find(&cells)?);
            continue;
        };
        let at = |i: usize| cells.get(i).cloned().unwrap_or(Cell::Empty);
        let row = Row {
            number,
            name: at(columns.name),
            price: at(columns.price),
            barcode: columns.barcode.map_or(Cell::Empty, at),
            stock: columns.stock.map_or(Cell::Empty, at),
            cost: columns.cost.map_or(Cell::Empty, at),
            extra: cells.iter().skip(columns.count).any(|c| *c != Cell::Empty),
        };
        if [&row.name, &row.price, &row.barcode, &row.stock, &row.cost] == [&Cell::Empty; 5] {
            continue;
        }
        if found.len() == MAX_ROWS {
            return Err(SheetError::TooManyRows);
        }
        found.push(row);
    }
    if columns.is_none() {
        return Err(SheetError::MissingColumns(vec!["nama", "harga"]));
    }
    Ok(found)
}

fn read_workbook(path: &Path) -> Result<Vec<Row>, SheetError> {
    let mut book = open_workbook_auto(path).map_err(unreadable)?;
    let range = book
        .worksheet_range_at(0)
        .ok_or_else(|| unreadable("tidak ada lembar"))?
        .map_err(unreadable)?;
    let first = range.start().map_or(0, |(row, _)| row);
    collect(range.rows().enumerate().map(|(i, cells)| {
        let cells = cells
            .iter()
            .map(|cell| match cell {
                Data::Empty => Cell::Empty,
                Data::Int(n) => Cell::Number(*n as f64),
                Data::Float(n) => Cell::Number(*n),
                other => text_cell(&other.to_string()),
            })
            .collect();
        Ok((first + i as u32 + 1, cells))
    }))
}

fn read_csv(path: &Path) -> Result<Vec<Row>, SheetError> {
    let bytes = std::fs::read(path).map_err(unreadable)?;
    // Excel saves plain "CSV" in the Windows code page, not UTF-8.
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text.into(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(&bytes).0,
    };
    // With "\r\n" the reader counts lines from the "\n" of the row before.
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .replace("\r\n", "\n");
    // Excel's own hint about the separator. Blanked, so rows keep their numbers.
    let (hint, text) = match text.split_once('\n') {
        Some((first, rest)) if first.to_lowercase().starts_with("sep=") => {
            (first.as_bytes().get(4).copied(), format!("\n{rest}"))
        }
        _ => (None, text),
    };
    let heading = text.lines().find(|l| !l.trim().is_empty());
    let count = |c: char| heading.unwrap_or_default().matches(c).count();
    let guess = if count(';') >= count(',') { b';' } else { b',' };
    let delimiter = hint.unwrap_or(guess);
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    collect(reader.records().map(|record| {
        let record = record.map_err(unreadable)?;
        let line = record.position().map_or(0, |p| p.line() as u32);
        Ok((line, record.iter().map(text_cell).collect()))
    }))
}
