//! One thread owns the application state, another talks to the printer, so the
//! window never waits for the database or a slow device.

use std::cell::Cell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::app::{
    App, CashView, CorrectionView, CustomerRow, CustomersView, Dialog, Effect, FormView,
    ImportView, Intent, OfficeView, PayView, ProductView, ReportView, Screen, SetupView, TermsView,
    UsersView, VERSION, ViewState,
};
use crate::{platform, renew, zoom};
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use tokari_core::PrintJob;
use tokari_data::shifts::CashKind;
use tokari_domain::{Method, format_decimal, format_rupiah};
use tokari_print::Line;
use tokari_update::{Release, Sources};

use crate::ui::{
    ActionItem, BalanceItem, BestItem, CashMoveItem, ColumnItem, CustomerItem, DebtItem,
    FailureItem, FormField, HeldItem, LineRow, MainWindow, MoveItem, NoteItem, PartItem,
    ProductItem, ReceiptLine, ReturnItem, Rights, ShiftItem, TableRow, TermItem, UserItem,
};

pub enum Msg {
    Intent(Intent),
    Printed {
        job: PrintJob,
        result: Result<Option<String>, String>,
    },
    /// What came of looking for a newer catalog.
    Fetched(Result<Option<Vec<u8>>, String>),
    /// What came of looking for a newer Tokari.
    Released(Result<Option<(Release, Vec<u8>)>, String>),
    /// What came of fetching its installer.
    Downloaded(Result<PathBuf, String>),
    Quit,
}

/// What the worker sends to the window.
pub struct Frame {
    pub view: ViewState,
    pub printers: Vec<String>,
    /// What the window was waiting for is done.
    pub done: bool,
}

pub fn frame(app: &App, printers: &[String]) -> Frame {
    Frame {
        view: app.view(),
        printers: printers.to_vec(),
        done: true,
    }
}

pub fn printers() -> Vec<String> {
    tokari_devices::windows_printers().unwrap_or_default()
}

fn show(app: &App, printers: &[String], ui: &Weak<MainWindow>, done: bool) {
    let next = Frame {
        done,
        ..frame(app, printers)
    };
    let ui = ui.clone();
    let display = next.view.display;
    // Fails once the window has closed; the queue is still worked off.
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui.upgrade() {
            apply(&ui, next);
            zoom::apply(&ui, display, platform::screen_size());
        }
    });
}

/// Runs the timed work and sets when to look again. `true` when it had to be
/// put off.
fn check(app: &mut App, next: &mut Instant, every: Duration) -> bool {
    *next = Instant::now() + every;
    !app.tick()
}

/// Replaces the window's contents with what happened and where to look.
pub fn show_crash(ui: &MainWindow, logs: &Path) {
    ui.set_failure(
        format!(
            "Tokari berhenti karena galat. Tutup aplikasi lalu buka lagi.\n\n\
             Transaksi yang sudah selesai tetap tersimpan.\n\nCatatan galat: {}",
            logs.display()
        )
        .into(),
    );
    ui.set_dialog("".into());
    ui.set_closing(false);
    ui.set_busy(false);
    ui.set_screen("fatal".into());
}

/// Tells the cashier when the thread dies, instead of leaving a window that
/// silently ignores them.
struct ReportPanic(Weak<MainWindow>);

impl Drop for ReportPanic {
    fn drop(&mut self) {
        if thread::panicking() {
            let _ = self
                .0
                .upgrade_in_event_loop(|ui| show_crash(&ui, &platform::log_dir()));
        }
    }
}

pub struct Options {
    /// How often to see whether a backup is due.
    pub check_every: Duration,
    /// Where newer catalogs are published.
    pub catalog_home: String,
    /// Where newer versions of Tokari are published.
    pub releases: Sources,
    /// Where their installers go.
    pub downloads: PathBuf,
    /// Called once the program has finished its closing work, with anything the
    /// cashier still needs to be told.
    pub on_closed: Box<dyn FnOnce(Option<String>) + Send>,
}

