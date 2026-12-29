//! The back office: purchases, suppliers, expenses, stocktakes, and reports.
//! Each page is a table, and Enter on a row opens what it is made of.

use chrono::NaiveDate;
use tokari_core::{
    BulkPlan, BuyForm, CoreError, Drill, Period, Report, ReportKind, Right, SHOWN, Session, SortBy,
    day_name, period_name,
};
use tokari_data::customers::DebtKind;
use tokari_data::openings::Party;
use tokari_data::products::WhenShort;
use tokari_data::purchases::MoveKind as SupplierMoveKind;
use tokari_data::reports::{Filter, Range};
use tokari_data::stock::MoveKind;
use tokari_domain::{Cell, Money, Qty, Table, UnitCost, base_qty, format_qty, format_rupiah};

use super::form::{Form, FormKind};
use super::goods::LabelList;
use super::stock::{SearchHit, stock_text};
use super::{App, Dialog, Effect, Intent, Screen};

/// Rows handed to the screen at once.
const WINDOW: usize = 200;
/// Characters a column gets at most, unless it is the widest one.
const NARROW: usize = 22;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Page {
    Menu,
    Report(ReportKind),
    Entries {
        filter: Filter,
        range: Range,
        title: String,
    },
    /// The invoice being typed in.
    Buying,
    Purchase(String),
    /// Those whose name holds this.
    Suppliers(String),
    Supplier(String),
    Customer(String),
    Stocktake,
    Product(String),
    Prices(String),
    /// Labels to print; see [`Office::labels`].
    Labels,
    /// Changes made to many goods at once.
    Bulk,
    /// One of those before it is made; see [`Office::bulk`].
    Plan,
    /// Entries of the catalog that hold this.
    Catalog(String),
    /// What is left to do in a new shop.
    Start,
    /// Debts from before Tokari.
    Openings,
    /// Versions of the program and its data.
    Renewal,
    /// Everything the shop has recorded.
    Data,
}

/// A question answered with Enter or Escape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Doubt {
    DropPurchase,
    UndoExpense(usize),
    CancelStocktake,
    DropLabels,
    GiveBarcodes,
    RunBulk,
    UndoBulk(String),
    /// The package.
    InstallCatalog(Vec<u8>),
    CatalogBack,
    UndoOpening(Party, String),
    InstallUpdate,
    PreviousVersion,
}

pub(super) struct Open {
    pub page: Page,
    pub report: Report,
    selected: usize,
}

pub(super) struct Office {
    origin: Screen,
    pub pages: Vec<Open>,
    pub range: Range,
    sort: SortBy,
    /// Kept when the page is left, until it is saved or dropped.
    pub buying: Option<BuyForm>,
    pub doubt: Option<Doubt>,
    /// Kept when the page is left, like the invoice.
    pub labels: LabelList,
    pub bulk: Option<BulkPlan>,
}

