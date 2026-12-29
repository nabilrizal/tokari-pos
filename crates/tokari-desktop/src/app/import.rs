//! Importing products from a spreadsheet: preview, then confirm.

use std::path::Path;

use tokari_core::{CoreError, ImportAction, ImportPlan, Session};
use tokari_domain::format_rupiah;
use tokari_sheet::{Field, MAX_ROWS, Row, Sheet, SheetError};

use super::form::{Form, FormKind, pick};
use super::goods::{column_letter, repeated};
use super::{App, Dialog, Intent};

/// Fields asked for when the headings are not known. The others are found by
/// their heading or not at all.
const ASKED: [(Field, &str); 8] = [
    (Field::Name, "Nama barang"),
    (Field::Price, "Harga jual"),
    (Field::Barcode, "Barcode"),
    (Field::Stock, "Stok awal"),
    (Field::Cost, "Modal"),
    (Field::Category, "Kategori"),
    (Field::Brand, "Merek"),
    (Field::Shelf, "Rak"),
];
const NEEDED: &str = "Pilih kolomnya";
const NONE: &str = "Tidak ada";

pub(super) struct Pending {
    file: String,
    rows: Vec<Row>,
    plan: ImportPlan,
    update: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportView {
    pub file: String,
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
    /// Row in the file and what is wrong with it.
    pub failures: Vec<(u32, String)>,
    /// Accepted rows worth a look: changed prices, and very low ones.
    pub changes: Vec<(u32, String)>,
    pub update_existing: bool,
}

fn explain(e: SheetError) -> CoreError {
    CoreError::Refused(match e {
        SheetError::Unreadable(cause) => {
            format!("Berkas tidak bisa dibaca. Bila sedang dibuka di Excel, tutup dulu. ({cause})")
        }
        SheetError::MissingColumns(names) => format!(
            "Kolom {} tidak ada di baris pertama. Pakai templat supaya judulnya tepat.",
            names.join(" dan ")
        ),
        SheetError::TooManyRows => {
            format!("Berkas lebih dari {MAX_ROWS} baris. Bagi menjadi beberapa berkas.")
        }
    })
}

fn changes(plan: &ImportPlan) -> Vec<(u32, String)> {
    let low = plan.low_prices().map(|i| {
        let price = format_rupiah(i.price);
        (
            i.row,
            format!("{}: harga hanya {price}, periksa lagi", i.name),
        )
    });
    let changed = plan.items.iter().filter_map(|i| match i.action {
        ImportAction::Update { old_price, .. } if old_price != i.price => {
            let (old, new) = (format_rupiah(old_price), format_rupiah(i.price));
            Some((i.row, format!("{}: {old} → {new}", i.name)))
        }
        _ => None,
    });
    let packs = plan
        .items
        .iter()
        .filter_map(|i| match (&i.action, &i.pack) {
            (
                ImportAction::Update {
                    old_pack_price: Some(old),
                    ..
                },
                Some(pack),
            ) if *old != pack.price => {
                let (old, new) = (format_rupiah(*old), format_rupiah(pack.price));
                Some((
                    i.row,
                    format!("{} per {}: {old} → {new}", i.name, pack.name),
                ))
            }
            _ => None,
        });
    let costs = plan.doubtful_costs().filter_map(|i| {
        let (cost, price) = (format_rupiah(i.cost?), format_rupiah(i.price));
        Some((
            i.row,
            format!("{}: modal {cost}, harga jual {price}, periksa lagi", i.name),
        ))
    });
    low.chain(changed).chain(packs).chain(costs).collect()
}

impl App {
    pub(super) fn read_import(&mut self, path: &Path) -> Result<(), CoreError> {
        let sheet = Sheet::read(path).map_err(explain)?;
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match sheet.products(&sheet.guess()) {
            Err(SheetError::MissingColumns(_))
                if sheet.headings().iter().any(|h| !h.is_empty()) =>
            {
                self.ask_columns(file, sheet);
                Ok(())
            }
            rows => self.preview_import(file, rows.map_err(explain)?),
        }
    }

