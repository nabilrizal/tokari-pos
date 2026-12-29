//! The real screens, driven by keys and clicks without a window. Intents wait in
//! the channel until [`Ui::pump`], which stands in for a worker that lags behind
//! a scanner.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType, Rgb565Pixel};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model, PhysicalSize, SharedString};
use tokari_core::{Core, PrinterConfig, SetupInput, StoreProfile, SystemClock};
use tokari_data::Db;
use tokari_desktop::app::{App, Effect, Intent};
use tokari_desktop::recovery;
use tokari_desktop::ui::MainWindow;
use tokari_desktop::wire::connect;
use tokari_desktop::worker::{self, Msg};

const INDOMIE: &str = "0089686010947";
const AQUA: &str = "555";

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }
}

struct Ui {
    ui: MainWindow,
    app: App,
    rx: Receiver<Msg>,
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
    /// The printers Windows would report.
    printers: Vec<String>,
    /// Holds the catalog and what is saved.
    _dir: tempfile::TempDir,
}

impl Ui {
    /// A new install, showing the setup screen.
    fn new() -> Ui {
        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
        core.open_catalog(dir.path()).unwrap();
        Ui::with(core, dir)
    }

    fn with(core: Core, dir: tempfile::TempDir) -> Ui {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        let clock = Rc::new(Cell::new(Duration::ZERO));
        slint::platform::set_platform(Box::new(Headless {
            window: window.clone(),
            clock: clock.clone(),
        }))
        .unwrap();
        window.set_size(PhysicalSize::new(1366, 768));
        let ui = MainWindow::new().unwrap();
        let (tx, rx) = channel();
        connect(&ui, &tx);
        let app = App::new(core, dir.path().join("struk")).unwrap();
        worker::apply(&ui, worker::frame(&app, &[]));
        ui.show().unwrap();
        let mut this = Ui {
            ui,
            app,
            rx,
            window,
            clock,
            printers: Vec::new(),
            _dir: dir,
        };
        this.settle();
        this
    }

    /// Logged in on the sale screen, with Aqua and Indomie in the catalogue.
    fn selling(printer: PrinterConfig) -> Ui {
        Ui::new().ready(printer)
    }

    fn ready(self, printer: PrinterConfig) -> Ui {
        let mut ui = self;
        for intent in [
            Intent::Setup(SetupInput {
                store: StoreProfile {
                    name: "Toko Maju".into(),
                    address: "".into(),
                    terminal: "K01".into(),
                    require_shift: false,
                    credit_days: 30,
                    auto_drawer: false,
                    ..Default::default()
                },
                admin_name: "Admin".into(),
                pin: "123456".into(),
                printer,
            }),
            Intent::RecoveryNoted,
        ] {
            ui.app.handle(intent);
        }
        let user_id = ui.app.view().users[0].0.clone();
        ui.app.handle(Intent::Login {
            user_id,
            pin: "123456".into(),
        });
        ui.add_product("Indomie", "3500", INDOMIE);
        ui.add_product("Aqua", "4000", AQUA);
        ui.pump();
        ui
    }

    fn add_product(&mut self, name: &str, price: &str, barcode: &str) {
        self.app.handle(Intent::OpenProducts);
        self.app.handle(Intent::SaveProduct {
            id: None,
            name: name.into(),
            price: price.into(),
            barcode: barcode.into(),
            extras: Default::default(),
        });
        self.app.handle(Intent::Back);
    }

    /// Runs timers, `changed` handlers, and a repaint, as an event loop would.
    fn settle(&mut self) {
        let mut buffer = vec![Rgb565Pixel::default(); 1366 * 768];
        for _ in 0..3 {
            slint::platform::update_timers_and_animations();
            self.window.request_redraw();
            self.window.draw_if_needed(|renderer| {
                renderer.render(&mut buffer, 1366);
            });
        }
    }

    /// Lets the worker catch up.
    fn pump(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        while let Ok(msg) = self.rx.try_recv() {
            if let Msg::Intent(intent) = msg {
                effects.extend(self.app.handle(intent));
            }
        }
        worker::apply(&self.ui, worker::frame(&self.app, &self.printers));
        self.settle();
        effects
    }

    fn advance(&mut self, millis: u64) {
        self.clock
            .set(self.clock.get() + Duration::from_millis(millis));
        self.settle();
    }

    fn send(&mut self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
    }

    /// One key, without waiting for the worker.
    fn key(&mut self, text: impl Into<SharedString>) {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
        self.settle();
    }

    fn typed(&mut self, text: &str) {
        for c in text.chars() {
            self.key(c.to_string());
        }
    }

    fn enter(&mut self) -> Vec<Effect> {
        self.key(Key::Return);
        self.pump()
    }

    fn scan(&mut self, code: &str) {
        self.typed(code);
        self.enter();
    }

    fn command(&mut self, key: impl Into<SharedString>) {
        self.key(key);
        self.pump();
    }

    fn ctrl(&mut self, key: &str) {
        self.send(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        self.key(key);
        self.send(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        self.pump();
    }

    fn click(&mut self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
        self.settle();
        self.pump();
    }

    fn rows(&self) -> Vec<(String, String)> {
        self.ui
            .get_lines()
            .iter()
            .map(|l| (l.name.into(), l.qty.into()))
            .collect()
    }
}

#[test]
fn a_click_on_an_empty_area_leaves_the_scanner_working() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    // The total bar, then the header.
    for (x, y) in [(600.0, 620.0), (60.0, 40.0)] {
        ui.click(x, y);
        ui.scan(AQUA);
    }
    assert_eq!(
        ui.rows(),
        [("Indomie".into(), "1".into()), ("Aqua".into(), "2".into())]
    );
}

#[test]
fn a_scan_while_a_button_has_focus_is_not_lost() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.key(Key::Tab);
    ui.scan(INDOMIE);
    ui.scan(AQUA);
    assert_eq!(ui.rows().len(), 2, "{:?}", ui.rows());
}

#[test]
fn the_line_just_scanned_stays_on_screen() {
    let mut ui = Ui::selling(PrinterConfig::None);
    for i in 0..14 {
        ui.add_product(&format!("Barang {i}"), "1000", &format!("77{i}"));
    }
    ui.pump();
    for i in 0..14 {
        ui.scan(&format!("77{i}"));
        let shot = ui.ui.window().take_snapshot().unwrap();
        // The highlight colour of the selected line.
        let visible = shot
            .as_slice()
            .iter()
            .filter(|p| p.r.abs_diff(0xd6) < 6 && p.g.abs_diff(0xeb) < 6 && p.b.abs_diff(0xe0) < 6)
            .count();
        assert!(visible > 5000, "line {} is off screen ({visible})", i + 1);
    }
}

#[test]
fn the_recovery_code_survives_an_extra_enter() {
    let mut ui = Ui::new();
    ui.ui.set_store_name("Toko".into());
    ui.ui.set_admin_name("Admin".into());
    ui.ui.set_pin("123456".into());
    ui.ui.set_pin_again("123456".into());
    ui.ui.invoke_submit_setup(true);
    ui.pump();
    assert_eq!(ui.ui.get_screen(), "recovery");
    ui.enter();
    ui.advance(2000);
    ui.enter();
    assert_eq!(ui.ui.get_screen(), "recovery");
    // Deliberate: Tab to the button, then Enter.
    ui.key(Key::Tab);
    ui.enter();
    assert_eq!(ui.ui.get_screen(), "login");
}

#[test]
fn a_double_enter_on_payment_keeps_the_change_on_screen() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    ui.typed("5000");
    ui.enter();
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "done");
    ui.advance(600);
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "");
}

#[test]
fn a_scan_on_the_change_screen_starts_the_next_sale_at_once() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    ui.enter();
    ui.scan(AQUA);
    assert_eq!(ui.ui.get_dialog(), "");
    assert_eq!(ui.rows(), [("Aqua".into(), "1".into())]);
}

#[test]
fn a_double_enter_does_not_confirm_a_zero_price() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan("12345");
    ui.typed("Bonus");
    ui.enter();
    ui.typed("0");
    ui.enter();
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "zero");
    ui.advance(600);
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "");
    assert_eq!(ui.rows(), [("Bonus".into(), "1".into())]);
}

#[test]
fn enter_right_after_a_scan_edits_that_product() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    // The worker has not answered the search yet when Enter arrives.
    ui.typed(INDOMIE);
    ui.enter();
    assert_eq!(ui.ui.get_form_name(), "Indomie");
}

#[test]
fn typing_a_new_price_replaces_the_old_one() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.enter(); // Aqua
    assert_eq!(ui.ui.get_form_name(), "Aqua");
    ui.enter(); // to the price
    ui.typed("600");
    ui.enter(); // to the barcode
    ui.enter(); // save
    let prices: Vec<String> = ui
        .ui
        .get_products()
        .iter()
        .map(|p| p.price.into())
        .collect();
    assert_eq!(prices, ["600", "3.500"]);
    assert_eq!(ui.ui.get_product_query(), "");
}

#[test]
fn scanning_over_an_opened_name_replaces_it() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.enter();
    ui.typed("Teh");
    assert_eq!(ui.ui.get_form_name(), "Teh");
}

#[test]
fn a_miss_in_the_search_dialog_does_not_glue_onto_the_next_scan() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.command(Key::F2);
    ui.scan("999999");
    ui.scan(AQUA);
    assert_eq!(ui.rows(), [("Aqua".into(), "1".into())]);
}

#[test]
fn a_retyped_amount_replaces_the_refused_one() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    for too_little in ["5", "4"] {
        ui.typed(too_little);
        ui.enter();
    }
    ui.typed("10000");
    ui.enter();
    assert_eq!(ui.ui.get_change(), "3.000");
}

