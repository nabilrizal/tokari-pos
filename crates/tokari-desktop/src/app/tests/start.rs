//! A new shop: the questions, what was owed before, and practising.

use tokari_core::Trade;

use super::*;

/// The answers a new shop has given so far.
fn answers(name: &str, admin: &str, pin: &str) -> SetupInput {
    let mut input = setup_input(PrinterConfig::None);
    input.store.name = name.into();
    input.admin_name = admin.into();
    input.pin = pin.into();
    input
}

fn next(app: &mut App, trade: usize, input: SetupInput) {
    app.handle(Intent::SetupNext { trade, input });
}

fn cell(app: &App, row: usize, column: usize) -> String {
    office(app).rows[row][column].clone()
}

#[test]
fn a_new_shop_answers_one_page_at_a_time() {
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    let mut app = App::new(core, std::env::temp_dir()).unwrap();
    let step = |app: &App| app.view().setup.step;
    let minimarket = Trade::ALL
        .iter()
        .position(|t| *t == Trade::Minimarket)
        .unwrap();
    next(&mut app, minimarket, answers("", "", ""));
    assert_eq!(step(&app), 1, "{}", app.view().error);
    let filled = app.view().setup;
    assert_eq!(filled.loads, 1);
    assert_eq!(
        (filled.store.round_to, filled.store.require_shift),
        (100, true)
    );

    // Without a name it stays, and says why.
    next(&mut app, minimarket, answers("", "", ""));
    assert_eq!(step(&app), 1);
    assert_ne!(app.view().error, "");
    next(&mut app, minimarket, answers("Toko Maju", "", ""));
    assert_eq!((step(&app), app.view().error.as_str()), (2, ""));

    // Back to the first page and on: what was changed since stays.
    app.handle(Intent::Escape);
    app.handle(Intent::SetupBack);
    app.handle(Intent::SetupBack);
    assert_eq!(step(&app), 0);
    next(&mut app, minimarket, answers("Toko Maju", "", ""));
    assert_eq!(app.view().setup.loads, 1);
    // Another trade fills in again.
    app.handle(Intent::SetupBack);
    next(&mut app, 0, answers("Toko Maju", "", ""));
    assert_eq!(app.view().setup.loads, 2);

    for _ in 0..3 {
        next(&mut app, 0, answers("Toko Maju", "", ""));
    }
    assert_eq!(step(&app), 4, "{}", app.view().error);
    app.handle(Intent::Setup(answers("Toko Maju", "Admin", "12")));
    assert_eq!(app.view().screen, Screen::Setup);
    app.handle(Intent::Setup(answers("Toko Maju", "Admin", "123456")));
    assert!(matches!(app.view().screen, Screen::Recovery { .. }));
}

#[test]
fn a_printer_can_be_tried_before_the_shop_exists() {
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    let mut app = App::new(core, std::env::temp_dir()).unwrap();
    let lan = PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 1,
        paper: Paper::Mm58,
    };
    let effects = app.handle(Intent::TestPrint(lan));
    assert!(matches!(effects[..], [Effect::Print(_)]));
}

#[test]
fn a_practised_sale_never_reaches_the_shop() {
    let mut app = app();
    assert!(app.view().welcome && app.view().can_practise);
    assert_eq!(app.view().practice, "");
    let before = actions(&app);

    app.handle(Intent::StartPractice);
    assert!(app.view().practice.contains("Scan"), "{}", app.view().error);
    assert!(!app.view().can_practise);
    scan(&mut app, INDOMIE);
    assert!(app.view().practice.contains("F12"));
    app.handle(Intent::OpenPay);
    assert!(app.view().practice.contains("uang"));
    app.handle(Intent::Pay("5000".into()));
    assert!(matches!(app.view().dialog, Dialog::Done { .. }));
    assert_eq!(sales(&app), 1);

    app.handle(Intent::EndPractice);
    let view = app.view();
    assert_eq!((view.practice.as_str(), view.dialog), ("", Dialog::None));
    assert!(view.notice.contains("Tidak ada yang masuk"));
    assert_eq!(actions(&app), before);
    assert!(app.core.last_sale_id().unwrap().is_none());
    let progress = app.core.progress().unwrap();
    assert!(progress.practised && !progress.sold);
    // The shop still welcomes its first real sale.
    assert!(app.view().welcome);
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    assert!(!app.view().welcome);
}

