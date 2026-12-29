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

/// What a column of a product list can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Price,
    Barcode,
    /// Opening stock.
    Stock,
    /// What one piece cost to buy.
    Cost,
    /// Name of the larger unit, such as `dus`, and what goes with it.
    Pack,
    PackSize,
    PackPrice,
    PackBarcode,
    Category,
    Brand,
    Shelf,
    MinStock,
    Alias,
}

const FIELDS: usize = 14;

impl Field {
    pub const ALL: [Field; FIELDS] = [
        Field::Name,
        Field::Price,
        Field::Barcode,
        Field::Stock,
        Field::Cost,
        Field::Pack,
        Field::PackSize,
        Field::PackPrice,
        Field::PackBarcode,
        Field::Category,
        Field::Brand,
        Field::Shelf,
        Field::MinStock,
        Field::Alias,
    ];

    /// The heading in files that Tokari writes.
    pub fn heading(self) -> &'static str {
        self.headings()[0]
    }

    /// Headings that are understood without asking.
    fn headings(self) -> &'static [&'static str] {
        match self {
            Field::Name => &["nama", "nama barang", "nama produk"],
            Field::Price => &["harga", "harga jual"],
            Field::Barcode => &["barcode", "kode barcode"],
            Field::Stock => &["stok", "stock"],
            Field::Cost => &["modal", "harga modal", "harga beli"],
            Field::Pack => &["satuan besar"],
            Field::PackSize => &["isi", "isi satuan besar"],
            Field::PackPrice => &["harga satuan besar"],
            Field::PackBarcode => &["barcode satuan besar"],
            Field::Category => &["kategori"],
            Field::Brand => &["merek", "merk"],
            Field::Shelf => &["rak"],
            Field::MinStock => &["stok minimum"],
            Field::Alias => &["alias"],
        }
    }
}

/// Where each field is. The place of a column is counted from 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Columns([Option<usize>; FIELDS]);

impl Columns {
    pub fn get(&self, field: Field) -> Option<usize> {
        self.0[field as usize]
    }

    pub fn set(&mut self, field: Field, column: Option<usize>) {
        self.0[field as usize] = column;
    }
}

/// One product as it stands in the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// Row in the file, counted from 1, so the user can find it.
    pub number: u32,
    pub name: Cell,
    pub price: Cell,
    pub barcode: Cell,
    pub stock: Cell,
    pub cost: Cell,
    pub pack: Cell,
    pub pack_size: Cell,
    pub pack_price: Cell,
    pub pack_barcode: Cell,
    pub category: Cell,
    pub brand: Cell,
    pub shelf: Cell,
    pub min_stock: Cell,
    pub alias: Cell,
    /// The row has cells beyond the last heading, so its columns have probably
    /// shifted, as in `Teh,3,500,899`.
    pub extra: bool,
    /// Text in this file was entered as text, so digits in it are all there. A
    /// CSV may have lost zeros on the way.
    pub typed: bool,
}