    fn ask_columns(&mut self, file: String, sheet: Sheet) {
        let names: Vec<String> = sheet
            .headings()
            .iter()
            .enumerate()
            .map(|(i, name)| match name.as_str() {
                "" => format!("{}: tanpa judul", column_letter(i)),
                name => format!("{}: {name}", column_letter(i)),
            })
            .collect();
        let guess = sheet.guess();
        let fields = ASKED
            .iter()
            .map(|(field, label)| {
                let needed = matches!(field, Field::Name | Field::Price);
                let mut options = vec![if needed { NEEDED } else { NONE }.to_string()];
                options.extend(names.iter().cloned());
                pick(label, options, guess.get(*field).map_or(0, |i| i + 1))
            })
            .collect();
        let title = format!("Kolom di {file}");
        self.ask_form(
            Form::new(FormKind::Columns { file, sheet }, title, fields, "Lanjut")
                .hint("Judul kolomnya belum dikenal. Pilih dengan panah kiri dan kanan."),
        );
    }

    pub(super) fn submit_columns(
        &mut self,
        file: String,
        sheet: Sheet,
        chosen: &[String],
    ) -> Result<(), CoreError> {
        let mut columns = sheet.guess();
        let mut used = Vec::new();
        for ((field, _), (choice, asked)) in ASKED.iter().zip(chosen.iter().zip(&self.form.fields))
        {
            let at = asked.options.iter().position(|o| o == choice);
            let column = at.and_then(|i| i.checked_sub(1));
            columns.set(*field, column);
            used.extend(column);
        }
        if columns.get(Field::Name).is_none() || columns.get(Field::Price).is_none() {
            return Err(CoreError::InvalidInput(
                "Pilih kolom untuk nama barang dan harga jual.",
            ));
        }
        if repeated(&used) {
            return Err(CoreError::InvalidInput(
                "Ada satu kolom yang dipilih dua kali.",
            ));
        }
        let rows = sheet.products(&columns).map_err(explain)?;
        self.preview_import(file, rows)
    }

    fn preview_import(&mut self, file: String, rows: Vec<Row>) -> Result<(), CoreError> {
        if rows.is_empty() {
            return Err(CoreError::InvalidInput("Berkas tidak berisi barang."));
        }
        self.import = Some(Pending {
            file,
            plan: self.core.plan_import(&rows, false)?,
            rows,
            update: false,
        });
        self.dialog = Dialog::Import;
        Ok(())
    }

    pub(super) fn import_dialog(&mut self, s: &Session, intent: Intent) -> Result<(), CoreError> {
        let Some(import) = &mut self.import else {
            self.dialog = Dialog::None;
            return Ok(());
        };
        match intent {
            Intent::Escape => {
                self.import = None;
                self.dialog = Dialog::None;
            }
            Intent::SetImportUpdate(update) => {
                import.plan = self.core.plan_import(&import.rows, update)?;
                import.update = update;
            }
            Intent::SaveImportFailures => {
                let plan = import.plan.clone();
                let path = self.core.save_failures(&plan, &self.output_dir())?;
                self.notice = format!("Daftar disimpan: {}", path.display());
            }
            Intent::ConfirmImport => self.run_import(s)?,
            _ => {}
        }
        Ok(())
    }

    fn run_import(&mut self, s: &Session) -> Result<(), CoreError> {
        // The way back if the file turns out to be wrong.
        self.back_up();
        if !self.backup_failure.is_empty() || self.last_copies.0.is_some() {
            return Err(CoreError::InvalidInput(
                "Backup gagal, jadi impor dibatalkan. Kosongkan ruang disk lalu coba lagi.",
            ));
        }
        let Some(import) = &self.import else {
            return Ok(());
        };
        let plan = self
            .core
            .run_import(s, &import.file, &import.rows, import.update)?;
        self.core.refresh_cart(&mut self.cart)?;
        self.import = None;
        self.dialog = Dialog::None;
        self.notice = format!(
            "Impor selesai: {} baru, {} diperbarui, {} dilewati, {} gagal.",
            plan.added(),
            plan.updated(),
            plan.skipped(),
            plan.failures.len()
        );
        self.refresh_products()
    }

    pub(super) fn import_view(&self) -> Option<ImportView> {
        let import = self.import.as_ref()?;
        Some(ImportView {
            file: import.file.clone(),
            added: import.plan.added(),
            updated: import.plan.updated(),
            skipped: import.plan.skipped(),
            failures: import
                .plan
                .failures
                .iter()
                .map(|f| (f.row, f.reason.to_string()))
                .collect(),
            changes: changes(&import.plan),
            update_existing: import.update,
        })
    }
}