#[test]
fn a_failed_print_is_shown_on_the_sale_screen() {
    let mut ui = Ui::selling(PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 9,
        paper: tokari_print::Paper::Mm58,
    });
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    let job = ui
        .enter()
        .into_iter()
        .find_map(|e| match e {
            Effect::Print(job) => Some(job),
            _ => None,
        })
        .unwrap();
    ui.app.print_finished(&job, Err("mati".into()));
    ui.pump();
    ui.advance(600);
    ui.enter();
    ui.scan(AQUA);
    assert!(ui.ui.get_print_warning().contains("F9"));
}

#[test]
fn a_refused_price_is_replaced_by_the_next_scan() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan("12345");
    ui.typed("Teh");
    ui.enter();
    ui.scan("96385074"); // a scanner fired into the price field
    ui.typed("3000");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "");
    assert_eq!(ui.rows(), [("Teh".into(), "1".into())]);
}

#[test]
fn no_change_is_shown_for_a_refused_amount() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    for code in ["01234565", AQUA] {
        ui.command(Key::F12);
        ui.scan(code);
        assert_eq!(ui.ui.get_dialog(), "pay", "{code}");
        assert_eq!(ui.ui.get_pay_preview(), "", "{code}");
        ui.command(Key::Escape);
    }
    ui.command(Key::F12);
    ui.typed("5000");
    assert_eq!(ui.ui.get_pay_preview(), "Kembali Rp 1.500");
}

#[test]
fn a_saved_printer_that_is_gone_is_not_swapped_for_another() {
    let mut ui = Ui::selling(PrinterConfig::Windows {
        name: "Struk Lama".into(),
        paper: tokari_print::Paper::Mm58,
    });
    ui.printers = vec!["Microsoft Print to PDF".into()];
    ui.ctrl(",");
    assert!(ui.ui.get_printer_missing());
    assert_eq!(ui.ui.get_printer_name(), "Struk Lama");
    ui.ui.set_printer_name("Microsoft Print to PDF".into());
    ui.settle();
    assert!(!ui.ui.get_printer_missing());
}

#[test]
fn an_ordinary_printer_comes_back_in_the_settings() {
    let mut ui = Ui::selling(PrinterConfig::Sheet {
        name: "Epson Lama".into(),
        paper: tokari_print::Paper::Mm80,
    });
    ui.printers = vec!["Microsoft Print to PDF".into()];
    ui.ctrl(",");
    assert_eq!(ui.ui.get_printer_kind(), 3);
    assert_eq!(ui.ui.get_printer_paper(), 1);
    assert!(ui.ui.get_printer_missing());
}

#[test]
fn quick_arrow_presses_all_count() {
    let mut ui = Ui::selling(PrinterConfig::None);
    for i in 0..5 {
        ui.add_product(&format!("Barang {i}"), "1000", &format!("77{i}"));
    }
    ui.pump();
    for i in 0..5 {
        ui.scan(&format!("77{i}"));
    }
    for _ in 0..3 {
        ui.key(Key::UpArrow);
    }
    ui.pump();
    assert_eq!(ui.ui.get_selected(), 1);
}

#[test]
fn half_typed_text_does_not_survive_logout() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.typed("89");
    ui.ctrl("l");
    ui.typed("123456");
    ui.enter();
    assert_eq!(ui.ui.get_screen(), "sale");
    ui.scan(AQUA);
    assert_eq!(ui.rows(), [("Aqua".into(), "1".into())]);
}

#[test]
fn shortcuts_work_with_caps_lock_on() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    ui.ctrl("Z");
    assert!(ui.rows().is_empty());
    ui.ctrl("P");
    assert_eq!(ui.ui.get_screen(), "products");
}

#[test]
fn a_crash_is_told_to_the_cashier() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.command(Key::F2);
    ui.ui.set_busy(true);
    worker::show_crash(&ui.ui, std::path::Path::new("C:\\data\\log"));
    ui.settle();
    assert_eq!(ui.ui.get_screen(), "fatal");
    assert!(!ui.ui.get_busy(), "nothing covers the message");
    assert_eq!(ui.ui.get_dialog(), "");
    assert!(ui.ui.get_failure().contains("C:\\data\\log"));
}

#[test]
fn a_failed_backup_is_shown_on_the_sale_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.app.set_backup_dir(dir.path().join("local"));
    let stick = dir.path().join("flashdisk");
    std::fs::create_dir(&stick).unwrap();
    ui.app.handle(Intent::OpenSettings);
    ui.app
        .handle(Intent::SetBackupFolder(Some(stick.display().to_string())));
    std::fs::remove_dir_all(&stick).unwrap();
    ui.app.handle(Intent::BackupNow);
    ui.app.handle(Intent::Back);
    ui.pump();
    assert!(ui.ui.get_backup_warning().contains("folder"));
}

#[test]
fn closing_keeps_the_window_until_the_backup_is_done() {
    let mut ui = Ui::selling(PrinterConfig::None);
    let (tx, rx) = channel();
    worker::wire_close(&ui.ui, tx, Duration::from_secs(60));
    ui.send(WindowEvent::CloseRequested);
    ui.settle();
    assert!(ui.ui.get_closing());
    assert!(ui.ui.window().is_visible());
    assert!(matches!(rx.try_recv(), Ok(Msg::Quit)));
    // A second click straight away does not take the warning off the screen.
    ui.send(WindowEvent::CloseRequested);
    ui.settle();
    assert!(ui.ui.window().is_visible());
}

#[test]
fn insisting_after_a_while_closes_a_stuck_window() {
    let mut ui = Ui::selling(PrinterConfig::None);
    let (tx, _rx) = channel();
    worker::wire_close(&ui.ui, tx, Duration::ZERO);
    ui.send(WindowEvent::CloseRequested);
    ui.send(WindowEvent::CloseRequested);
    ui.settle();
    assert!(!ui.ui.window().is_visible());
}

#[test]
fn a_database_that_will_not_open_can_be_restored_from_the_error_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut shop = Ui::selling(PrinterConfig::None);
    shop.app.set_backup_dir(dir.path().join("copies"));
    shop.app.backup_on_close();
    let backup = std::fs::read_dir(dir.path().join("copies"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let live = dir.path().join("tokari.db");
    std::fs::write(&live, b"garbage").unwrap();

    // The same window, as main shows it when the data will not open.
    shop.ui.set_screen("fatal".into());
    shop.ui.set_dialog("".into());
    let picked = backup.clone();
    recovery::offer(
        &shop.ui,
        live.clone(),
        dir.path().join("aside"),
        move || Some(picked.clone()),
    );
    shop.settle();
    shop.ui.invoke_pick_restore_file();
    shop.settle();
    assert_eq!(shop.ui.get_dialog(), "restore");
    let summary = shop.ui.get_restore_summary();
    for part in ["Toko Maju", "dibuat", "0 nota"] {
        assert!(summary.contains(part), "{part} missing in {summary}");
    }
    shop.key(Key::Return);
    assert_eq!(shop.ui.get_dialog(), "restore", "not on a stray Enter");
    shop.advance(600);
    shop.key(Key::Return);
    assert!(
        shop.ui.get_failure().contains("dipulihkan"),
        "{}",
        shop.ui.get_failure()
    );
    assert!(!shop.ui.get_can_restore());
    Db::open(&live).unwrap();
}

#[test]
fn a_stray_enter_does_not_restore() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.app.set_backup_dir(dir.path().to_path_buf());
    ui.app.backup_on_close();
    let file = std::fs::read_dir(dir.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    ui.ctrl(",");
    ui.app.handle(Intent::ChooseRestore(file));
    ui.pump();
    assert_eq!(ui.ui.get_dialog(), "restore");
    ui.enter(); // straight away
    ui.typed("8886008101053"); // a scanner
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "restore");
    ui.advance(600);
    ui.enter();
    assert_eq!(ui.ui.get_screen(), "login");
}

impl Ui {
    fn sell_one(&mut self) {
        self.scan(INDOMIE);
        self.app.handle(Intent::OpenPay);
        self.app.handle(Intent::Pay("".into()));
        self.app.handle(Intent::CloseDone);
        self.pump();
    }

    /// Whether the highlight of a selected row is on screen.
    fn highlighted(&self) -> bool {
        let shot = self.ui.window().take_snapshot().unwrap();
        shot.as_slice()
            .iter()
            .filter(|p| p.r.abs_diff(0xd6) < 6 && p.g.abs_diff(0xeb) < 6 && p.b.abs_diff(0xe0) < 6)
            .count()
            > 5000
    }
}

#[test]
fn ctrl_r_opens_the_report_and_arrows_change_the_day() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.sell_one();
    ui.ctrl("r");
    assert_eq!(ui.ui.get_screen(), "report");
    assert_eq!(ui.ui.get_report_total(), "3.500");
    ui.command(Key::RightArrow);
    assert_eq!(ui.ui.get_report_total(), "3.500", "no later day");
    ui.command(Key::LeftArrow);
    assert_eq!(ui.ui.get_report_total(), "0");
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_screen(), "sale");
    ui.scan(AQUA);
    assert_eq!(ui.rows().len(), 1, "the scanner works again");
}

#[test]
fn enter_opens_the_selected_note_and_escape_returns() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.sell_one();
    ui.sell_one();
    ui.ctrl("r");
    ui.command(Key::DownArrow);
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt");
    assert!(ui.ui.get_preview().iter().any(|l| l.text.contains("0001")));
    ui.command(Key::Escape);
    assert_eq!(
        (ui.ui.get_dialog(), ui.ui.get_screen()),
        ("".into(), "report".into())
    );
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt", "keys still arrive");
}

#[test]
fn the_selected_note_stays_on_screen_in_a_long_day() {
    let mut ui = Ui::selling(PrinterConfig::None);
    for _ in 0..40 {
        ui.sell_one();
    }
    ui.ctrl("r");
    assert!(ui.highlighted());
    for _ in 0..39 {
        ui.command(Key::DownArrow);
    }
    assert_eq!(ui.ui.get_report_selected(), 39);
    assert!(ui.highlighted(), "the last note is off screen");
}