impl Row {
    pub fn cells(&self) -> [&Cell; FIELDS] {
        [
            &self.name,
            &self.price,
            &self.barcode,
            &self.stock,
            &self.cost,
            &self.pack,
            &self.pack_size,
            &self.pack_price,
            &self.pack_barcode,
            &self.category,
            &self.brand,
            &self.shelf,
            &self.min_stock,
            &self.alias,
        ]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SheetError {
    /// Holds the cause as the system gave it.
    Unreadable(String),
    MissingColumns(Vec<&'static str>),
    TooManyRows,
}

/// A list as read, before anyone has said which column is which.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    headings: Vec<String>,
    rows: Vec<(u32, Vec<Cell>)>,
    typed: bool,
}

impl Sheet {
    /// Reads the first sheet of a workbook, or a CSV file. The first row holds
    /// the headings.
    pub fn read(path: &Path) -> Result<Sheet, SheetError> {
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

    pub fn headings(&self) -> &[String] {
        &self.headings
    }

    /// The columns whose headings are known.
    pub fn guess(&self) -> Columns {
        let mut found = Columns::default();
        for field in Field::ALL {
            let known = field.headings().iter().find_map(|wanted| {
                let same = |h: &String| h.to_lowercase() == *wanted;
                self.headings.iter().position(same)
            });
            found.set(field, known);
        }
        found
    }

    /// The products, with the columns as chosen. Name and price are needed.
    pub fn products(&self, columns: &Columns) -> Result<Vec<Row>, SheetError> {
        let missing: Vec<_> = [Field::Name, Field::Price]
            .into_iter()
            .filter(|f| columns.get(*f).is_none())
            .map(Field::heading)
            .collect();
        if !missing.is_empty() {
            return Err(SheetError::MissingColumns(missing));
        }
        let rows = self.rows.iter().map(|(number, cells)| {
            let at = |field| {
                columns
                    .get(field)
                    .and_then(|i| cells.get(i).cloned())
                    .unwrap_or_default()
            };
            Row {
                number: *number,
                name: at(Field::Name),
                price: at(Field::Price),
                barcode: at(Field::Barcode),
                stock: at(Field::Stock),
                cost: at(Field::Cost),
                pack: at(Field::Pack),
                pack_size: at(Field::PackSize),
                pack_price: at(Field::PackPrice),
                pack_barcode: at(Field::PackBarcode),
                category: at(Field::Category),
                brand: at(Field::Brand),
                shelf: at(Field::Shelf),
                min_stock: at(Field::MinStock),
                alias: at(Field::Alias),
                extra: cells
                    .iter()
                    .skip(self.headings.len())
                    .any(|c| *c != Cell::Empty),
                typed: self.typed,
            }
        });
        // Rows that hold only something else, such as a running number.
        Ok(rows
            .filter(|r| r.cells().iter().any(|c| **c != Cell::Empty))
            .collect())
    }
}

/// Reads a list whose headings are known.
pub fn read_products(path: &Path) -> Result<Vec<Row>, SheetError> {
    let sheet = Sheet::read(path)?;
    sheet.products(&sheet.guess())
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
    mut rows: impl Iterator<Item = Result<(u32, Vec<Cell>), SheetError>>,
    typed: bool,
) -> Result<Sheet, SheetError> {
    let Some(first) = rows.next() else {
        return Err(SheetError::MissingColumns(vec!["nama", "harga"]));
    };
    let headings = first?
        .1
        .into_iter()
        .map(|cell| match cell {
            Cell::Text(text) => text,
            Cell::Number(n) => n.to_string(),
            Cell::Empty => String::new(),
        })
        .collect();
    let mut found = Vec::new();
    for row in rows {
        let row = row?;
        if row.1.iter().all(|c| *c == Cell::Empty) {
            continue;
        }
        if found.len() == MAX_ROWS {
            return Err(SheetError::TooManyRows);
        }
        found.push(row);
    }
    Ok(Sheet {
        headings,
        rows: found,
        typed,
    })
}

fn read_workbook(path: &Path) -> Result<Sheet, SheetError> {
    let mut book = open_workbook_auto(path).map_err(unreadable)?;
    let range = book
        .worksheet_range_at(0)
        .ok_or_else(|| unreadable("tidak ada lembar"))?
        .map_err(unreadable)?;
    let first = range.start().map_or(0, |(row, _)| row);
    let rows = range.rows().enumerate().map(|(i, cells)| {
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
    });
    collect(rows, true)
}

fn read_csv(path: &Path) -> Result<Sheet, SheetError> {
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
    let rows = reader.records().map(|record| {
        let record = record.map_err(unreadable)?;
        let line = record.position().map_or(0, |p| p.line() as u32);
        Ok((line, record.iter().map(text_cell).collect()))
    });
    collect(rows, false)
}