/// Keeps the window open while the closing backup runs, so nobody pulls the
/// flash drive or shuts the PC down in the middle of it.
/// After `patience`, asking again closes a window whose backup seems stuck.
pub fn wire_close(ui: &MainWindow, tx: Sender<Msg>, patience: Duration) {
    let weak = ui.as_weak();
    let asked: Cell<Option<Instant>> = Cell::new(None);
    ui.window().on_close_requested(move || {
        let Some(ui) = weak.upgrade() else {
            return CloseRequestResponse::HideWindow;
        };
        // A double click must not take the warning off the screen.
        if asked.get().is_some_and(|first| first.elapsed() >= patience) {
            return CloseRequestResponse::HideWindow;
        }
        // Fails once the worker has gone, and then there is nothing to wait for.
        if tx.send(Msg::Quit).is_err() {
            return CloseRequestResponse::HideWindow;
        }
        if asked.get().is_none() {
            asked.set(Some(Instant::now()));
            ui.set_closing(true);
        }
        CloseRequestResponse::KeepWindowShown
    });
}

/// What the application thread reaches outside of itself.
struct Outside {
    printing: Sender<PrintJob>,
    answers: Sender<Msg>,
    ui: Weak<MainWindow>,
    catalog_home: String,
    releases: Sources,
    downloads: PathBuf,
}

impl Outside {
    /// Does it on a thread of its own: a slow line must not hold up a sale.
    fn ask(&self, work: impl FnOnce() -> Msg + Send + 'static) {
        let answers = self.answers.clone();
        thread::spawn(move || {
            // Fails only while the program is closing.
            let _ = answers.send(work());
        });
    }

    fn run(&self, effect: Effect) {
        match effect {
            Effect::Print(job) => {
                // Fails only if the print thread is gone; the job then stays
                // pending and is marked at start.
                let _ = self.printing.send(job);
            }
            Effect::Beep(kind) => platform::beep(kind),
            Effect::PickCatalogFile => {
                // Fails once the window has closed.
                let _ = self
                    .ui
                    .upgrade_in_event_loop(|ui| ui.invoke_pick_catalog_file());
            }
            Effect::FetchCatalog { current, skip } => {
                let home = self.catalog_home.clone();
                self.ask(move || {
                    let found = tokari_catalog::newer(&home, &current, skip.as_deref());
                    Msg::Fetched(found.map_err(|e| e.to_string()))
                });
            }
            Effect::FetchRelease => {
                let from = self.releases.clone();
                self.ask(move || {
                    let found = tokari_update::trusted_key()
                        .and_then(|key| tokari_update::newer(&from, VERSION, &key));
                    Msg::Released(found.map_err(|e| e.to_string()))
                });
            }
            Effect::FetchInstaller(release) => {
                let (from, dir) = (self.releases.clone(), self.downloads.clone());
                self.ask(move || {
                    let got = tokari_update::download(&from, &release, &dir);
                    Msg::Downloaded(got.map_err(|e| e.to_string()))
                });
            }
            // Those need the application itself.
            Effect::Work | Effect::Replace { .. } => {}
        }
    }
}

