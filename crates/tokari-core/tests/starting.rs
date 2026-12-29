//! Beginning with Tokari: the first questions, what was there before, and
//! practising.

mod common;

use chrono::NaiveDate;
use common::*;
use tokari_core::*;
use tokari_data::Db;
use tokari_data::customers::CustomerInput;
use tokari_data::openings::Party;
use tokari_domain::*;
use tokari_print::Paper;

fn shop() -> (Core, TestClock, Session) {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    (core, clock, s)
}

fn only_product(core: &Core) -> String {
    let mut all = core.search("").unwrap();
    assert_eq!(all.len(), 1);
    all.remove(0).product_id
}

fn day(m: u32, d: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(2026, m, d)
}

fn refused<T>(result: Result<T, CoreError>, part: &str) {
    match result {
        Err(CoreError::InvalidInput(text)) => assert!(text.contains(part), "{text}"),
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("should be refused: {part}"),
    }
}

#[test]
fn each_question_is_checked_on_its_own_screen() {
    let good = setup_input();
    for step in SetupStep::ALL {
        good.check(step).unwrap();
    }
    let empty = SetupInput {
        printer: PrinterConfig::Windows {
            name: " ".into(),
            paper: Paper::Mm58,
        },
        ..SetupInput::default()
    };
    empty.check(SetupStep::Trade).unwrap();
    refused(empty.check(SetupStep::Store), "nama toko");
    empty.check(SetupStep::Money).unwrap();
    refused(empty.check(SetupStep::Printer), "printer");
    refused(empty.check(SetupStep::Owner), "nama pengguna");
}

#[test]
fn what_a_trade_fills_in_is_always_valid() {
    for trade in Trade::ALL {
        let input = SetupInput {
            store: trade.applied(setup_input().store),
            ..setup_input()
        };
        input.check(SetupStep::Money).unwrap();
        assert_eq!(input.store.name, "Toko Maju");
    }
}

#[test]
fn debts_from_before_count_as_debts_and_not_as_sales() {
    let (mut core, _, s) = shop();
    let siti = CustomerInput {
        name: "Bu Siti".into(),
        phone: "0812".into(),
        limit: Some(Money(10_000)),
    };
    let siti = core.save_customer(&s, None, &siti).unwrap();
    // Above the limit, which is about new debts.
    let amount = Money(75_000);
    core.add_opening(&s, Party::Customer, " bu siti", amount, day(10, 1))
        .unwrap();
    core.add_opening(&s, Party::Customer, "Pak Budi", Money(5_000), None)
        .unwrap();
    core.add_opening(&s, Party::Supplier, "CV Sumber", Money(90_000), None)
        .unwrap();

    let account = core.account(&siti.id).unwrap();
    assert_eq!(account.customer.debt, amount);
    // Late since 31 October, and 87 days old.
    assert_eq!(account.aging.overdue, amount);
    assert_eq!(account.aging.buckets[2], amount);
    assert_eq!(core.customers("").unwrap().len(), 2);

    let all = core.openings(&s).unwrap();
    let names: Vec<_> = all.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["Bu Siti", "Pak Budi", "CV Sumber"]);
    let last = &all[2];
    core.undo_opening(&s, last.party, &last.id).unwrap();
    refused(core.undo_opening(&s, last.party, &last.id), "dibatalkan");
    assert_eq!(core.openings(&s).unwrap().len(), 2);
    assert!(core.run_checks().unwrap().is_empty());
}

#[test]
fn an_opening_that_makes_no_sense_is_refused() {
    let (mut core, _, s) = shop();
    let mut add = |name: &str, amount, since| {
        core.add_opening(&s, Party::Customer, name, Money(amount), since)
    };
    refused(add("Bu Siti", 0, None), "lebih dari 0");
    refused(add("Bu Siti", 5_000, day(12, 31)), "belum lewat");
    refused(add("  ", 5_000, None), "nama pelanggan");
    assert!(core.openings(&s).unwrap().is_empty());
}

#[test]
fn stock_from_before_is_only_for_goods_that_never_moved() {
    let (mut core, _, s) = shop();
    core.add_product(&s, "Teh", Money(5_000), "").unwrap();
    let id = only_product(&core);
    let row = core
        .open_stock(&s, &id, Qty::units(12), Some(Money(4_000)))
        .unwrap();
    assert_eq!(row.stock, Qty::units(12));
    refused(
        core.open_stock(&s, &id, Qty::units(1), None),
        "sudah tercatat",
    );
}

#[test]
fn practice_never_reaches_the_shop() {
    let (mut core, _, s) = shop();
    let mut practice = core.practice().unwrap();
    assert!(practice.is_practice() && !core.is_practice());

    let Scan::Found(teh) = practice.scan("111").unwrap() else {
        panic!("a shop without goods gets some to practise with");
    };
    let mut cart = Cart::default();
    cart.add(teh).unwrap();
    let sold = practice.checkout(&s, &cart, Money(10_000)).unwrap();
    let lines = practice.receipt_lines(&sold.sale.id, false).unwrap();
    assert!(lines[0].text.contains("LATIHAN"), "{lines:?}");
    assert!(lines.iter().any(|l| l.text.contains("LAT")));
    assert!(practice.progress().unwrap().sold);

    let after = core.progress().unwrap();
    assert!(!after.sold && after.products == 0 && !after.practised);
    core.note_practice().unwrap();
    assert!(core.progress().unwrap().practised);
}

#[test]
fn practising_again_gives_no_more_guesses_at_a_pin() {
    let (mut core, _, s) = shop();
    for _ in 0..4 {
        let mut copy = core.practice().unwrap();
        assert!(matches!(
            copy.login(&s.user_id, "999999"),
            Err(CoreError::WrongPin)
        ));
        core.share_locks(&copy).unwrap();
    }
    let mut copy = core.practice().unwrap();
    let last = copy.login(&s.user_id, "999999");
    assert!(matches!(last, Err(CoreError::Locked { .. })));
    core.share_locks(&copy).unwrap();
    let locked = core.login(&s.user_id, "123456");
    assert!(matches!(locked, Err(CoreError::Locked { .. })));
}

#[test]
fn practice_cannot_change_the_shop_or_its_files() {
    let (mut core, _, s) = shop();
    core.add_product(&s, "Teh", Money(5_000), "").unwrap();
    let mut practice = core.practice().unwrap();
    // Its own goods, and no samples.
    assert_eq!(practice.progress().unwrap().products, 1);
    assert_eq!(only_product(&practice), only_product(&core));

    let dir = tempfile::tempdir().unwrap();
    let store = practice.store().unwrap();
    assert!(!practice.may(&s, Right::Manage) && core.may(&s, Right::Manage));
    refused(
        practice.save_settings(&s, store, PrinterConfig::None),
        "latihan",
    );
    refused(practice.backup_now(dir.path()), "latihan");
    refused(practice.export_everything(&s, dir.path()), "latihan");
    refused(practice.before_update(&s, "9.9.9", dir.path()), "latihan");
    refused(
        practice.restore(Some(&s), &dir.path().join("x.db"), dir.path()),
        "latihan",
    );
    assert!(!practice.backup_due().unwrap() && !practice.check_due().unwrap());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_display_can_be_changed_before_anyone_is_known() {
    let mut core = Core::new(Db::open_in_memory().unwrap(), Box::new(TestClock::new()));
    assert_eq!(core.display(), Display::default());
    let large = Display {
        zoom: 150,
        contrast: true,
    };
    core.set_display(large).unwrap();
    assert_eq!(core.display(), large);
    core.setup(setup_input()).unwrap();
    assert_eq!(core.practice().unwrap().display(), large);
}