#[test]
fn an_empty_shop_practises_with_samples() {
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(SystemClock));
    let mut app = App::new(core, std::env::temp_dir()).unwrap();
    app.handle(Intent::Setup(setup_input(PrinterConfig::None)));
    app.handle(Intent::RecoveryNoted);
    let user_id = app.view().users[0].0.clone();
    app.handle(Intent::Login {
        user_id,
        pin: "123456".into(),
    });
    app.handle(Intent::StartPractice);
    assert!(app.view().practice.contains("111"), "{}", app.view().error);
    scan(&mut app, "111");
    assert_eq!(app.view().rows.len(), 1);
    app.handle(Intent::EndPractice);
    assert_eq!(app.core.progress().unwrap().products, 0);
}

#[test]
fn a_note_in_progress_is_not_lost_to_practice() {
    let mut app = app();
    scan(&mut app, INDOMIE);
    app.handle(Intent::StartPractice);
    assert!(app.view().error.contains("nota"));
    assert_eq!(
        (app.view().practice.as_str(), app.view().rows.len()),
        ("", 1)
    );
}

#[test]
fn settings_wait_and_logging_out_ends_practice() {
    let mut app = app();
    app.handle(Intent::StartPractice);
    app.handle(Intent::OpenSettings);
    assert_eq!(app.view().screen, Screen::Sale);
    assert!(app.view().error.contains("latihan"));
    app.handle(Intent::Logout);
    assert_eq!(app.view().practice, "");
    assert_eq!(app.view().screen, Screen::Sale);
    app.handle(Intent::Logout);
    assert_eq!(app.view().screen, Screen::Login);
}

#[test]
fn closing_while_practising_backs_up_the_shop() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("tokari.db")).unwrap();
    let mut app = app_on(db, PrinterConfig::None);
    app.set_backup_dir(dir.path().join("backup"));
    app.handle(Intent::StartPractice);
    scan(&mut app, INDOMIE);
    pay(&mut app, "5000");
    app.backup_on_close();
    let copy = std::fs::read_dir(dir.path().join("backup"))
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .find(|p| p.extension().is_some_and(|e| e == "db"))
        .unwrap();
    let kept = Core::new(Db::open(&copy).unwrap(), Box::new(SystemClock));
    assert_eq!(kept.progress().unwrap().products, 1);
    assert!(kept.last_sale_id().unwrap().is_none());
}

#[test]
fn a_receipt_that_fails_during_practice_is_still_the_shop_s() {
    let lan = PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 1,
        paper: Paper::Mm58,
    };
    let mut app = app_on(Db::open_in_memory().unwrap(), lan);
    scan(&mut app, INDOMIE);
    let effects = pay(&mut app, "5000");
    let Some(Effect::Print(job)) = effects.into_iter().find(|e| matches!(e, Effect::Print(_)))
    else {
        panic!("nothing to print");
    };
    app.handle(Intent::Escape);
    app.handle(Intent::StartPractice);
    assert_ne!(app.view().practice, "", "{}", app.view().error);
    app.print_finished(&job, Err("kertas habis".into()));
    app.handle(Intent::EndPractice);
    assert_eq!(app.unprinted.len(), 1);
    assert_eq!(app.core.pending_print_jobs().unwrap(), 0);
}

#[test]
fn a_printer_that_stands_in_is_named_once() {
    let lan = PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 1,
        paper: Paper::Mm58,
    };
    let mut app = app_on(Db::open_in_memory().unwrap(), lan);
    let sell = |app: &mut App| {
        scan(app, INDOMIE);
        let effects = pay(app, "5000");
        let job = effects.into_iter().find_map(|e| match e {
            Effect::Print(job) => Some(job),
            _ => None,
        });
        app.print_finished(&job.unwrap(), Ok(Some("POS-58 (Copy 1)".into())));
        let said = app.view().notice;
        app.handle(Intent::Escape);
        said
    };
    assert!(sell(&mut app).contains("POS-58 (Copy 1)"));
    assert!(!sell(&mut app).contains("POS-58"));
}

#[test]
fn the_first_steps_lead_to_what_they_say() {
    let mut app = app();
    app.handle(Intent::OpenOffice);
    assert_eq!(cell(&app, 0, 0), "Langkah awal");
    app.handle(Intent::OfficeEnter(String::new()));
    let steps = office(&app).rows;
    assert_eq!(steps[0][1], "Sudah, 1 barang");
    assert_eq!(steps[2][1], "Belum");
    app.handle(Intent::Escape);
    app.handle(Intent::Escape);
    let open = |app: &mut App, step: usize| {
        app.handle(Intent::OpenOffice);
        open_page(app, "Langkah awal");
        app.handle(Intent::OfficeSelect(step));
        app.handle(Intent::OfficeEnter(String::new()));
        let view = app.view();
        assert_eq!(view.error, "", "step {step}");
        app.handle(Intent::Escape);
        app.handle(Intent::Escape);
        app.handle(Intent::Escape);
        view.screen
    };
    assert_eq!(open(&mut app, 0), Screen::Products);
    assert_eq!(open(&mut app, 1), Screen::Office);
    assert_eq!(open(&mut app, 3), Screen::Settings);
    assert_eq!(open(&mut app, 5), Screen::Users);
    assert_eq!(open(&mut app, 6), Screen::Sale);
    assert_eq!(open(&mut app, 2), Screen::Sale);
    assert_ne!(app.view().practice, "");
}