#[test]
fn an_import_needs_a_deliberate_enter() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.csv");
    std::fs::write(
        &file,
        "nama;harga;barcode\nTeh;6000;111\nIndomie;4000;89686010947\nX;0;\n",
    )
    .unwrap();
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.app.handle(Intent::ImportFile(file));
    ui.pump();
    assert_eq!(ui.ui.get_dialog(), "import");
    ui.enter(); // straight away
    ui.typed("8886008101053"); // a scanner
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "import");
    ui.advance(600);
    assert_eq!(ui.ui.get_import_updated(), 0);
    ui.ctrl("u");
    assert_eq!(ui.ui.get_import_updated(), 1);
    ui.key(Key::Return);
    assert!(ui.ui.get_busy(), "busy until the worker answers");
    ui.pump();
    assert!(!ui.ui.get_busy());
    assert_eq!(ui.ui.get_dialog(), "");
    assert_eq!(ui.ui.get_products().row_count(), 3);
}

#[test]
fn keys_are_refused_while_busy() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.ui.set_busy(true);
    ui.settle();
    ui.key(Key::Escape);
    assert!(ui.rx.try_recv().is_err());
}

#[test]
fn a_scan_on_the_report_does_not_open_a_note() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.sell_one();
    ui.ctrl("r");
    ui.scan(AQUA);
    assert_eq!(ui.ui.get_dialog(), "");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt");
}

#[test]
fn stock_is_received_from_the_keyboard_alone() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.enter(); // Aqua
    ui.ctrl("m");
    assert_eq!(ui.ui.get_dialog(), "stock-in");
    ui.typed("12");
    ui.key(Key::Return); // to the price
    ui.typed("3.000");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "");
    let row = ui.ui.get_products().row_data(0).unwrap();
    assert_eq!((row.name.as_str(), row.stock.as_str()), ("Aqua", "12 pcs"));
    ui.ctrl("h");
    ui.typed("9");
    ui.enter();
    assert_eq!(ui.ui.get_products().row_data(0).unwrap().stock, "9 pcs");
    ui.ctrl("k");
    assert_eq!(ui.ui.get_stock_card().row_count(), 2);
    ui.command(Key::Escape);
    ui.ctrl("t");
    assert_eq!(ui.ui.get_products().row_count(), 0);
}

#[test]
fn stock_keys_do_nothing_without_a_product() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.enter();
    ui.ctrl("n");
    ui.ctrl("m");
    assert_eq!(ui.ui.get_dialog(), "", "the form is empty again");
}

#[test]
fn a_pack_is_saved_from_the_form_and_the_form_empties() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.ctrl("n");
    ui.typed("Mie");
    ui.enter();
    ui.typed("3500");
    ui.enter();
    ui.typed("111");
    for value in ["dus", "40", "130000", "222", "5"] {
        ui.key(Key::Tab);
        ui.typed(value);
    }
    ui.enter();
    assert_eq!(ui.ui.get_error(), "");
    assert_eq!(ui.ui.get_form_pack_size(), "");
    ui.command(Key::Escape);
    ui.scan("222");
    assert_eq!(ui.rows(), [("Mie (dus)".into(), "1".into())]);
}

/// Whether the margin below the panels is still on screen, untouched.
fn bottom_margin_is_clear(ui: &Ui) -> bool {
    let shot = ui.ui.window().take_snapshot().unwrap();
    let width = shot.width() as usize;
    let last = &shot.as_slice()[(shot.height() as usize - 1) * width..];
    last.iter().all(|p| *p == last[0])
}

/// Nothing runs off the right edge of the window.
fn right_margin_is_clear(ui: &Ui) -> bool {
    let shot = ui.ui.window().take_snapshot().unwrap();
    let width = shot.width() as usize;
    // The bar of practice goes from edge to edge.
    let bar = if ui.ui.get_practice().is_empty() {
        0
    } else {
        44
    };
    let mut edge = shot
        .as_slice()
        .iter()
        .skip(width - 1)
        .step_by(width)
        .skip(bar);
    let first = edge.next().unwrap();
    edge.all(|p| p == first)
}

#[test]
fn the_products_form_fits_a_small_laptop() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.enter();
    ui.ctrl("m");
    ui.typed("12");
    ui.key(Key::Return);
    ui.enter(); // leaves a notice above the form
    ui.app.handle(Intent::SaveProduct {
        id: None,
        name: "".into(),
        price: "1".into(),
        barcode: "".into(),
        extras: Default::default(),
    });
    // 768 pixels less the title bar and the taskbar.
    ui.window.set_size(PhysicalSize::new(1366, 690));
    ui.pump();
    assert_ne!(ui.ui.get_error(), "");
    assert!(bottom_margin_is_clear(&ui));
    // With less room than that it scrolls.
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.pump();
    assert!(bottom_margin_is_clear(&ui));
}

#[test]
fn goods_are_received_one_product_after_another() {
    let mut ui = Ui::selling(PrinterConfig::None);
    let stocks = |ui: &Ui| -> Vec<String> {
        let rows = ui.ui.get_products();
        rows.iter().map(|p| p.stock.to_string()).collect()
    };
    ui.ctrl("p");
    ui.enter(); // Aqua
    ui.ctrl("m");
    ui.typed("12");
    ui.enter();
    ui.enter();
    ui.command(Key::DownArrow);
    ui.enter(); // Indomie
    ui.ctrl("m");
    assert_eq!(ui.ui.get_stock_name(), "Indomie");
    ui.typed("5");
    ui.enter();
    ui.enter();
    assert_eq!(stocks(&ui), ["12 pcs", "5 pcs"]);
    // Typing goes to the search box and replaces what was there.
    ui.typed("aqua");
    ui.enter();
    assert_eq!(ui.ui.get_product_query(), "aqua");
    assert_eq!(ui.ui.get_form_name(), "Aqua");
}

#[test]
fn an_unlikely_purchase_price_is_kept_only_by_its_own_key() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.enter();
    ui.ctrl("m");
    ui.typed("1");
    ui.enter();
    ui.typed("900.000");
    ui.enter();
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "stock-in");
    ui.ctrl("b");
    assert_eq!(ui.ui.get_dialog(), "");
}

#[test]
fn turning_the_low_list_on_empties_the_search_box() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.typed("aqua");
    ui.pump();
    ui.ctrl("t");
    assert_eq!(ui.ui.get_product_query(), "");
}

#[test]
fn a_doubted_price_can_be_typed_again() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.typed("aqua");
    ui.pump();
    ui.enter();
    ui.ctrl("m");
    ui.typed("2");
    ui.enter();
    ui.typed("900.000");
    ui.enter();
    assert!(ui.ui.get_stock_in_doubt());
    ui.typed("2.000");
    ui.pump();
    assert!(!ui.ui.get_stock_in_doubt());
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "");
    assert_eq!(ui.ui.get_stock_average(), "2.000");
    assert_eq!(ui.ui.get_product_query(), "aqua");
}

/// Sells `units` of Indomie and returns to the sale screen.
fn sell(ui: &mut Ui, units: usize) {
    for _ in 0..units {
        ui.scan(INDOMIE);
    }
    ui.command(Key::F12);
    ui.enter();
    ui.advance(600);
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "");
}

#[test]
fn goods_come_back_from_the_keyboard_alone() {
    let mut ui = Ui::selling(PrinterConfig::None);
    sell(&mut ui, 3);
    ui.command(Key::F10);
    assert_eq!(ui.ui.get_dialog(), "find-note");
    ui.typed("1");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt");
    ui.ctrl("t");
    assert_eq!(ui.ui.get_dialog(), "return-items");
    // A stray scan moves nothing on.
    ui.scan(INDOMIE);
    assert_eq!(ui.ui.get_dialog(), "return-items");
    ui.key(Key::RightArrow);
    ui.key(Key::RightArrow);
    ui.pump();
    assert_eq!(ui.ui.get_refund(), "7.000");
    ui.command(" ");
    assert_eq!(ui.ui.get_refund(), "10.500");
    ui.command(Key::LeftArrow);
    ui.ctrl("r");
    assert!(!ui.ui.get_restocked());
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "approve");
    ui.typed("pecah");
    ui.enter();
    ui.typed("123456");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt", "{}", ui.ui.get_error());
    assert!(ui.ui.get_notice().contains("Rp 7.000"));
    ui.command(Key::Escape);
    let note = ui.ui.get_report_sales().row_data(0).unwrap();
    assert_eq!(note.status, "Retur");
    // The keys still belong to the report.
    ui.command(Key::LeftArrow);
    assert!(!ui.ui.get_report_today());
}

#[test]
fn a_wrong_pin_is_replaced_by_the_next_one() {
    let mut ui = Ui::selling(PrinterConfig::None);
    sell(&mut ui, 1);
    ui.command(Key::F10);
    ui.enter();
    ui.ctrl("b");
    ui.typed("salah");
    ui.enter();
    ui.typed("000000");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "approve");
    ui.typed("123456");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt", "{}", ui.ui.get_error());
    // Nothing is left to undo, so the keys do nothing.
    ui.ctrl("b");
    ui.ctrl("t");
    assert_eq!(ui.ui.get_dialog(), "receipt");
}

#[test]
fn the_find_box_keeps_the_keys_after_a_miss_and_the_report_after_escape() {
    let mut ui = Ui::selling(PrinterConfig::None);
    sell(&mut ui, 1);
    ui.ctrl("r");
    ui.ctrl("f");
    ui.typed("99");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "find-note");
    ui.typed("1");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt");
    ui.command(Key::Escape);
    ui.ctrl("f");
    ui.command(Key::Escape);
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt");
}

