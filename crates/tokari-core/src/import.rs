use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tokari_data::prices;
use tokari_data::products::{self, Code, Label, PackInput, ProductInput, ProductRow};
use tokari_data::stock::{self, By};
use tokari_data::{DataError, audit};
use tokari_domain::{
    Cell as Value, MAX_PRICE, Money, Qty, UnitCost, looks_like_barcode, normalize_barcode,
    parse_amount,
};
use tokari_sheet::{Cell, Field, Row, csv_bytes, products_bytes, template_bytes};

use crate::catalog::{MAX_PACK_SIZE, holds_barcode, product_input, unit_name};
use crate::files::write_new;
use crate::{Core, CoreError, Right, Session};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportAction {
    Add,
    Update {
        product_id: String,
        old_price: Money,
        /// Of the larger unit, if it had one.
        old_pack_price: Option<Money>,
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
    /// `None` leaves the larger unit as it is.
    pub pack: Option<PackInput>,
    pub extras: Extras,
    pub action: ImportAction,
}

/// What a file may say about a product besides its price. `None` leaves it as
/// it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extras {
    pub category: Option<String>,
    pub brand: Option<String>,
    pub shelf: Option<String>,
    /// In pieces.
    pub min_stock: Option<u32>,
    pub alias: Option<String>,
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

/// `typed` is whether text was entered as text, so that no digit went missing.
fn barcode(cell: &Cell, typed: bool) -> Result<Option<String>, &'static str> {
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
    let whole = typed && matches!(cell, Cell::Text(_));
    if !whole && text.len() == 11 && text.bytes().all(|b| b.is_ascii_digit()) {
        let restored = normalize_barcode(&format!("0{text}")).filter(|c| c.len() == 13);
        if restored.is_some() {
            return Ok(restored);
        }
    }
    Ok(normalize_barcode(&text))
}

/// Text with single spaces, whatever was typed.
fn words(cell: &Cell) -> String {
    let text = match cell {
        Cell::Empty => return String::new(),
        Cell::Text(text) => text.clone(),
        Cell::Number(n) => n.to_string(),
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn reason(e: CoreError) -> &'static str {
    match e {
        CoreError::InvalidInput(reason) => reason,
        _ => "Harga terlalu besar, paling banyak 1.000.000.000.",
    }
}

/// The larger unit of a row, with `base` as the name of the smallest.
fn pack(row: &Row, base: &str) -> Result<Option<PackInput>, &'static str> {
    if row.pack == Cell::Empty {
        let rest = [&row.pack_size, &row.pack_price, &row.pack_barcode];
        return match rest.iter().all(|c| **c == Cell::Empty) {
            true => Ok(None),
            false => Err("Nama satuan besar kosong, padahal kolom lainnya diisi."),
        };
    }
    let name = words(&row.pack);
    let name = unit_name(&name).map_err(reason)?;
    if name.eq_ignore_ascii_case(base) {
        return Err("Satuan besar tidak boleh bernama sama dengan satuan dasar.");
    }
    let size = amount(&row.pack_size)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| (2..=MAX_PACK_SIZE).contains(n))
        .ok_or("Isi satuan besar harus 2 sampai 10.000.")?;
    let price = price(&row.pack_price).map_err(|_| "Harga satuan besar tidak terbaca.")?;
    if price.0 > MAX_PRICE {
        return Err("Harga terlalu besar, paling banyak 1.000.000.000.");
    }
    Ok(Some(PackInput {
        name: name.into(),
        size,
        price,
        barcode: barcode(&row.pack_barcode, row.typed)?,
    }))
}

/// Everything in the shop that rows are compared with.
struct Known {
    products: HashMap<String, ProductRow>,
    /// Which product a barcode belongs to, and whether to its smallest unit.
    codes: HashMap<String, (String, bool)>,
    names: HashMap<String, Vec<String>>,
    /// Spelling in use by label and lower case.
    labels: HashMap<(u8, String), String>,
}