pub fn spawn(
    mut app: App,
    mut printer_list: Vec<String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ui: Weak<MainWindow>,
    options: Options,
) -> JoinHandle<()> {
    let (print_tx, print_rx) = channel::<PrintJob>();
    let answers = tx.clone();
    let printing = thread::spawn(move || {
        for job in print_rx {
            let result = job.send();
            let done = Msg::Printed { job, result };
            if tx.send(done).is_err() {
                return;
            }
        }
    });

    thread::spawn(move || {
        let _guard = ReportPanic(ui.clone());
        let outside = Outside {
            printing: print_tx,
            answers,
            ui: ui.clone(),
            catalog_home: options.catalog_home,
            releases: options.releases,
            downloads: options.downloads,
        };
        let look = |app: &mut App| {
            for effect in [app.catalog_due(), app.release_due()].into_iter().flatten() {
                outside.run(effect);
            }
        };
        // Another copy waits for this one to close.
        let mut replaced = false;
        // A long day without closing still gets backups, and a busy one does
        // not put them off: the check is by time, not by idleness.
        app.tick();
        look(&mut app);
        let mut next_check = Instant::now() + options.check_every;
        // A timed backup is due but a note is open.
        let mut waiting = false;
        'open: loop {
            let msg = match rx.recv_timeout(next_check.saturating_duration_since(Instant::now())) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let Some(msg) = msg else {
                waiting = check(&mut app, &mut next_check, options.check_every);
                look(&mut app);
                if !waiting {
                    show(&app, &printer_list, &ui, false);
                }
                continue;
            };
            // Other news, such as a printed receipt, leaves the window waiting.
            let mut done = matches!(
                msg,
                Msg::Intent(Intent::ImportFile(_) | Intent::ConfirmImport)
            );
            let effects = match msg {
                Msg::Quit => break,
                Msg::Fetched(found) => {
                    app.catalog_fetched(found);
                    waiting = true;
                    Vec::new()
                }
                Msg::Released(found) => {
                    app.release_fetched(found);
                    Vec::new()
                }
                Msg::Downloaded(installer) => app.installer_fetched(installer),
                Msg::Printed { job, result } => {
                    app.print_finished(&job, result);
                    Vec::new()
                }
                Msg::Intent(intent) => {
                    if matches!(intent, Intent::OpenSettings | Intent::SetupNext { .. }) {
                        printer_list = printers();
                    }
                    app.handle(intent)
                }
            };
            let mut todo = VecDeque::from(effects);
            while let Some(effect) = todo.pop_front() {
                match effect {
                    Effect::Work => {
                        show(&app, &printer_list, &ui, false);
                        todo.extend(app.work());
                        done = true;
                    }
                    Effect::Replace { helper, job } => match renew::start(&helper, &job) {
                        Ok(()) => {
                            replaced = true;
                            break 'open;
                        }
                        Err(e) => app.not_replaced(&e.to_string()),
                    },
                    other => outside.run(other),
                }
            }
            // Shown before backing up, so the change after a payment is not
            // kept waiting by a slow flash drive.
            show(&app, &printer_list, &ui, done);
            if waiting || Instant::now() >= next_check {
                waiting = check(&mut app, &mut next_check, options.check_every);
                if !waiting {
                    show(&app, &printer_list, &ui, false);
                }
            }
        }
        // Closing: let receipts already queued finish, and record how they went.
        drop(outside);
        let _ = printing.join();
        for msg in rx.try_iter() {
            if let Msg::Printed { job, result } = msg {
                app.print_finished(&job, result);
            }
        }
        // A copy was made just before, and nobody is asked to press anything
        // while the other one waits.
        let warning = match replaced {
            true => None,
            false => app.backup_on_close(),
        };
        drop(app);
        (options.on_closed)(warning);
    })
}

fn model<T: Clone + 'static>(items: impl Iterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items.collect::<Vec<_>>()))
}

fn strings(items: impl Iterator<Item = String>) -> ModelRc<SharedString> {
    model(items.map(SharedString::from))
}

fn products(items: &[ProductView]) -> ModelRc<ProductItem> {
    model(items.iter().map(|p| ProductItem {
        id: p.id.as_str().into(),
        name: p.name.as_str().into(),
        price: p.price.as_str().into(),
        barcode: p.barcode.as_str().into(),
        stock: p.stock.as_str().into(),
        low: p.low,
    }))
}

/// Copies the form values that must only change when a screen opens, so that a
/// later update does not overwrite what is being typed.
fn fill_settings(ui: &MainWindow, view: &ViewState) {
    use tokari_core::PrinterConfig;
    use tokari_print::Paper;

    if let Some(store) = &view.store {
        ui.set_store_name(store.name.as_str().into());
        ui.set_address(store.address.as_str().into());
        ui.set_terminal(store.terminal.as_str().into());
        ui.set_require_shift(store.require_shift);
        ui.set_auto_drawer(store.auto_drawer);
        ui.set_credit_days(store.credit_days.to_string().into());
        ui.set_cashier_discount(format_decimal(store.cashier_discount.into(), 2).into());
        let rounding = tokari_core::ROUND_TO
            .iter()
            .position(|n| *n == store.round_to);
        ui.set_rounding(rounding.unwrap_or(0) as i32);
        ui.set_pkp(store.pkp);
        ui.set_tax_inclusive(store.tax_inclusive);
    }
    let paper_index = |p: &Paper| i32::from(*p == Paper::Mm80);
    match &view.printer {
        PrinterConfig::None => ui.set_printer_kind(0),
        PrinterConfig::Windows { name, paper } => {
            ui.set_printer_kind(1);
            ui.set_printer_name(name.as_str().into());
            ui.set_printer_paper(paper_index(paper));
        }
        PrinterConfig::Sheet { name, paper } => {
            ui.set_printer_kind(3);
            ui.set_printer_name(name.as_str().into());
            ui.set_printer_paper(paper_index(paper));
        }
        PrinterConfig::Lan { host, port, paper } => {
            ui.set_printer_kind(2);
            ui.set_printer_host(host.as_str().into());
            ui.set_printer_port(port.to_string().into());
            ui.set_printer_paper(paper_index(paper));
        }
    }
}

