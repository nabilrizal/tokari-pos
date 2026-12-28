use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tokari_data::products::{self, ProductInput, ProductRow};
use tokari_data::{DataError, audit};
use tokari_domain::{Money, looks_like_barcode, normalize_barcode, parse_amount};
use tokari_sheet::{Cell, Row, csv_bytes, template_bytes};

use crate::catalog::product_input;
use crate::files::write_new;
use crate::{Core, CoreError, Session};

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

/// `#N/A` and the like, left by a formula that failed.
fn is_formula_error(cell: &Cell) -> bool {
    const ERRORS: [&str; 7] = [
        "#N/A", "#REF!", "#VALUE!", "#NAME?", "#DIV/0!", "#NUM!", "#NULL!",
    ];
    matches!(cell, Cell::Text(t) if ERRORS.contains(&t.as_str()))
}

fn price(cell: &Cell) -> Result<Money, &'static str> {
    let amount = match cell {
        Cell::Empty => return Err("Harga kosong."),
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
    };
    match amount {
        Some(0) => Err("Harga 0. Isi harga jualnya."),
        Some(n) if n < LOWEST_PRICE => {
            Err("Harga di bawah Rp 100. Mungkin 25.000 terbaca sebagai 25. Isi 25000.")
        }
        Some(n) => Ok(Money(n)),
        None => Err("Harga tidak terbaca. Isi angka saja, contoh 3500."),
    }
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

fn check(row: &Row) -> Result<ProductInput, &'static str> {
    if row.extra {
        return Err("Jumlah kolom melebihi judulnya. Periksa koma di dalam harga atau nama.");
    }
    if [&row.name, &row.price, &row.barcode]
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
    product_input(&name, price(&row.price)?, code.as_deref().unwrap_or("")).map_err(|e| match e {
        CoreError::InvalidInput(reason) => reason,
        _ => "Harga terlalu besar, paling banyak 1.000.000.000.",
    })
}

fn plan(existing: Vec<ProductRow>, rows: &[Row], update: bool) -> ImportPlan {
    let names: HashSet<String> = existing.iter().map(|p| p.name.to_lowercase()).collect();
    let by_barcode: HashMap<String, ProductRow> = existing
        .into_iter()
        .filter_map(|p| Some((p.barcode.clone()?, p)))
        .collect();
    let mut in_file = HashSet::new();
    let mut names_in_file = HashSet::new();
    let mut plan = ImportPlan::default();
    for row in rows {
        let input = match check(row) {
            Ok(input) => input,
            Err(reason) => {
                plan.failures.push(ImportFailure {
                    row: row.number,
                    reason,
                });
                continue;
            }
        };
        let action = match &input.barcode {
            Some(code) if !in_file.insert(code.clone()) => {
                plan.failures.push(ImportFailure {
                    row: row.number,
                    reason: "Barcode sama dengan baris lain di berkas ini.",
                });
                continue;
            }
            Some(code) => match by_barcode.get(code) {
                Some(p) if update && (p.name != input.name || p.price != input.price) => {
                    ImportAction::Update {
                        product_id: p.product_id.clone(),
                        old_price: p.price,
                    }
                }
                Some(_) => ImportAction::Skip,
                None => ImportAction::Add,
            },
            None if names.contains(&input.name.to_lowercase()) => ImportAction::Skip,
            None if names_in_file.contains(&input.name.to_lowercase()) => {
                plan.failures.push(ImportFailure {
                    row: row.number,
                    reason: "Nama sama dengan baris lain di berkas ini. Beri nama berbeda atau isi barcode.",
                });
                continue;
            }
            None => ImportAction::Add,
        };
        names_in_file.insert(input.name.to_lowercase());
        plan.items.push(ImportItem {
            row: row.number,
            name: input.name,
            price: input.price,
            barcode: input.barcode,
            action,
        });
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
        let now = self.clock.now();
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
                        products::insert(c, &input, now)?;
                    }
                    ImportAction::Update { product_id, .. } => {
                        let old = products::price_of(c, product_id)?.0;
                        products::update(c, product_id, &input, now)?;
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