#[test]
fn the_drawer_is_opened_used_and_closed_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("k");
    assert_eq!(ui.ui.get_screen(), "cash");
    ui.typed("50000");
    ui.enter();
    ui.enter();
    assert!(ui.ui.get_cash_open());
    assert_eq!(ui.ui.get_error(), "");
    ui.ctrl("m");
    ui.typed("5000");
    ui.enter();
    ui.typed("receh");
    ui.enter();
    assert_eq!(ui.ui.get_cash_moves().row_count(), 1);
    ui.ctrl("t");
    assert_eq!(ui.ui.get_dialog(), "cash-count");
    ui.enter();
    ui.typed("1");
    ui.enter();
    assert_eq!(ui.ui.get_cash_total(), "50.000");
    ui.ctrl("s");
    assert_eq!(ui.ui.get_dialog(), "cash-diff");
    assert_eq!(ui.ui.get_cash_difference(), "-5.000");
    // Counting again starts from what was typed.
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_cash_counts().row_data(1).unwrap(), "1");
    for _ in 0..4 {
        ui.enter();
    }
    ui.typed("1");
    for _ in 0..6 {
        ui.enter();
    }
    assert_eq!(ui.ui.get_dialog(), "shift-report", "{}", ui.ui.get_error());
    ui.command(Key::Escape);
    assert!(!ui.ui.get_cash_open());
    assert_eq!(ui.ui.get_cash_total(), "0");
    // The box for the next opening has the keys at once.
    ui.typed("0");
    ui.enter();
    assert!(ui.ui.get_cash_open());
    ui.ctrl("o");
    assert_eq!(ui.ui.get_dialog(), "shift-report");
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_screen(), "sale");
    ui.scan(INDOMIE);
    assert_eq!(ui.rows().len(), 1);
}

#[test]
fn the_setting_to_insist_on_the_drawer_is_kept() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl(",");
    assert!(!ui.ui.get_require_shift());
    ui.ui.set_require_shift(true);
    ui.ui.invoke_save_settings();
    ui.pump();
    ui.command(Key::Escape);
    ui.ui.set_require_shift(false);
    ui.ctrl(",");
    assert!(ui.ui.get_require_shift());
}

#[test]
fn a_note_is_split_over_qris_and_a_debt_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    ui.typed("1500");
    ui.command(Key::F5);
    assert_eq!(ui.ui.get_dialog(), "pay-reference");
    ui.typed("77");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "pay");
    assert_eq!(ui.ui.get_pay_rest(), "2.000");
    assert_eq!(ui.ui.get_pay_amount(), "");
    // The payment box has the keys again.
    ui.typed("5000");
    assert_eq!(ui.ui.get_pay_preview(), "Kembali Rp 3.000");
    for _ in 0..4 {
        ui.key(Key::Backspace);
    }
    ui.command(Key::F8);
    ui.ctrl("n");
    ui.typed("Bu Siti");
    ui.enter();
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "done", "{}", ui.ui.get_error());

    ui.advance(600);
    ui.enter();
    ui.ctrl("b");
    assert_eq!(ui.ui.get_screen(), "customers");
    assert_eq!(ui.ui.get_customer_name(), "Bu Siti");
    ui.ctrl("t");
    ui.typed("500");
    ui.command(Key::F6);
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "");
    assert_eq!(ui.ui.get_customer_debt(), "1.500");
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_screen(), "sale");
    ui.scan(AQUA);
    assert_eq!(ui.rows().len(), 1);
}

#[test]
fn the_note_keeps_the_keys_after_a_transfer_is_marked_with_tab() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    ui.command(Key::F6);
    ui.ctrl("b");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "done", "{}", ui.ui.get_error());
    ui.advance(600);
    ui.enter();
    ui.ctrl("r");
    ui.enter();
    assert!(ui.ui.get_pending());
    for _ in 0..6 {
        if ui.ui.get_pending() {
            ui.key(Key::Tab);
            ui.enter();
        }
    }
    assert!(!ui.ui.get_pending());
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_dialog(), "");
    assert_eq!(ui.ui.get_screen(), "report");
}

#[test]
fn a_customer_is_added_and_changed_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("b");
    ui.ctrl("n");
    ui.typed("Pak Budi");
    ui.enter();
    ui.typed("0813");
    ui.enter();
    ui.typed("50000");
    ui.enter();
    assert_ne!(ui.ui.get_customer_id(), "", "{}", ui.ui.get_error());
    assert_eq!(ui.ui.get_customer_limit(), "50.000");
    ui.ctrl("n");
    assert_eq!(ui.ui.get_customer_name(), "");
    ui.command(Key::DownArrow);
    assert_eq!(ui.ui.get_customer_name(), "Pak Budi");
}

#[test]
fn every_payment_dialog_fits_a_small_laptop() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    for _ in 0..2 {
        ui.typed("1000");
        ui.command(Key::F5);
        ui.enter();
    }
    ui.typed("9");
    ui.command(Key::F7);
    ui.typed("4111111111111111");
    ui.enter();
    assert!(ui.ui.get_error().contains("nomor kartu"));
    assert!(bottom_margin_is_clear(&ui));
}

fn add_user(ui: &mut Ui, name: &str, role: usize) {
    for intent in [
        Intent::OpenSettings,
        Intent::OpenUsers,
        Intent::NewUser,
        Intent::SaveUser {
            id: "".into(),
            name: name.into(),
            role,
            pin: "654321".into(),
        },
        Intent::Back,
        Intent::Back,
    ] {
        ui.app.handle(intent);
    }
    ui.pump();
}

fn log_in(ui: &mut Ui, name: &str) {
    ui.app.handle(Intent::Logout);
    let users = ui.app.view().users;
    let user_id = users.iter().find(|u| u.1 == name).unwrap().0.clone();
    ui.app.handle(Intent::Login {
        user_id,
        pin: "654321".into(),
    });
    ui.pump();
    assert_eq!(ui.ui.get_user_name(), name);
}

/// The place of a role in the list the owner chooses from.
fn role(ui: &mut Ui, label: &str) -> usize {
    ui.app.handle(Intent::OpenSettings);
    ui.app.handle(Intent::OpenUsers);
    let roles = ui.app.view().staff.unwrap().roles;
    ui.app.handle(Intent::Back);
    ui.app.handle(Intent::Back);
    ui.pump();
    roles.iter().position(|r| r == label).unwrap()
}

#[test]
fn notes_are_held_and_called_back_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan("3*");
    assert_eq!(ui.ui.get_times(), "3 x");
    ui.scan(INDOMIE);
    ui.ctrl("h");
    assert_eq!(ui.ui.get_dialog(), "hold");
    ui.typed("Bu Ani");
    ui.enter();
    assert_eq!((ui.rows().len(), ui.ui.get_held_count()), (0, 1));
    ui.scan(AQUA);
    ui.ctrl("h");
    ui.enter();
    ui.ctrl("h");
    assert_eq!(ui.ui.get_dialog(), "held");
    // A scan here calls up nothing.
    ui.scan(INDOMIE);
    assert_eq!(ui.ui.get_dialog(), "held");
    ui.command(Key::DownArrow);
    ui.command(Key::Delete);
    assert_eq!(ui.ui.get_dialog(), "discard");
    ui.advance(600);
    ui.enter();
    assert_eq!(
        (ui.ui.get_dialog().as_str(), ui.ui.get_held_count()),
        ("held", 1)
    );
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "");
    assert_eq!(ui.rows(), [("Indomie".into(), "3".into())]);
    ui.scan(AQUA);
    assert_eq!(ui.rows().len(), 2);
}

#[test]
fn quick_keys_add_with_control_and_a_digit() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("p");
    ui.enter();
    ui.ui.set_form_quick(true);
    // Name, price, then barcode, which saves.
    for _ in 0..3 {
        ui.enter();
    }
    assert_eq!(ui.ui.get_error(), "");
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_quick().row_count(), 1);
    ui.ctrl("1");
    ui.ctrl("2");
    assert_eq!(ui.rows().len(), 1);
    ui.scan(INDOMIE);
    assert_eq!(ui.ui.get_error(), "");
}

#[test]
fn a_cashier_cancels_a_note_with_the_supervisors_pin() {
    let mut ui = Ui::selling(PrinterConfig::None);
    let (cashier, supervisor) = (role(&mut ui, "Kasir"), role(&mut ui, "Supervisor"));
    add_user(&mut ui, "Sari", cashier);
    add_user(&mut ui, "Budi", supervisor);
    log_in(&mut ui, "Sari");
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    ui.enter();
    ui.command(Key::Escape);
    ui.ctrl("r");
    assert!(!ui.ui.get_report_full());
    ui.enter();
    ui.ctrl("b");
    assert_eq!(ui.ui.get_dialog(), "approve", "{}", ui.ui.get_error());
    if ui.ui.get_approver() != "Budi" {
        ui.ctrl("u");
    }
    assert_eq!(ui.ui.get_approver(), "Budi");
    ui.typed("salah barang");
    ui.enter();
    ui.typed("654321");
    ui.enter();
    assert_ne!(ui.ui.get_dialog(), "approve", "{}", ui.ui.get_error());
    assert!(ui.ui.get_notice().contains("Kembalikan uang"));
}

#[test]
fn a_cashier_asks_for_the_drawer_and_types_reason_then_pin() {
    let mut ui = Ui::selling(PrinterConfig::Windows {
        name: "Tidak ada".into(),
        paper: tokari_print::Paper::Mm58,
    });
    let cashier = role(&mut ui, "Kasir");
    add_user(&mut ui, "Sari", cashier);
    log_in(&mut ui, "Sari");
    ui.ctrl("d");
    assert_eq!(ui.ui.get_dialog(), "ask");
    ui.typed("tukar uang");
    ui.enter();
    ui.typed("000000");
    ui.enter();
    assert!(
        ui.ui.get_error().contains("PIN salah"),
        "{}",
        ui.ui.get_error()
    );
    // The wrong PIN is selected: the right one replaces it.
    ui.typed("123456");
    let effects = ui.enter();
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Print(j) if j.open_drawer))
    );
}