fn fill_setup(ui: &MainWindow, view: &SetupView) {
    ui.set_setup_step(view.step as i32);
    // Only what the kind of shop chooses, and only when it was chosen.
    if view.loads as i32 != ui.get_setup_loads() {
        let rounding = tokari_core::ROUND_TO
            .iter()
            .position(|n| *n == view.store.round_to);
        ui.set_rounding(rounding.unwrap_or(0) as i32);
        ui.set_require_shift(view.store.require_shift);
        ui.set_credit_days(view.store.credit_days.to_string().into());
        ui.set_setup_loads(view.loads as i32);
    }
}

fn receipt(lines: &[Line]) -> ModelRc<ReceiptLine> {
    model(lines.iter().map(|l| ReceiptLine {
        text: l.text.as_str().into(),
        bold: l.bold,
    }))
}

fn fill_report(ui: &MainWindow, report: &ReportView) {
    ui.set_report_date(report.date.as_str().into());
    ui.set_report_today(report.today);
    ui.set_report_full(report.full);
    ui.set_report_show_profit(report.show_profit);
    ui.set_report_total(report.total.as_str().into());
    ui.set_report_notes(report.notes.as_str().into());
    ui.set_report_items(report.items.as_str().into());
    ui.set_report_profit(report.profit.as_str().into());
    ui.set_report_methods(report.methods.as_str().into());
    ui.set_report_profit_note(report.profit_note.as_str().into());
    ui.set_report_best(model(report.best.iter().map(|b| BestItem {
        name: b.name.as_str().into(),
        qty: b.qty.as_str().into(),
        total: b.total.as_str().into(),
    })));
    ui.set_report_sales(model(report.sales.iter().map(|n| NoteItem {
        number: n.number.as_str().into(),
        time: n.time.as_str().into(),
        cashier: n.cashier.as_str().into(),
        total: n.total.as_str().into(),
        status: n.status.as_str().into(),
    })));
    ui.set_report_selected(report.selected as i32);
}

fn fill_correction(ui: &MainWindow, view: &CorrectionView) {
    ui.set_voiding(view.void);
    ui.set_blind(view.blind);
    ui.set_return_items(model(view.rows.iter().map(|r| ReturnItem {
        name: r.name.as_str().into(),
        price: r.price.as_str().into(),
        left: r.left.as_str().into(),
        qty: r.qty.as_str().into(),
    })));
    ui.set_return_selected(view.selected as i32);
    ui.set_restocked(view.restocked);
    ui.set_refund(view.refund.as_str().into());
    ui.set_refund_note(view.refund_note.as_str().into());
    ui.set_refund_method(view.method.as_str().into());
    ui.set_refund_methods(view.methods as i32);
}

fn customers(rows: &[CustomerRow]) -> ModelRc<CustomerItem> {
    model(rows.iter().map(|c| CustomerItem {
        name: c.name.as_str().into(),
        phone: c.phone.as_str().into(),
        debt: c.debt.as_str().into(),
    }))
}

fn fill_pay(ui: &MainWindow, view: &PayView) {
    ui.set_pay_rest(view.rest.as_str().into());
    ui.set_pay_note(view.note.as_str().into());
    ui.set_pay_parts(model(view.parts.iter().map(|(label, amount)| PartItem {
        label: label.as_str().into(),
        amount: amount.as_str().into(),
    })));
    ui.set_payers(customers(&view.customers));
}

fn fill_customers(ui: &MainWindow, view: &CustomersView, loads: u32) {
    ui.set_customers(customers(&view.rows));
    ui.set_customer_selected(view.selected as i32);
    ui.set_customer_id(view.id.as_str().into());
    ui.set_customer_debt(view.debt.as_str().into());
    ui.set_customer_owes(view.owes);
    ui.set_customer_summary(view.summary.as_str().into());
    ui.set_customer_moves(model(view.moves.iter().map(|m| DebtItem {
        date: m.date.as_str().into(),
        what: m.what.as_str().into(),
        amount: m.amount.as_str().into(),
        balance: m.balance.as_str().into(),
    })));
    ui.set_debt_method(view.method as i32);
    ui.set_customer_level(view.level as i32);
    if loads as i32 != ui.get_customer_loads() {
        ui.set_customer_name(view.name.as_str().into());
        ui.set_customer_phone(view.phone.as_str().into());
        ui.set_customer_limit(view.limit.as_str().into());
        ui.set_customer_loads(loads as i32);
    }
}

