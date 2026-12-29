//! What the screens show and what happens on each action. No Slint types here,
//! so every rule of the cashier flow can be tested without a window.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use tokari_core::{
    Core, CoreError, Correctable, Display, DrawerCount, Exchange, PackForm, PrintJob,
    PrinterConfig, ProductForm, Right, Scan, Session, SetupInput, StoreProfile,
};
use tokari_data::DataError;
use tokari_data::products::ProductRow;
use tokari_data::shifts::CashKind;
use tokari_domain::*;
use tokari_print::Line;
use tokari_update::Release;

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
    Cash,
    Customers,
    Users,
    /// See [`ViewState::office`].
    Office,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Dialog {
    #[default]
    None,
    Search,
    QuickAdd {
        barcode: String,
        /// From the catalog, if it knows the barcode.
        name: String,
    },
    Qty,
    /// Off the selected line, or off the whole note.
    Discount {
        note: bool,
    },
    /// The price of a product that has none of its own.
    OpenPrice,
    /// Whom the note is for.
    Buyer,
    NewBuyer,
    /// Units and barcodes of a product; see [`ViewState::terms`].
    Units,
    /// Its other prices.
    Offers,
    Pay,
    /// Asks for the reference of a part not paid in cash.
    PayReference {
        method: Method,
        amount: Money,
        /// The money has not been seen to arrive.
        pending: bool,
    },
    /// Who will owe `amount`; see [`ViewState::pay`].
    PickCustomer {
        amount: Money,
    },
    NewCustomer {
        amount: Money,
    },
    /// A payment of the customer on screen.
    DebtPay,
    DebtCard,
    ConfirmErase,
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
        can: Correctable,
        /// Money is still awaited.
        pending: bool,
    },
    /// Asks which note to open.
    FindNote,
    /// Choosing what comes back; see [`ViewState::correction`].
    ReturnItems,
    /// Reason and PIN for a correction.
    Approve,
    /// Something that needs a reason, or the PIN of whoever is in
    /// [`ViewState::approver`].
    Ask {
        title: String,
        reason: bool,
    },
    /// What to call the note being set aside.
    Hold,
    /// Notes set aside; see [`ViewState::held`].
    Held,
    ConfirmDiscard {
        name: String,
    },
    /// The next cashier and their PIN.
    HandOver,
    /// How shifts came out, by who closed them.
    Balances,
    /// Goods that came back without their note.
    ReturnSlip {
        return_id: String,
        preview: Vec<Line>,
    },
    /// Money put in the drawer or taken out.
    CashMove {
        kind: CashKind,
    },
    CashCount,
    /// What was counted is not what should be there.
    CashDiff {
        expected: String,
        counted: String,
        difference: String,
    },
    ShiftReport {
        shift_id: String,
        preview: Vec<Line>,
    },
    /// What an import would do; see [`ViewState::import`].
    Import,
    /// Goods coming in, counted in larger units or in pieces.
    StockIn {
        in_pack: bool,
    },
    StockCount,
    StockCard,
    /// See [`ViewState::form`].
    Form,
    /// Goes ahead with Enter.
    Confirm {
        title: String,
        accept: String,
    },
    Error {
        message: String,
    },
}