#[test]
fn a_user_is_added_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl(",");
    ui.ctrl("u");
    assert_eq!(ui.ui.get_screen(), "users");
    ui.ctrl("n");
    ui.typed("Sari");
    ui.enter();
    ui.typed("654321");
    ui.enter();
    assert_eq!(ui.ui.get_error(), "");
    assert_eq!(ui.ui.get_users().row_count(), 2);
    assert_eq!(ui.ui.get_form_pin(), "");
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    ui.scan(INDOMIE);
    assert_eq!(ui.rows().len(), 1);
}

#[test]
fn the_drawer_is_handed_over_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    let cashier = role(&mut ui, "Kasir");
    add_user(&mut ui, "Sari", cashier);
    ui.ctrl("k");
    ui.typed("100000");
    ui.enter();
    ui.enter();
    assert!(ui.ui.get_cash_open());
    ui.ctrl("g");
    ui.typed("1");
    ui.ctrl("s");
    assert_eq!(ui.ui.get_dialog(), "hand-over", "{}", ui.ui.get_error());
    ui.typed("654321");
    ui.enter();
    assert_eq!(ui.ui.get_user_name(), "Sari", "{}", ui.ui.get_error());
    assert!(ui.ui.get_cash_open());
}

#[test]
fn goods_without_a_note_come_back_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    ui.ctrl("j");
    assert!(ui.ui.get_blind());
    ui.ctrl("r");
    ui.typed("struk hilang");
    ui.enter();
    ui.typed("123456");
    ui.enter();
    assert_eq!((ui.ui.get_dialog().as_str(), ui.rows().len()), ("", 0));
    ui.scan(AQUA);
    assert_eq!(ui.rows().len(), 1);
}

#[test]
fn the_new_screens_fit_a_small_laptop() {
    let mut ui = Ui::selling(PrinterConfig::Windows {
        name: "Tidak ada".into(),
        paper: tokari_print::Paper::Mm58,
    });
    ui.window.set_size(PhysicalSize::new(960, 540));
    let cashier = role(&mut ui, "Kasir");
    add_user(&mut ui, "Sari", cashier);
    for _ in 0..12 {
        ui.app.handle(Intent::Scan(INDOMIE.into()));
        ui.app.handle(Intent::OpenHold);
        ui.app.handle(Intent::Hold("".into()));
    }
    ui.pump();
    assert_eq!(ui.ui.get_held_count(), 12);
    assert!(right_margin_is_clear(&ui), "sale");
    ui.window.set_size(PhysicalSize::new(800, 600));
    ui.pump();
    assert!(
        !right_margin_is_clear(&ui),
        "the check sees buttons that are cut off"
    );
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.pump();
    ui.ctrl("k");
    ui.typed("0");
    ui.enter();
    ui.enter();
    assert!(ui.ui.get_cash_open());
    assert!(right_margin_is_clear(&ui), "cash");
    ui.command(Key::Escape);
    ui.ctrl("r");
    assert!(right_margin_is_clear(&ui), "report today");
    ui.command(Key::LeftArrow);
    assert!(right_margin_is_clear(&ui), "report yesterday");
    ui.command(Key::Escape);
    ui.ctrl("k");
    ui.command(Key::Escape);
    ui.ctrl(",");
    ui.ctrl("u");
    assert!(right_margin_is_clear(&ui), "users");
    ui.ctrl("n");
    ui.enter();
    ui.enter();
    assert_ne!(ui.ui.get_error(), "");
    assert!(bottom_margin_is_clear(&ui), "users");
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    ui.ctrl("p");
    ui.enter();
    assert!(bottom_margin_is_clear(&ui), "products");
}

/// Opens the first product of the list on the form, by name.
fn open_product(ui: &mut Ui, name: &str) {
    ui.ctrl("p");
    ui.typed(name);
    ui.pump();
    ui.enter();
    assert_eq!(ui.ui.get_form_name(), name);
}

fn total(ui: &Ui) -> String {
    ui.ui.get_total().into()
}

#[test]
fn a_discount_is_typed_for_a_line_and_for_the_note() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan("10*");
    ui.scan(INDOMIE);
    ui.command(Key::F5);
    assert_eq!(ui.ui.get_dialog(), "discount");
    ui.typed("10%");
    ui.enter();
    assert_eq!(
        (ui.ui.get_dialog().as_str(), total(&ui)),
        ("", "31.500".into())
    );
    let line = ui.ui.get_lines().row_data(0).unwrap();
    assert_eq!(line.info, "diskon 10% -3.500");
    ui.command(Key::F5);
    ui.ctrl("t");
    ui.typed("1500");
    ui.enter();
    assert_eq!(total(&ui), "30.000");
    assert!(
        ui.ui.get_summary().contains("-1.500"),
        "{}",
        ui.ui.get_summary()
    );
    // What was typed comes back selected; more than the price is refused.
    ui.command(Key::F5);
    ui.typed("99999");
    ui.enter();
    assert!(
        ui.ui.get_error().contains("lebih besar"),
        "{}",
        ui.ui.get_error()
    );
    ui.typed("0");
    ui.enter();
    assert_eq!(total(&ui), "33.500");
    ui.command(Key::F12);
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "done", "{}", ui.ui.get_error());
}

#[test]
fn a_cashiers_large_discount_needs_the_owner() {
    let mut ui = Ui::selling(PrinterConfig::None);
    let cashier = role(&mut ui, "Kasir");
    add_user(&mut ui, "Sari", cashier);
    log_in(&mut ui, "Sari");
    ui.scan(AQUA);
    ui.command(Key::F5);
    ui.typed("5%");
    ui.enter();
    assert_eq!(
        (ui.ui.get_dialog().as_str(), total(&ui)),
        ("", "3.800".into())
    );
    ui.command(Key::F5);
    ui.typed("50%");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "ask");
    // Without the PIN the note is as it was.
    ui.command(Key::Escape);
    assert_eq!(total(&ui), "3.800");
    ui.command(Key::F5);
    ui.typed("50%");
    ui.enter();
    ui.typed("123456");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(total(&ui), "2.000");
    ui.command(Key::F12);
    assert_eq!(ui.ui.get_dialog(), "pay");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "done", "{}", ui.ui.get_error());
}

#[test]
fn units_and_prices_are_entered_and_sold_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    open_product(&mut ui, "Indomie");
    ui.ctrl("u");
    assert_eq!(ui.ui.get_dialog(), "units", "{}", ui.ui.get_error());
    ui.ctrl("n");
    ui.typed("dus");
    ui.enter();
    // From the name to the price; the size is one Tab back.
    ui.typed("130000");
    ui.enter();
    assert_ne!(ui.ui.get_error(), "", "a second unit of size 1 is refused");
    ui.command(Key::Escape);
    ui.app.handle(Intent::OpenUnits(ui.ui.get_form_id().into()));
    ui.app.handle(Intent::NewTerm);
    for (name, size, price, barcodes) in [
        ("dus", "40", "130000", "777, 778"),
        ("renteng", "5", "17000", ""),
    ] {
        ui.app.handle(Intent::NewTerm);
        ui.app.handle(Intent::SaveUnit {
            name: name.into(),
            size: size.into(),
            price: price.into(),
            barcodes: barcodes.into(),
        });
    }
    ui.pump();
    assert_eq!(ui.ui.get_error(), "");
    assert_eq!(ui.ui.get_terms().row_count(), 3);
    ui.command(Key::Escape);
    ui.ctrl("g");
    assert_eq!(ui.ui.get_dialog(), "offers");
    ui.typed("10");
    ui.enter();
    ui.typed("3000");
    ui.enter();
    assert_eq!(ui.ui.get_error(), "");
    assert_eq!(ui.ui.get_terms().row_count(), 1);
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_screen(), "sale");
    ui.scan("778");
    assert_eq!(total(&ui), "130.000");
    ui.command(Key::Delete);
    ui.scan("10*");
    ui.scan(INDOMIE);
    assert_eq!(total(&ui), "30.000");
    assert_eq!(ui.ui.get_lines().row_data(0).unwrap().info, "harga jumlah");
    ui.command(Key::F3);
    ui.typed("9");
    ui.enter();
    assert_eq!(total(&ui), "31.500");
    ui.ctrl("u");
    assert_eq!(total(&ui), "153.000");
    ui.ctrl("u");
    assert_eq!(total(&ui), "1.170.000");
    ui.ctrl("u");
    assert_eq!(total(&ui), "31.500");
}

#[test]
fn weighed_and_unpriced_goods_are_sold_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.scan(INDOMIE);
    ui.command(Key::F3);
    ui.typed("0,5");
    ui.enter();
    assert!(ui.ui.get_error().contains("bulat"), "{}", ui.ui.get_error());
    ui.command(Key::Escape);
    ui.command(Key::Delete);
    for (name, index) in [("Aqua", 0), ("Indomie", 1)] {
        open_product(&mut ui, name);
        ui.ctrl("u");
        ui.app.handle(Intent::ToggleTrait(index));
        ui.pump();
        assert_eq!(ui.ui.get_term_traits().row_data(index), Some(true));
        ui.command(Key::Escape);
        ui.command(Key::Escape);
    }
    ui.scan("0,75*");
    ui.scan(AQUA);
    assert_eq!(
        (ui.rows()[0].1.as_str(), total(&ui)),
        ("0,75", "3.000".into())
    );
    ui.scan(INDOMIE);
    assert_eq!(ui.ui.get_dialog(), "open-price");
    ui.typed("2500");
    ui.enter();
    assert_eq!(total(&ui), "5.500");
    ui.scan(INDOMIE);
    ui.command(Key::Escape);
    assert_eq!((ui.ui.get_dialog().as_str(), ui.rows().len()), ("", 2));
}