fn fill_cash(ui: &MainWindow, view: &CashView) {
    ui.set_cash_open(view.open);
    ui.set_cash_opened(view.opened.as_str().into());
    ui.set_cash_moves(model(view.moves.iter().map(|m| CashMoveItem {
        time: m.time.as_str().into(),
        user: m.user.as_str().into(),
        reason: m.reason.as_str().into(),
        amount: m.amount.as_str().into(),
    })));
    ui.set_shifts(model(view.history.iter().map(|s| ShiftItem {
        closed: s.closed.as_str().into(),
        by: s.by.as_str().into(),
        counted: s.counted.as_str().into(),
        difference: s.difference.as_str().into(),
        matches: s.matches,
    })));
    ui.set_shift_selected(view.selected as i32);
}

fn fill_import(ui: &MainWindow, import: &ImportView) {
    ui.set_import_file(import.file.as_str().into());
    ui.set_import_added(import.added as i32);
    ui.set_import_updated(import.updated as i32);
    ui.set_import_skipped(import.skipped as i32);
    let rows = |rows: &[(u32, String)]| {
        model(rows.iter().map(|(row, reason)| FailureItem {
            row: *row as i32,
            reason: reason.as_str().into(),
        }))
    };
    ui.set_import_failures(rows(&import.failures));
    ui.set_import_changes(rows(&import.changes));
    ui.set_import_update(import.update_existing);
}

fn fill_terms(ui: &MainWindow, view: &TermsView, loads: u32) {
    ui.set_terms(model(view.rows.iter().map(|t| TermItem {
        name: t.name.as_str().into(),
        detail: t.detail.as_str().into(),
        price: t.price.as_str().into(),
    })));
    ui.set_term_selected(view.selected as i32);
    ui.set_term_name(view.name.as_str().into());
    ui.set_term_size(view.size.as_str().into());
    ui.set_term_price(view.price.as_str().into());
    ui.set_term_barcodes(view.barcodes.as_str().into());
    ui.set_term_base(view.is_base);
    ui.set_term_new(view.is_new);
    ui.set_term_units(strings(view.units.iter().cloned()));
    ui.set_term_traits(model(view.traits.iter().copied()));
    // Last: the form takes the values above when it changes.
    ui.set_term_loads(loads as i32);
}

/// What depends on who is signed in, and what others may do for them.
fn fill_team(ui: &MainWindow, view: &ViewState) {
    let r = view.rights;
    ui.set_rights(Rights {
        sell: r.sell,
        price: r.price,
        cost: r.cost,
        receive: r.receive,
        reports: r.reports,
        cash_reports: r.cash_reports,
        credit: r.credit,
        manage: r.manage,
        office: r.office,
    });
    ui.set_times(view.times.as_str().into());
    ui.set_quick(strings(view.quick.iter().cloned()));
    ui.set_held_count(view.held_count as i32);
    ui.set_held(model(view.held.iter().map(|h| HeldItem {
        name: h.name.as_str().into(),
        what: h.what.as_str().into(),
        total: h.total.as_str().into(),
    })));
    ui.set_held_selected(view.held_selected as i32);
    ui.set_approver(view.approver.as_str().into());
    ui.set_more_approvers(view.more_approvers);
    ui.set_handing(view.handing);
    ui.set_balances(model(view.balances.iter().map(|b| BalanceItem {
        name: b.name.as_str().into(),
        shifts: b.shifts.as_str().into(),
        short: b.short.as_str().into(),
        over: b.over.as_str().into(),
    })));
    if let Some(staff) = &view.staff {
        fill_users(ui, staff, view.user_loads);
    }
}