pub enum Intent {
    /// The answers so far, and the position in [`tokari_core::Trade::ALL`].
    SetupNext {
        trade: usize,
        input: SetupInput,
    },
    SetupBack,
    /// All answers, from the last page.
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
    SetQty(Qty),
    /// Sells the selected line by another unit.
    NextUnit,
    OpenDiscount,
    ToggleDiscount,
    /// `10%`, an amount, or nothing.
    SetDiscount(String),
    SetPrice(String),
    OpenBuyer,
    RemoveBuyer,
    /// Goods on the return dialog go back for others.
    Exchange {
        reason: String,
        pin: String,
    },
    CustomerLevel(usize),
    /// These name the product on the form, as the stock dialogs do.
    OpenUnits(String),
    OpenOffers(String),
    MoveTerm(isize),
    PickTerm(usize),
    NewTerm,
    RemoveTerm,
    SaveUnit {
        name: String,
        size: String,
        price: String,
        barcodes: String,
    },
    /// Sold by weight, priced by the cashier, or without VAT.
    ToggleTrait(usize),
    SaveOffer {
        /// Position in [`TermsView::units`].
        unit: usize,
        min_qty: String,
        /// Everyone, a level, or one customer.
        who: usize,
        customer: String,
        price: String,
    },
    AddTaxRate {
        from: String,
        rate: String,
        base: String,
    },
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
    /// Cash for part of what is due.
    PayPartCash(String),
    PayWith {
        method: Method,
        amount: String,
    },
    PayReference(String),
    TogglePending,
    SearchCustomer(String),
    PickCustomer(usize),
    MoveCustomer(isize),
    OpenNewCustomer,
    NewCustomer {
        name: String,
        phone: String,
    },
    OpenCustomers,
    SaveCustomer {
        /// Empty for a new one.
        id: String,
        name: String,
        phone: String,
        limit: String,
    },
    OpenDebtPay,
    DebtMethod(usize),
    PayDebt {
        amount: String,
        reference: String,
    },
    OpenDebtCard,
    OpenErase,
    ConfirmErase,
    /// The transfer awaited for the open note has arrived.
    ConfirmPayment,
    /// Another way to hand money back.
    NextRefundMethod,
    OpenXReport,
    Reprint,
    SavePdf,
    CloseDone,
    OpenProducts,
    SaveProduct {
        id: Option<String>,
        name: String,
        price: String,
        barcode: String,
        extras: ProductExtras,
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
    OpenFindNote,
    /// A number, its last digits, or nothing for the latest note.
    FindNote(String),
    /// Starts cancelling the open note, or taking goods back.
    OpenVoid,
    OpenReturn,
    MoveReturn(isize),
    /// More or fewer of a line come back; `None` is the selected one.
    ReturnQty {
        line: Option<usize>,
        step: i32,
    },
    /// All of the selected line, or none.
    ReturnAll,
    ToggleRestock,
    ReturnNext,
    Approve {
        reason: String,
        pin: String,
    },
    OpenCash,
    OpenShift(String),
    OpenCashMove {
        kind: CashKind,
    },
    CashMove {
        amount: String,
        reason: String,
    },
    OpenCashCount,
    /// Pieces of each denomination, as typed.
    CashCount(Vec<String>),
    /// Closes with the reason for the difference.
    CloseShift(String),
    SelectShift(usize),
    MoveShift(isize),
    OpenShiftReport,
    ImportFile(PathBuf),
    /// Whether products already there take the name and price of the file.
    SetImportUpdate(bool),
    ConfirmImport,
    SaveImportFailures,
    SaveTemplate,
    ExportProducts,
    /// A package for the catalog was picked.
    CatalogFile(PathBuf),
    /// These name the product on the form, so a stale one is never changed.
    OpenStockIn(String),
    OpenStockCount(String),
    OpenStockCard(String),
    /// Switches goods coming in between the larger unit and pieces.
    StockUnit,
    StockIn {
        count: String,
        price: String,
    },
    /// The count or price was changed after it was doubted.
    StockInEdited,
    /// Keeps the purchase price that was doubted.
    StockInAnyway,
    StockCount {
        packs: String,
        pieces: String,
    },
    /// Shows only products that need buying, or all again.
    ToggleLow,
    /// Someone else gives their PIN.
    NextApprover,
    Answer {
        reason: String,
        pin: String,
    },
    OpenDrawer,
    /// Takes back what is on the note.
    OpenBlindReturn,
    /// Sets the note aside, or lists those that are.
    OpenHold,
    Hold(String),
    MoveHeld(isize),
    SelectHeld(usize),
    Recall,
    OpenDiscard,
    ConfirmDiscard,
    /// The product with this quick key.
    Quick(usize),
    OpenHandOver,
    HandOver(String),
    OpenBalances,
    OpenUsers,
    PickUser(usize),
    MoveUser(isize),
    NewUser,
    SaveUser {
        /// Empty for a new one.
        id: String,
        name: String,
        /// Position in [`UsersView::roles`].
        role: usize,
        /// Empty to keep the one they have.
        pin: String,
    },
    /// Switches the user on the form off or on.
    ToggleUser,
    ToggleAccess(usize),
    OpenOffice,
    /// The page of a product in the back office.
    OpenDetails(String),
    OfficeMove(isize),
    OfficeSelect(usize),
    /// Opens the selected row, or looks for what was typed.
    OfficeEnter(String),
    /// Ctrl and a letter.
    OfficeKey(String),
    SubmitForm(Vec<String>),
    /// Yes to [`Dialog::Confirm`].
    Accept,
    /// Tries things out on a copy of the shop.
    StartPractice,
    EndPractice,
    SetDisplay(Display),
    /// Everything larger, or smaller when negative.
    Zoom(isize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeepKind {
    Ok,
    /// Nothing has that barcode.
    Unknown,
    Refused,
}

#[derive(Debug)]
pub enum Effect {
    Print(PrintJob),
    Beep(BeepKind),
    /// Asks for a file; answered with [`Intent::CatalogFile`].
    PickCatalogFile,
    /// Looks for a newer catalog; answered with [`App::catalog_fetched`].
    FetchCatalog {
        current: String,
        /// Not wanted, even if it is newer.
        skip: Option<String>,
    },
    /// Looks for a newer Tokari; answered with [`App::release_fetched`].
    FetchRelease,
    /// Answered with [`App::installer_fetched`].
    FetchInstaller(Release),
    /// Shows [`ViewState::busy`], and then calls [`App::work`].
    Work,
    /// Closes the program and lets this copy of it do the job.
    Replace {
        helper: PathBuf,
        job: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineView {
    pub name: String,
    pub qty: String,
    pub price: String,
    pub subtotal: String,
    /// Why the price is what it is.
    pub info: String,
    /// What is on record when the note asks for more than that.
    pub warning: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductView {
    pub id: String,
    pub name: String,
    pub price: String,
    pub barcode: String,
    /// Empty until stock is counted.
    pub stock: String,
    pub low: bool,
    /// Average cost of a piece; empty while unknown.
    pub average: String,
    pub extras: ProductExtras,
    /// The smallest unit it is sold by.
    pub unit: String,
}

/// What the one signed in may do, so that the rest is not offered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rights {
    pub sell: bool,
    pub price: bool,
    pub cost: bool,
    pub receive: bool,
    pub reports: bool,
    pub cash_reports: bool,
    pub credit: bool,
    pub manage: bool,
    /// Something in the back office.
    pub office: bool,
}

/// Everything a screen needs, already formatted.
#[derive(Debug, Clone, Default)]
pub struct ViewState {
    pub screen: Screen,
    pub dialog: Dialog,
    pub setup: SetupView,
    pub display: Display,
    /// What to try next; empty unless someone practises.
    pub practice: String,
    pub can_practise: bool,
    /// Nothing has been sold here yet, and the one signed in can set things up.
    pub welcome: bool,
    /// What takes a moment; empty for nothing.
    pub busy: String,
    pub rows: Vec<LineView>,
    pub line_count: String,
    pub qty_count: String,
    pub total: String,
    /// What the total is made of, such as a discount or tax.
    pub summary: String,
    /// The discount on the selected line and on the note, as typed.
    pub discounts: (String, String),
    pub buyer: String,
    pub exchanging: bool,
    /// The product whose price is asked for.
    pub unpriced: String,
    pub terms: Option<TermsView>,
    /// Counts units put on the form.
    pub term_loads: u32,
    /// The VAT rate in force and any to come.
    pub tax_rates: String,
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
    pub stock_card: Vec<MoveView>,
    pub stock_in_doubt: bool,
    /// How many products need buying.
    pub low_count: usize,
    pub only_low: bool,
    pub import: Option<ImportView>,
    pub correction: Option<CorrectionView>,
    pub cash: Option<CashView>,
    pub pay: PayView,
    pub customers: Option<CustomersView>,
    /// Counts customers put on the form, so that typing is not overwritten.
    pub customer_loads: u32,
    pub rights: Rights,
    /// How many of the next item, such as `12 x`; empty for one.
    pub times: String,
    /// Names on the quick keys.
    pub quick: Vec<String>,
    pub held_count: usize,
    pub held: Vec<HeldView>,
    pub held_selected: usize,
    /// Whose PIN is asked for; empty for one's own.
    pub approver: String,
    /// Someone else could give it too.
    pub more_approvers: bool,
    /// The count is for handing the drawer over, not for closing it.
    pub handing: bool,
    pub balances: Vec<BalanceView>,
    pub staff: Option<UsersView>,
    /// Counts users put on the form.
    pub user_loads: u32,
    pub office: Option<OfficeView>,
    pub form: Option<FormView>,
    /// Counts forms opened, so that typing is not overwritten.
    pub form_loads: u32,
}

/// A product form as typed.
#[derive(Clone, PartialEq)]
struct TypedProduct {
    name: String,
    price: String,
    barcode: String,
    extras: ProductExtras,
}

/// A product waiting for the cashier to confirm a price of zero.
struct Unconfirmed {
    id: Option<String>,
    name: String,
    barcode: String,
    pack: Option<PackForm>,
    min_stock: u32,
    alias: String,
    quick: bool,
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
    search: Vec<SearchHit>,
    product_query: String,
    products: Vec<ProductRow>,
    unconfirmed: Option<Unconfirmed>,
    /// Where the copies on this PC go; `None` turns backups off.
    backup_dir: Option<PathBuf>,
    /// A backup that could not even be attempted.
    backup_failure: String,
    /// The daily check could not be made.
    check_failure: String,
    /// Why the last local and folder copies failed, from the attempt itself:
    /// on a full disk the stored status may not have been written.
    last_copies: (Option<String>, Option<String>),
    restoring: Option<PathBuf>,
    /// The new product just saved, until anything else happens.
    just_added: Option<TypedProduct>,
    saved: u32,
    report: Option<report::Opened>,
    import: Option<import::Pending>,
    stock_card: Vec<MoveView>,
    /// Goods in with a purchase price that looks wrong.
    doubted: Option<(Qty, Money)>,
    only_low: bool,
    low_count: usize,
    correcting: Option<corrections::Correcting>,
    drawer: Option<cash::Drawer>,
    /// The count waiting for a reason why it differs.
    counted: Option<DrawerCount>,
    paying: payment::Paying,
    book: customers::Book,
    customer_loads: u32,
    /// The note as last written to the database.
    kept: Cart,
    /// The note was open when the program stopped, and nobody was told yet.
    recovered: bool,
    /// How many of the next item.
    times: Option<Qty>,
    quick: Vec<ProductRow>,
    shelf: notes::Shelf,
    /// Who could give their PIN, the chosen one first; empty for one's own.
    approvers: Vec<(String, String)>,
    asking: Option<approval::Asking>,
    /// A return without a note, and whether the goods can be sold again.
    blind: Option<bool>,
    /// The drawer goes to the next cashier, with the reason for a difference.
    handing: Option<String>,
    /// Who closed the shift on screen.
    closer: Option<Session>,
    balances: Vec<BalanceView>,
    staff: users::Staff,
    user_loads: u32,
    /// Goods brought back that pay for the note.
    exchange: Option<Exchange>,
    /// Waiting for its price.
    unpriced: Option<SellableUnit>,
    terms: pricing::Terms,
    term_loads: u32,
    office: office::Office,
    office_opens: u32,
    form: form::Form,
    form_loads: u32,
    updates: goods::Updates,
    wizard: start::Wizard,
    /// The shop itself while someone practises.
    aside: Option<start::Aside>,
    /// Nothing had been sold yet when someone signed in.
    fresh: bool,
    renewal: renewal::Renewal,
    working: Option<renewal::Work>,
    /// The printer that took over for the chosen one, once that was told.
    stand_in: String,
}

fn refusal(right: Right) -> &'static str {
    match right {
        Right::Sell => "Pengguna ini tidak bisa berjualan.",
        Right::Correct
        | Right::OpenDrawer
        | Right::Count
        | Right::CashReports
        | Right::Discount => "Ini perlu supervisor, admin, atau pemilik.",
        Right::SeeCost => "Modal barang tidak ditampilkan untuk pengguna ini.",
        Right::ChangePrice => "Barang dan harganya hanya bisa diubah admin atau pemilik.",
        Right::Purchase => "Pembelian dan biaya hanya untuk yang boleh melihat modal.",
        Right::Receive => "Pengguna ini tidak bisa mencatat barang masuk.",
        Right::Reports => "Laporan penjualan hanya untuk pemilik.",
        Right::Credit => "Batas kasbon dan penghapusan pelanggan perlu supervisor.",
        Right::Manage => "Pengaturan hanya untuk admin dan pemilik.",
    }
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
        CoreError::NeedsApproval(right) => refusal(*right).into(),
        CoreError::Data(DataError::File(cause)) => format!("Berkas tidak bisa dipakai: {cause}."),
        CoreError::Domain(e) => domain_message(e).into(),
        CoreError::Data(DataError::Invalid(e)) => domain_message(e).into(),
        CoreError::Data(DataError::DuplicateBarcode) => "Barcode sudah dipakai barang lain.".into(),
        CoreError::Data(DataError::DiskFull) => {
            "Penyimpanan penuh. Kosongkan ruang disk lalu coba lagi.".into()
        }
        CoreError::Data(DataError::Stale) => {
            "Data sudah berubah. Tutup lalu buka lagi untuk melihat yang terbaru.".into()
        }
        CoreError::Data(_) => "Data tidak bisa disimpan. Coba lagi.".into(),
    }
}

fn domain_message(error: &DomainError) -> &'static str {
    match error {
        DomainError::NotEnoughCash => {
            "Uang kurang dari tagihan. Tekan F4 bila sisanya dibayar cara lain."
        }
        DomainError::TooMuchPaid => "Lebih dari sisa tagihan. Hanya tunai yang diberi kembalian.",
        DomainError::TooMuchCash => "Nominal terlalu besar. Ketik ulang.",
        DomainError::PriceOutOfRange => "Harga harus 0 sampai 1.000.000.000.",
        DomainError::QtyOutOfRange => "Jumlah harus 1 sampai 9999.",
        DomainError::QtyNotWhole => "Barang ini tidak dijual timbang, jadi jumlahnya harus bulat.",
        DomainError::NoSuchLine => "Pilih barang di nota dulu.",
        DomainError::Overflow => "Angka terlalu besar.",
    }
}

fn product_view(row: &ProductRow) -> ProductView {
    ProductView {
        stock: stock_text(row),
        low: row.is_low(),
        average: row
            .average
            .map(|c| format_rupiah(c.rupiah()))
            .unwrap_or_default(),
        extras: ProductExtras::of(row),
        unit: row.unit_name.clone(),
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
        let office = office::Office::new(core.today());
        let mut app = App {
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
            check_failure: String::new(),
            last_copies: (None, None),
            restoring: None,
            just_added: None,
            saved: 0,
            report: None,
            import: None,
            stock_card: Vec::new(),
            doubted: None,
            only_low: false,
            low_count: 0,
            correcting: None,
            drawer: None,
            counted: None,
            paying: Default::default(),
            book: Default::default(),
            customer_loads: 0,
            kept: Cart::default(),
            recovered: false,
            times: None,
            quick: Vec::new(),
            shelf: Default::default(),
            approvers: Vec::new(),
            asking: None,
            blind: None,
            handing: None,
            closer: None,
            balances: Vec::new(),
            staff: Default::default(),
            user_loads: 0,
            exchange: None,
            unpriced: None,
            terms: Default::default(),
            term_loads: 0,
            office,
            office_opens: 0,
            form: Default::default(),
            form_loads: 0,
            updates: Default::default(),
            wizard: Default::default(),
            aside: None,
            fresh: false,
            renewal: Default::default(),
            working: None,
            stand_in: String::new(),
        };
        app.reopen_note()?;
        Ok(app)
    }

    /// Applies one action. Actions that do not fit the current screen and
    /// dialog are ignored, so a stray key or scan cannot do harm.
    pub fn handle(&mut self, intent: Intent) -> Vec<Effect> {
        // A second Enter, sent before the dialog had closed.
        let late = match &intent {
            Intent::StockIn { .. }
            | Intent::StockCount { .. }
            | Intent::CashMove { .. }
            | Intent::PayDebt { .. } => self.dialog == Dialog::None,
            Intent::Approve { .. } => self.dialog != Dialog::Approve,
            Intent::SubmitForm(_) => self.dialog != Dialog::Form,
            Intent::CashCount(_) => self.dialog != Dialog::CashCount,
            Intent::CloseShift(_) => !matches!(self.dialog, Dialog::CashDiff { .. }),
            Intent::OpenShift(_) => matches!(self.core.shift(), Ok(Some(_))),
            _ => false,
        };
        if late {
            return Vec::new();
        }
        // These change how things look and nothing else, not even a message.
        match intent {
            Intent::Zoom(step) => {
                self.zoom(step);
                return Vec::new();
            }
            Intent::SetDisplay(display) => {
                self.set_display(display);
                return Vec::new();
            }
            _ => {}
        }
        self.notice.clear();
        self.error.clear();
        let mut effects = match self.apply(intent) {
            Ok(effects) => effects,
            Err(e) => {
                if matches!(e, CoreError::WrongPin | CoreError::Locked { .. }) {
                    self.keep_locks();
                }
                self.error = message(&e);
                vec![Effect::Beep(BeepKind::Refused)]
            }
        };
        if let Err(e) = self.keep_note() {
            self.notice = format!("Nota ini belum aman bila listrik padam. {}", message(&e));
            effects.push(Effect::Beep(BeepKind::Refused));
        }
        effects
    }

    pub(crate) fn rights(&self) -> Rights {
        let Some(s) = &self.session else {
            return Rights::default();
        };
        let may = |right| self.core.may(s, right);
        Rights {
            sell: may(Right::Sell),
            price: may(Right::ChangePrice),
            cost: may(Right::SeeCost),
            receive: may(Right::Receive),
            reports: may(Right::Reports),
            cash_reports: may(Right::CashReports),
            credit: may(Right::Credit),
            manage: may(Right::Manage),
            office: self.has_office(s),
        }
    }

    /// Turns backups on, keeping the copies on this PC in `dir`.
    pub fn set_backup_dir(&mut self, dir: PathBuf) {
        self.backup_dir = Some(dir);
    }

    /// Backs up if it is time, and installs a catalog that was found. Call now
    /// and then. `false` means a note is open
    /// and the call should be repeated soon.
    pub fn tick(&mut self) -> bool {
        // Reads everything, so not while a customer waits.
        if self.cart.lines().is_empty() && matches!(self.core.check_due(), Ok(true)) {
            self.check_failure = match self.core.run_checks() {
                Ok(_) => String::new(),
                Err(e) => format!("Pemeriksaan harian gagal. {}", message(&e)),
            };
        }
        let settled = self.install_found();
        let backed_up = match self.core.backup_due() {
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
        };
        settled && backed_up
    }

    /// Returns what the cashier should be told before the program ends.
    pub fn backup_on_close(&mut self) -> Option<String> {
        // The shop is backed up, not the copy. What failed is in its own place.
        let _ = self.end_practice();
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

    /// What the daily check found, for those who can do something about it.
    fn check_warning(&self) -> String {
        if !self.rights().manage {
            return String::new();
        }
        match self.core.check_result() {
            Ok((found, _)) if !found.is_empty() => format!(
                "Pemeriksaan harian menemukan data yang tidak cocok. {} Simpan backup lalu \
                 hubungi pengembang.",
                found.join(" ")
            ),
            _ => self.check_failure.clone(),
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
                // The cause already says what to do when it is another drive.
                parts.push(if cause.contains("pilih lagi") {
                    format!("Salinan ke folder backup gagal ({cause}).")
                } else {
                    format!(
                        "Salinan ke folder backup gagal ({cause}). Pasang flashdisknya, \
                         lalu buka Pengaturan dan tekan Backup sekarang."
                    )
                });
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
        self.empty_note();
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

    /// `result` names the printer that was used if it is not the chosen one.
    pub fn print_finished(&mut self, job: &PrintJob, result: Result<Option<String>, String>) {
        // It may have been sent before someone began to practise.
        let elsewhere = self.aside.is_some()
            && !job.sale_id.is_empty()
            && self.core.receipt_lines(&job.sale_id, false).is_err();
        let used = result.as_ref().ok().cloned().flatten();
        let result = result.map(|_| ());
        match elsewhere {
            true => self.on_shop(|app| app.printed(job, result)),
            false => self.printed(job, result),
        }
        if let Some(name) = used.filter(|name| *name != self.stand_in) {
            self.notice = format!(
                "{} Printer yang dipilih tidak tersambung, jadi dicetak di {name}.",
                self.notice
            )
            .trim()
            .into();
            self.stand_in = name;
        }
    }

    fn printed(&mut self, job: &PrintJob, result: Result<(), String>) {
        if job.job_id.is_empty() {
            self.notice = match &result {
                // Seen on paper; nothing to add to what the screen says.
                Ok(()) if job.title != "Tes cetak" => return,
                Ok(()) => "Tes cetak terkirim tanpa galat. Periksa hasilnya di kertas.".into(),
                Err(e) if job.title == "Tes cetak" => format!("Tes cetak gagal: {e}"),
                // Beside what it already says, such as the money to give back.
                Err(e) => format!("{} {} gagal dicetak: {e}", self.notice, job.title)
                    .trim()
                    .into(),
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
        format!("{what}: {reason}. Transaksi tersimpan. Tekan F9 bila perlu cetak ulang.")
    }

    pub fn view(&self) -> ViewState {
        let short = self.core.short_lines(&self.cart).unwrap_or_default();
        let priced = self.core.quote(&self.cart).unwrap_or_default();
        let off = |i: usize| priced.lines.get(i).map_or(Money(0), |l| l.discount);
        let rows: Vec<LineView> = self
            .cart
            .lines()
            .iter()
            .enumerate()
            .map(|(i, line)| LineView {
                name: unit_label(&line.unit.name, &line.unit.unit_name),
                warning: match short.get(i) {
                    Some(Some(left)) => {
                        let base = match self.core.units_like(&line.unit.unit_id) {
                            Ok(units) if !units.is_empty() => units[0].unit_name.clone(),
                            _ => "pcs".into(),
                        };
                        format!("stok tercatat {}", format_stock(*left, &base, None))
                    }
                    _ => String::new(),
                },
                info: pricing::line_info(line, off(i)),
                qty: format_qty(line.qty),
                price: format_rupiah(line.unit.price),
                subtotal: line_subtotal(line.unit.price, line.qty)
                    .map(|gross| format_rupiah(Money(gross.0 - off(i).0)))
                    .unwrap_or_default(),
            })
            .collect();
        let backups = self.core.backup_status().unwrap_or_default();
        let rights = self.rights();
        let product_view = |row: &ProductRow| {
            let mut view = product_view(row);
            if !rights.cost {
                view.average.clear();
            }
            view
        };
        let (held, held_selected) = self.held_view();
        ViewState {
            screen: self.screen.clone(),
            dialog: self.dialog.clone(),
            setup: self.setup_view(),
            display: self.core.display(),
            practice: self.practice_hint(),
            can_practise: self.can_practise(),
            welcome: self.welcome(),
            busy: self
                .working
                .as_ref()
                .map(|w| w.label().into())
                .unwrap_or_default(),
            line_count: rows.len().to_string(),
            qty_count: self.cart.qty_units().to_string(),
            total: format_rupiah(priced.total),
            summary: self.cart_summary(&priced),
            discounts: (
                self.cart
                    .lines()
                    .get(self.selected)
                    .map(|l| l.discount.text())
                    .unwrap_or_default(),
                self.cart.discount.text(),
            ),
            buyer: self
                .cart
                .buyer
                .as_ref()
                .map(|b| b.name.clone())
                .unwrap_or_default(),
            exchanging: self.exchange.is_some(),
            unpriced: self
                .unpriced
                .as_ref()
                .map(|u| u.name.clone())
                .unwrap_or_default(),
            terms: self.terms_view(),
            term_loads: self.term_loads,
            tax_rates: match self.screen {
                Screen::Settings => self.tax_view(),
                _ => String::new(),
            },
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
            backup_warning: [self.backup_warning(), self.check_warning()]
                .join(" ")
                .trim()
                .into(),
            editing: self.editing.as_ref().map(product_view),
            edits: self.edits,
            error: self.error.clone(),
            search_query: self.search_query.clone(),
            search: self.search.iter().map(SearchHit::view).collect(),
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
            stock_card: self.stock_card.clone(),
            stock_in_doubt: self.doubted.is_some(),
            low_count: self.low_count,
            only_low: self.only_low,
            import: self.import_view(),
            correction: self.correction_view(),
            cash: self.cash_view(),
            pay: self.pay_view(),
            customers: self.customers_view(),
            customer_loads: self.customer_loads,
            rights,
            times: self
                .times
                .map(|n| format!("{} x", format_qty(n)))
                .unwrap_or_default(),
            quick: self.quick.iter().map(|p| p.name.clone()).collect(),
            held_count: self.core.held_count().unwrap_or(0) as usize,
            held,
            held_selected,
            approver: self
                .approvers
                .first()
                .map(|(_, name)| name.clone())
                .unwrap_or_default(),
            more_approvers: self.approvers.len() > 1,
            handing: self.handing.is_some(),
            balances: self.balances.clone(),
            staff: self.users_view(),
            user_loads: self.user_loads,
            office: self.office_view(),
            form: self.form_view(),
            form_loads: self.form_loads,
        }
    }

    fn apply(&mut self, intent: Intent) -> Result<Vec<Effect>, CoreError> {
        match (&intent, &self.session) {
            (Intent::EndPractice, _) => {
                self.end_practice()?;
                return Ok(Vec::new());
            }
            (Intent::StartPractice, Some(s)) if self.dialog == Dialog::None => {
                self.start_practice(&s.clone())?;
                return Ok(Vec::new());
            }
            _ => {}
        }
        match self.screen {
            Screen::Setup | Screen::Recovery { .. } | Screen::Login => self.signed_out(intent),
            Screen::Sale
            | Screen::Products
            | Screen::Settings
            | Screen::Report
            | Screen::Cash
            | Screen::Customers
            | Screen::Users
            | Screen::Office => {
                let Some(session) = self.session.clone() else {
                    return Ok(Vec::new());
                };
                if matches!(self.dialog, Dialog::Ask { .. }) {
                    return self.ask_dialog(&session, intent);
                }
                if self.dialog == Dialog::Form {
                    return self.form_dialog(&session, intent);
                }
                match self.screen {
                    Screen::Office => self.office_screen(&session, intent),
                    Screen::Sale => self.sale(&session, intent),
                    Screen::Products => self.products_screen(&session, intent),
                    Screen::Report => self.report_screen(&session, intent),
                    Screen::Cash => self.cash_screen(&session, intent),
                    Screen::Customers => self.customers_screen(&session, intent),
                    Screen::Users => self.users_screen(&session, intent),
                    _ => self.settings_screen(&session, intent),
                }
            }
        }
    }

    fn signed_out(&mut self, intent: Intent) -> Result<Vec<Effect>, CoreError> {
        match (&self.screen, intent) {
            (Screen::Setup, Intent::SetupNext { trade, input }) if self.dialog == Dialog::None => {
                self.setup_next(trade, input)?;
            }
            (Screen::Setup, Intent::SetupBack | Intent::Escape) if self.dialog == Dialog::None => {
                self.setup_back();
            }
            (Screen::Setup, Intent::TestPrint(printer)) => return self.test_print(&printer),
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
                self.quick = self.core.quick_products()?;
                self.times = None;
                if !self.rights().sell {
                    self.open_products()?;
                    return Ok(Vec::new());
                }
                self.fresh = !self.core.progress()?.sold;
                self.screen = Screen::Sale;
                self.notice = self.drawer_notice();
                if self.rights().manage
                    && let Some(version) = self.newer_version()
                {
                    let told = format!("Versi {version} tersedia. Buka Ctrl+O, Pembaruan.");
                    self.notice = format!("{} {told}", self.notice).trim_start().into();
                }
                if std::mem::take(&mut self.recovered) {
                    let told = "Nota yang belum dibayar dibuka lagi. Periksa barangnya.";
                    self.notice = format!("{told} {}", self.notice).trim_end().into();
                }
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
        Ok(Vec::new())
    }

    fn test_print(&mut self, printer: &PrinterConfig) -> Result<Vec<Effect>, CoreError> {
        let job = self.core.test_print(printer)?;
        self.notice = "Mencetak tes, tunggu sebentar...".into();
        Ok(vec![Effect::Print(job)])
    }

    fn sale(&mut self, s: &Session, intent: Intent) -> Result<Vec<Effect>, CoreError> {
        if matches!(
            self.dialog,
            Dialog::Pay
                | Dialog::PayReference { .. }
                | Dialog::PickCustomer { .. }
                | Dialog::NewCustomer { .. }
        ) {
            return self.pay_dialog(s, intent);
        }
        if matches!(
            self.dialog,
            Dialog::Hold | Dialog::Held | Dialog::ConfirmDiscard { .. }
        ) {
            return self.held_dialog(s, intent);
        }
        if self.dialog == Dialog::Approve {
            return self.blind_dialog(s, intent);
        }
        if matches!(
            self.dialog,
            Dialog::Discount { .. } | Dialog::OpenPrice | Dialog::Buyer | Dialog::NewBuyer
        ) {
            return self.pricing_dialog(s, intent);
        }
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
                self.search = self.find(&query)?;
                self.search_query = query;
            }
            Intent::Pick(index) if self.dialog == Dialog::Search => {
                if let Some(hit) = self.search.get(index) {
                    let unit = hit.unit.clone();
                    self.dialog = Dialog::None;
                    return Ok(vec![self.add(unit)]);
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
                    let detail = format!("{} x{}", line.unit.name, format_qty(line.qty));
                    self.core.log(s, "sale.line_removed", &detail)?;
                }
            }
            Intent::Undo if idle => {
                let before = self.cart.lines().to_vec();
                self.cart.undo_last_add();
                self.selected = self.selected.min(self.cart.lines().len().saturating_sub(1));
                if self.cart.lines() != before {
                    self.core.price_cart(&mut self.cart)?;
                    self.core.log(s, "sale.undo", "1")?;
                }
            }
            Intent::Escape if idle && self.times.is_some() => self.times = None,
            Intent::Escape
                if idle && self.cart.lines().is_empty() && self.exchange.take().is_some() =>
            {
                self.notice = "Tukar barang dibatalkan. Tidak ada yang dicatat.".into();
            }
            Intent::NextUnit if idle => self.next_unit()?,
            Intent::OpenDiscount if idle && !self.cart.lines().is_empty() => {
                self.dialog = Dialog::Discount { note: false };
            }
            Intent::OpenBuyer if idle => self.open_buyer()?,
            Intent::OpenHold | Intent::OpenBlindReturn if idle && self.exchange.is_some() => {
                self.notice = "Selesaikan tukar barang dulu, atau kosongkan notanya.".into();
            }
            Intent::Escape => self.escape(),
            Intent::Quick(index) if idle || done => {
                if let Some(row) = self.quick.get(index).cloned() {
                    self.dialog = Dialog::None;
                    return Ok(vec![self.add(tokari_core::sellable(row))]);
                }
            }
            Intent::OpenHold if idle => self.open_hold()?,
            Intent::OpenBlindReturn if idle => return self.open_blind_return(s),
            Intent::OpenDrawer if idle => self.ask(s, Right::OpenDrawer, Asked::Drawer)?,
            Intent::ConfirmClear if self.dialog == Dialog::ConfirmClear => {
                let detail = format!(
                    "lines={} total={}",
                    self.cart.lines().len(),
                    self.core.quote(&self.cart).unwrap_or_default().total.0
                );
                self.cart.clear();
                self.dialog = Dialog::None;
                self.core.log(s, "sale.cleared", &detail)?;
            }
            Intent::QuickAdd { name, price } => {
                if let Dialog::QuickAdd { barcode, .. } = self.dialog.clone() {
                    return self.save_product(
                        s,
                        None,
                        TypedProduct {
                            name,
                            price,
                            barcode: barcode.clone(),
                            extras: ProductExtras::default(),
                        },
                        Some(barcode),
                    );
                }
            }
            Intent::ConfirmZeroPrice if self.dialog == Dialog::ConfirmZeroPrice => {
                return self.confirm_zero_price(s);
            }
            Intent::OpenPay if idle && !self.cart.lines().is_empty() => {
                // Said on the sale screen, before any money is taken.
                match self.core.check_drawer() {
                    Ok(()) => {
                        self.paying = Default::default();
                        if !self.need_leave(s, None)? {
                            self.dialog = Dialog::Pay;
                        }
                    }
                    Err(e) => {
                        self.notice = message(&e);
                        return Ok(vec![Effect::Beep(BeepKind::Refused)]);
                    }
                }
            }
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
                self.open_products()?;
            }
            Intent::OpenSettings if idle => {
                if self.aside.is_some() {
                    return Err(CoreError::InvalidInput(
                        "Tidak tersedia saat latihan. Akhiri latihan dulu.",
                    ));
                }
                if !self.rights().manage {
                    return Err(CoreError::NeedsApproval(Right::Manage));
                }
                self.screen = Screen::Settings;
            }
            Intent::OpenReport if idle => self.open_report(s)?,
            Intent::OpenFindNote if idle => {
                self.open_report(s)?;
                self.dialog = Dialog::FindNote;
            }
            Intent::OpenOffice if idle => self.open_office(s, Page::Menu)?,
            Intent::OpenCustomers if idle => self.open_customers()?,
            Intent::OpenCash if idle => self.open_cash(s)?,
            Intent::Logout if idle => self.log_out()?,
            _ => {}
        }
        Ok(Vec::new())
    }

    fn log_out(&mut self) -> Result<(), CoreError> {
        if self.aside.is_some() {
            return self.end_practice();
        }
        self.session = None;
        self.times = None;
        self.exchange = None;
        self.screen = Screen::Login;
        Ok(())
    }

    fn open_products(&mut self) -> Result<(), CoreError> {
        self.product_query.clear();
        self.only_low = false;
        self.refresh_products()?;
        self.screen = Screen::Products;
        Ok(())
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
            extras,
        } = &intent
        {
            let sent = TypedProduct {
                name: name.clone(),
                price: price.clone(),
                barcode: barcode.clone(),
                extras: extras.clone(),
            };
            if just_added == Some(sent.clone()) {
                self.just_added = just_added;
                return Ok(Vec::new());
            }
            let before = self.saved;
            let effects = self.save_product(s, None, sent.clone(), None)?;
            if self.saved != before {
                self.just_added = Some(sent);
            }
            return Ok(effects);
        }
        match intent {
            Intent::ConfirmZeroPrice if self.dialog == Dialog::ConfirmZeroPrice => {
                return self.confirm_zero_price(s);
            }
            // Those who do not sell have this screen for their first.
            Intent::Escape | Intent::Back if self.dialog == Dialog::None && !self.rights().sell => {
            }
            Intent::Logout if self.dialog == Dialog::None && !self.rights().sell => {
                self.log_out()?;
            }
            _ if self.dialog == Dialog::Import => self.import_dialog(s, intent)?,
            _ if matches!(
                self.dialog,
                Dialog::StockIn { .. } | Dialog::StockCount | Dialog::StockCard
            ) =>
            {
                self.stock_dialog(s, intent)?
            }
            _ if matches!(self.dialog, Dialog::Units | Dialog::Offers) => {
                self.terms_dialog(s, intent)?;
            }
            Intent::Escape if self.dialog != Dialog::None => self.escape(),
            Intent::Escape | Intent::Back => {
                self.quick = self.core.quick_products()?;
                self.screen = Screen::Sale;
            }
            _ if self.dialog != Dialog::None => {}
            Intent::ImportFile(path) => self.read_import(&path)?,
            Intent::SaveTemplate => {
                let path = self.core.save_template(&self.output_dir())?;
                self.notice = format!("Templat disimpan: {}", path.display());
            }
            Intent::ExportProducts => {
                let path = self.core.export_products(s, &self.output_dir())?;
                self.notice = format!("Disimpan: {}", path.display());
            }
            Intent::Search(query) => {
                if !query.trim().is_empty() {
                    self.only_low = false;
                }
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
                extras,
            } => {
                let typed = TypedProduct {
                    name,
                    price,
                    barcode,
                    extras,
                };
                return self.save_product(s, id, typed, None);
            }
            Intent::OpenUnits(id) => self.open_terms(&id, Dialog::Units)?,
            Intent::OpenOffers(id) => self.open_terms(&id, Dialog::Offers)?,
            Intent::OpenOffice => self.open_office(s, Page::Menu)?,
            Intent::OpenDetails(id) => self.open_office(s, Page::Product(id))?,
            Intent::OpenStockIn(id) => self.open_stock(&id, StockTask::In)?,
            Intent::OpenStockCount(id) => self.open_stock(&id, StockTask::Count)?,
            Intent::OpenStockCard(id) => self.open_stock(&id, StockTask::Card)?,
            Intent::ToggleLow => {
                self.only_low = !self.only_low;
                self.product_query.clear();
                self.refresh_products()?;
            }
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
            Intent::OpenUsers => {
                self.load_users(s, None)?;
                self.screen = Screen::Users;
            }
            Intent::SaveSettings(store, printer) => {
                self.core.save_settings(s, store, printer)?;
                self.notice = "Pengaturan disimpan.".into();
            }
            Intent::AddTaxRate { from, rate, base } => self.add_tax_rate(s, &from, &rate, &base)?,
            Intent::TestPrint(printer) => return self.test_print(&printer),
            _ => {}
        }
        Ok(Vec::new())
    }

    fn scan(&mut self, text: &str) -> Result<Vec<Effect>, CoreError> {
        let (times, text) = notes::split_times(text);
        if let Some(n) = times {
            if n.0 == 0 {
                self.notice = domain_message(&DomainError::QtyOutOfRange).into();
                return Ok(vec![Effect::Beep(BeepKind::Refused)]);
            }
            self.times = Some(n);
        }
        match self.core.scan(text)? {
            Scan::Found(unit) => Ok(vec![self.add(unit)]),
            Scan::Unknown(code) => {
                if code.bytes().all(|b| b.is_ascii_digit()) {
                    let known = self.core.catalog_entry(&code);
                    self.dialog = Dialog::QuickAdd {
                        barcode: code,
                        name: known.map(|e| e.name).unwrap_or_default(),
                    };
                } else {
                    self.open_search(code)?;
                }
                Ok(vec![Effect::Beep(BeepKind::Unknown)])
            }
            Scan::Empty => Ok(Vec::new()),
        }
    }

    fn open_search(&mut self, query: String) -> Result<(), CoreError> {
        self.search = self.find(&query)?;
        self.search_query = query;
        self.dialog = Dialog::Search;
        Ok(())
    }

    fn set_qty(&mut self, s: &Session, qty: Qty) -> Result<(), CoreError> {
        let before = self.cart.lines().get(self.selected).map(|l| l.qty);
        self.cart.set_quantity(self.selected, qty)?;
        self.core.price_line(&mut self.cart, self.selected)?;
        self.dialog = Dialog::None;
        if let (Some(before), Some(line)) = (before, self.cart.lines().get(self.selected))
            && line.qty < before
        {
            let (before, now) = (format_qty(before), format_qty(qty));
            let detail = format!("{} {before} -> {now}", line.unit.name);
            self.core.log(s, "sale.qty_reduced", &detail)?;
        }
        Ok(())
    }

    /// Closes the open dialog, or asks to empty the note if none is open.
    fn escape(&mut self) {
        self.dialog = match std::mem::take(&mut self.dialog) {
            Dialog::ConfirmZeroPrice => match self.unconfirmed.take().and_then(|u| u.quick_add) {
                // The window still has the name that was typed.
                Some(barcode) => Dialog::QuickAdd {
                    barcode,
                    name: String::new(),
                },
                None => Dialog::None,
            },
            Dialog::None if !self.cart.lines().is_empty() => Dialog::ConfirmClear,
            _ => Dialog::None,
        };
    }

    fn is_registered(&self, text: &str) -> Result<bool, CoreError> {
        Ok(matches!(self.core.scan(text)?, Scan::Found(_)))
    }

    /// Money typed into a field, refusing what a scanner would have put there.
    fn typed_amount(&self, text: &str, hint: &'static str) -> Result<i64, CoreError> {
        let text = text.trim();
        let registered = !text.contains('.') && self.is_registered(text)?;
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
        typed: TypedProduct,
        quick_add: Option<String>,
    ) -> Result<Vec<Effect>, CoreError> {
        let extras = &typed.extras;
        let price = self.typed_amount(&typed.price, "Isi harga dengan angka saja, contoh 3500.")?;
        let product = Unconfirmed {
            id,
            pack: self.typed_pack(extras)?,
            min_stock: Self::typed_count(&extras.min_stock, "Isi stok minimum dengan angka saja.")?
                .unwrap_or(0),
            alias: extras.alias.clone(),
            quick: extras.quick,
            name: typed.name,
            barcode: typed.barcode,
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
                name: product.name.clone(),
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
        if p.quick_add.is_some() && !s.has_leave() && !self.core.may(s, Right::ChangePrice) {
            self.ask(s, Right::ChangePrice, Asked::Product(p, price))?;
            return Ok(Vec::new());
        }
        let form = ProductForm {
            name: p.name,
            price,
            barcode: p.barcode,
            pack: p.pack,
            min_stock: p.min_stock,
            alias: p.alias,
            quick: p.quick,
        };
        let row = self.core.save_product(s, p.id.as_deref(), &form)?;
        if p.quick_add.is_some() {
            self.dialog = Dialog::None;
            return Ok(vec![self.add(tokari_core::sellable(row))]);
        }
        self.saved += 1;
        self.notice = if self.core.refresh_cart(&mut self.cart)? {
            "Barang disimpan. Isi nota yang terbuka ikut berubah.".into()
        } else {
            "Barang disimpan.".into()
        };
        self.refresh_products()?;
        Ok(Vec::new())
    }

    fn refresh_products(&mut self) -> Result<(), CoreError> {
        self.low_count = self.core.low_count()?;
        self.products = match self.only_low {
            true => self.core.low_stock()?,
            false => self.core.search(&self.product_query)?,
        };
        Ok(())
    }
}

mod approval;
mod cash;
mod corrections;
mod customers;
mod form;
mod goods;
mod import;
mod notes;
mod office;
mod payment;
mod pricing;
mod renewal;
mod report;
mod start;
mod stock;
#[cfg(test)]
mod tests;
mod users;

use approval::Asked;
pub use cash::{BalanceView, CashMoveView, CashView, ShiftView, drawer_count};
pub use corrections::{CorrectionView, ReturnRow};
pub use customers::{CustomersView, DebtMoveView};
pub use form::{Field, FormView};
pub use import::ImportView;
pub use notes::HeldView;
use office::Page;
pub use office::{ActionView, ColumnView, OfficeView};
pub use payment::{CustomerRow, PayView};
pub use pricing::{TermRow, TermsView, typed_qty};
pub use renewal::{Place, VERSION};
pub use report::{BestView, NoteView, ReportView};
pub use start::SetupView;
pub use stock::{MoveView, ProductExtras};
use stock::{SearchHit, StockTask, stock_text, unit_label};
pub use users::{UserView, UsersView};