#[test]
fn a_member_gets_the_member_price_and_owes_without_being_asked_again() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("b");
    ui.ctrl("n");
    ui.typed("Bu Ani");
    for _ in 0..3 {
        ui.enter();
    }
    ui.app.handle(Intent::CustomerLevel(1));
    ui.command(Key::Escape);
    open_product(&mut ui, "Aqua");
    ui.ctrl("g");
    ui.ctrl("g");
    ui.enter();
    ui.typed("3500");
    ui.enter();
    assert_eq!(ui.ui.get_error(), "");
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    ui.scan(AQUA);
    assert_eq!(total(&ui), "4.000");
    ui.ctrl("m");
    assert_eq!(ui.ui.get_dialog(), "buyer");
    ui.typed("ani");
    ui.pump();
    ui.enter();
    assert_eq!(
        (ui.ui.get_buyer().as_str(), total(&ui)),
        ("Bu Ani", "3.500".into())
    );
    ui.ctrl("m");
    ui.ctrl("d");
    assert_eq!(
        (ui.ui.get_buyer().as_str(), total(&ui)),
        ("", "4.000".into())
    );
    ui.ctrl("m");
    ui.enter();
    ui.command(Key::F12);
    ui.command(Key::F8);
    assert_eq!(ui.ui.get_dialog(), "done", "{}", ui.ui.get_error());
}

#[test]
fn only_cash_is_rounded() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.add_product("Permen", "3530", "901");
    ui.ctrl(",");
    ui.ui.set_rounding(1);
    ui.ui.invoke_save_settings();
    ui.pump();
    assert_eq!(ui.ui.get_error(), "");
    ui.command(Key::Escape);
    for (keys, method) in [
        (vec![Key::Return], "cash"),
        (vec![Key::F5, Key::Return], "qris"),
    ] {
        ui.scan("901");
        ui.command(Key::F12);
        assert_eq!(ui.ui.get_pay_rest(), "3.500");
        assert!(
            ui.ui.get_pay_note().contains("3.500"),
            "{}",
            ui.ui.get_pay_note()
        );
        for key in keys {
            ui.command(key);
        }
        assert_eq!(ui.ui.get_dialog(), "done", "{method} {}", ui.ui.get_error());
        ui.command(Key::Escape);
    }
    let day = |ui: &mut Ui| {
        ui.ctrl("r");
        ui.ui
            .get_report_sales()
            .iter()
            .map(|n| n.total.to_string())
            .collect::<Vec<_>>()
    };
    let mut totals = day(&mut ui);
    totals.sort();
    assert_eq!(totals, ["3.500", "3.530"]);
}

#[test]
fn goods_are_swapped_for_others_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    for (code, paid, due) in [(AQUA, "", "500"), (INDOMIE, "", "0")] {
        // Indomie, 3.500, goes back; Aqua costs 4.000.
        ui.scan(INDOMIE);
        ui.command(Key::F12);
        ui.enter();
        ui.command(Key::Escape);
        ui.command(Key::F10);
        ui.enter();
        ui.ctrl("t");
        ui.key(" ");
        ui.enter();
        assert_eq!(ui.ui.get_dialog(), "approve", "{}", ui.ui.get_error());
        ui.typed("salah rasa");
        ui.enter();
        ui.typed("123456");
        ui.ctrl("x");
        assert_eq!(
            (ui.ui.get_screen().as_str(), ui.ui.get_dialog().as_str()),
            ("sale", ""),
            "{}",
            ui.ui.get_error()
        );
        assert!(ui.ui.get_summary().contains("tukar"));
        ui.scan(code);
        ui.command(Key::F12);
        assert_eq!(ui.ui.get_pay_rest(), due);
        let left = format!("Tinggal dibayar Rp {due}.");
        assert!(ui.ui.get_pay_note().contains(&left));
        ui.typed(paid);
        ui.enter();
        assert_eq!(ui.ui.get_dialog(), "done", "{}", ui.ui.get_error());
        ui.command(Key::Escape);
        assert_eq!(ui.ui.get_summary(), "");
    }
}

#[test]
fn tax_is_set_up_and_shown() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl(",");
    ui.ui.set_pkp(true);
    ui.ui.set_tax_inclusive(false);
    ui.ctrl("s");
    assert!(ui.ui.get_notice().contains("disimpan"));
    assert!(
        ui.ui.get_tax_rates().contains("12% dari 11/12"),
        "{}",
        ui.ui.get_tax_rates()
    );
    ui.app.handle(Intent::AddTaxRate {
        from: "2099-01-01".into(),
        rate: "13".into(),
        base: "1".into(),
    });
    ui.pump();
    assert!(
        ui.ui.get_tax_rates().contains("mulai 01/01/2099: 13%"),
        "{}",
        ui.ui.get_tax_rates()
    );
    for base in ["x", "11/", "2"] {
        ui.app.handle(Intent::AddTaxRate {
            from: "2099-02-01".into(),
            rate: "13".into(),
            base: base.into(),
        });
        ui.pump();
        assert!(ui.ui.get_error().contains("dasar"), "{base}");
    }
    ui.command(Key::Escape);
    ui.scan(AQUA);
    assert_eq!(
        (total(&ui), ui.ui.get_summary().as_str()),
        ("4.440".into(), "PPN 440")
    );
}

#[test]
fn the_pricing_dialogs_fit_a_small_laptop() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    open_product(&mut ui, "Aqua");
    assert!(bottom_margin_is_clear(&ui), "products");
    ui.ctrl("u");
    ui.ctrl("n");
    ui.enter();
    ui.enter();
    assert_ne!(ui.ui.get_error(), "");
    assert!(bottom_margin_is_clear(&ui), "units");
    ui.command(Key::Escape);
    ui.ctrl("g");
    ui.enter();
    ui.enter();
    assert_ne!(ui.ui.get_error(), "");
    assert!(bottom_margin_is_clear(&ui), "offers");
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    ui.scan(AQUA);
    ui.ctrl("m");
    ui.ctrl("n");
    ui.typed("Pelanggan dengan nama yang cukup panjang");
    ui.enter();
    ui.enter();
    ui.command(Key::F5);
    ui.typed("3%");
    ui.enter();
    assert!(right_margin_is_clear(&ui), "sale");
    ui.ctrl("m");
    assert!(bottom_margin_is_clear(&ui), "buyer");
}

/// Opens the row of the back office whose first cell is `name`.
fn open_row(ui: &mut Ui, name: &str) {
    let rows = ui.ui.get_office_rows();
    let at = (0..rows.row_count())
        .find(|i| rows.row_data(*i).unwrap().cells.row_data(0).unwrap() == name)
        .unwrap_or_else(|| panic!("no {name}"));
    for _ in ui.ui.get_office_selected()..at as i32 {
        ui.command(Key::DownArrow);
    }
    for _ in at as i32..ui.ui.get_office_selected() {
        ui.command(Key::UpArrow);
    }
    ui.enter();
}

fn office_cells(ui: &Ui, row: usize) -> Vec<String> {
    let row = ui.ui.get_office_rows().row_data(row).unwrap();
    row.cells.iter().map(|c| c.to_string()).collect()
}

/// Types each value and Enter, in the order the fields have the keys.
fn fill(ui: &mut Ui, values: &[&str]) {
    for value in values {
        ui.typed(value);
        ui.enter();
    }
}

/// An invoice of ten Aqua at 2.000 from Sumber, half paid by transfer.
fn buy_aqua(ui: &mut Ui) {
    ui.ctrl("o");
    open_row(ui, "Pembelian");
    ui.ctrl("n");
    assert_eq!(ui.ui.get_dialog(), "form");
    fill(ui, &["Sumber", "F-1", "10%", "", "1000", ""]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert!(ui.ui.get_notice().contains("supplier baru"));
    fill(ui, &[AQUA]);
    assert_eq!(ui.ui.get_form_title(), "Aqua");
    fill(ui, &["10", "2000", "", ""]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    // 20.000 less 10% and 1.000 for bringing it.
    assert_eq!(ui.ui.get_office_total().row_data(6).unwrap(), "19.000");
    ui.ctrl("s");
    ui.typed("9000");
    ui.enter();
    ui.key(Key::RightArrow);
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert!(ui.ui.get_notice().contains("bertambah Rp 10.000"));
}

#[test]
fn an_invoice_is_typed_in_paid_and_corrected_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    buy_aqua(&mut ui);
    assert_eq!(office_cells(&ui, 0)[..3], ["Aqua", "pcs", "10"]);
    ui.ctrl("k");
    fill(&mut ui, &["2100", "salah ketik"]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(ui.ui.get_office_total().row_data(6).unwrap(), "19.900");
    // To the product, and back through the list to the sale.
    ui.enter();
    assert_eq!(ui.ui.get_office_title(), "Aqua");
    assert!(ui.ui.get_office_note().contains("modal Rp 1.990"));
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    assert_eq!(office_cells(&ui, 0)[5], "19.900");
    ui.command(Key::Escape);
    open_row(&mut ui, "Supplier");
    assert_eq!(office_cells(&ui, 0), ["Sumber", "", "10.900"]);
    ui.enter();
    ui.ctrl("t");
    ui.typed("900");
    ui.enter();
    ui.key(Key::RightArrow);
    ui.enter();
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(ui.ui.get_office_period(), "Utang Rp 10.000");
    for _ in 0..3 {
        ui.command(Key::Escape);
    }
    assert_eq!(ui.ui.get_screen(), "sale");
    ui.scan(AQUA);
    assert_eq!(ui.rows().len(), 1);
}

#[test]
fn an_unsaved_invoice_waits_and_is_dropped_only_when_told() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("o");
    open_row(&mut ui, "Pembelian");
    // Escape on the first form leaves nothing behind.
    ui.ctrl("n");
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_office_title(), "Pembelian");
    assert!(!ui.ui.get_office_note().contains("belum disimpan"));
    ui.ctrl("n");
    fill(&mut ui, &["Sumber", "", "", "", "", ""]);
    fill(&mut ui, &["a"]);
    assert_eq!(ui.ui.get_dialog(), "form", "one product has an a and an ua");
    fill(&mut ui, &["0"]);
    ui.ctrl("s");
    assert!(!ui.ui.get_error().is_empty());
    // What was refused is still there and does not count.
    ui.command(Key::Escape);
    fill(&mut ui, &[AQUA, "3", "2000", "", ""]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    ui.command(Key::Escape);
    assert!(ui.ui.get_office_note().contains("belum disimpan"));
    ui.ctrl("n");
    assert_eq!(ui.ui.get_office_rows().row_count(), 1);
    ui.ctrl("b");
    assert_eq!(ui.ui.get_dialog(), "confirm");
    ui.advance(600);
    ui.enter();
    assert_eq!(ui.ui.get_office_title(), "Pembelian");
    assert_eq!(ui.ui.get_office_rows().row_count(), 0);
}

#[test]
fn a_shelf_is_counted_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    buy_aqua(&mut ui);
    for _ in 0..2 {
        ui.command(Key::Escape);
    }
    open_row(&mut ui, "Opname stok");
    ui.ctrl("n");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    fill(&mut ui, &[AQUA, "7"]);
    assert_eq!(office_cells(&ui, 0)[2..], ["10", "7", "-3", "-5.700"]);
    // More of it on another shelf.
    fill(&mut ui, &[AQUA, "2"]);
    ui.key(Key::RightArrow);
    ui.enter();
    assert_eq!(office_cells(&ui, 0)[3], "9");
    ui.ctrl("s");
    ui.enter();
    assert!(
        ui.ui.get_notice().contains("Opname selesai"),
        "{}",
        ui.ui.get_error()
    );
    ui.command(Key::Escape);
    open_row(&mut ui, "Penyesuaian stok");
    assert_eq!(ui.ui.get_office_total().row_data(5).unwrap(), "-1.900");
}