fn fill_users(ui: &MainWindow, view: &UsersView, loads: u32) {
    ui.set_users(model(view.rows.iter().map(|u| UserItem {
        name: u.name.as_str().into(),
        role: u.role.as_str().into(),
        active: u.active,
    })));
    ui.set_user_selected(view.selected as i32);
    ui.set_user_id(view.id.as_str().into());
    ui.set_user_active(view.active);
    ui.set_user_roles(strings(view.roles.iter().cloned()));
    ui.set_user_access(model(view.access.iter().copied()));
    // Only when someone is newly opened, so typing is not overwritten.
    if loads as i32 != ui.get_user_loads() {
        ui.set_form_user(view.name.as_str().into());
        ui.set_form_role(view.role as i32);
        ui.set_form_pin("".into());
        ui.set_user_loads(loads as i32);
    }
}

fn fill_office(ui: &MainWindow, view: &OfficeView) {
    ui.set_office_title(view.title.as_str().into());
    ui.set_office_period(view.period.as_str().into());
    ui.set_office_columns(model(view.columns.iter().map(|c| ColumnItem {
        figure: c.figure,
        chars: c.chars as i32,
    })));
    ui.set_office_names(strings(view.columns.iter().map(|c| c.name.clone())));
    ui.set_office_wide(view.wide as i32);
    ui.set_office_rows(model(view.rows.iter().map(|row| TableRow {
        cells: strings(row.iter().cloned()),
    })));
    ui.set_office_total(strings(view.total.iter().cloned()));
    ui.set_office_note(view.note.as_str().into());
    ui.set_office_selected(view.selected as i32);
    ui.set_office_position(view.position.as_str().into());
    ui.set_office_actions(model(view.actions.iter().map(|a| ActionItem {
        key: a.key.as_str().into(),
        text: format!("Ctrl+{} {}", a.key.to_uppercase(), a.label).into(),
    })));
    ui.set_office_search(view.search.as_str().into());
    ui.set_office_opened(view.opened as i32);
}

fn fill_form(ui: &MainWindow, view: &FormView, loads: u32) {
    if loads as i32 == ui.get_form_loads() {
        // Refused: what was typed stays and is ready to be replaced.
        if !ui.get_error().is_empty() {
            ui.set_refusals(ui.get_refusals() + 1);
        }
        return;
    }
    ui.set_form_title(view.title.as_str().into());
    ui.set_form_hint(view.hint.as_str().into());
    ui.set_form_accept(view.accept.as_str().into());
    ui.set_form_values(strings(view.fields.iter().map(|f| f.value.clone())));
    ui.set_form_fields(model(view.fields.iter().map(|f| FormField {
        label: f.label.as_str().into(),
        options: strings(f.options.iter().cloned()),
        chosen: f.options.iter().position(|o| *o == f.value).unwrap_or(0) as i32,
    })));
    ui.set_form_first(view.first as i32);
    ui.set_form_loads(loads as i32);
}