impl Known {
    fn new(products: Vec<ProductRow>, codes: Vec<Code>) -> Known {
        let mut names: HashMap<String, Vec<String>> = HashMap::new();
        let mut labels = HashMap::new();
        for p in &products {
            let same = names.entry(p.name.to_lowercase()).or_default();
            same.push(p.product_id.clone());
            for (kind, text) in [&p.details.category, &p.details.brand, &p.details.shelf]
                .into_iter()
                .enumerate()
            {
                labels
                    .entry((kind as u8, text.to_lowercase()))
                    .or_insert_with(|| text.clone());
            }
        }
        Known {
            products: products
                .into_iter()
                .map(|p| (p.product_id.clone(), p))
                .collect(),
            codes: codes
                .into_iter()
                .map(|c| (c.barcode, (c.product_id, c.is_base)))
                .collect(),
            names,
            labels,
        }
    }

    /// A label as it is already spelled, by its place among [`Label`]s.
    fn label(&mut self, kind: Label, cell: &Cell) -> Result<Option<String>, &'static str> {
        let text = words(cell);
        if text.is_empty() {
            return Ok(None);
        }
        if text.chars().count() > 40 {
            return Err("Kategori, merek, dan rak paling banyak 40 huruf.");
        }
        let key = (kind as u8, text.to_lowercase());
        Ok(Some(self.labels.entry(key).or_insert(text).clone()))
    }

    fn extras(&mut self, row: &Row) -> Result<Extras, &'static str> {
        let alias = words(&row.alias);
        if alias.chars().count() > 100 || holds_barcode(&alias) {
            return Err("Alias paling banyak 100 huruf dan tidak memuat barcode.");
        }
        Ok(Extras {
            category: self.label(Label::Category, &row.category)?,
            brand: self.label(Label::Brand, &row.brand)?,
            shelf: self.label(Label::Shelf, &row.shelf)?,
            min_stock: opening_stock(&row.min_stock)
                .map_err(|_| "Stok minimum tidak terbaca. Isi jumlah pcs.")?,
            alias: Some(alias).filter(|a| !a.is_empty()),
        })
    }
}

/// What earlier rows of the file have claimed.
#[derive(Default)]
struct Taken {
    codes: HashSet<String>,
    names: HashSet<String>,
    products: HashSet<String>,
}

const SAME_NAME: &str = "Nama sama dengan baris lain. Ganti namanya atau isi barcode.";

/// Which product a row is about. `None` for a new one, and an inner `None` for
/// one that is there but cannot be told apart.
fn target(
    known: &Known,
    taken: &Taken,
    name: &str,
    code: Option<&str>,
    update: bool,
) -> Result<Option<Option<String>>, &'static str> {
    let named = known.names.get(name).map_or(&[][..], Vec::as_slice);
    if let Some(code) = code {
        return match known.codes.get(code) {
            Some((_, false)) => Err("Barcode ini sudah dipakai satuan besar sebuah barang."),
            Some((id, true)) if taken.products.contains(id) => {
                Err("Barang ini sudah ada di baris lain di berkas ini.")
            }
            Some((id, true)) => Ok(Some(Some(id.clone()))),
            // A product first entered without its barcode is the same one.
            None => Ok(named
                .iter()
                .find(|id| !taken.products.contains(*id) && known.products[*id].barcode.is_none())
                .map(|id| Some(id.clone()))),
        };
    }
    match named {
        [] if taken.names.contains(name) => Err(SAME_NAME),
        [] => Ok(None),
        [one] if taken.products.contains(one) => Err(SAME_NAME),
        [one] => Ok(Some(Some(one.clone()))),
        _ if update => Err("Nama ini dipakai beberapa barang. Isi barcodenya."),
        _ => Ok(Some(None)),
    }
}

