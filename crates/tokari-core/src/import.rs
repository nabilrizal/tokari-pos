use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tokari_data::prices;
use tokari_data::products::{self, ProductInput, ProductRow};
use tokari_data::stock::{self, By};
use tokari_data::{DataError, audit};
use tokari_domain::{
    MAX_PRICE, Money, Qty, UnitCost, looks_like_barcode, normalize_barcode, parse_amount,
};
use tokari_sheet::{Cell, Row, csv_bytes, template_bytes};

use crate::catalog::product_input;
use crate::files::write_new;
use crate::{Core, CoreError, Right, Session};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportAction {
    Add,
    Update {
        product_id: String,
        old_price: Money,
    },
    /// Already there, and nothing to change.
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportItem {
    pub row: u32,
    pub name: String,
    pub price: Money,
    pub barcode: Option<String>,
    /// Opening stock in pieces, for a new product.
    pub stock: Option<u32>,
    /// What a piece cost, for a new product.
    pub cost: Option<Money>,
    pub action: ImportAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportFailure {
    pub row: u32,
    pub reason: &'static str,
}

#[derive(Debug, Clone, Default)]
pub struct ImportPlan {
    pub items: Vec<ImportItem>,
    pub failures: Vec<ImportFailure>,
}

/// Above the selling price, or so low that zeros or a unit went missing.
pub fn unlikely_cost(cost: Money, price: Money) -> bool {
    cost > price || cost.0 * 20 < price.0
}

impl ImportPlan {
    fn count(&self, wanted: fn(&ImportAction) -> bool) -> usize {
        self.items.iter().filter(|i| wanted(&i.action)).count()
    }

    /// Accepted prices so low that a spreadsheet may have dropped three zeros:
    /// English Excel stores a typed `250.000` as 250.
    pub fn low_prices(&self) -> impl Iterator<Item = &ImportItem> {
        self.items
            .iter()
            .filter(|i| i.action != ImportAction::Skip && i.price.0 < 1000)
    }

    /// New goods that would sell at a loss, or whose cost looks like it lost
    /// three zeros.
    pub fn doubtful_costs(&self) -> impl Iterator<Item = &ImportItem> {
        self.items.iter().filter(|i| {
            i.action == ImportAction::Add && i.cost.is_some_and(|c| unlikely_cost(c, i.price))
        })
    }

    pub fn added(&self) -> usize {
        self.count(|a| matches!(a, ImportAction::Add))
    }

    pub fn updated(&self) -> usize {
        self.count(|a| matches!(a, ImportAction::Update { .. }))
    }

    pub fn skipped(&self) -> usize {
        self.count(|a| matches!(a, ImportAction::Skip))
    }
}

/// A whole number that a spreadsheet can hold exactly.
fn whole(n: f64) -> Option<i64> {
    (n.fract() == 0.0 && (0.0..1e15).contains(&n)).then_some(n as i64)
}

/// Lower than any price in a shop; more likely a typed `25.000` stored as 25.
const LOWEST_PRICE: i64 = 100;
const MAX_STOCK: u32 = 1_000_000;

/// `#N/A` and the like, left by a formula that failed.
fn is_formula_error(cell: &Cell) -> bool {
    const ERRORS: [&str; 7] = [
        "#N/A", "#REF!", "#VALUE!", "#NAME?", "#DIV/0!", "#NUM!", "#NULL!",
    ];
    matches!(cell, Cell::Text(t) if ERRORS.contains(&t.as_str()))
}

/// Whole rupiah from a cell, however people and Excel write it.
fn amount(cell: &Cell) -> Option<i64> {
    match cell {
        Cell::Empty => None,
        // Formulas leave results such as 3850.0000000000005.
        Cell::Number(n) if (n - n.round()).abs() < 1e-6 => whole(n.round()),
        Cell::Number(_) => None,
        Cell::Text(text) => {
            let text = text.trim();
            let text = match text.get(..2) {
                Some(rp) if rp.eq_ignore_ascii_case("rp") => &text[2..],
                _ => text,
            };
            let text = text.trim_start_matches('.').trim();
            let text = [",00", ".00", ",-"]
                .iter()
                .find_map(|end| text.strip_suffix(end))
                .unwrap_or(text);
            parse_amount(text)
        }
    }
}

fn price(cell: &Cell) -> Result<Money, &'static str> {
    if *cell == Cell::Empty {
        return Err("Harga kosong.");
    }
    match amount(cell) {
        Some(0) => Err("Harga 0. Isi harga jualnya."),
        Some(n) if n < LOWEST_PRICE => {
            Err("Harga di bawah Rp 100. Mungkin 25.000 terbaca sebagai 25. Isi 25000.")
        }
        Some(n) => Ok(Money(n)),
        None => Err("Harga tidak terbaca. Isi angka saja, contoh 3500."),
    }
}

fn cost(cell: &Cell) -> Result<Option<Money>, &'static str> {
    // The price of a box divided by what is in it is seldom whole.
    let read = match cell {
        Cell::Number(n) => whole(n.round()),
        _ => amount(cell),
    };
    match (cell, read) {
        (Cell::Empty, _) | (_, Some(0)) => Ok(None),
        (_, Some(n)) if n <= MAX_PRICE => Ok(Some(Money(n))),
        _ => Err("Modal tidak terbaca. Isi angka saja, contoh 2750."),
    }
}