#[test]
fn a_report_leads_to_its_notes_and_is_saved() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.sell_one();
    ui.ctrl("r");
    ui.ctrl("o");
    open_row(&mut ui, "Penjualan per hari");
    ui.enter();
    assert!(ui.ui.get_office_title().starts_with("Nota "));
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "receipt");
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_screen(), "office");
    ui.ctrl("e");
    ui.enter();
    assert!(
        ui.ui.get_notice().contains(".xlsx"),
        "{}",
        ui.ui.get_error()
    );
    ui.command(Key::Escape);
    ui.ctrl("p");
    fill(&mut ui, &["01/01/2020", "31/01/2020"]);
    assert_eq!(
        ui.ui.get_office_rows().row_count(),
        0,
        "{}",
        ui.ui.get_error()
    );
    // A scan is not a wish to open a row.
    ui.command(Key::Escape);
    ui.typed(AQUA);
    ui.enter();
    assert_eq!(ui.ui.get_office_title(), "Toko");
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_screen(), "report");
}

#[test]
fn a_note_cancelled_from_a_report_leaves_it_up_to_date() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.sell_one();
    ui.ctrl("o");
    open_row(&mut ui, "Penjualan per nota");
    let before = ui.ui.get_office_rows().row_count();
    ui.enter();
    ui.ctrl("b");
    assert_eq!(ui.ui.get_dialog(), "approve");
    fill(&mut ui, &["salah", "123456"]);
    ui.pump();
    while ui.ui.get_dialog() != "" {
        ui.command(Key::Escape);
    }
    assert_eq!(ui.ui.get_screen(), "office");
    assert_eq!(ui.ui.get_office_rows().row_count(), before + 1);
    assert_eq!(ui.ui.get_office_total().row_data(4).unwrap(), "0");
}

#[test]
fn an_expense_is_noted_and_undone_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("o");
    open_row(&mut ui, "Biaya");
    ui.ctrl("n");
    ui.typed("25000");
    ui.enter();
    ui.key(Key::RightArrow);
    ui.enter();
    fill(&mut ui, &["", "Budi"]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(office_cells(&ui, 0)[1..4], ["Gaji", "Budi", "Luar laci"]);
    ui.ctrl("b");
    ui.advance(600);
    ui.enter();
    assert_eq!(ui.ui.get_office_total().row_data(5).unwrap(), "0");
}

#[test]
fn stockroom_staff_adjust_with_a_seniors_pin_and_see_no_cost() {
    let mut ui = Ui::selling(PrinterConfig::None);
    buy_aqua(&mut ui);
    for _ in 0..3 {
        ui.command(Key::Escape);
    }
    let stock = role(&mut ui, "Gudang");
    add_user(&mut ui, "Gudi", stock);
    log_in(&mut ui, "Gudi");
    assert_eq!(ui.ui.get_screen(), "products");
    ui.typed(AQUA);
    ui.enter();
    ui.ctrl("d");
    assert_eq!(ui.ui.get_office_title(), "Aqua");
    assert!(!ui.ui.get_office_note().contains("modal"));
    ui.ctrl("m");
    assert_eq!(ui.ui.get_dialog(), "", "no way to the cost");
    ui.ctrl("r");
    fill(&mut ui, &["2", "", "pecah"]);
    assert_eq!(ui.ui.get_dialog(), "ask");
    fill(&mut ui, &["123456"]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(ui.ui.get_office_period(), "stok 8 pcs");
    ui.command(Key::Escape);
    ui.ctrl("o");
    // Counting the stock, and labels for the shelves.
    assert_eq!(ui.ui.get_office_rows().row_count(), 2);
}

#[test]
fn a_product_gets_its_shelf_and_may_not_go_below_zero() {
    let mut ui = Ui::selling(PrinterConfig::None);
    buy_aqua(&mut ui);
    for _ in 0..3 {
        ui.command(Key::Escape);
    }
    open_product(&mut ui, "Aqua");
    ui.ctrl("d");
    ui.ctrl("k");
    fill(&mut ui, &["Minuman", "Aqua", "A1"]);
    ui.key(Key::LeftArrow);
    ui.enter();
    assert!(
        ui.ui.get_office_note().contains("larang jual"),
        "{}",
        ui.ui.get_office_note()
    );
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    ui.typed("11*");
    ui.enter();
    ui.scan(AQUA);
    ui.command(Key::F12);
    fill(&mut ui, &["999999"]);
    assert!(
        ui.ui.get_error().contains("tinggal 10"),
        "{}",
        ui.ui.get_error()
    );
}

#[test]
fn money_out_of_the_drawer_is_booked_as_an_expense() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("k");
    ui.typed("50000");
    ui.enter();
    ui.ctrl("k");
    ui.typed("7000");
    ui.enter();
    ui.key(Key::RightArrow);
    ui.enter();
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(ui.ui.get_cash_moves().row_data(0).unwrap().amount, "-7.000");
    ui.command(Key::Escape);
    ui.ctrl("o");
    open_row(&mut ui, "Biaya");
    assert_eq!(office_cells(&ui, 0)[3], "Laci");
}

#[test]
fn the_back_office_fits_a_small_laptop() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    buy_aqua(&mut ui);
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.enter();
    assert_eq!(ui.ui.get_office_title(), "Aqua");
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.ctrl("k");
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.command(Key::Escape);
    ui.command(Key::Escape);
    for _ in 0..2 {
        ui.command(Key::Escape);
    }
    for row in 0..ui.ui.get_office_rows().row_count() {
        let name = office_cells(&ui, row)[0].clone();
        open_row(&mut ui, &name);
        assert_ne!(ui.ui.get_office_title(), "Toko", "{name}");
        assert!(right_margin_is_clear(&ui), "{name}");
        assert!(bottom_margin_is_clear(&ui), "{name}");
        ui.command(Key::Escape);
    }
    ui.ctrl("o");
    open_row(&mut ui, "Pembelian");
    ui.ctrl("n");
    ui.ctrl("s"); // refused, so with an error below
    assert_ne!(ui.ui.get_error(), "");
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
}

/// Sold in a paper bag; from the list that comes with Tokari.
const COFFEE: &str = "8991002105423";

#[test]
fn a_barcode_the_catalog_knows_needs_only_a_price() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.scan(COFFEE);
    assert_eq!(ui.ui.get_dialog(), "quick");
    let name = ui.ui.get_quick_name();
    assert!(name.contains("Kapal Api"), "{name}");
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    // Nothing typed yet: asked whether it is free, then back to the price.
    ui.typed("0");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "zero");
    ui.command(Key::Escape);
    assert_eq!(
        (ui.ui.get_dialog().as_str(), ui.ui.get_quick_name()),
        ("quick", name.clone())
    );
    ui.command(Key::Escape);
    ui.scan(COFFEE);
    assert_eq!(ui.ui.get_quick_price(), "");
    ui.typed("15000");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(total(&ui), "15.000");
    // One it does not know starts empty, with the name first.
    ui.scan("901");
    assert_eq!(ui.ui.get_quick_name(), "");
    ui.typed("Gula");
    assert_eq!(ui.ui.get_quick_name(), "Gula");
}