impl Office {
    pub fn new(today: NaiveDate) -> Office {
        Office {
            origin: Screen::Sale,
            pages: Vec::new(),
            range: Period::Month.range(today),
            sort: SortBy::default(),
            buying: None,
            doubt: None,
            labels: LabelList::default(),
            bulk: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnView {
    pub name: String,
    /// Figures line up on the right.
    pub figure: bool,
    /// How many characters it needs.
    pub chars: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionView {
    /// The letter pressed with Ctrl.
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfficeView {
    pub title: String,
    pub period: String,
    pub columns: Vec<ColumnView>,
    /// The column that takes what room is left.
    pub wide: usize,
    pub rows: Vec<Vec<String>>,
    pub total: Vec<String>,
    pub note: String,
    /// Position in `rows`.
    pub selected: usize,
    /// Which rows these are, when there are more.
    pub position: String,
    pub actions: Vec<ActionView>,
    /// What the box above the table is for; empty for none.
    pub search: String,
    /// Counts pages opened, so that the box is emptied.
    pub opened: u32,
}

pub(super) fn move_label(kind: MoveKind) -> &'static str {
    match kind {
        MoveKind::Sale => "Terjual",
        MoveKind::Receive => "Barang masuk",
        MoveKind::Count => "Hitung stok",
        MoveKind::Void => "Nota batal",
        MoveKind::Return => "Retur",
        MoveKind::Purchase => "Pembelian",
        MoveKind::SendBack => "Faktur batal",
        MoveKind::Adjust => "Penyesuaian",
        MoveKind::Cost => "Ubah modal",
    }
}

pub(super) fn short_label(rule: WhenShort) -> &'static str {
    match rule {
        WhenShort::Warn => "Beri peringatan",
        WhenShort::Allow => "Biarkan",
        WhenShort::Block => "Larang jual",
    }
}

pub(super) fn table(title: impl Into<String>, columns: &[&str]) -> Report {
    Report {
        table: Table {
            title: title.into(),
            columns: columns.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        },
        drills: Vec::new(),
    }
}

pub(super) fn push(report: &mut Report, row: Vec<Cell>, drill: Option<Drill>) {
    report.table.rows.push(row);
    report.drills.push(drill);
}

/// `value`, or nothing when it is zero.
fn some_qty(value: Qty) -> Cell {
    match value {
        Qty(0) => Cell::Empty,
        qty => Cell::Qty(qty),
    }
}

impl App {
    /// What the back office offers `s`, in the order shown.
    fn menu(&self, s: &Session) -> Vec<(&'static str, String, Page)> {
        let mut menu: Vec<(&'static str, &str, Page)> = Vec::new();
        let manage = self.core.may(s, Right::Manage);
        let start = (
            "Langkah awal",
            "Yang perlu disiapkan di toko baru, dan latihan jualan",
            Page::Start,
        );
        if manage && self.fresh {
            menu.push(start.clone());
        }
        if self.core.may(s, Right::Purchase) {
            menu.push((
                "Pembelian",
                "Catat faktur supplier, lihat dan koreksi yang lama",
                Page::Report(ReportKind::Purchases),
            ));
            menu.push((
                "Supplier",
                "Daftar supplier, utang, dan pembayarannya",
                Page::Suppliers(String::new()),
            ));
            menu.push((
                "Biaya",
                "Listrik, gaji, sewa, dan biaya toko lain",
                Page::Report(ReportKind::Expenses),
            ));
        }
        if self.core.may(s, Right::Receive) {
            menu.push((
                "Opname stok",
                "Hitung isi satu rak atau seluruh toko",
                Page::Stocktake,
            ));
        }
        let price = self.core.may(s, Right::ChangePrice);
        if price || self.core.may(s, Right::Receive) {
            menu.push((
                "Label dan barcode",
                "Cetak label rak, stiker barcode, dan label promo ke PDF",
                Page::Labels,
            ));
        }
        if price {
            menu.push((
                "Ubah massal",
                "Ubah harga, kategori, merek, atau rak banyak barang sekaligus",
                Page::Bulk,
            ));
        }
        if manage {
            menu.push((
                "Katalog barcode",
                "Nama barang untuk barcode yang baru discan, dan pembaruannya",
                Page::Catalog(String::new()),
            ));
        }
        for kind in self.core.report_kinds(s) {
            if !matches!(kind, ReportKind::Purchases | ReportKind::Expenses) {
                menu.push((kind.label(), "Laporan", Page::Report(kind)));
            }
        }
        let newer = self.newer_version().map(|v| format!("Versi {v} tersedia"));
        if manage {
            menu.push((
                "Saldo awal",
                "Utang piutang dan stok dari sebelum memakai Tokari",
                Page::Openings,
            ));
            menu.push((
                "Data toko",
                "Simpan semua data ke Excel, atau buat berkas diagnosa",
                Page::Data,
            ));
            menu.push((
                "Pembaruan",
                newer
                    .as_deref()
                    .unwrap_or("Versi aplikasi, dan memasang yang lebih baru"),
                Page::Renewal,
            ));
            if !self.fresh {
                menu.push(start);
            }
        }
        menu.into_iter()
            .map(|(name, what, page)| (name, what.to_string(), page))
            .collect()
    }

    /// Whether there is anything in the back office for the one signed in.
    pub(super) fn has_office(&self, s: &Session) -> bool {
        [
            Right::Purchase,
            Right::Receive,
            Right::Reports,
            Right::Manage,
        ]
        .into_iter()
        .any(|right| self.core.may(s, right))
    }

    pub(super) fn open_office(&mut self, s: &Session, page: Page) -> Result<(), CoreError> {
        if !self.has_office(s) {
            return Err(CoreError::NeedsApproval(Right::Reports));
        }
        let report = self.build(s, &page)?;
        self.office.pages.clear();
        self.office.origin = self.screen.clone();
        self.show_page(page, report);
        self.screen = Screen::Office;
        Ok(())
    }

    fn show_page(&mut self, page: Page, report: Report) {
        self.office.pages.push(Open {
            page,
            report,
            selected: 0,
        });
        self.office_opens += 1;
    }

    pub(super) fn go(&mut self, s: &Session, page: Page) -> Result<(), CoreError> {
        let report = self.build(s, &page)?;
        self.show_page(page, report);
        Ok(())
    }

    /// Shows the page on top as it is now.
    pub(super) fn rebuild(&mut self, s: &Session) -> Result<(), CoreError> {
        let Some(page) = self.office.pages.last().map(|o| o.page.clone()) else {
            return Ok(());
        };
        let report = self.build(s, &page)?;
        if let Some(open) = self.office.pages.last_mut() {
            open.selected = open.selected.min(report.table.rows.len().saturating_sub(1));
            open.report = report;
        }
        Ok(())
    }

    pub(super) fn page(&self) -> Option<&Page> {
        self.office.pages.last().map(|open| &open.page)
    }

    /// Puts another page in place of the one on top.
    pub(super) fn turn(&mut self, s: &Session, page: Page) -> Result<(), CoreError> {
        let report = self.build(s, &page)?;
        self.office.pages.pop();
        self.show_page(page, report);
        Ok(())
    }

    pub(super) fn office_select(&mut self, index: usize) {
        if let Some(open) = self.office.pages.last_mut() {
            open.selected = index.min(open.report.table.rows.len().saturating_sub(1));
        }
    }

    pub(super) fn selected_row(&self) -> usize {
        self.office.pages.last().map_or(0, |open| open.selected)
    }

    pub(super) fn back(&mut self, s: &Session) -> Result<(), CoreError> {
        if matches!(self.page(), Some(Page::Buying))
            && self
                .office
                .buying
                .as_ref()
                .is_some_and(|b| b.items.is_empty())
        {
            self.office.buying = None;
        }
        if matches!(self.page(), Some(Page::Plan)) {
            self.office.bulk = None;
        }
        self.office.pages.pop();
        if self.office.pages.is_empty() {
            self.screen = std::mem::replace(&mut self.office.origin, Screen::Sale);
            return match self.screen {
                Screen::Products => self.refresh_products(),
                _ => Ok(()),
            };
        }
        self.office_opens += 1;
        self.rebuild(s)
    }

    fn build(&self, s: &Session, page: &Page) -> Result<Report, CoreError> {
        match page {
            Page::Menu => {
                let mut report = table("Toko", &["Menu", "Isi"]);
                for (name, what, _) in self.menu(s) {
                    push(&mut report, vec![Cell::text(name), Cell::text(what)], None);
                }
                Ok(report)
            }
            Page::Report(kind) => {
                let range = self.office.range;
                let mut report = self.core.report(s, *kind, range, self.office.sort)?;
                if *kind == ReportKind::Purchases && self.office.buying.is_some() {
                    report.table.note =
                        "Ada faktur yang belum disimpan. Tekan Ctrl+N untuk melanjutkan.".into();
                }
                Ok(report)
            }
            Page::Entries {
                filter,
                range,
                title,
            } => {
                let mut report = self.core.entries(s, *range, filter, SHOWN)?;
                report.table.title = title.clone();
                Ok(report)
            }
            Page::Buying => self.buying_page(),
            Page::Purchase(id) => self.purchase_page(s, id),
            Page::Suppliers(text) => {
                let mut report = table("Supplier", &["Nama", "Kontak", "Utang"]);
                report.table.period = match text.as_str() {
                    "" => String::new(),
                    text => format!("berisi \"{text}\""),
                };
                for found in self.core.suppliers(s, text)? {
                    let row = vec![
                        Cell::Text(found.name),
                        Cell::Text(found.phone),
                        Cell::Money(found.debt),
                    ];
                    push(&mut report, row, Some(Drill::Supplier(found.id)));
                }
                Ok(report)
            }
            Page::Supplier(id) => self.supplier_page(s, id),
            Page::Customer(id) => {
                let account = self.core.account(id)?;
                let columns = ["Waktu", "Jenis", "Keterangan", "Jumlah", "Sisa"];
                let mut report = table(format!("Kasbon {}", account.customer.name), &columns);
                for m in account.moves {
                    let row = vec![
                        Cell::text(self.core.local_time(m.at)),
                        Cell::text(match m.kind {
                            DebtKind::Opening => "Saldo awal",
                            DebtKind::Sale => "Belanja",
                            DebtKind::Payment => "Bayar",
                            DebtKind::Return => "Retur",
                        }),
                        Cell::Text(m.detail),
                        Cell::Money(m.amount),
                        Cell::Money(m.balance),
                    ];
                    push(&mut report, row, None);
                }
                Ok(report)
            }
            Page::Stocktake => self.stocktake_page(),
            Page::Product(id) => self.product_page(id),
            Page::Prices(id) => self.prices_page(s, id),
            Page::Labels => Ok(self.labels_page()),
            Page::Bulk => self.bulk_page(),
            Page::Plan => Ok(self.plan_page()),
            Page::Catalog(text) => self.catalog_page(text),
            Page::Start => self.start_page(),
            Page::Openings => self.openings_page(s),
            Page::Renewal => self.renewal_page(),
            Page::Data => self.data_page(s),
        }
    }

    fn buying_page(&self) -> Result<Report, CoreError> {
        let empty = BuyForm::default();
        let form = self.office.buying.as_ref().unwrap_or(&empty);
        let landed = self.core.landed(form)?;
        let mut report = table(
            format!("Pembelian dari {}", form.supplier.trim()),
            &[
                "Barang",
                "Satuan",
                "Jumlah",
                "Bonus",
                "Harga",
                "Diskon",
                "Bersih",
                "Modal satuan dasar",
            ],
        );
        report.table.period = match form.invoice.trim() {
            "" => String::new(),
            number => format!("Faktur {number}"),
        };
        for (item, line) in form.items.iter().zip(&landed.lines) {
            let base = base_qty(Qty(item.qty.0 + item.bonus.0), item.factor_milli)?;
            let row = vec![
                Cell::text(&item.name),
                Cell::text(&item.unit_name),
                Cell::Qty(item.qty),
                some_qty(item.bonus),
                Cell::Money(item.price),
                Cell::text(&item.discounts),
                Cell::Money(line.net),
                Cell::Money(UnitCost::of(line.cost, base)?.rupiah()),
            ];
            push(&mut report, row, None);
        }
        let mut total = vec![Cell::Empty; 8];
        total[0] = Cell::text("Jumlah faktur");
        total[6] = Cell::Money(landed.total);
        report.table.total = Some(total);
        let mut note = vec![format!("Barang Rp {}", format_rupiah(landed.goods))];
        if !form.discounts.trim().is_empty() {
            note.push(format!("setelah diskon faktur {}", form.discounts.trim()));
        }
        if landed.tax.0 > 0 {
            note.push(format!("PPN Rp {}", format_rupiah(landed.tax)));
        }
        if form.freight.0 > 0 {
            note.push(format!("ongkir Rp {}", format_rupiah(form.freight)));
        }
        report.table.note = format!("{}.", note.join(", "));
        Ok(report)
    }

    fn purchase_page(&self, s: &Session, id: &str) -> Result<Report, CoreError> {
        let (p, items) = self.core.purchase(s, id)?;
        let columns = [
            "Barang", "Satuan", "Jumlah", "Bonus", "Harga", "Diskon", "Bersih",
        ];
        let mut report = table(format!("{} dari {}", p.number, p.supplier), &columns);
        report.table.period = match p.invoice.as_str() {
            "" => day_name(p.business_date),
            number => format!("Faktur {number}, {}", day_name(p.business_date)),
        };
        for item in items {
            let row = vec![
                Cell::Text(item.name),
                Cell::Text(item.unit_name),
                Cell::Qty(item.qty),
                some_qty(item.bonus),
                Cell::Money(item.price),
                Cell::Text(item.discount),
                Cell::Money(item.net),
            ];
            push(&mut report, row, Some(Drill::Product(item.product_id)));
        }
        let mut total = vec![Cell::Empty; 7];
        total[0] = Cell::text("Jumlah faktur");
        total[6] = Cell::Money(Money(p.total.0 + p.changed.0));
        report.table.total = Some(total);
        let mut note = vec![format!("Dicatat {}", p.user)];
        if !p.discount.is_empty() {
            note.push(format!("diskon faktur {}", p.discount));
        }
        if p.tax.0 > 0 {
            note.push(format!("PPN Rp {}", format_rupiah(p.tax)));
        }
        if p.freight.0 > 0 {
            note.push(format!("ongkir Rp {}", format_rupiah(p.freight)));
        }
        note.push(format!("jatuh tempo {}", day_name(p.due)));
        if p.changed.0 != 0 && !p.voided {
            note.push(format!("semula Rp {}", format_rupiah(p.total)));
        }
        report.table.note = match p.voided {
            true => "Faktur ini sudah dibatalkan.".into(),
            false => format!("{}.", note.join(", ")),
        };
        Ok(report)
    }

    fn supplier_page(&self, s: &Session, id: &str) -> Result<Report, CoreError> {
        let account = self.core.supplier_account(s, id)?;
        let columns = [
            "Waktu",
            "Jenis",
            "Keterangan",
            "Jatuh tempo",
            "Jumlah",
            "Sisa",
        ];
        let mut report = table(account.supplier.name, &columns);
        let debt = account.supplier.debt;
        report.table.period = match debt.0 {
            0 => "Tidak ada utang".into(),
            n if n < 0 => format!("Uang toko di supplier Rp {}", format_rupiah(Money(-n))),
            _ => format!("Utang Rp {}", format_rupiah(debt)),
        };
        for m in account.moves {
            let row = vec![
                Cell::text(self.core.local_time(m.at)),
                Cell::text(match m.kind {
                    SupplierMoveKind::Opening => "Saldo awal",
                    SupplierMoveKind::Purchase => "Pembelian",
                    SupplierMoveKind::Payment if m.amount.0 > 0 => "Uang kembali",
                    SupplierMoveKind::Payment => "Bayar",
                    SupplierMoveKind::Change => "Koreksi",
                }),
                Cell::Text(m.detail),
                m.due.map_or(Cell::Empty, |d| Cell::text(day_name(d))),
                Cell::Money(m.amount),
                Cell::Money(m.balance),
            ];
            push(&mut report, row, m.purchase_id.map(Drill::Purchase));
        }
        let mut note = Vec::new();
        if let Some(due) = account.due {
            note.push(format!("Jatuh tempo terdekat {}.", day_name(due)));
        }
        if account.aging.overdue.0 > 0 {
            let late = format_rupiah(account.aging.overdue);
            note.push(format!("Lewat jatuh tempo Rp {late}."));
        }
        report.table.note = note.join(" ");
        Ok(report)
    }

    fn stocktake_page(&self) -> Result<Report, CoreError> {
        let cost = self.rights().cost;
        let mut columns = vec!["Barang", "Satuan", "Catatan", "Hitungan", "Selisih"];
        if cost {
            columns.push("Nilai");
        }
        let mut report = table("Opname stok", &columns);
        let Some(sheet) = self.core.stocktake()? else {
            report.table.note = "Tekan Ctrl+N untuk mulai menghitung. Toko boleh tetap berjualan: \
                                 yang terjual sesudah barang dihitung ikut diperhitungkan."
                .into();
            return Ok(report);
        };
        report.table.period = match sheet.take.shelf.as_str() {
            "" => "seluruh toko".into(),
            shelf => format!("rak {shelf}"),
        };
        for row in &sheet.rows {
            let mut cells = vec![
                Cell::text(&row.name),
                Cell::text(&row.unit_name),
                Cell::Qty(row.recorded),
            ];
            match row.counted {
                Some(counted) => cells.extend([Cell::Qty(counted), Cell::Qty(row.off())]),
                None => cells.extend([Cell::Empty, Cell::Empty]),
            }
            if cost {
                cells.push(match row.counted {
                    Some(_) => Cell::Money(row.worth()?),
                    None => Cell::Empty,
                });
            }
            push(
                &mut report,
                cells,
                Some(Drill::Product(row.product_id.clone())),
            );
        }
        let worth = match cost {
            true => format!(", senilai Rp {}", format_rupiah(sheet.worth)),
            false => String::new(),
        };
        report.table.note = format!(
            "Sudah dihitung {} dari {} barang. {} berselisih{worth}.",
            sheet.counted,
            sheet.rows.len(),
            sheet.off
        );
        Ok(report)
    }

    fn product_page(&self, id: &str) -> Result<Report, CoreError> {
        let row = self.core.product(id)?;
        let columns = ["Waktu", "Jenis", "Sebab", "Oleh", "Jumlah", "Sisa"];
        let mut report = table(&row.name, &columns);
        report.table.period = match stock_text(&row).as_str() {
            "" => "stok belum dicatat".into(),
            stock => format!("stok {stock}"),
        };
        for m in self.core.stock_card(id)? {
            let cells = vec![
                Cell::text(self.core.local_time(m.at)),
                Cell::text(move_label(m.kind)),
                Cell::Text(m.reason),
                Cell::Text(m.user),
                Cell::Qty(m.qty),
                Cell::Qty(m.balance),
            ];
            push(&mut report, cells, None);
        }
        let named = |what: &str, value: &str| match value {
            "" => format!("{what} belum diisi"),
            value => format!("{what} {value}"),
        };
        let mut note = vec![
            named("Kategori", &row.details.category),
            named("merek", &row.details.brand),
            named("rak", &row.details.shelf),
            format!(
                "bila stok kurang: {}",
                short_label(row.details.when_short).to_lowercase()
            ),
        ];
        if self.rights().cost {
            note.push(match row.average {
                Some(cost) => format!(
                    "modal Rp {} per {}",
                    format_rupiah(cost.rupiah()),
                    row.unit_name
                ),
                None => "modal belum diketahui".into(),
            });
        }
        report.table.note = format!("{}.", note.join(", "));
        Ok(report)
    }

    fn prices_page(&self, s: &Session, id: &str) -> Result<Report, CoreError> {
        let row = self.core.product(id)?;
        let (bought, sold) = self.core.price_history(s, id)?;
        let columns = ["Waktu", "Jenis", "Keterangan", "Semula", "Harga"];
        let mut report = table(format!("Riwayat harga {}", row.name), &columns);
        let mut rows: Vec<(chrono::DateTime<chrono::Utc>, Vec<Cell>)> = Vec::new();
        for b in bought {
            let from = match b.supplier.as_str() {
                "" => "tanpa faktur".to_string(),
                name => name.to_string(),
            };
            rows.push((
                b.at,
                vec![
                    Cell::text("Modal beli"),
                    Cell::text(format!("{from}, {} {}", format_qty(b.qty), row.unit_name)),
                    Cell::Empty,
                    Cell::Money(b.cost.rupiah()),
                ],
            ));
        }
        for change in sold {
            rows.push((
                change.at,
                vec![
                    Cell::text("Harga jual"),
                    Cell::text(format!("per {}, {}", change.unit_name, change.user)),
                    Cell::Money(change.old),
                    Cell::Money(change.new),
                ],
            ));
        }
        rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        for (at, mut cells) in rows {
            cells.insert(0, Cell::text(self.core.local_time(at)));
            push(&mut report, cells, None);
        }
        report.table.note =
            "Harga jual tercatat sejak versi 0.9.0. Modal beli sudah termasuk diskon dan ongkir."
                .into();
        Ok(report)
    }

    /// What Ctrl and a letter do on this page.
    fn actions(&self, s: &Session, page: &Page) -> Vec<ActionView> {
        let may = |right| self.core.may(s, right);
        let mut found: Vec<(&str, String)> = Vec::new();
        let mut add = |key, label: &str| found.push((key, label.to_string()));
        match page {
            Page::Menu | Page::Start => {}
            Page::Openings => {
                add("k", "Kasbon pelanggan");
                if may(Right::Purchase) {
                    add("t", "Utang supplier");
                }
                add("b", "Batalkan");
            }
            Page::Renewal => found = self.renewal_actions(),
            Page::Data => {
                if may(Right::Reports) && may(Right::SeeCost) {
                    add("s", "Ekspor semua");
                }
                add("g", "Berkas diagnosa");
            }
            Page::Report(kind) => {
                match kind {
                    ReportKind::Purchases if self.office.buying.is_some() => {
                        add("n", "Lanjutkan faktur");
                    }
                    ReportKind::Purchases => add("n", "Faktur baru"),
                    ReportKind::Expenses => {
                        add("n", "Catat biaya");
                        add("b", "Batalkan biaya");
                    }
                    _ => {}
                }
                if !matches!(kind, ReportKind::Receivables | ReportKind::Payables) {
                    add("p", "Periode");
                }
                if kind.sorts() {
                    add("u", &format!("Urut {}", self.office.sort.label()));
                }
            }
            Page::Entries { .. } | Page::Customer(_) | Page::Prices(_) => {}
            Page::Buying => {
                add("k", "Data faktur");
                add("d", "Hapus baris");
                add("b", "Buang");
                add("s", "Simpan faktur");
            }
            Page::Purchase(_) => {
                add("k", "Koreksi harga");
                add("b", "Batalkan faktur");
            }
            Page::Suppliers(_) => add("n", "Supplier baru"),
            Page::Supplier(_) => {
                add("t", "Bayar");
                add("n", "Faktur baru");
                add("k", "Ubah data");
            }
            Page::Stocktake if matches!(self.core.stocktake(), Ok(Some(_))) => {
                add("d", "Hapus hitungan");
                add("b", "Batalkan");
                add("s", "Selesai");
            }
            Page::Stocktake => add("n", "Mulai opname"),
            Page::Product(_) => {
                if may(Right::ChangePrice) {
                    add("k", "Rincian");
                }
                if may(Right::Receive) {
                    add("r", "Sesuaikan");
                }
                if may(Right::Purchase) {
                    add("m", "Modal");
                }
                add("h", "Riwayat harga");
            }
            Page::Labels | Page::Bulk | Page::Plan | Page::Catalog(_) => {
                found = self.goods_actions(s, page);
            }
        }
        let kept = matches!(
            page,
            Page::Menu
                | Page::Buying
                | Page::Labels
                | Page::Plan
                | Page::Catalog(_)
                | Page::Start
                | Page::Renewal
                | Page::Data
        );
        if may(Right::Reports) && !kept {
            found.push(("e", "Ekspor".into()));
        }
        found
            .into_iter()
            .map(|(key, label)| ActionView {
                key: key.into(),
                label,
            })
            .collect()
    }

    pub(super) fn office_view(&self) -> Option<OfficeView> {
        if self.screen != Screen::Office {
            return None;
        }
        let (open, s) = (self.office.pages.last()?, self.session.as_ref()?);
        let table = &open.report.table;
        let first = open.selected / WINDOW * WINDOW;
        let last = (first + WINDOW).min(table.rows.len());
        let shown = |row: &Vec<Cell>| row.iter().map(Cell::shown).collect::<Vec<_>>();
        let rows: Vec<Vec<String>> = table.rows[first..last].iter().map(shown).collect();
        let total = table.total.as_ref().map(shown).unwrap_or_default();
        let columns: Vec<ColumnView> = table
            .columns
            .iter()
            .enumerate()
            .map(|(i, name)| ColumnView {
                name: name.clone(),
                figure: table.is_figure(i),
                chars: rows
                    .iter()
                    .chain([&total])
                    .filter_map(|row| row.get(i))
                    .map(|cell| cell.chars().count())
                    .chain([name.chars().count()])
                    .max()
                    .unwrap_or(0),
            })
            .collect();
        // The longest text gets what is left; the first one if all are short.
        let wide = columns
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, c)| !c.figure)
            .max_by_key(|(_, c)| c.chars)
            .map_or(0, |(i, _)| i);
        let columns = columns
            .into_iter()
            .map(|c| ColumnView {
                chars: c.chars.min(NARROW),
                ..c
            })
            .collect();
        Some(OfficeView {
            title: table.title.clone(),
            period: table.period.clone(),
            columns,
            wide,
            total,
            note: table.note.clone(),
            selected: open.selected - first,
            position: match table.rows.len() {
                n if n > WINDOW => format!("{} sampai {last} dari {n} baris", first + 1),
                _ => String::new(),
            },
            rows,
            actions: self.actions(s, &open.page),
            search: match &open.page {
                Page::Buying => "Scan atau cari barang yang dibeli".into(),
                Page::Suppliers(_) => "Cari supplier".into(),
                Page::Stocktake if matches!(self.core.stocktake(), Ok(Some(_))) => {
                    "Scan atau cari barang yang dihitung".into()
                }
                Page::Labels => "Scan atau cari barang yang mau diberi label".into(),
                Page::Catalog(_) => "Cari nama atau barcode di katalog".into(),
                Page::Openings => "Scan atau cari barang untuk mengisi stok awalnya".into(),
                _ => String::new(),
            },
            opened: self.office_opens,
        })
    }

    pub(super) fn office_screen(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        if matches!(
            self.dialog,
            Dialog::Receipt { .. }
                | Dialog::ReturnItems
                | Dialog::Approve
                | Dialog::ReturnSlip { .. }
        ) {
            let effects = self.report_screen(s, intent)?;
            // A note taken back changes the figures it was opened from.
            if self.screen == Screen::Office {
                self.rebuild(s)?;
            }
            return Ok(effects);
        }
        if self.dialog == Dialog::Search {
            match intent {
                Intent::Search(query) => {
                    self.search = self.find(&query)?;
                    self.search_query = query;
                }
                Intent::Pick(index) if index < self.search.len() => {
                    let hit = self.search.swap_remove(index);
                    self.dialog = Dialog::None;
                    self.take(s, &hit)?;
                }
                Intent::Escape => self.dialog = Dialog::None,
                _ => {}
            }
            return Ok(Vec::new());
        }
        if matches!(self.dialog, Dialog::Confirm { .. }) {
            match intent {
                Intent::Accept => {
                    self.dialog = Dialog::None;
                    return self.settle_doubt(s);
                }
                Intent::Escape => {
                    self.dialog = Dialog::None;
                    self.office.doubt = None;
                }
                _ => {}
            }
            return Ok(Vec::new());
        }
        if self.dialog != Dialog::None {
            if matches!(intent, Intent::Escape) {
                self.dialog = Dialog::None;
            }
            return Ok(Vec::new());
        }
        match intent {
            Intent::Escape | Intent::Back => self.back(s)?,
            Intent::OfficeMove(step) => {
                if let Some(open) = self.office.pages.last_mut() {
                    let last = open.report.table.rows.len().saturating_sub(1);
                    open.selected = open.selected.saturating_add_signed(step).min(last);
                }
            }
            Intent::OfficeSelect(index) => {
                if let Some(open) = self.office.pages.last_mut() {
                    let last = open.report.table.rows.len().saturating_sub(1);
                    let index = open.selected / WINDOW * WINDOW + index;
                    open.selected = index.min(last);
                }
            }
            Intent::OfficeEnter(text) => self.office_enter(s, text.trim())?,
            Intent::OfficeKey(key) => return self.office_key(s, &key),
            Intent::CatalogFile(path) if matches!(self.page(), Some(Page::Catalog(_))) => {
                self.catalog_file(&path)?;
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    fn office_enter(&mut self, s: &Session, text: &str) -> Result<(), CoreError> {
        let Some(page) = self.page().cloned() else {
            return Ok(());
        };
        let index = self.selected_row();
        match page {
            Page::Suppliers(before) if text != before && !text.is_empty() => {
                return self.turn(s, Page::Suppliers(text.into()));
            }
            Page::Catalog(before) => {
                if text != before {
                    return self.turn(s, Page::Catalog(text.into()));
                }
            }
            Page::Labels if text.is_empty() => self.ask_label_count(index),
            Page::Start => return self.start_step(s, index),
            Page::Buying | Page::Stocktake | Page::Labels | Page::Openings if !text.is_empty() => {
                return self.look_up(s, text);
            }
            Page::Menu => {
                if let Some((_, _, page)) = self.menu(s).into_iter().nth(index) {
                    if page == Page::Labels {
                        self.refresh_labels()?;
                    }
                    return self.go(s, page);
                }
            }
            Page::Buying => {
                let line = self.office.buying.as_ref().and_then(|b| b.items.get(index));
                if let Some(item) = line.cloned() {
                    return self.ask_line(item, Some(index));
                }
            }
            Page::Stocktake => {
                let row = self
                    .core
                    .stocktake()?
                    .and_then(|t| t.rows.into_iter().nth(index));
                if let Some(row) = row {
                    self.ask_count(&row.product_id)?;
                }
            }
            _ => {
                let drill = self
                    .office
                    .pages
                    .last()
                    .and_then(|open| open.report.drills.get(index))
                    .cloned()
                    .flatten();
                if let Some(drill) = drill {
                    return self.follow(s, drill);
                }
            }
        }
        Ok(())
    }

    fn follow(&mut self, s: &Session, drill: Drill) -> Result<(), CoreError> {
        let page = match drill {
            Drill::Entries {
                filter,
                range,
                title,
            } => Page::Entries {
                filter,
                range,
                title,
            },
            Drill::Report(kind) => Page::Report(kind),
            Drill::Sale(id) => return self.open_receipt(&id),
            Drill::Return(id) => {
                self.dialog = Dialog::ReturnSlip {
                    preview: self.core.return_lines(&id)?,
                    return_id: id,
                };
                return Ok(());
            }
            Drill::Purchase(id) => Page::Purchase(id),
            Drill::Product(id) => Page::Product(id),
            Drill::Customer(id) => Page::Customer(id),
            Drill::Supplier(id) => Page::Supplier(id),
        };
        self.go(s, page)
    }

    /// Goes on with the product scanned, or lists those it could be.
    fn look_up(&mut self, s: &Session, text: &str) -> Result<(), CoreError> {
        self.office_opens += 1;
        let mut hits = self.find(text)?;
        let exact = hits.first().is_some_and(|hit| hit.is_code(text));
        if exact || hits.len() == 1 {
            return self.take(s, &hits.swap_remove(0));
        }
        self.search = hits;
        self.search_query = text.into();
        self.dialog = Dialog::Search;
        Ok(())
    }

    fn take(&mut self, s: &Session, hit: &SearchHit) -> Result<(), CoreError> {
        match self.page() {
            Some(Page::Buying) => {
                let unit = hit.is_code(&self.search_query).then_some(&hit.unit.unit_id);
                let item = self
                    .core
                    .buy_item(hit.product_id(), unit.map(String::as_str))?;
                self.ask_line(item, None)
            }
            Some(Page::Stocktake) => self.ask_count(hit.product_id()),
            Some(Page::Labels) => self.add_label(s, &hit.unit.unit_id),
            Some(Page::Openings) => {
                let row = self.core.product(hit.product_id())?;
                self.ask_open_stock(&row);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub(super) fn confirm(&mut self, what: Doubt, title: impl Into<String>, accept: &str) {
        self.office.doubt = Some(what);
        self.dialog = Dialog::Confirm {
            title: title.into(),
            accept: accept.into(),
        };
    }

    fn settle_doubt(&mut self, s: &Session) -> Result<Vec<Effect>, CoreError> {
        match self.office.doubt.take() {
            Some(Doubt::DropPurchase) => {
                self.office.buying = None;
                self.back(s)?;
                self.notice = "Faktur dibuang. Tidak ada yang dicatat.".into();
            }
            Some(Doubt::UndoExpense(index)) => {
                let all = self.core.expenses(s, self.office.range)?;
                if let Some(expense) = all.get(index) {
                    self.core.undo_expense(s, expense)?;
                    self.rebuild(s)?;
                    self.notice = "Biaya dibatalkan.".into();
                }
            }
            Some(Doubt::CancelStocktake) => {
                self.core.cancel_stocktake(s)?;
                self.rebuild(s)?;
                self.notice = "Opname dibatalkan. Stok tidak berubah.".into();
            }
            Some(Doubt::UndoOpening(party, id)) => self.settle_opening(s, party, &id)?,
            Some(doubt @ (Doubt::InstallUpdate | Doubt::PreviousVersion)) => {
                return self.settle_renewal(s, &doubt);
            }
            Some(other) => self.settle_goods(s, other)?,
            None => {}
        }
        Ok(Vec::new())
    }

    fn office_key(&mut self, s: &Session, key: &str) -> Result<Vec<Effect>, CoreError> {
        let Some(page) = self.page().cloned() else {
            return Ok(Vec::new());
        };
        // Only what the page offers, so that nothing hidden can be reached.
        if !self.actions(s, &page).iter().any(|a| a.key == key) {
            return Ok(Vec::new());
        }
        let index = self.selected_row();
        match (page, key) {
            (_, "e") => self.ask_form(Form::export()),
            (Page::Report(_), "p") => {
                let range = self.office.range;
                self.ask_form(Form::period(range));
            }
            (Page::Report(_), "u") => {
                self.office.sort = match self.office.sort {
                    SortBy::Qty => SortBy::Total,
                    SortBy::Total if self.rights().cost => SortBy::Profit,
                    _ => SortBy::Qty,
                };
                self.rebuild(s)?;
            }
            (Page::Report(ReportKind::Purchases), "n") => self.open_buying(s, "")?,
            (Page::Report(_), "n") => self.ask_form(Form::expense()),
            (Page::Report(_), "b") => {
                let all = self.core.expenses(s, self.office.range)?;
                if let Some(e) = all.get(index) {
                    let title = format!(
                        "Batalkan biaya {} Rp {}?",
                        e.category,
                        format_rupiah(e.amount)
                    );
                    self.confirm(Doubt::UndoExpense(index), title, "Batalkan biaya");
                }
            }
            (Page::Buying, "k") => self.ask_head()?,
            (Page::Buying, "d") => {
                if let Some(form) = &mut self.office.buying
                    && index < form.items.len()
                {
                    form.items.remove(index);
                    self.rebuild(s)?;
                }
            }
            (Page::Buying, "b") => {
                self.confirm(Doubt::DropPurchase, "Buang faktur ini?", "Buang");
            }
            (Page::Buying, _) => self.ask_buy_pay()?,
            (Page::Purchase(id), "k") => {
                let (purchase, items) = self.core.purchase(s, &id)?;
                if let Some(item) = items.get(index).filter(|_| !purchase.voided) {
                    self.ask_form(Form::correct(&id, index, item));
                }
            }
            (Page::Purchase(id), _) => {
                let (purchase, _) = self.core.purchase(s, &id)?;
                if !purchase.voided {
                    self.ask_form(Form::void(&id, &purchase.number));
                }
            }
            (Page::Suppliers(_), _) => self.ask_form(Form::supplier(None)),
            (Page::Supplier(id), "t") => {
                let account = self.core.supplier_account(s, &id)?;
                if account.supplier.debt.0 == 0 {
                    return Err(CoreError::InvalidInput("Tidak ada utang ke supplier ini."));
                }
                self.ask_form(Form::pay(&account.supplier));
            }
            (Page::Supplier(id), "n") => {
                let name = self.core.supplier_account(s, &id)?.supplier.name;
                self.open_buying(s, &name)?;
            }
            (Page::Supplier(id), _) => {
                let known = self.core.supplier_account(s, &id)?.supplier;
                self.ask_form(Form::supplier(Some(&known)));
            }
            (Page::Stocktake, "n") => {
                let shelves = self.core.labels(tokari_data::products::Label::Shelf)?;
                self.ask_form(Form::shelf(shelves));
            }
            (Page::Stocktake, "d") => {
                let row = self
                    .core
                    .stocktake()?
                    .and_then(|t| t.rows.into_iter().nth(index));
                if let Some(row) = row.filter(|r| r.counted.is_some()) {
                    self.core.forget_counted(s, &row.product_id)?;
                    self.rebuild(s)?;
                }
            }
            (Page::Stocktake, "b") => {
                let title = "Batalkan opname ini? Semua hitungannya hilang dan stok tetap.";
                self.confirm(Doubt::CancelStocktake, title, "Batalkan opname");
            }
            (Page::Stocktake, _) => {
                if let Some(sheet) = self.core.stocktake()? {
                    self.ask_form(Form::finish(sheet.counted, sheet.rows.len()));
                }
            }
            (Page::Product(id), "k") => {
                let row = self.core.product(&id)?;
                self.ask_form(Form::details(&row));
            }
            (Page::Product(id), "r") => {
                let row = self.core.product(&id)?;
                self.ask_form(Form::adjust(&row));
            }
            (Page::Product(id), "m") => {
                let row = self.core.product(&id)?;
                self.ask_form(Form::cost(&row));
            }
            (Page::Product(id), _) => self.go(s, Page::Prices(id))?,
            (Page::Openings, key) => self.openings_key(s, key)?,
            (Page::Renewal, key) => return self.renewal_key(s, key),
            (Page::Data, key) => return self.data_key(key),
            (page, key) => return self.goods_key(s, &page, key),
        }
        Ok(Vec::new())
    }

    /// Opens the invoice being typed in, or a new one from `supplier`.
    fn open_buying(&mut self, s: &Session, supplier: &str) -> Result<(), CoreError> {
        let fresh = self.office.buying.is_none();
        if fresh {
            self.office.buying = Some(BuyForm {
                supplier: supplier.into(),
                ..Default::default()
            });
        }
        self.go(s, Page::Buying)?;
        match fresh {
            true => self.ask_head(),
            false => {
                self.notice = "Melanjutkan faktur yang belum disimpan.".into();
                Ok(())
            }
        }
    }

    /// Rows in full for a file.
    pub(super) fn whole_table(&self, s: &Session) -> Result<Table, CoreError> {
        match self.office.pages.last() {
            Some(Open {
                page:
                    Page::Entries {
                        filter,
                        range,
                        title,
                    },
                ..
            }) => {
                let mut report = self.core.entries(s, *range, filter, usize::MAX)?;
                report.table.title = title.clone();
                Ok(report.table)
            }
            Some(open) => Ok(open.report.table.clone()),
            None => Ok(Table::default()),
        }
    }

    pub(super) fn period_set(&mut self, s: &Session, range: Range) -> Result<(), CoreError> {
        self.office.range = range;
        self.rebuild(s)?;
        self.notice = format!("Periode {}.", period_name(range));
        Ok(())
    }

    pub(super) fn leave_empty_purchase(&mut self, s: &Session) -> Result<(), CoreError> {
        // Escape on the first form means the invoice was not wanted.
        let unnamed = self
            .office
            .buying
            .as_ref()
            .is_some_and(|b| b.supplier.trim().is_empty() && b.items.is_empty());
        if unnamed && matches!(self.form.kind, FormKind::BuyHead) {
            self.back(s)?;
        }
        Ok(())
    }
}
