//! What the screens show and what happens on each action. No Slint types here,
//! so every rule of the cashier flow can be tested without a window.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use tokari_core::{
    Core, CoreError, PrintJob, PrinterConfig, Scan, Session, SetupInput, StoreProfile,
};
use tokari_data::DataError;
use tokari_data::products::ProductRow;
use tokari_domain::*;
use tokari_print::Line;

use crate::platform;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Setup,
    Recovery {
        code: String,
    },
    Login,
    Sale,
    Products,
    Settings,
    Report,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Dialog {
    #[default]
    None,
    Search,
    QuickAdd {
        barcode: String,
    },
    Qty,
    Pay,
    Done {
        sale_id: String,
        change: Money,
        preview: Vec<Line>,
    },
    ConfirmClear,
    ConfirmZeroPrice,
    ConfirmRestore {
        summary: String,
    },
    /// A sale opened from the report.
    Receipt {
        sale_id: String,
        preview: Vec<Line>,
    },
    /// What an import would do; see [`ViewState::import`].
    Import,
    Error {
        message: String,
    },
}

pub enum Intent {
    Setup(SetupInput),
    RecoveryNoted,
    Login {
        user_id: String,
        pin: String,
    },
    ResetPin {
        user_id: String,
        recovery: String,
        new_pin: String,
    },
    Logout,
    Scan(String),
    OpenSearch,
    Search(String),
    Pick(usize),
    SelectLine(usize),
    /// Lines up or down from the selected one, so fast presses all count.
    MoveSelection(isize),
    OpenQty,
    SetQty(u32),
    RemoveSelected,
    Undo,
    Escape,
    ConfirmClear,
    QuickAdd {
        name: String,
        price: String,
    },
    ConfirmZeroPrice,
    OpenPay,
    Pay(String),
    Reprint,
    SavePdf,
    CloseDone,
    OpenProducts,
    SaveProduct {
        id: Option<String>,
        name: String,
        price: String,
        barcode: String,
    },
    ArchiveProduct(String),
    OpenSettings,
    SaveSettings(StoreProfile, PrinterConfig),
    TestPrint(PrinterConfig),
    Back,
    /// Opens the product at this position of the list for editing.
    PickProduct(usize),
    DismissPrintWarning,
    SetBackupFolder(Option<String>),
    BackupNow,
    /// A backup file was picked; asks before using it.
    ChooseRestore(PathBuf),
    ConfirmRestore,
    OpenReport,
    /// Days forward, or back when negative.
    ReportDay(i64),
    SelectSale(usize),
    MoveSale(isize),
    OpenSale,
    ExportReport,
    ImportFile(PathBuf),
    /// Whether products already there take the name and price of the file.
    SetImportUpdate(bool),
    ConfirmImport,
    SaveImportFailures,
    SaveTemplate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeepKind {
    Ok,
    Error,
}

#[derive(Debug)]
pub enum Effect {
    Print(PrintJob),
    Beep(BeepKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineView {
    pub name: String,
    pub qty: String,
    pub price: String,
    pub subtotal: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductView {
    pub id: String,
    pub name: String,
    pub price: String,
    pub barcode: String,
}

/// Everything a screen needs, already formatted.
#[derive(Debug, Clone, Default)]
pub struct ViewState {
    pub screen: Screen,
    pub dialog: Dialog,
    pub rows: Vec<LineView>,
    pub line_count: String,
    pub qty_count: String,
    pub total: String,
    pub selected: Option<usize>,
    pub notice: String,
    /// Receipts that did not print. Stays until printed or dismissed.
    pub print_warning: String,
    pub backup_folder: String,
    /// When the last backup on this PC was made.
    pub backup_status: String,
    /// When the chosen folder last got a copy.
    pub backup_external_status: String,
    /// Where the copies on this PC are.
    pub backup_local_path: String,
    /// The chosen folder is on the same drive as the data.
    pub backup_same_disk: bool,
    /// The last backup did not reach everywhere it should.
    pub backup_warning: String,
    /// The product being edited, and how many times one was opened.
    pub editing: Option<ProductView>,
    pub edits: u32,
    /// What was wrong with the last input, shown next to it.
    pub error: String,
    pub search_query: String,
    pub search: Vec<ProductView>,
    pub products: Vec<ProductView>,
    /// Counts saved products, so a form knows when to empty itself.
    pub saved: u32,
    pub users: Vec<(String, String)>,
    pub user_name: String,
    pub store: Option<StoreProfile>,
    pub printer: PrinterConfig,
    pub report: Option<ReportView>,
    pub import: Option<ImportView>,
}

/// A product waiting for the cashier to confirm a price of zero.
struct Unconfirmed {
    id: Option<String>,
    name: String,
    barcode: String,
    /// The quick add dialog it came from, `None` for the products screen.
    quick_add: Option<String>,
}

pub struct App {
    core: Core,
    pdf_dir: PathBuf,
    session: Option<Session>,
    cart: Cart,
    screen: Screen,
    dialog: Dialog,
    selected: usize,
    notice: String,
    /// Sales whose receipt failed to print, oldest first, with the reason.
    unprinted: Vec<(String, String)>,
    editing: Option<ProductRow>,
    edits: u32,
    error: String,
    search_query: String,
    search: Vec<ProductRow>,
    product_query: String,
    products: Vec<ProductRow>,
    unconfirmed: Option<Unconfirmed>,
    /// Where the copies on this PC go; `None` turns backups off.
    backup_dir: Option<PathBuf>,
    /// A backup that could not even be attempted.
    backup_failure: String,
    /// Why the last local and folder copies failed, from the attempt itself:
    /// on a full disk the stored status may not have been written.
    last_copies: (Option<String>, Option<String>),
    restoring: Option<PathBuf>,
    /// The new product just saved, until anything else happens.
    just_added: Option<(String, String, String)>,
    saved: u32,
    report: Option<report::Opened>,
    import: Option<import::Pending>,
}

fn message(error: &CoreError) -> String {
    match error {
        CoreError::InvalidPin => "PIN harus 6 angka.".into(),
        CoreError::InvalidInput(text) => (*text).into(),
        CoreError::WrongPin => "PIN salah. Coba lagi.".into(),
        CoreError::Locked { seconds } => {
            format!("Terlalu banyak percobaan. Tunggu {seconds} detik.")
        }
        CoreError::WrongRecoveryCode => {
            "Kode pemulihan salah. Periksa kembali catatan Anda.".into()
        }
        CoreError::File(cause) => format!("File tidak bisa ditulis: {cause}"),
        CoreError::Refused(text) => text.clone(),
        CoreError::Data(DataError::File(cause)) => format!("Berkas tidak bisa dipakai: {cause}."),
        CoreError::Domain(e) => domain_message(e).into(),
        CoreError::Data(DataError::Invalid(e)) => domain_message(e).into(),
        CoreError::Data(DataError::DuplicateBarcode) => "Barcode sudah dipakai barang lain.".into(),
        CoreError::Data(DataError::DiskFull) => {
            "Penyimpanan penuh. Kosongkan ruang disk lalu coba lagi.".into()
        }
        CoreError::Data(_) => "Data tidak bisa disimpan. Coba lagi.".into(),
    }
}

fn domain_message(error: &DomainError) -> &'static str {
    match error {
        DomainError::NotEnoughCash => "Uang kurang dari total.",
        DomainError::TooMuchCash => "Nominal terlalu besar. Ketik ulang.",
        DomainError::PriceOutOfRange => "Harga harus 0 sampai 1.000.000.000.",
        DomainError::QtyOutOfRange => "Jumlah harus 1 sampai 9999.",
        DomainError::NoSuchLine => "Pilih barang di nota dulu.",
        DomainError::Overflow => "Angka terlalu besar.",
    }
}

fn product_view(row: &ProductRow) -> ProductView {
    ProductView {
        id: row.product_id.clone(),
        name: row.name.clone(),
        price: format_rupiah(row.price),
        barcode: row.barcode.clone().unwrap_or_default(),
    }
}

impl App {
    pub fn new(mut core: Core, pdf_dir: PathBuf) -> Result<App, CoreError> {
        let screen = if core.needs_setup()? {
            Screen::Setup
        } else {
            Screen::Login
        };
        core.fail_pending_print_jobs()?;
        Ok(App {
            core,
            pdf_dir,
            session: None,
            cart: Cart::default(),
            screen,
            dialog: Dialog::None,
            selected: 0,
            notice: String::new(),
            unprinted: Vec::new(),
            editing: None,
            edits: 0,
            error: String::new(),
            search_query: String::new(),
            search: Vec::new(),
            product_query: String::new(),
            products: Vec::new(),
            unconfirmed: None,
            backup_dir: None,
            backup_failure: String::new(),
            last_copies: (None, None),
            restoring: None,
            just_added: None,
            saved: 0,
            report: None,
            import: None,
        })
    }

    /// Applies one action. Actions that do not fit the current screen and
    /// dialog are ignored, so a stray key or scan cannot do harm.
    pub fn handle(&mut self, intent: Intent) -> Vec<Effect> {
        self.notice.clear();
        self.error.clear();
        match self.apply(intent) {
            Ok(effects) => effects,
            Err(e) => {
                self.error = message(&e);
                vec![Effect::Beep(BeepKind::Error)]
            }
        }
    }

    /// Turns backups on, keeping the copies on this PC in `dir`.
    pub fn set_backup_dir(&mut self, dir: PathBuf) {
        self.backup_dir = Some(dir);
    }

    /// Backs up if it is time. Call now and then. `false` means a note is open
    /// and the call should be repeated soon.
    pub fn tick(&mut self) -> bool {
        match self.core.backup_due() {
            Ok(false) => true,
            Ok(true) if !self.cart.lines().is_empty() => false,
            Ok(true) => {
                self.back_up();
                true
            }
            Err(e) => {
                self.backup_failure = format!("Backup gagal. {}", message(&e));
                true
            }
        }
    }

    /// Returns what the cashier should be told before the program ends.
    pub fn backup_on_close(&mut self) -> Option<String> {
        if !matches!(self.core.needs_setup(), Ok(false)) {
            return None;
        }
        self.back_up();
        Some(self.backup_warning()).filter(|w| !w.is_empty())
    }

    fn back_up(&mut self) {
        let Some(dir) = self.backup_dir.clone() else {
            return;
        };
        match self.core.backup_now(&dir) {
            Ok(report) => {
                self.backup_failure.clear();
                self.last_copies = (report.local.err(), report.external.and_then(Result::err));
            }
            Err(e) => self.backup_failure = format!("Backup gagal. {}", message(&e)),
        }
    }

    /// Built from what is stored, so it is still there after a restart.
    fn backup_warning(&self) -> String {
        if self.backup_dir.is_none() {
            return String::new();
        }
        let Ok(status) = self.core.backup_status() else {
            return self.backup_failure.clone();
        };
        let mut parts = Vec::new();
        if !self.backup_failure.is_empty() {
            parts.push(self.backup_failure.clone());
        }
        if let Some(cause) = status.local_error.or_else(|| self.last_copies.0.clone()) {
            parts.push(format!("Backup di PC gagal ({cause})."));
        }
        if status.folder.is_some() {
            if let Some(cause) = status.external_error.or_else(|| self.last_copies.1.clone()) {
                parts.push(format!(
                    "Salinan ke folder backup gagal ({cause}). Pasang flashdisknya, \
                     lalu buka Pengaturan dan tekan Backup sekarang."
                ));
            } else if status.external_last.is_none() && status.local_last.is_some() {
                parts.push("Folder backup belum punya salinan.".into());
            }
        }
        parts.join(" ")
    }

    /// Asks before replacing the data with `file`.
    fn choose_restore(&mut self, file: PathBuf) -> Result<(), CoreError> {
        if !self.cart.lines().is_empty() {
            return Err(CoreError::InvalidInput(
                "Selesaikan atau kosongkan nota dulu.",
            ));
        }
        let preview = self.core.preview_restore(&file).map_err(|e| {
            CoreError::InvalidInput(match e {
                CoreError::Data(DataError::NewerSchema(_)) => {
                    "Berkas backup dibuat oleh Tokari yang lebih baru."
                }
                CoreError::File(_) => "Itu data yang sedang dipakai. Pilih berkas backup.",
                _ => "Berkas ini bukan backup Tokari yang utuh. Pilih berkas lain.",
            })
        })?;
        let store = preview
            .store
            .and_then(|s| serde_json::from_str::<StoreProfile>(&s).ok())
            .map(|s| s.name)
            .unwrap_or_default();
        let made = preview
            .made_at
            .map(|t| format!(", dibuat {}", self.core.local_time(t)))
            .unwrap_or_default();
        let last = preview
            .last_sale
            .map(|t| format!(", terakhir {}", self.core.local_time(t)))
            .unwrap_or_default();
        let mut summary = format!("Backup {store}{made}: {} nota{last}.", preview.sales);
        if !matches!(self.screen, Screen::Setup) {
            match (preview.current_sales, preview.lost) {
                (Some(current), Some(lost)) => {
                    summary.push_str(&format!(" Sekarang: {current} nota."));
                    if lost > 0 {
                        summary.push_str(&format!(
                            " {lost} nota akan hilang karena tidak ada di backup."
                        ));
                    }
                }
                _ => summary.push_str(" Data sekarang tidak bisa dibaca seluruhnya."),
            }
            summary.push_str(" Data sekarang dicadangkan dulu.");
        }
        self.dialog = Dialog::ConfirmRestore { summary };
        self.restoring = Some(file);
        Ok(())
    }

    fn restore(&mut self) -> Result<(), CoreError> {
        self.dialog = Dialog::None;
        let (Some(file), Some(dir)) = (self.restoring.take(), self.backup_dir.clone()) else {
            return Ok(());
        };
        let fresh = self.core.needs_setup()?;
        // An error here means nothing was replaced.
        let problem = self.core.restore(self.session.as_ref(), &file, &dir)?;
        self.session = None;
        self.cart.clear();
        self.unprinted.clear();
        self.backup_failure.clear();
        self.last_copies = (None, None);
        self.screen = Screen::Login;
        self.notice = "Data dipulihkan. Silakan masuk.".into();
        if fresh {
            self.notice
                .push_str(" Lalu pilih lagi folder backup di Pengaturan.");
        }
        if let Some(problem) = problem {
            self.notice
                .push_str(&format!(" Ada langkah yang gagal: {problem}."));
        }
        Ok(())
    }

    pub fn print_finished(&mut self, job: &PrintJob, result: Result<(), String>) {
        if job.job_id.is_empty() {
            self.notice = match &result {
                Ok(()) => "Tes cetak terkirim.".into(),
                Err(e) => format!("Tes cetak gagal: {e}"),
            };
        } else if self.core.receipt_lines(&job.sale_id, false).is_ok() {
            // A restore may have removed the sale while it was printing.
            self.unprinted.retain(|(sale, _)| *sale != job.sale_id);
            if let Err(e) = &result {
                self.unprinted.push((job.sale_id.clone(), e.clone()));
            }
        }
        if let Err(e) = self.core.finish_print(&job.job_id, result) {
            self.notice = message(&e);
        }
    }

    fn when(&self, at: Option<DateTime<Utc>>) -> String {
        at.map(|t| self.core.local_time(t)).unwrap_or_default()
    }

    fn same_disk(&self) -> bool {
        match (self.core.backup_folder(), &self.backup_dir) {
            (Ok(Some(folder)), Some(local)) => platform::same_disk(Path::new(&folder), local),
            _ => false,
        }
    }

    fn print_warning(&self) -> String {
        // With a note open, its own failure matters more than an older one.
        let opened = match &self.dialog {
            Dialog::Receipt { sale_id, .. } => self.unprinted.iter().find(|(s, _)| s == sale_id),
            _ => None,
        };
        let Some((_, reason)) = opened.or(self.unprinted.first()) else {
            return String::new();
        };
        let what = match self.unprinted.len() {
            1 => "Struk tidak tercetak".into(),
            n => format!("{n} struk tidak tercetak"),
        };
        format!("{what}: {reason}. Transaksi tersimpan. Tekan F9 untuk cetak ulang.")
    }

    pub fn view(&self) -> ViewState {
        let rows: Vec<LineView> = self
            .cart
            .lines()
            .iter()
            .map(|line| LineView {
                name: line.unit.name.clone(),
                qty: (line.qty.0 / 1000).to_string(),
                price: format_rupiah(line.unit.price),
                subtotal: line_subtotal(line.unit.price, line.qty)
                    .map(format_rupiah)
                    .unwrap_or_default(),
            })
            .collect();
        let backups = self.core.backup_status().unwrap_or_default();
        ViewState {
            screen: self.screen.clone(),
            dialog: self.dialog.clone(),
            line_count: rows.len().to_string(),
            qty_count: self.cart.qty_units().to_string(),
            total: self.cart.total().map(format_rupiah).unwrap_or_default(),
            selected: rows
                .len()
                .checked_sub(1)
                .map(|last| self.selected.min(last)),
            rows,
            notice: self.notice.clone(),
            print_warning: self.print_warning(),
            backup_folder: backups.folder.clone().unwrap_or_default(),
            backup_status: self.when(backups.local_last),
            backup_external_status: self.when(backups.external_last),
            backup_local_path: self
                .backup_dir
                .as_ref()
                .map(|d| d.display().to_string())
                .unwrap_or_default(),
            backup_same_disk: self.same_disk(),
            backup_warning: self.backup_warning(),
            editing: self.editing.as_ref().map(product_view),
            edits: self.edits,
            error: self.error.clone(),
            search_query: self.search_query.clone(),
            search: self.search.iter().map(product_view).collect(),
            products: self.products.iter().map(product_view).collect(),
            saved: self.saved,
            users: self.core.users().unwrap_or_default(),
            user_name: self
                .session
                .as_ref()
                .map(|s| s.user_name.clone())
                .unwrap_or_default(),
            store: self.core.store().ok(),
            printer: self.core.printer().unwrap_or_default(),
            report: self.report_view(),
            import: self.import_view(),
        }
    }

    fn apply(&mut self, intent: Intent) -> Result<Vec<Effect>, CoreError> {
        match self.screen {
            Screen::Setup | Screen::Recovery { .. } | Screen::Login => {
                self.signed_out(intent)?;
                Ok(Vec::new())
            }
            Screen::Sale | Screen::Products | Screen::Settings | Screen::Report => {
                let Some(session) = self.session.clone() else {
                    return Ok(Vec::new());
                };
                match self.screen {
                    Screen::Sale => self.sale(&session, intent),
                    Screen::Products => self.products_screen(&session, intent),
                    Screen::Report => self.report_screen(&session, intent),
                    _ => self.settings_screen(&session, intent),
                }
            }
        }
    }

    fn signed_out(&mut self, intent: Intent) -> Result<(), CoreError> {
        match (&self.screen, intent) {
            (Screen::Setup, Intent::ChooseRestore(file)) if self.dialog == Dialog::None => {
                self.choose_restore(file)?;
            }
            (Screen::Setup, Intent::ConfirmRestore)
                if matches!(self.dialog, Dialog::ConfirmRestore { .. }) =>
            {
                self.restore()?;
            }
            (Screen::Setup, Intent::Escape) => self.dialog = Dialog::None,
            (Screen::Setup, Intent::Setup(input)) if self.dialog == Dialog::None => {
                let code = self.core.setup(input)?;
                self.screen = Screen::Recovery { code };
            }
            (Screen::Recovery { .. }, Intent::RecoveryNoted) => self.screen = Screen::Login,
            (Screen::Login, Intent::Login { user_id, pin }) => {
                self.session = Some(self.core.login(&user_id, &pin)?);
                self.screen = Screen::Sale;
            }
            (
                Screen::Login,
                Intent::ResetPin {
                    user_id,
                    recovery,
                    new_pin,
                },
            ) => {
                self.core.reset_pin(&user_id, &recovery, &new_pin)?;
                self.notice = "PIN diganti. Silakan masuk.".into();
            }
            _ => {}
        }
        Ok(())
    }

    fn sale(&mut self, s: &Session, intent: Intent) -> Result<Vec<Effect>, CoreError> {
        let idle = self.dialog == Dialog::None;
        let done = matches!(self.dialog, Dialog::Done { .. });
        match intent {
            // Enter on an empty box is not a scan and must not close "Done".
            Intent::Scan(text) if (idle || done) && !text.trim().is_empty() => {
                self.dialog = Dialog::None;
                return self.scan(&text);
            }
            Intent::OpenSearch if idle => self.open_search(String::new())?,
            Intent::Search(query) if self.dialog == Dialog::Search => {
                self.search = self.core.search(&query)?;
                self.search_query = query;
            }
            Intent::Pick(index) if self.dialog == Dialog::Search => {
                if let Some(row) = self.search.get(index).cloned() {
                    self.dialog = Dialog::None;
                    return Ok(vec![self.add(tokari_core::sellable(row))]);
                }
            }
            Intent::SelectLine(index) if idle => {
                self.selected = index.min(self.cart.lines().len().saturating_sub(1));
            }
            Intent::MoveSelection(step) if idle => {
                let last = self.cart.lines().len().saturating_sub(1);
                self.selected = self.selected.saturating_add_signed(step).min(last);
            }
            Intent::OpenQty if idle && !self.cart.lines().is_empty() => self.dialog = Dialog::Qty,
            Intent::SetQty(units) if self.dialog == Dialog::Qty => self.set_qty(s, units)?,
            Intent::RemoveSelected if idle => {
                if let Some(line) = self.cart.remove(self.selected) {
                    self.selected = self.selected.min(self.cart.lines().len().saturating_sub(1));
                    let detail = format!("{} x{}", line.unit.name, line.qty.0 / 1000);
                    self.core.log(s, "sale.line_removed", &detail)?;
                }
            }
            Intent::Undo if idle => {
                let before = self.cart.qty_units();
                self.cart.undo_last_add();
                self.selected = self.selected.min(self.cart.lines().len().saturating_sub(1));
                if self.cart.qty_units() < before {
                    self.core.log(s, "sale.undo", "1")?;
                }
            }
            Intent::Escape => self.escape(),
            Intent::ConfirmClear if self.dialog == Dialog::ConfirmClear => {
                let detail = format!(
                    "lines={} total={}",
                    self.cart.lines().len(),
                    self.cart.total().unwrap_or_default().0
                );
                self.cart.clear();
                self.dialog = Dialog::None;
                self.core.log(s, "sale.cleared", &detail)?;
            }
            Intent::QuickAdd { name, price } => {
                if let Dialog::QuickAdd { barcode } = self.dialog.clone() {
                    return self.save_product(
                        s,
                        None,
                        name,
                        &price,
                        barcode.clone(),
                        Some(barcode),
                    );
                }
            }
            Intent::ConfirmZeroPrice if self.dialog == Dialog::ConfirmZeroPrice => {
                return self.confirm_zero_price(s);
            }
            Intent::OpenPay if idle && !self.cart.lines().is_empty() => self.dialog = Dialog::Pay,
            Intent::Pay(amount) if self.dialog == Dialog::Pay => return self.pay(s, &amount),
            Intent::Reprint if idle || done => {
                // The receipt that failed comes first; otherwise the latest sale.
                let target = match self.unprinted.first().filter(|_| !done) {
                    Some((sale, _)) => Some(sale.clone()),
                    None => self.core.last_sale_id()?,
                };
                let Some(sale_id) = target else {
                    self.notice = "Belum ada transaksi untuk dicetak.".into();
                    return Ok(Vec::new());
                };
                return self.reprint(s, &sale_id);
            }
            Intent::SavePdf if idle || done => {
                let sale_id = match &self.dialog {
                    Dialog::Done { sale_id, .. } => Some(sale_id.clone()),
                    _ => self.core.last_sale_id()?,
                };
                match sale_id {
                    Some(id) => self.save_pdf(&id)?,
                    None => self.notice = "Belum ada transaksi.".into(),
                }
            }
            Intent::CloseDone if done => self.dialog = Dialog::None,
            Intent::DismissPrintWarning => self.unprinted.clear(),
            Intent::OpenProducts if idle => {
                self.product_query.clear();
                self.refresh_products()?;
                self.screen = Screen::Products;
            }
            Intent::OpenSettings if idle => self.screen = Screen::Settings,
            Intent::OpenReport if idle => self.open_report()?,
            Intent::Logout if idle => {
                self.session = None;
                self.screen = Screen::Login;
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    fn reprint(&mut self, s: &Session, sale_id: &str) -> Result<Vec<Effect>, CoreError> {
        Ok(match self.core.prepare_print(s, sale_id, true)? {
            Some(job) => vec![Effect::Print(job)],
            None => {
                self.notice = "Printer belum diatur. Buka pengaturan (Ctrl+,).".into();
                Vec::new()
            }
        })
    }

    fn save_pdf(&mut self, sale_id: &str) -> Result<(), CoreError> {
        let path = self.core.save_pdf(sale_id, &self.pdf_dir)?;
        self.notice = format!("PDF disimpan: {}", path.display());
        Ok(())
    }

    /// The folder that holds the receipts folder.
    fn output_dir(&self) -> PathBuf {
        self.pdf_dir.parent().unwrap_or(&self.pdf_dir).to_path_buf()
    }

    fn products_screen(&mut self, s: &Session, intent: Intent) -> Result<Vec<Effect>, CoreError> {
        // A second Enter arrives before the form has emptied; saving again
        // would make a twin.
        let just_added = self.just_added.take();
        if let Intent::SaveProduct {
            id: None,
            name,
            price,
            barcode,
        } = &intent
        {
            let sent = (name.clone(), price.clone(), barcode.clone());
            if just_added == Some(sent.clone()) {
                self.just_added = just_added;
                return Ok(Vec::new());
            }
            let before = self.saved;
            let effects =
                self.save_product(s, None, sent.0.clone(), price, barcode.clone(), None)?;
            if self.saved != before {
                self.just_added = Some(sent);
            }
            return Ok(effects);
        }
        match intent {
            Intent::ConfirmZeroPrice if self.dialog == Dialog::ConfirmZeroPrice => {
                return self.confirm_zero_price(s);
            }
            _ if self.dialog == Dialog::Import => self.import_dialog(s, intent)?,
            Intent::Escape if self.dialog != Dialog::None => self.escape(),
            Intent::Escape | Intent::Back => self.screen = Screen::Sale,
            _ if self.dialog != Dialog::None => {}
            Intent::ImportFile(path) => self.read_import(&path)?,
            Intent::SaveTemplate => {
                let path = self.core.save_template(&self.output_dir())?;
                self.notice = format!("Templat disimpan: {}", path.display());
            }
            Intent::Search(query) => {
                self.product_query = query;
                self.refresh_products()?;
            }
            Intent::PickProduct(index) => {
                if let Some(row) = self.products.get(index) {
                    self.editing = Some(row.clone());
                    self.edits += 1;
                }
            }
            Intent::SaveProduct {
                id,
                name,
                price,
                barcode,
            } => return self.save_product(s, id, name, &price, barcode, None),
            Intent::ArchiveProduct(id) => {
                self.core.archive_product(s, &id)?;
                self.refresh_products()?;
                self.notice = "Barang diarsipkan.".into();
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    fn settings_screen(&mut self, s: &Session, intent: Intent) -> Result<Vec<Effect>, CoreError> {
        let asking = matches!(self.dialog, Dialog::ConfirmRestore { .. });
        match intent {
            Intent::ConfirmRestore if asking => self.restore()?,
            Intent::Escape if asking => self.dialog = Dialog::None,
            _ if asking => {}
            Intent::Escape | Intent::Back => self.screen = Screen::Sale,
            Intent::SetBackupFolder(folder) => {
                let chosen = folder.is_some();
                self.core.set_backup_folder(s, folder)?;
                // A copy now, so the folder is not believed to hold one before
                // it does.
                if chosen {
                    self.back_up();
                    if self.backup_warning().is_empty() {
                        self.notice = "Folder dipilih dan salinan dibuat.".into();
                    }
                }
            }
            Intent::BackupNow => {
                self.back_up();
                if self.backup_warning().is_empty() {
                    self.notice = "Backup selesai.".into();
                }
            }
            Intent::ChooseRestore(file) => self.choose_restore(file)?,
            Intent::SaveSettings(store, printer) => {
                self.core.save_settings(s, store, printer)?;
                self.notice = "Pengaturan disimpan.".into();
            }
            Intent::TestPrint(printer) => {
                return Ok(vec![Effect::Print(self.core.test_print(&printer)?)]);
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    fn scan(&mut self, text: &str) -> Result<Vec<Effect>, CoreError> {
        match self.core.scan(text)? {
            Scan::Found(unit) => Ok(vec![self.add(unit)]),
            Scan::Unknown(code) => {
                if code.bytes().all(|b| b.is_ascii_digit()) {
                    self.dialog = Dialog::QuickAdd { barcode: code };
                } else {
                    self.open_search(code)?;
                }
                Ok(vec![Effect::Beep(BeepKind::Error)])
            }
            Scan::Empty => Ok(Vec::new()),
        }
    }

    fn open_search(&mut self, query: String) -> Result<(), CoreError> {
        self.search = self.core.search(&query)?;
        self.search_query = query;
        self.dialog = Dialog::Search;
        Ok(())
    }

    fn add(&mut self, unit: SellableUnit) -> Effect {
        match self.cart.add(unit) {
            Ok(index) => {
                self.selected = index;
                Effect::Beep(BeepKind::Ok)
            }
            Err(e) => {
                self.notice = domain_message(&e).into();
                Effect::Beep(BeepKind::Error)
            }
        }
    }

    fn set_qty(&mut self, s: &Session, units: u32) -> Result<(), CoreError> {
        let before = self.cart.lines().get(self.selected).map(|l| l.qty);
        self.cart.set_qty(self.selected, units)?;
        self.dialog = Dialog::None;
        if let (Some(before), Some(line)) = (before, self.cart.lines().get(self.selected))
            && line.qty < before
        {
            let detail = format!("{} {} -> {units}", line.unit.name, before.0 / 1000);
            self.core.log(s, "sale.qty_reduced", &detail)?;
        }
        Ok(())
    }

    /// Closes the open dialog, or asks to empty the note if none is open.
    fn escape(&mut self) {
        self.dialog = match std::mem::take(&mut self.dialog) {
            Dialog::ConfirmZeroPrice => match self.unconfirmed.take().and_then(|u| u.quick_add) {
                Some(barcode) => Dialog::QuickAdd { barcode },
                None => Dialog::None,
            },
            Dialog::None if !self.cart.lines().is_empty() => Dialog::ConfirmClear,
            _ => Dialog::None,
        };
    }

    fn pay(&mut self, s: &Session, amount: &str) -> Result<Vec<Effect>, CoreError> {
        let total = self.cart.total()?;
        let tendered = if amount.trim().is_empty() {
            total.0
        } else {
            self.typed_amount(amount, "Isi uang dengan angka saja, contoh 50000.")?
        };
        // Wrong amounts are reported beside the input; anything past this point
        // is a failure to save, which gets its own dialog.
        check_cash(total, Money(tendered))?;
        let checkout = match self.core.checkout(s, &self.cart, Money(tendered)) {
            Ok(checkout) => checkout,
            Err(e) => {
                self.dialog = Dialog::Error {
                    message: format!("Transaksi belum tersimpan. {}", message(&e)),
                };
                return Ok(vec![Effect::Beep(BeepKind::Error)]);
            }
        };
        self.cart.clear();
        self.selected = 0;
        let sale_id = checkout.sale.id;
        // The sale is saved, so the screen says so even if what follows fails.
        self.dialog = Dialog::Done {
            sale_id: sale_id.clone(),
            change: checkout.sale.change,
            preview: self.core.receipt_lines(&sale_id, false).unwrap_or_default(),
        };
        if checkout.clock_rolled_back {
            self.notice = "Jam komputer lebih awal dari transaksi sebelumnya. \
                           Periksa tanggal dan jam Windows."
                .into();
        }
        match self.core.prepare_print(s, &sale_id, false) {
            Ok(Some(job)) => Ok(vec![Effect::Print(job)]),
            Ok(None) => Ok(Vec::new()),
            Err(e) => {
                self.notice = format!("Struk tidak tercetak. {} Tekan F9.", message(&e));
                Ok(Vec::new())
            }
        }
    }

    /// Money typed into a field, refusing what a scanner would have put there.
    fn typed_amount(&self, text: &str, hint: &'static str) -> Result<i64, CoreError> {
        let text = text.trim();
        let registered = !text.contains('.') && matches!(self.core.scan(text)?, Scan::Found(_));
        if registered || looks_like_barcode(text) {
            return Err(CoreError::InvalidInput(
                "Itu barcode, bukan nominal. Untuk angka besar pakai titik, contoh 50.000.",
            ));
        }
        parse_amount(text).ok_or(CoreError::InvalidInput(hint))
    }

    fn save_product(
        &mut self,
        s: &Session,
        id: Option<String>,
        name: String,
        price: &str,
        barcode: String,
        quick_add: Option<String>,
    ) -> Result<Vec<Effect>, CoreError> {
        let price = self.typed_amount(price, "Isi harga dengan angka saja, contoh 3500.")?;
        let product = Unconfirmed {
            id,
            name,
            barcode,
            quick_add,
        };
        if price == 0 {
            self.unconfirmed = Some(product);
            self.dialog = Dialog::ConfirmZeroPrice;
            return Ok(Vec::new());
        }
        self.store_product(s, product, Money(price))
    }

    fn confirm_zero_price(&mut self, s: &Session) -> Result<Vec<Effect>, CoreError> {
        let Some(product) = self.unconfirmed.take() else {
            self.dialog = Dialog::None;
            return Ok(Vec::new());
        };
        // Back to where it came from first, so an error is shown there.
        self.dialog = match &product.quick_add {
            Some(barcode) => Dialog::QuickAdd {
                barcode: barcode.clone(),
            },
            None => Dialog::None,
        };
        self.store_product(s, product, Money(0))
    }

    fn store_product(
        &mut self,
        s: &Session,
        p: Unconfirmed,
        price: Money,
    ) -> Result<Vec<Effect>, CoreError> {
        if let Some(id) = &p.id {
            self.core
                .update_product(s, id, &p.name, price, &p.barcode)?;
        } else {
            let unit = self.core.add_product(s, &p.name, price, &p.barcode)?;
            if p.quick_add.is_some() {
                self.dialog = Dialog::None;
                return Ok(vec![self.add(unit)]);
            }
        }
        self.saved += 1;
        self.notice = "Barang disimpan.".into();
        self.refresh_products()?;
        Ok(Vec::new())
    }

    fn refresh_products(&mut self) -> Result<(), CoreError> {
        self.products = self.core.search(&self.product_query)?;
        Ok(())
    }
}

mod import;
mod report;
#[cfg(test)]
mod tests;

pub use import::ImportView;
pub use report::{BestView, NoteView, ReportView};