#[test]
fn what_was_owed_before_is_written_down_and_undone() {
    let mut app = app();
    app.handle(Intent::OpenOffice);
    open_page(&mut app, "Saldo awal");
    app.handle(Intent::OfficeKey("k".into()));
    app.handle(Intent::SubmitForm(vec![
        "Bu Siti".into(),
        "50.000".into(),
        "".into(),
    ]));
    assert_eq!(app.view().dialog, Dialog::None, "{}", app.view().error);
    app.handle(Intent::OfficeKey("t".into()));
    app.handle(Intent::SubmitForm(vec![
        "Sumber".into(),
        "75000".into(),
        "01/12/2026".into(),
    ]));
    assert_eq!(app.view().dialog, Dialog::None, "{}", app.view().error);
    let rows = office(&app).rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0][0].as_str(), rows[0][3].as_str()),
        ("Bu Siti", "50.000")
    );
    assert_eq!(
        (rows[1][0].as_str(), rows[1][2].as_str()),
        ("Sumber", "31 Des 2026")
    );

    app.handle(Intent::OfficeSelect(0));
    app.handle(Intent::OfficeKey("b".into()));
    assert!(matches!(app.view().dialog, Dialog::Confirm { .. }));
    app.handle(Intent::Accept);
    assert_eq!(office(&app).rows.len(), 1, "{}", app.view().error);
}

#[test]
fn a_shelf_begins_with_what_was_on_it() {
    let mut app = app();
    app.handle(Intent::OpenOffice);
    open_page(&mut app, "Saldo awal");
    app.handle(Intent::OfficeEnter(INDOMIE.into()));
    assert_eq!(app.view().dialog, Dialog::Form, "{}", app.view().error);
    app.handle(Intent::SubmitForm(vec!["24".into(), "2900".into()]));
    assert_eq!(app.view().dialog, Dialog::None, "{}", app.view().error);
    assert!(app.view().notice.contains("24"), "{}", app.view().notice);
    // Counted once: afterwards it is a matter of stock taking.
    app.handle(Intent::OfficeEnter(INDOMIE.into()));
    app.handle(Intent::SubmitForm(vec!["30".into(), "".into()]));
    assert_ne!(app.view().error, "");
}

#[test]
fn larger_letters_are_kept_and_leave_the_message_alone() {
    let mut app = app();
    app.handle(Intent::OpenSettings);
    app.handle(Intent::TestPrint(PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 1,
        paper: Paper::Mm58,
    }));
    let said = app.view().notice;
    assert_ne!(said, "");
    app.handle(Intent::Zoom(1));
    app.handle(Intent::Zoom(1));
    assert_eq!(app.view().display.zoom, 125);
    assert_eq!(app.view().notice, said);
    app.handle(Intent::Back);
    app.handle(Intent::Zoom(-9));
    assert_eq!(app.view().display.zoom, 100);

    // Set while practising, and still there afterwards.
    app.handle(Intent::StartPractice);
    let display = Display {
        zoom: 200,
        contrast: true,
    };
    app.handle(Intent::SetDisplay(display));
    assert_eq!(app.view().display, display);
    app.handle(Intent::EndPractice);
    assert_eq!(app.view().display, display);
}

#[test]
fn a_cashier_practises_but_does_not_set_things_up() {
    let mut app = app();
    app.handle(Intent::OpenSettings);
    app.handle(Intent::OpenUsers);
    app.handle(Intent::NewUser);
    app.handle(Intent::SaveUser {
        id: "".into(),
        name: "Budi".into(),
        role: 2,
        pin: "654321".into(),
    });
    app.handle(Intent::Back);
    app.handle(Intent::Back);
    app.handle(Intent::Logout);
    let users = app.view().users;
    let user_id = users.iter().find(|u| u.1 == "Budi").unwrap().0.clone();
    app.handle(Intent::Login {
        user_id,
        pin: "654321".into(),
    });
    assert_eq!(app.view().screen, Screen::Sale);
    assert!(!app.view().welcome && app.view().can_practise);
    app.handle(Intent::StartPractice);
    assert_ne!(app.view().practice, "");
}
