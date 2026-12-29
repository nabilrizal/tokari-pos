//! One dialog for every small form of the back office.

use chrono::{Days, NaiveDate};
use tokari_core::{BuyItem, CoreError, EXPENSES, Format, Period, Reason, Right, Session};
use tokari_data::openings::Party;
use tokari_data::products::{Details, ProductRow, WhenShort};
use tokari_data::purchases::{Item, Supplier};
use tokari_data::reports::Range;
use tokari_data::shifts::CashKind;
use tokari_domain::{Money, Qty, base_qty, format_qty, format_rupiah};
use tokari_sheet::Sheet;

use super::approval::Asked;
use super::office::{Page, short_label};
use super::pricing::typed_qty;
use super::stock::stock_text;
use super::{App, Dialog, Effect, Intent};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    pub value: String,
    /// Empty for one that is typed.
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum FormKind {
    #[default]
    None,
    BuyHead,
    /// Which line, or none for a new one.
    BuyLine(BuyItem, Option<usize>),
    BuyPay,
    Correct(String, usize),
    Void(String),
    Supplier(Option<String>),
    Pay(String),
    Expense,
    CashOut,
    Adjust(String),
    Cost(String),
    Details(String),
    Shelf,
    /// The product, and whether it was counted before.
    Count(String, bool),
    Finish,
    Period,
    Export,
    LabelGroup,
    /// How many of this unit.
    LabelCount(String),
    LabelSheet,
    Bulk,
    /// What someone owed, or was owed, before.
    Opening(Party),
    /// The stock of a product from before.
    OpenStock(String),
    /// Which column of the file holds what.
    Columns {
        file: String,
        sheet: Sheet,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Form {
    pub kind: FormKind,
    pub title: String,
    pub hint: String,
    pub fields: Vec<Field>,
    pub accept: String,
    /// Starts on the first field, even if that is a choice.
    pub focus_first: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormView {
    pub title: String,
    pub hint: String,
    pub fields: Vec<Field>,
    pub accept: String,
    /// The field that has the keys at first.
    pub first: usize,
}

/// What waits for someone else's PIN.
pub(super) enum OfficeTask {
    Adjust {
        id: String,
        qty: Qty,
        reason: Reason,
        note: String,
    },
    Finish {
        empty_rest: bool,
    },
}

const PAID_BY: [&str; 2] = ["Tunai dari laci", "Transfer"];
const NOT_EXPENSE: &str = "Bukan biaya";
const OTHER_DATES: &str = "Tanggal sendiri";
const FORMATS: [(&str, Format); 3] = [
    ("Excel", Format::Xlsx),
    ("PDF", Format::Pdf),
    ("CSV", Format::Csv),
];
const LEAVE: &str = "Biarkan stoknya";
const GONE: &str = "Anggap habis";
const REPLACE: &str = "Ganti hitungan";
const ADD: &str = "Tambahkan";
const AMOUNT: &str = "Isi nominal dengan angka saja, contoh 50000.";

pub(super) fn text(label: &str, value: impl Into<String>) -> Field {
    Field {
        label: label.into(),
        value: value.into(),
        options: Vec::new(),
    }
}

pub(super) fn pick(label: &str, options: Vec<String>, chosen: usize) -> Field {
    Field {
        label: label.into(),
        value: options.get(chosen).cloned().unwrap_or_default(),
        options,
    }
}

fn owned(options: &[&str]) -> Vec<String> {
    options.iter().map(|o| o.to_string()).collect()
}

/// Nothing for zero, so the field is empty.
fn amount(value: Money) -> String {
    match value.0 {
        0 => String::new(),
        _ => format_rupiah(value),
    }
}

fn count(value: Qty) -> String {
    match value.0 {
        0 => String::new(),
        _ => format_qty(value),
    }
}

pub(super) fn typed_date(text: &str) -> Result<NaiveDate, CoreError> {
    let text = text.trim();
    NaiveDate::parse_from_str(text, "%d/%m/%Y")
        .or_else(|_| NaiveDate::parse_from_str(text, "%Y-%m-%d"))
        .map_err(|_| CoreError::InvalidInput("Tulis tanggal seperti 28/12/2026."))
}

impl Form {
    pub(super) fn new(
        kind: FormKind,
        title: impl Into<String>,
        fields: Vec<Field>,
        accept: &str,
    ) -> Form {
        Form {
            kind,
            title: title.into(),
            hint: String::new(),
            fields,
            accept: accept.into(),
            focus_first: false,
        }
    }

    pub(super) fn hint(mut self, hint: impl Into<String>) -> Form {
        self.hint = hint.into();
        self
    }

    pub(super) fn focus_first(mut self) -> Form {
        self.focus_first = true;
        self
    }

    pub fn export() -> Form {
        let names = FORMATS.map(|f| f.0);
        let fields = vec![pick("Bentuk berkas", owned(&names), 0)];
        Form::new(FormKind::Export, "Ekspor tabel ini", fields, "Simpan")
    }

    pub fn period(range: Range) -> Form {
        let mut names: Vec<String> = Period::ALL.iter().map(|p| p.label().into()).collect();
        names.push(OTHER_DATES.into());
        let day = |d: NaiveDate| d.format("%d/%m/%Y").to_string();
        let fields = vec![
            pick("Periode", names, 3),
            text("Dari tanggal", day(range.from)),
            text("Sampai tanggal", day(range.to)),
        ];
        Form::new(FormKind::Period, "Periode laporan", fields, "Tampilkan")
            .hint("Tanggal hanya dipakai bila diubah.")
    }

    pub fn expense() -> Form {
        let fields = vec![
            text("Jumlah", ""),
            pick("Kategori", owned(&EXPENSES), 0),
            text("Kategori lain, boleh kosong", ""),
            text("Catatan, boleh kosong", ""),
        ];
        Form::new(FormKind::Expense, "Catat biaya", fields, "Simpan")
            .hint("Untuk biaya yang tidak diambil dari laci. Yang dari laci dicatat di Kas.")
    }

    pub fn cash_out() -> Form {
        let mut kinds = owned(&[NOT_EXPENSE]);
        kinds.extend(owned(&EXPENSES));
        let fields = vec![
            text("Nominal", ""),
            pick("Kategori biaya", kinds, 0),
            text("Untuk apa, contoh beli es batu", ""),
        ];
        Form::new(FormKind::CashOut, "Uang keluar dari laci", fields, "Simpan")
    }

    pub fn correct(id: &str, index: usize, item: &Item) -> Form {
        let fields = vec![
            text("Harga yang benar", format_rupiah(item.price)),
            text("Alasan", ""),
        ];
        Form::new(
            FormKind::Correct(id.into(), index),
            format!("Harga {} per {}", item.name, item.unit_name),
            fields,
            "Koreksi",
        )
        .hint("Modal stok yang tersisa ikut dibetulkan. Laba nota lama tidak berubah.")
    }

    pub fn void(id: &str, number: &str) -> Form {
        let fields = vec![text("Alasan", "")];
        let title = format!("Batalkan faktur {number}?");
        Form::new(FormKind::Void(id.into()), title, fields, "Batalkan faktur")
            .hint("Barangnya keluar dari stok dan utangnya dihapus.")
    }

    pub fn supplier(known: Option<&Supplier>) -> Form {
        let fields = vec![
            text("Nama", known.map_or("", |k| &k.name)),
            text("Kontak, boleh kosong", known.map_or("", |k| &k.phone)),
        ];
        let title = match known {
            Some(_) => "Ubah supplier",
            None => "Supplier baru",
        };
        let kind = FormKind::Supplier(known.map(|k| k.id.clone()));
        Form::new(kind, title, fields, "Simpan")
    }

    pub fn pay(supplier: &Supplier) -> Form {
        let (title, owed) = match supplier.debt.0 {
            n if n < 0 => ("Terima uang dari", Money(-n)),
            _ => ("Bayar", supplier.debt),
        };
        let fields = vec![
            text("Jumlah", format_rupiah(owed)),
            pick("Cara", owned(&PAID_BY), 0),
            text("Catatan, boleh kosong", ""),
        ];
        Form::new(
            FormKind::Pay(supplier.id.clone()),
            format!("{title} {}", supplier.name),
            fields,
            "Simpan",
        )
    }

    pub fn shelf(shelves: Vec<String>) -> Form {
        let mut names = owned(&["Seluruh toko"]);
        names.extend(shelves);
        let fields = vec![pick("Yang dihitung", names, 0)];
        Form::new(FormKind::Shelf, "Mulai opname", fields, "Mulai")
            .hint("Pilih dengan panah kiri dan kanan. Rak diisi di halaman barang.")
    }

    pub fn finish(counted: usize, all: usize) -> Form {
        let fields = vec![pick("Barang yang belum dihitung", owned(&[LEAVE, GONE]), 0)];
        Form::new(FormKind::Finish, "Selesaikan opname?", fields, "Selesaikan").hint(format!(
            "{counted} dari {all} barang sudah dihitung. Stoknya diubah menjadi hasil hitungan."
        ))
    }

    pub fn details(row: &ProductRow) -> Form {
        let rules = WhenShort::ALL.map(|r| short_label(r).to_string()).to_vec();
        let now = WhenShort::ALL
            .iter()
            .position(|r| *r == row.details.when_short);
        let fields = vec![
            text("Kategori", &row.details.category),
            text("Merek", &row.details.brand),
            text("Rak", &row.details.shelf),
            pick("Bila stok kurang", rules, now.unwrap_or(0)),
        ];
        let kind = FormKind::Details(row.product_id.clone());
        Form::new(kind, format!("Rincian {}", row.name), fields, "Simpan")
    }

    pub fn adjust(row: &ProductRow) -> Form {
        let reasons = Reason::ALL.map(|r| r.label().to_string()).to_vec();
        let fields = vec![
            text(&format!("Jumlah, dalam {}", row.unit_name), ""),
            pick("Sebab", reasons, 0),
            text("Catatan, boleh kosong", ""),
        ];
        let kind = FormKind::Adjust(row.product_id.clone());
        Form::new(
            kind,
            format!("Sesuaikan stok {}", row.name),
            fields,
            "Simpan",
        )
        .hint(format!(
            "Stok sekarang {}. Hanya barang ditemukan yang menambah stok.",
            match stock_text(row).as_str() {
                "" => "belum dicatat",
                stock => stock,
            }
        ))
    }

    pub fn cost(row: &ProductRow) -> Form {
        let now = row
            .average
            .map_or(String::new(), |c| format_rupiah(c.rupiah()));
        let fields = vec![
            text(&format!("Modal per {}", row.unit_name), now),
            text("Alasan", ""),
        ];
        let kind = FormKind::Cost(row.product_id.clone());
        Form::new(kind, format!("Ubah modal {}", row.name), fields, "Simpan")
            .hint("Selisih nilai stok masuk ke laba rugi. Laba nota lama tidak berubah.")
    }
}

impl App {
    pub(super) fn ask_form(&mut self, form: Form) {
        self.form = form;
        self.form_loads += 1;
        self.dialog = Dialog::Form;
    }

    pub(super) fn form_view(&self) -> Option<FormView> {
        (self.dialog == Dialog::Form).then(|| FormView {
            title: self.form.title.clone(),
            hint: self.form.hint.clone(),
            fields: self.form.fields.clone(),
            accept: self.form.accept.clone(),
            // Typing comes first; what is chosen has a sensible start.
            first: match self.form.focus_first {
                true => 0,
                false => {
                    let typed = |f: &Field| f.options.is_empty();
                    self.form.fields.iter().position(typed).unwrap_or(0)
                }
            },
        })
    }

    pub(super) fn ask_head(&mut self) -> Result<(), CoreError> {
        let days = self.core.store()?.credit_days;
        let today = self.core.today();
        let Some(form) = &self.office.buying else {
            return Ok(());
        };
        let days = form.due.map_or(i64::from(days), |d| (d - today).num_days());
        let fields = vec![
            text("Supplier", &form.supplier),
            text("Nomor faktur, boleh kosong", &form.invoice),
            text("Diskon faktur, contoh 5%+2%", &form.discounts),
            text("PPN, contoh 11%", &form.tax),
            text("Ongkir", amount(form.freight)),
            text("Jatuh tempo, dalam hari", days.to_string()),
        ];
        self.ask_form(
            Form::new(FormKind::BuyHead, "Data faktur", fields, "Lanjut")
                .hint("Nama yang belum ada menjadi supplier baru."),
        );
        Ok(())
    }

    pub(super) fn ask_line(&mut self, item: BuyItem, at: Option<usize>) -> Result<(), CoreError> {
        let units = self.core.units(&item.product_id)?;
        let now = units.iter().position(|u| u.id == item.unit_id);
        let names = units
            .iter()
            .map(|u| match u.size {
                1 => u.name.clone(),
                size => format!("{} isi {size}", u.name),
            })
            .collect();
        let fields = vec![
            pick("Satuan", names, now.unwrap_or(0)),
            text("Jumlah dibeli", count(item.qty)),
            text("Harga per satuan", amount(item.price)),
            text("Diskon, contoh 10%+5%", &item.discounts),
            text("Bonus, boleh kosong", count(item.bonus)),
        ];
        let title = item.name.clone();
        self.ask_form(
            Form::new(FormKind::BuyLine(item, at), title, fields, "Simpan")
                .hint("Bonus ikut masuk stok dan menurunkan modal."),
        );
        Ok(())
    }

    pub(super) fn ask_buy_pay(&mut self) -> Result<(), CoreError> {
        let Some(form) = &self.office.buying else {
            return Ok(());
        };
        if form.items.is_empty() {
            return Err(CoreError::InvalidInput("Belum ada barang di faktur ini."));
        }
        if form.supplier.trim().is_empty() {
            return self.ask_head();
        }
        let total = self.core.landed(form)?.total;
        let title = format!("Simpan faktur Rp {}", format_rupiah(total));
        let fields = vec![
            text("Dibayar sekarang, boleh kosong", ""),
            pick("Cara", owned(&PAID_BY), 0),
        ];
        self.ask_form(
            Form::new(FormKind::BuyPay, title, fields, "Simpan faktur")
                .hint("Yang belum dibayar dicatat sebagai utang ke supplier."),
        );
        Ok(())
    }

    pub(super) fn ask_count(&mut self, product_id: &str) -> Result<(), CoreError> {
        let row = self.core.product(product_id)?;
        let before = self.core.stocktake()?.and_then(|t| {
            t.rows
                .into_iter()
                .find(|r| r.product_id == product_id)
                .and_then(|r| r.counted)
        });
        let mut fields = Vec::new();
        if let Some(pack) = &row.pack {
            fields.push(text(&format!("{} isi {}", pack.name, pack.size), ""));
        }
        fields.push(text(&format!("Jumlah {}", row.unit_name), ""));
        if before.is_some() {
            fields.push(pick("Sudah pernah dihitung", owned(&[REPLACE, ADD]), 0));
        }
        let kind = FormKind::Count(row.product_id.clone(), before.is_some());
        let mut form = Form::new(kind, row.name, fields, "Simpan");
        if let Some(before) = before {
            form = form.hint(format!(
                "Hitungan sebelumnya {} {}.",
                format_qty(before),
                row.unit_name
            ));
        }
        self.ask_form(form);
        Ok(())
    }

    fn optional_amount(&self, text: &str) -> Result<Money, CoreError> {
        match text.trim() {
            "" => Ok(Money(0)),
            text => Ok(Money(self.typed_amount(text, AMOUNT)?)),
        }
    }

    pub(super) fn form_dialog(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        match intent {
            Intent::Escape => {
                self.dialog = Dialog::None;
                self.leave_empty_purchase(s)?;
            }
            Intent::SubmitForm(values) => {
                // What was typed stays, should the form come back.
                for (field, value) in self.form.fields.iter_mut().zip(&values) {
                    field.value = value.clone();
                }
                if values.len() == self.form.fields.len() {
                    self.submit(s, &values)?;
                }
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    /// Closes the form and shows what it changed.
    pub(super) fn form_done(
        &mut self,
        s: &Session,
        notice: impl Into<String>,
    ) -> Result<(), CoreError> {
        self.dialog = Dialog::None;
        if self.screen == super::Screen::Office {
            self.rebuild(s)?;
        }
        self.notice = notice.into();
        Ok(())
    }

    fn submit(&mut self, s: &Session, v: &[String]) -> Result<(), CoreError> {
        match self.form.kind.clone() {
            FormKind::None => self.dialog = Dialog::None,
            FormKind::BuyHead => return self.submit_head(s, v),
            FormKind::BuyLine(item, at) => return self.submit_line(s, item, at, v),
            FormKind::BuyPay => {
                let paid = self.optional_amount(&v[0])?;
                let Some(form) = &self.office.buying else {
                    return Ok(());
                };
                let mut form = form.clone();
                form.paid = paid;
                form.transfer = v[1] == PAID_BY[1];
                let id = self.core.save_purchase(s, &form)?;
                self.office.buying = None;
                let (saved, _) = self.core.purchase(s, &id)?;
                self.dialog = Dialog::None;
                self.turn(s, Page::Purchase(id))?;
                self.notice = format!(
                    "Faktur {} tersimpan, utang bertambah Rp {}.",
                    saved.number,
                    format_rupiah(Money(saved.total.0 - paid.0))
                );
            }
            FormKind::Correct(id, index) => {
                let price = Money(self.typed_amount(&v[0], AMOUNT)?);
                self.core.correct_purchase(s, &id, index, price, &v[1])?;
                self.form_done(s, "Harga beli dikoreksi.")?;
            }
            FormKind::Void(id) => {
                self.core.void_purchase(s, &id, &v[0])?;
                self.form_done(s, "Faktur dibatalkan.")?;
            }
            FormKind::Supplier(id) => {
                let saved = self.core.save_supplier(s, id.as_deref(), &v[0], &v[1])?;
                self.form_done(s, "Supplier disimpan.")?;
                if id.is_none() {
                    self.go(s, Page::Supplier(saved))?;
                }
            }
            FormKind::Pay(id) => {
                let paid = Money(self.typed_amount(&v[0], AMOUNT)?);
                let left = self
                    .core
                    .pay_supplier(s, &id, paid, v[1] == PAID_BY[1], &v[2])?;
                let notice = format!(
                    "Rp {} dicatat. Sisa Rp {}.",
                    format_rupiah(paid),
                    format_rupiah(left)
                );
                self.form_done(s, notice)?;
            }
            FormKind::Expense => {
                let spent = Money(self.typed_amount(&v[0], AMOUNT)?);
                let category = match v[2].trim() {
                    "" => &v[1],
                    other => other,
                };
                self.core.add_expense(s, category, spent, &v[3])?;
                self.form_done(s, format!("Biaya Rp {} dicatat.", format_rupiah(spent)))?;
            }
            FormKind::CashOut => {
                let taken = Money(self.typed_amount(&v[0], AMOUNT)?);
                let expense = Some(v[1].as_str()).filter(|c| *c != NOT_EXPENSE);
                self.core
                    .move_cash(s, CashKind::Out, taken, &v[2], expense)?;
                self.load_drawer(s)?;
                let notice = format!("Uang keluar Rp {} dicatat.", format_rupiah(taken));
                self.form_done(s, notice)?;
            }
            FormKind::Adjust(id) => {
                let qty = typed_qty(&v[0]).ok_or(CoreError::InvalidInput("Isi jumlahnya."))?;
                let reason = Reason::ALL.into_iter().find(|r| r.label() == v[1]);
                let task = OfficeTask::Adjust {
                    id,
                    qty,
                    reason: reason.unwrap_or(Reason::Damaged),
                    note: v[2].clone(),
                };
                return self.allowed_or_ask(s, task);
            }
            FormKind::Finish => {
                let task = OfficeTask::Finish {
                    empty_rest: v[0] == GONE,
                };
                return self.allowed_or_ask(s, task);
            }
            FormKind::Cost(id) => {
                let cost = Money(self.typed_amount(&v[0], AMOUNT)?);
                self.core.set_cost(s, &id, cost, &v[1])?;
                self.form_done(s, "Modal diubah.")?;
            }
            FormKind::Details(id) => {
                let rule = WhenShort::ALL
                    .into_iter()
                    .find(|r| short_label(*r) == v[3])
                    .unwrap_or_default();
                let details = Details {
                    category: v[0].clone(),
                    brand: v[1].clone(),
                    shelf: v[2].clone(),
                    when_short: rule,
                };
                self.core.set_details(s, &id, &details)?;
                self.form_done(s, "Rincian barang disimpan.")?;
            }
            FormKind::Shelf => {
                // The first choice is the whole shop, even if a shelf is named so.
                let whole = self.form.fields[0].options.first() == Some(&v[0]);
                let shelf = if whole { "" } else { v[0].as_str() };
                self.core.start_stocktake(s, shelf)?;
                self.office_opens += 1;
                self.form_done(s, "Opname dimulai. Scan barang lalu isi jumlahnya.")?;
            }
            FormKind::Count(id, again) => {
                let mut typed = v.iter();
                let row = self.core.product(&id)?;
                const COUNT: &str = "Isi jumlah yang ada di rak, 0 bila habis.";
                let packs = match (&row.pack, v.len() - usize::from(again)) {
                    (Some(pack), 2) => {
                        let packs = typed.next().map_or("", |t| t.as_str());
                        Self::typed_count(packs, COUNT)?.map(|n| (n, pack.size))
                    }
                    _ => None,
                };
                let pieces = match typed.next().map_or("", |t| t.trim()) {
                    "" => None,
                    text => Some(typed_qty(text).ok_or(CoreError::InvalidInput(COUNT))?),
                };
                if packs.is_none() && pieces.is_none() {
                    return Err(CoreError::InvalidInput(COUNT));
                }
                let in_packs = packs.map_or(0, |(n, size)| i64::from(n) * i64::from(size) * 1000);
                let counted = Qty(in_packs + pieces.unwrap_or(Qty(0)).0);
                let add = again && v.last().is_some_and(|c| c == ADD);
                self.core.put_counted(s, &id, counted, add)?;
                let notice = format!(
                    "{}: {} {} dihitung.",
                    row.name,
                    format_qty(counted),
                    row.unit_name
                );
                self.form_done(s, notice)?;
            }
            FormKind::Period => {
                let day = |d: NaiveDate| d.format("%d/%m/%Y").to_string();
                let now = self.office.range;
                let typed = v[1].trim() != day(now.from) || v[2].trim() != day(now.to);
                let chosen = Period::ALL.into_iter().find(|p| p.label() == v[0]);
                let range = match chosen {
                    Some(period) if !typed => period.range(self.core.today()),
                    _ => Range {
                        from: typed_date(&v[1])?,
                        to: typed_date(&v[2])?,
                    },
                };
                if range.from > range.to {
                    return Err(CoreError::InvalidInput(
                        "Tanggal awal harus sebelum tanggal akhir.",
                    ));
                }
                self.dialog = Dialog::None;
                self.period_set(s, range)?;
            }
            FormKind::Export => {
                let format = FORMATS.iter().find(|f| f.0 == v[0]);
                let format = format.map_or(Format::Xlsx, |f| f.1);
                let table = self.whole_table(s)?;
                let dir = self.output_dir().join("laporan");
                let path = self.core.export_table(s, &table, format, &dir)?;
                self.dialog = Dialog::None;
                self.notice = format!("Disimpan: {}", path.display());
            }
            FormKind::Columns { file, sheet } => self.submit_columns(file, sheet, v)?,
            FormKind::Opening(party) => return self.submit_opening(s, party, v),
            FormKind::OpenStock(id) => return self.submit_open_stock(s, &id, v),
            kind => return self.submit_goods(s, kind, v),
        }
        Ok(())
    }

    fn submit_head(&mut self, s: &Session, v: &[String]) -> Result<(), CoreError> {
        let name = v[0].trim();
        if name.is_empty() {
            return Err(CoreError::InvalidInput("Isi nama supplier."));
        }
        let freight = self.optional_amount(&v[4])?;
        let days = Self::typed_count(&v[5], "Isi jatuh tempo dalam hari, 0 bila tunai.")?;
        let today = self.core.today();
        let known = self
            .core
            .suppliers(s, name)?
            .into_iter()
            .find(|k| k.name.to_lowercase() == name.to_lowercase());
        let Some(form) = &mut self.office.buying else {
            return Ok(());
        };
        let before = form.clone();
        form.supplier = known.as_ref().map_or(name, |k| &k.name).into();
        form.invoice = v[1].trim().into();
        form.discounts = v[2].trim().into();
        form.tax = v[3].trim().into();
        form.freight = freight;
        form.due = days.map(|n| today + Days::new(u64::from(n.min(3_650))));
        // Only kept if the figures still make sense.
        if let Err(e) = self.core.landed(form) {
            *form = before;
            return Err(e);
        }
        let notice = match known {
            Some(_) => String::new(),
            None => format!("{name} belum ada, jadi akan dicatat sebagai supplier baru."),
        };
        self.form_done(s, notice)
    }

    fn submit_line(
        &mut self,
        s: &Session,
        item: BuyItem,
        at: Option<usize>,
        v: &[String],
    ) -> Result<(), CoreError> {
        const QTY: &str = "Isi jumlah yang dibeli, lebih dari 0.";
        let units = self.core.units(&item.product_id)?;
        let chosen = self.form.fields[0].options.iter().position(|o| *o == v[0]);
        let unit = chosen.and_then(|i| units.get(i)).map(|u| u.id.as_str());
        let mut line = self.core.buy_item(&item.product_id, unit)?;
        line.qty = typed_qty(&v[1])
            .filter(|n| n.0 > 0)
            .ok_or(CoreError::InvalidInput(QTY))?;
        line.price = Money(self.typed_amount(&v[2], "Isi harga beli, contoh 45000.")?);
        line.discounts = v[3].trim().into();
        line.bonus = match v[4].trim() {
            "" => Qty(0),
            text => typed_qty(text).ok_or(CoreError::InvalidInput("Isi bonus dengan angka."))?,
        };
        self.core.check_buy_item(&line)?;
        let row = self.core.product(&line.product_id)?;
        let Some(form) = &mut self.office.buying else {
            return Ok(());
        };
        let before = form.clone();
        let index = at.unwrap_or(form.items.len());
        match form.items.get_mut(index) {
            Some(old) => *old = line.clone(),
            None => form.items.push(line.clone()),
        }
        let landed = match self.core.landed(form) {
            Ok(landed) => landed,
            Err(e) => {
                *form = before;
                return Err(e);
            }
        };
        let base = base_qty(Qty(line.qty.0 + line.bonus.0), line.factor_milli)?;
        let cost = tokari_domain::UnitCost::of(landed.lines[index].cost, base)?.rupiah();
        let odd = row.price.0 > 0 && tokari_core::unlikely_cost(cost, row.price);
        self.form_done(s, "")?;
        if odd {
            self.notice = format!(
                "Periksa harga dan satuannya: modal {} jadi Rp {} per {}, padahal dijual Rp {}.",
                row.name,
                format_rupiah(cost),
                row.unit_name,
                format_rupiah(row.price)
            );
        }
        self.office_select(index);
        Ok(())
    }

    /// Does what needs a senior, or asks for one's PIN.
    fn allowed_or_ask(&mut self, s: &Session, task: OfficeTask) -> Result<(), CoreError> {
        match self.core.may(s, Right::Count) {
            true => self.do_office_task(s, s, task),
            false => self.ask(s, Right::Count, Asked::Office(task)),
        }
    }

    /// `by` has the leave; `s` keeps looking at the page.
    pub(super) fn do_office_task(
        &mut self,
        s: &Session,
        by: &Session,
        task: OfficeTask,
    ) -> Result<(), CoreError> {
        match task {
            OfficeTask::Adjust {
                id,
                qty,
                reason,
                note,
            } => {
                let row = self.core.adjust_stock(by, &id, qty, reason, &note)?;
                let notice = format!("Stok {} sekarang {}.", row.name, stock_text(&row));
                self.form_done(s, notice)
            }
            OfficeTask::Finish { empty_rest } => {
                self.core.finish_stocktake(by, empty_rest)?;
                self.office_opens += 1;
                self.form_done(s, "Opname selesai. Stok sudah sesuai hitungan.")
            }
        }
    }
}