pub fn apply(ui: &MainWindow, frame: Frame) {
    let view = frame.view;
    let screen = match &view.screen {
        Screen::Setup => "setup",
        Screen::Recovery { code } => {
            ui.set_recovery_code(code.as_str().into());
            "recovery"
        }
        Screen::Login => "login",
        Screen::Sale => "sale",
        Screen::Products => "products",
        Screen::Settings => "settings",
        Screen::Report => "report",
        Screen::Cash => "cash",
        Screen::Customers => "customers",
        Screen::Users => "users",
        Screen::Office => "office",
    };
    let dialog = match &view.dialog {
        Dialog::None => "",
        Dialog::Search => "search",
        Dialog::QuickAdd { barcode, name } => {
            ui.set_barcode(barcode.as_str().into());
            // Back from a question about it, what was typed is still there.
            if !["quick", "zero", "ask"].contains(&ui.get_dialog().as_str()) {
                ui.set_quick_name(name.as_str().into());
                ui.set_quick_price("".into());
                ui.set_quick_known(!name.is_empty());
            }
            "quick"
        }
        Dialog::Qty => {
            let name = view.selected.and_then(|i| view.rows.get(i));
            ui.set_qty_item(name.map(|r| r.name.as_str()).unwrap_or_default().into());
            "qty"
        }
        Dialog::Discount { note } => {
            let name = view.selected.and_then(|i| view.rows.get(i));
            ui.set_qty_item(name.map(|r| r.name.as_str()).unwrap_or_default().into());
            ui.set_line_discount(view.discounts.0.as_str().into());
            ui.set_note_discount(view.discounts.1.as_str().into());
            ui.set_discount_note(*note);
            "discount"
        }
        Dialog::OpenPrice => {
            ui.set_unpriced(view.unpriced.as_str().into());
            "open-price"
        }
        Dialog::Buyer => "buyer",
        Dialog::NewBuyer => "new-customer",
        Dialog::Units => "units",
        Dialog::Offers => "offers",
        Dialog::Pay => "pay",
        Dialog::PayReference {
            method,
            amount,
            pending,
        } => {
            ui.set_pay_method(method.label().into());
            ui.set_pay_transfer(*method == Method::Transfer);
            ui.set_pay_pending(*pending);
            ui.set_part_amount(format_rupiah(*amount).into());
            "pay-reference"
        }
        Dialog::PickCustomer { amount } => {
            ui.set_part_amount(format_rupiah(*amount).into());
            "pick-customer"
        }
        Dialog::NewCustomer { .. } => "new-customer",
        Dialog::DebtPay => "debt-pay",
        Dialog::DebtCard => "debt-card",
        Dialog::ConfirmErase => "erase",
        Dialog::Done {
            change, preview, ..
        } => {
            ui.set_change(format_rupiah(*change).into());
            ui.set_preview(receipt(preview));
            "done"
        }
        Dialog::ConfirmClear => "clear",
        Dialog::ConfirmZeroPrice => "zero",
        Dialog::ConfirmRestore { summary } => {
            ui.set_restore_summary(summary.as_str().into());
            "restore"
        }
        Dialog::Receipt {
            preview,
            can,
            pending,
            ..
        } => {
            ui.set_pending(*pending);
            ui.set_preview(receipt(preview));
            ui.set_can_void(can.void);
            ui.set_can_return(can.returns);
            "receipt"
        }
        Dialog::FindNote => "find-note",
        Dialog::ReturnItems => "return-items",
        Dialog::Approve => "approve",
        Dialog::Ask { title, reason } => {
            ui.set_ask_title(title.as_str().into());
            ui.set_ask_reason(*reason);
            "ask"
        }
        Dialog::Hold => "hold",
        Dialog::Held => "held",
        Dialog::ConfirmDiscard { name } => {
            ui.set_discard_name(name.as_str().into());
            "discard"
        }
        Dialog::HandOver => "hand-over",
        Dialog::Balances => "balances",
        Dialog::ReturnSlip { preview, .. } => {
            ui.set_preview(receipt(preview));
            "shift-report"
        }
        Dialog::CashMove { kind } => {
            let kind = match kind {
                CashKind::In => "in",
                CashKind::Out => "out",
                CashKind::Drop => "drop",
            };
            ui.set_cash_move_kind(kind.into());
            "cash-move"
        }
        Dialog::CashCount => "cash-count",
        Dialog::CashDiff {
            expected,
            counted,
            difference,
        } => {
            ui.set_cash_expected(expected.as_str().into());
            ui.set_cash_counted(counted.as_str().into());
            ui.set_cash_difference(difference.as_str().into());
            "cash-diff"
        }
        Dialog::ShiftReport { preview, .. } => {
            ui.set_preview(receipt(preview));
            "shift-report"
        }
        Dialog::Import => "import",
        Dialog::StockIn { in_pack } => {
            ui.set_stock_in_pack(*in_pack);
            "stock-in"
        }
        Dialog::StockCount => "stock-count",
        Dialog::StockCard => "stock-card",
        Dialog::Form => "form",
        Dialog::Confirm { title, accept } => {
            ui.set_confirm_title(title.as_str().into());
            ui.set_confirm_accept(accept.as_str().into());
            "confirm"
        }
        Dialog::Error { .. } => "error",
    };
    if screen == "settings" && ui.get_screen() != "settings" {
        fill_settings(ui, &view);
    }
    match &view.dialog {
        Dialog::Error { message } => ui.set_error(message.as_str().into()),
        _ => ui.set_error(view.error.as_str().into()),
    }
    ui.set_printers(strings(frame.printers.into_iter()));
    ui.set_user_names(strings(view.users.iter().map(|u| u.1.clone())));
    ui.set_user_ids(strings(view.users.iter().map(|u| u.0.clone())));
    ui.set_user_name(view.user_name.as_str().into());
    ui.set_lines(model(view.rows.iter().map(|r| LineRow {
        name: r.name.as_str().into(),
        qty: r.qty.as_str().into(),
        price: r.price.as_str().into(),
        subtotal: r.subtotal.as_str().into(),
        info: r.info.as_str().into(),
        warning: r.warning.as_str().into(),
    })));
    ui.set_line_count(view.line_count.as_str().into());
    ui.set_qty_count(view.qty_count.as_str().into());
    ui.set_total(view.total.as_str().into());
    ui.set_summary(view.summary.as_str().into());
    ui.set_buyer(view.buyer.as_str().into());
    ui.set_tax_rates(view.tax_rates.as_str().into());
    ui.set_selected(view.selected.map_or(-1, |i| i as i32));
    ui.set_notice(view.notice.as_str().into());
    ui.set_print_warning(view.print_warning.as_str().into());
    ui.set_backup_folder(view.backup_folder.as_str().into());
    ui.set_backup_status(view.backup_status.as_str().into());
    ui.set_backup_external_status(view.backup_external_status.as_str().into());
    ui.set_backup_local_path(view.backup_local_path.as_str().into());
    ui.set_backup_same_disk(view.backup_same_disk);
    ui.set_backup_warning(view.backup_warning.as_str().into());
    ui.set_search_query(view.search_query.as_str().into());
    ui.set_search(products(&view.search));
    ui.set_products(products(&view.products));
    ui.set_saved(view.saved as i32);
    // Only when a product is newly opened, so typing is not overwritten.
    if let Some(product) = &view.editing
        && view.edits as i32 != ui.get_edits()
    {
        ui.set_form_name(product.name.as_str().into());
        ui.set_form_price(product.price.as_str().into());
        ui.set_form_barcode(product.barcode.as_str().into());
        ui.set_form_pack_name(product.extras.pack_name.as_str().into());
        ui.set_form_pack_size(product.extras.pack_size.as_str().into());
        ui.set_form_pack_price(product.extras.pack_price.as_str().into());
        ui.set_form_pack_barcode(product.extras.pack_barcode.as_str().into());
        ui.set_form_min_stock(product.extras.min_stock.as_str().into());
        ui.set_form_alias(product.extras.alias.as_str().into());
        ui.set_form_quick(product.extras.quick);
        ui.set_edit_id(product.id.as_str().into());
        ui.set_edits(view.edits as i32);
    }
    if let Some(product) = &view.editing {
        ui.set_stock_name(product.name.as_str().into());
        ui.set_stock_now(product.stock.as_str().into());
        ui.set_stock_unit(product.unit.as_str().into());
        ui.set_stock_average(product.average.as_str().into());
        ui.set_stock_pack(product.extras.pack_name.as_str().into());
        ui.set_stock_pack_size(product.extras.pack_size.as_str().into());
    }
    ui.set_low_count(view.low_count as i32);
    ui.set_only_low(view.only_low);
    ui.set_stock_in_doubt(view.stock_in_doubt);
    ui.set_stock_card(model(view.stock_card.iter().map(|m| MoveItem {
        time: m.time.as_str().into(),
        kind: m.kind.as_str().into(),
        qty: m.qty.as_str().into(),
        balance: m.balance.as_str().into(),
        user: m.user.as_str().into(),
    })));
    if let Some(terms) = &view.terms {
        fill_terms(ui, terms, view.term_loads);
    }
    if let Some(report) = &view.report {
        fill_report(ui, report);
    }
    if let Some(correction) = &view.correction {
        fill_correction(ui, correction);
    }
    fill_pay(ui, &view.pay);
    if let Some(book) = &view.customers {
        fill_customers(ui, book, view.customer_loads);
    }
    if let Some(cash) = &view.cash {
        fill_cash(ui, cash);
    }
    if let Some(import) = &view.import {
        fill_import(ui, import);
    }
    if let Some(office) = &view.office {
        fill_office(ui, office);
    }
    if let Some(form) = &view.form {
        fill_form(ui, form, view.form_loads);
    }
    fill_team(ui, &view);
    fill_setup(ui, &view.setup);
    ui.set_practice(view.practice.as_str().into());
    ui.set_can_practise(view.can_practise);
    ui.set_welcome(view.welcome);
    if !view.busy.is_empty() {
        ui.set_busy_text(view.busy.as_str().into());
        ui.set_busy(true);
    } else if frame.done {
        ui.set_busy(false);
        ui.set_busy_text("".into());
    }
    // Screen and dialog last, so what they show is already in place.
    ui.set_screen(screen.into());
    ui.set_dialog(dialog.into());
}