fn opening_stock(cell: &Cell) -> Result<Option<u32>, &'static str> {
    if *cell == Cell::Empty {
        return Ok(None);
    }
    amount(cell)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n <= MAX_STOCK)
        .map(Some)
        .ok_or("Stok tidak terbaca. Isi jumlah pcs, 0 sampai 1.000.000.")
}

/// `8,99E+12`: what Excel leaves of a long number, with digits already lost.
fn is_scientific(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    let Some((digits, exponent)) = upper.split_once("E+") else {
        return false;
    };
    let number = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
    number(digits)
        && digits
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        && !exponent.is_empty()
        && exponent.bytes().all(|b| b.is_ascii_digit())
}

const CUT_BY_EXCEL: &str =
    "Barcode terpotong oleh Excel. Format kolomnya sebagai teks, lalu isi ulang.";

fn barcode(cell: &Cell) -> Result<Option<String>, &'static str> {
    let text = match cell {
        Cell::Empty => return Ok(None),
        Cell::Number(n) => {
            let text = whole(*n)
                .ok_or("Barcode bukan angka bulat. Format kolomnya sebagai teks.")?
                .to_string();
            // What is left once `8,99276E+12` has been saved as a number.
            if (12..=14).contains(&text.len())
                && text.ends_with("00000")
                && !looks_like_barcode(&text)
            {
                return Err(CUT_BY_EXCEL);
            }
            text
        }
        Cell::Text(text) if is_scientific(text) => {
            return Err(CUT_BY_EXCEL);
        }
        // A dash or a dot stands for "none".
        Cell::Text(text) if !text.contains(char::is_alphanumeric) => return Ok(None),
        Cell::Text(text) => text.clone(),
    };
    // A spreadsheet drops the zero that starts a UPC. Eleven digits is no
    // barcode format, so a valid check digit settles it.
    if text.len() == 11 && text.bytes().all(|b| b.is_ascii_digit()) {
        let restored = normalize_barcode(&format!("0{text}")).filter(|c| c.len() == 13);
        if restored.is_some() {
            return Ok(restored);
        }
    }
    Ok(normalize_barcode(&text))
}

type Checked = (ProductInput, Option<u32>, Option<Money>);

fn check(row: &Row) -> Result<Checked, &'static str> {
    if row.extra {
        return Err("Jumlah kolom melebihi judulnya. Periksa koma di dalam harga atau nama.");
    }
    if [&row.name, &row.price, &row.barcode, &row.stock, &row.cost]
        .into_iter()
        .any(is_formula_error)
    {
        return Err("Ada sel berisi galat rumus Excel, misalnya #N/A.");
    }
    let name = match &row.name {
        Cell::Empty => "",
        Cell::Text(text) => text,
        Cell::Number(n) => &n.to_string(),
    };
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let code = barcode(&row.barcode)?;
    let input = product_input(&name, price(&row.price)?, code.as_deref().unwrap_or("")).map_err(
        |e| match e {
            CoreError::InvalidInput(reason) => reason,
            _ => "Harga terlalu besar, paling banyak 1.000.000.000.",
        },
    )?;
    Ok((input, opening_stock(&row.stock)?, cost(&row.cost)?))
}