#[test]
fn labels_are_made_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.add_product("Es batu", "2000", "");
    ui.ctrl("o");
    open_row(&mut ui, "Label dan barcode");
    fill(&mut ui, &[AQUA, AQUA]);
    assert_eq!(
        office_cells(&ui, 0),
        ["Aqua", "pcs", "4.000", AQUA, "", "2"]
    );
    ui.ctrl("t");
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    for _ in 0..4 {
        ui.key(Key::RightArrow);
    }
    fill(&mut ui, &["", "", ""]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(ui.ui.get_office_rows().row_count(), 3);
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.ctrl("k");
    ui.advance(600);
    ui.enter();
    assert!(
        ui.ui.get_notice().contains("1 barang"),
        "{}",
        ui.ui.get_error()
    );
    // Enter with nothing typed asks for the number of labels.
    ui.command(Key::UpArrow);
    ui.command(Key::UpArrow);
    ui.enter();
    assert_eq!(ui.ui.get_form_title(), "Label Aqua");
    ui.typed("12");
    ui.enter();
    assert_eq!(office_cells(&ui, 0)[5], "12", "{}", ui.ui.get_error());
    ui.ctrl("s");
    assert!(ui.ui.get_form_title().contains("14 label"));
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    fill(&mut ui, &["", "", ""]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert!(ui.ui.get_notice().contains(".pdf"));
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
}

#[test]
fn many_prices_are_changed_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.ctrl("o");
    open_row(&mut ui, "Ubah massal");
    ui.ctrl("n");
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.key(Key::LeftArrow);
    fill(&mut ui, &["", "", "", "10%", ""]);
    assert_eq!(ui.ui.get_dialog(), "", "{}", ui.ui.get_error());
    assert_eq!(office_cells(&ui, 0)[..4], ["Aqua", "pcs", "4.000", "4.400"]);
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.command(Key::DownArrow);
    ui.ctrl("d");
    ui.ctrl("s");
    ui.advance(600);
    ui.enter();
    assert_eq!(
        ui.ui.get_office_title(),
        "Ubah massal",
        "{}",
        ui.ui.get_error()
    );
    assert_eq!(office_cells(&ui, 0)[3], "1");
    ui.ctrl("b");
    ui.advance(600);
    ui.enter();
    assert_eq!(
        office_cells(&ui, 0)[4],
        "Dibatalkan",
        "{}",
        ui.ui.get_error()
    );
}

#[test]
fn the_catalog_page_searches_and_fits_a_small_laptop() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.ctrl("o");
    open_row(&mut ui, "Katalog barcode");
    let all = ui.ui.get_office_rows().row_count();
    ui.ctrl("i");
    assert!(ui.ui.get_notice().contains("sekali sehari"));
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.typed("indomie");
    ui.enter();
    assert!((1..all).contains(&ui.ui.get_office_rows().row_count()));
    let effects = {
        ui.key("");
        ui.app.handle(Intent::OfficeKey("n".into()))
    };
    assert!(matches!(effects[..], [Effect::PickCatalogFile]));
}

#[test]
fn columns_are_chosen_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join("Daftar barang dari program kasir yang lama.csv");
    std::fs::write(&path, "No;Item;Jual\n1;Teh;6000\n").unwrap();
    ui.ctrl("p");
    ui.app.handle(Intent::ImportFile(path));
    ui.pump();
    assert_eq!(ui.ui.get_dialog(), "form", "{}", ui.ui.get_error());
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.enter();
    ui.key(Key::RightArrow);
    for _ in 0..6 {
        ui.enter();
    }
    ui.enter();
    assert_ne!(ui.ui.get_error(), "");
    assert!(bottom_margin_is_clear(&ui), "with an error");
    // The keys are still on the last field after what was refused.
    let chosen = |ui: &Ui, field: usize| ui.ui.get_form_values().row_data(field).unwrap();
    ui.key(Key::RightArrow);
    assert_eq!(chosen(&ui, 7), "A: No");
    ui.key(Key::LeftArrow);
    let refusals = ui.ui.get_refusals();
    ui.click(792.0, 490.0);
    assert_eq!(ui.ui.get_refusals(), refusals + 1, "the button was hit");
    ui.key(Key::RightArrow);
    assert_eq!(chosen(&ui, 7), "A: No", "after a click on the button");
}

#[test]
fn the_window_waits_for_its_own_answer() {
    let ui = Ui::selling(PrinterConfig::None);
    ui.ui.set_busy(true);
    let mut other = worker::frame(&ui.app, &[]);
    other.done = false;
    worker::apply(&ui.ui, other);
    assert!(ui.ui.get_busy(), "a receipt that was printed meanwhile");
    worker::apply(&ui.ui, worker::frame(&ui.app, &[]));
    assert!(!ui.ui.get_busy());
}

#[test]
fn the_product_list_is_exported_from_the_keyboard() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.ctrl("p");
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.ctrl("e");
    assert!(
        ui.ui.get_notice().contains("daftar-barang-"),
        "{}",
        ui.ui.get_error()
    );
}
#[test]
fn a_catalog_that_can_be_taken_back_fits_a_small_laptop() {
    use tokari_catalog::{Entry, Store, full, unpack, update};
    let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
    let entries = |name: &str| {
        [Entry {
            gtin: COFFEE.into(),
            name: name.into(),
            category: "Kopi".into(),
            unit: "pcs".into(),
            updated: "2026-12-29".into(),
            source: "buatan sendiri".into(),
            ..Entry::default()
        }]
    };
    let first = full(&entries("Kopi"), "2026.12.1", "0.10.0", &key).unwrap();
    let earlier = unpack(&first, &key.verifying_key()).unwrap();
    let next = update(&earlier, &entries("Kopi Baru"), "2026.12.2", "0.10.0", &key).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path(), &first, key.verifying_key(), "0.10.0").unwrap();
    store.install(&next).unwrap();
    let mut core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    core.set_catalog(store);
    let mut ui = Ui::with(core, dir).ready(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.ctrl("o");
    open_row(&mut ui, "Katalog barcode");
    assert_eq!(office_cells(&ui, 0)[1], "Kopi Baru");
    ui.ctrl("i");
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.ctrl("b");
    ui.advance(600);
    ui.enter();
    assert_eq!(office_cells(&ui, 0)[1], "Kopi", "{}", ui.ui.get_error());
}

#[test]
fn a_new_shop_is_set_up_from_the_keyboard() {
    let mut ui = Ui::new();
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.settle();
    assert_eq!(ui.ui.get_setup_step(), 0);
    // The second trade counts the drawer and rounds to 100.
    ui.command(Key::DownArrow);
    ui.enter();
    assert_eq!(ui.ui.get_setup_step(), 1);
    fill(&mut ui, &["Toko Maju", "Jl. Mawar 1", ""]);
    assert_eq!(ui.ui.get_setup_step(), 2, "{}", ui.ui.get_error());
    assert!(ui.ui.get_require_shift());
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.enter();
    assert_eq!(ui.ui.get_setup_step(), 3);
    ui.command(Key::Escape);
    assert_eq!(ui.ui.get_setup_step(), 2);
    ui.enter();
    ui.enter();
    assert_eq!(ui.ui.get_setup_step(), 4, "{}", ui.ui.get_error());
    fill(&mut ui, &["Admin", "123456"]);
    ui.typed("123457");
    ui.key(Key::Return);
    assert!(ui.ui.get_error().contains("tidak sama"));
    ui.ui.set_pin_again("123456".into());
    ui.enter();
    assert_eq!(ui.ui.get_screen(), "recovery", "{}", ui.ui.get_error());
}

#[test]
fn help_opens_over_a_payment_and_leaves_it_alone() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.scan(INDOMIE);
    ui.command(Key::F12);
    ui.typed("50");
    ui.command(Key::F1);
    assert!(ui.ui.get_help_open());
    assert_eq!(ui.ui.get_help_topic(), 2);
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    let page = |ui: &Ui| ui.ui.window().take_snapshot().unwrap().as_bytes().to_vec();
    let top = page(&ui);
    ui.command(Key::PageDown);
    assert!(top != page(&ui), "the text does not move");
    // Neither a scan nor Enter reaches the payment underneath.
    ui.scan(AQUA);
    ui.command(Key::DownArrow);
    assert_eq!(ui.ui.get_help_topic(), 3);
    ui.command(Key::Escape);
    assert!(!ui.ui.get_help_open());
    assert_eq!(ui.ui.get_dialog(), "pay");
    ui.typed("00");
    ui.enter();
    assert_eq!(ui.ui.get_dialog(), "done", "{}", ui.ui.get_error());
}

#[test]
fn practice_starts_from_help_and_always_shows() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.window.set_size(PhysicalSize::new(960, 540));
    ui.command(Key::F1);
    ui.ctrl("l");
    assert!(!ui.ui.get_help_open());
    assert_ne!(ui.ui.get_practice(), "");
    ui.scan(INDOMIE);
    assert_eq!(ui.rows().len(), 1);
    assert!(right_margin_is_clear(&ui) && bottom_margin_is_clear(&ui));
    ui.command(Key::F12);
    assert!(bottom_margin_is_clear(&ui), "pay");
    ui.enter();
    ui.advance(600);
    ui.enter();
    // The button in the bar.
    ui.click(880.0, 22.0);
    assert_eq!(ui.ui.get_practice(), "", "{}", ui.ui.get_error());
    ui.scan(INDOMIE);
    assert_eq!(ui.rows().len(), 1, "the scanner works again");
}

#[test]
fn everything_grows_and_the_choice_stays_visible_without_colour() {
    let mut ui = Ui::selling(PrinterConfig::None);
    ui.ctrl("+");
    ui.ctrl("=");
    assert_eq!(ui.app.view().display.zoom, 125);
    ui.ctrl("-");
    assert_eq!(ui.app.view().display.zoom, 110);
    let mut display = ui.app.view().display;
    display.contrast = true;
    display.zoom = 125;
    ui.app.handle(Intent::SetDisplay(display));
    ui.scan(INDOMIE);
    let screen = Some((1366, 768));
    tokari_desktop::zoom::apply(&ui.ui, display, screen);
    ui.settle();
    assert_eq!(ui.ui.window().scale_factor(), 1.25);
    assert!(right_margin_is_clear(&ui));
    let shot = ui.ui.window().take_snapshot().unwrap();
    let has = |r, g, b| {
        shot.as_slice()
            .iter()
            .filter(|p| p.r.abs_diff(r) < 6 && p.g.abs_diff(g) < 6 && p.b.abs_diff(b) < 6)
            .count()
    };
    assert!(has(0xff, 0xe1, 0x4d) > 5000, "the chosen line");
    display.zoom = 100;
    tokari_desktop::zoom::apply(&ui.ui, display, screen);
    assert_eq!(ui.ui.window().scale_factor(), 1.0);
}