/// What a row does, or why it cannot be used.
fn decide(
    known: &mut Known,
    taken: &mut Taken,
    row: &Row,
    update: bool,
) -> Result<ImportItem, &'static str> {
    if row.extra {
        return Err("Jumlah kolom melebihi judulnya. Periksa koma di dalam harga atau nama.");
    }
    if row.cells().into_iter().any(is_formula_error) {
        return Err("Ada sel berisi galat rumus Excel, misalnya #N/A.");
    }
    let name = words(&row.name);
    let code = barcode(&row.barcode, row.typed)?;
    let lower = name.to_lowercase();
    if code.as_ref().is_some_and(|c| taken.codes.contains(c)) {
        return Err("Barcode sama dengan baris lain di berkas ini.");
    }
    let found = target(known, taken, &lower, code.as_deref(), update)?;
    let old = found.as_ref().and_then(Option::as_ref);
    let old = old.map(|id| known.products[id].clone());
    let price = match (price(&row.price), &old) {
        // An odd price that is already in use is meant.
        (Err(_), Some(old)) if amount(&row.price) == Some(old.price.0) => old.price,
        (price, _) => price?,
    };
    let mut input = product_input(&name, price, code.as_deref().unwrap_or("")).map_err(reason)?;
    let base = old.as_ref().map_or("pcs", |p| &p.unit_name).to_string();
    let mut pack = pack(row, &base)?;
    let extras = known.extras(row)?;
    if let Some(code) = pack.as_ref().and_then(|p| p.barcode.as_ref()) {
        let own = old.as_ref().and_then(|p| p.pack.as_ref()?.barcode.as_ref());
        if input.barcode.as_ref() == Some(code) || taken.codes.contains(code) {
            return Err("Barcode satuan besar sama dengan barcode lain di berkas ini.");
        }
        if own != Some(code) && known.codes.contains_key(code) {
            return Err("Barcode satuan besar sudah dipakai barang lain.");
        }
    }
    let action = match (&old, found.is_some()) {
        (None, false) => ImportAction::Add,
        (None, true) => ImportAction::Skip,
        (Some(old), _) => {
            // One of its other barcodes, or none, leaves the main one alone.
            let other = |c: &String| known.codes.contains_key(c);
            if input.barcode.as_ref().is_none_or(other) {
                input.barcode = old.barcode.clone();
            }
            if let (Some(new), Some(had)) = (&mut pack, &old.pack)
                && new.barcode.is_none()
            {
                new.barcode = had.barcode.clone();
            }
            let same_pack = pack.as_ref().is_none_or(|new| {
                old.pack.as_ref().is_some_and(|had| {
                    (&had.name, had.size, had.price, &had.barcode)
                        == (&new.name, new.size, new.price, &new.barcode)
                })
            });
            let kept = |new: &Option<String>, had: &String| new.as_ref().is_none_or(|n| n == had);
            let same = (&old.name, old.price, &old.barcode)
                == (&input.name, input.price, &input.barcode)
                && same_pack
                && kept(&extras.category, &old.details.category)
                && kept(&extras.brand, &old.details.brand)
                && kept(&extras.shelf, &old.details.shelf)
                && kept(&extras.alias, &old.alias)
                && extras
                    .min_stock
                    .is_none_or(|n| Qty::units(n) == old.min_stock);
            match update && !same {
                true => ImportAction::Update {
                    product_id: old.product_id.clone(),
                    old_price: old.price,
                    old_pack_price: old.pack.as_ref().map(|p| p.price),
                },
                false => ImportAction::Skip,
            }
        }
    };
    // Stock and cost only mean something for goods that are new.
    let (stock, cost) = match action {
        ImportAction::Add => (opening_stock(&row.stock)?, cost(&row.cost)?),
        _ => (None, None),
    };
    // Only a row that will be used stands in the way of others.
    taken.codes.extend(code);
    taken
        .codes
        .extend(pack.as_ref().and_then(|p| p.barcode.clone()));
    taken.products.extend(old.map(|p| p.product_id));
    taken.names.insert(lower);
    Ok(ImportItem {
        row: row.number,
        name: input.name,
        price: input.price,
        barcode: input.barcode,
        stock,
        cost,
        pack,
        extras,
        action,
    })
}

fn plan(existing: Vec<ProductRow>, codes: Vec<Code>, rows: &[Row], update: bool) -> ImportPlan {
    let mut known = Known::new(existing, codes);
    let mut taken = Taken::default();
    let mut plan = ImportPlan::default();
    for row in rows {
        match decide(&mut known, &mut taken, row, update) {
            Ok(item) => plan.items.push(item),
            Err(reason) => plan.failures.push(ImportFailure {
                row: row.number,
                reason,
            }),
        }
    }
    plan
}

/// Writes what a row says about a product besides its price.
fn set_extras(
    conn: &tokari_data::Connection,
    product_id: &str,
    extras: &Extras,
) -> Result<(), DataError> {
    if extras.category.is_some() || extras.brand.is_some() || extras.shelf.is_some() {
        let mut details = products::get(conn, product_id)?.details;
        let take = |to: &mut String, from: &Option<String>| {
            if let Some(text) = from {
                text.clone_into(to);
            }
        };
        take(&mut details.category, &extras.category);
        take(&mut details.brand, &extras.brand);
        take(&mut details.shelf, &extras.shelf);
        products::set_details(conn, product_id, &details)?;
    }
    if let Some(n) = extras.min_stock {
        products::set_min_stock(conn, product_id, Qty::units(n))?;
    }
    if let Some(alias) = &extras.alias {
        products::set_alias(conn, product_id, alias)?;
    }
    Ok(())
}