fn plan(existing: Vec<ProductRow>, rows: &[Row], update: bool) -> ImportPlan {
    let names: HashSet<String> = existing.iter().map(|p| p.name.to_lowercase()).collect();
    let packs: HashSet<String> = existing
        .iter()
        .filter_map(|p| p.pack.as_ref()?.barcode.clone())
        .collect();
    let mut by_barcode = HashMap::new();
    let mut without_barcode = HashMap::new();
    for product in existing {
        match &product.barcode {
            Some(code) => by_barcode.insert(code.clone(), product),
            None => without_barcode.insert(product.name.to_lowercase(), product),
        };
    }
    let mut in_file = HashSet::new();
    let mut names_in_file = HashSet::new();
    let mut plan = ImportPlan::default();
    for row in rows {
        let decided = check(row).and_then(|(input, stock, cost)| {
            let name = input.name.to_lowercase();
            let action = match &input.barcode {
                Some(code) if !in_file.insert(code.clone()) => {
                    return Err("Barcode sama dengan baris lain di berkas ini.");
                }
                Some(code) if packs.contains(code) => {
                    return Err("Barcode ini sudah dipakai satuan besar sebuah barang.");
                }
                // A product first entered without its barcode is the same one.
                Some(code) => match by_barcode
                    .remove(code)
                    .or_else(|| without_barcode.remove(&name))
                {
                    Some(p)
                        if update
                            && (p.name != input.name
                                || p.price != input.price
                                || p.barcode != input.barcode) =>
                    {
                        ImportAction::Update {
                            product_id: p.product_id,
                            old_price: p.price,
                        }
                    }
                    Some(_) => ImportAction::Skip,
                    None => ImportAction::Add,
                },
                None if names.contains(&name) => ImportAction::Skip,
                None if names_in_file.contains(&name) => {
                    return Err("Nama sama dengan baris lain. Ganti namanya atau isi barcode.");
                }
                None => ImportAction::Add,
            };
            names_in_file.insert(name);
            Ok(ImportItem {
                row: row.number,
                name: input.name,
                price: input.price,
                barcode: input.barcode,
                stock,
                cost,
                action,
            })
        });
        match decided {
            Ok(item) => plan.items.push(item),
            Err(reason) => plan.failures.push(ImportFailure {
                row: row.number,
                reason,
            }),
        }
    }
    plan
}

impl Core {
    /// What importing `rows` would do. Saves nothing.
    pub fn plan_import(
        &self,
        rows: &[Row],
        update_existing: bool,
    ) -> Result<ImportPlan, CoreError> {
        Ok(plan(products::all(self.db.read())?, rows, update_existing))
    }

    /// Saves every row that passes, or none if saving fails. Products may have
    /// changed since the preview, so the plan is made again here.
    pub fn run_import(
        &mut self,
        s: &Session,
        file_name: &str,
        rows: &[Row],
        update_existing: bool,
    ) -> Result<ImportPlan, CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let done = self.db.write(|c| -> Result<ImportPlan, DataError> {
            let plan = plan(products::all(c)?, rows, update_existing);
            for item in &plan.items {
                let input = ProductInput {
                    name: item.name.clone(),
                    price: item.price,
                    barcode: item.barcode.clone(),
                };
                match &item.action {
                    ImportAction::Skip => {}
                    ImportAction::Add => {
                        let id = products::insert(c, &input, now)?.product_id;
                        let cost = item.cost.map(|m| UnitCost::per_base(m, 1)).transpose()?;
                        match (item.stock, cost) {
                            (Some(n), cost) => {
                                stock::receive(c, &id, Qty::units(n), cost, by)?;
                            }
                            (None, Some(cost)) => stock::set_cost(c, &id, cost, "Impor", by)?,
                            (None, None) => {}
                        }
                    }
                    ImportAction::Update { product_id, .. } => {
                        let old = products::price_of(c, product_id)?.0;
                        prices::tracked(c, product_id, by, || {
                            products::update(c, product_id, &input, now)
                        })?;
                        let detail =
                            format!("{product_id} {} price={old} -> {}", item.name, item.price.0);
                        audit::append(c, now, Some(&s.user_id), "product.updated", Some(&detail))?;
                    }
                }
            }
            let detail = format!(
                "{file_name} added={} updated={} skipped={} failed={}",
                plan.added(),
                plan.updated(),
                plan.skipped(),
                plan.failures.len()
            );
            audit::append(c, now, Some(&s.user_id), "product.imported", Some(&detail))?;
            Ok(plan)
        })?;
        Ok(done)
    }

    /// Writes the rows that failed, with why, as CSV.
    pub fn save_failures(&self, plan: &ImportPlan, dir: &Path) -> Result<PathBuf, CoreError> {
        let mut rows = vec![vec!["baris".to_string(), "alasan".to_string()]];
        rows.extend(
            plan.failures
                .iter()
                .map(|f| vec![f.row.to_string(), f.reason.to_string()]),
        );
        write_new(dir, "impor-gagal", "csv", &csv_bytes(&rows))
    }

    /// Writes an empty workbook with the columns an import expects.
    pub fn save_template(&self, dir: &Path) -> Result<PathBuf, CoreError> {
        let bytes =
            template_bytes().map_err(|_| CoreError::File("templat tidak bisa dibuat".into()))?;
        write_new(dir, "templat-barang", "xlsx", &bytes)
    }
}