impl Core {
    /// What importing `rows` would do. Saves nothing.
    pub fn plan_import(
        &self,
        rows: &[Row],
        update_existing: bool,
    ) -> Result<ImportPlan, CoreError> {
        let c = self.db.read();
        let (all, codes) = (products::all(c)?, products::codes(c)?);
        Ok(plan(all, codes, rows, update_existing))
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
        self.not_in_practice()?;
        self.allow(s, Right::ChangePrice)?;
        let now = self.clock.now();
        let by = By {
            user_id: &s.user_id,
            now,
        };
        let done = self.db.write(|c| -> Result<ImportPlan, DataError> {
            let (all, codes) = (products::all(c)?, products::codes(c)?);
            let plan = plan(all, codes, rows, update_existing);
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
                        if item.pack.is_some() {
                            products::set_pack(c, &id, item.pack.as_ref())?;
                        }
                        set_extras(c, &id, &item.extras)?;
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
                            if item.pack.is_some() {
                                // Out of the way first, so that the barcodes of
                                // the two units can be exchanged.
                                let bare = ProductInput {
                                    barcode: None,
                                    ..input.clone()
                                };
                                products::update(c, product_id, &bare, now)?;
                                products::set_pack(c, product_id, item.pack.as_ref())?;
                            }
                            products::update(c, product_id, &input, now)
                        })?;
                        set_extras(c, product_id, &item.extras)?;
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

    /// Writes every product as a workbook that can be changed and imported
    /// again. Costs are left out for those who may not see them.
    pub fn export_products(&self, s: &Session, dir: &Path) -> Result<PathBuf, CoreError> {
        self.allow(s, Right::ChangePrice)?;
        let costs = self.may(s, Right::SeeCost);
        let text = |text: &str| match text {
            "" => Value::Empty,
            text => Value::text(text),
        };
        let mut all = products::all(self.db.read())?;
        all.sort_by_cached_key(|p| p.name.to_lowercase());
        let rows: Vec<_> = all
            .iter()
            .map(|p| {
                let pack = p.pack.as_ref();
                Field::ALL.map(|field| match field {
                    Field::Name => text(&p.name),
                    Field::Price => Value::Money(p.price),
                    Field::Barcode => text(p.barcode.as_deref().unwrap_or("")),
                    Field::Stock if p.tracked => Value::Qty(p.stock),
                    Field::Cost if costs => {
                        p.average.map_or(Value::Empty, |a| Value::Money(a.rupiah()))
                    }
                    Field::Stock | Field::Cost => Value::Empty,
                    Field::Pack => text(pack.map_or("", |k| &k.name)),
                    Field::PackSize => pack.map_or(Value::Empty, |k| Value::Count(k.size.into())),
                    Field::PackPrice => pack.map_or(Value::Empty, |k| Value::Money(k.price)),
                    Field::PackBarcode => {
                        text(pack.and_then(|k| k.barcode.as_deref()).unwrap_or(""))
                    }
                    Field::Category => text(&p.details.category),
                    Field::Brand => text(&p.details.brand),
                    Field::Shelf => text(&p.details.shelf),
                    Field::MinStock if p.min_stock.0 > 0 => Value::Qty(p.min_stock),
                    Field::MinStock => Value::Empty,
                    Field::Alias => text(&p.alias),
                })
            })
            .collect();
        let bytes =
            products_bytes(&rows).map_err(|_| CoreError::File("Excel tidak bisa dibuat".into()))?;
        let name = format!("daftar-barang-{}", self.today().format("%Y-%m-%d"));
        write_new(dir, &name, "xlsx", &bytes)
    }

    /// Writes an empty workbook with the columns an import expects.
    pub fn save_template(&self, dir: &Path) -> Result<PathBuf, CoreError> {
        let bytes =
            template_bytes().map_err(|_| CoreError::File("templat tidak bisa dibuat".into()))?;
        write_new(dir, "templat-barang", "xlsx", &bytes)
    }
}
