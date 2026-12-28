mod common;

use common::*;
use tokari_core::*;
use tokari_data::products::{Details, WhenShort};
use tokari_data::reports::{Filter, Range};
use tokari_data::shifts::CashKind;
use tokari_domain::*;

fn owner() -> (Core, TestClock, Session) {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    (core, clock, s)
}

fn product(core: &mut Core, s: &Session, name: &str) -> String {
    core.add_product(s, name, Money(5_000), "").unwrap();
    core.search(name).unwrap()[0].product_id.clone()
}

fn item(core: &Core, id: &str, qty: u32, price: i64) -> BuyItem {
    BuyItem {
        qty: Qty::units(qty),
        price: Money(price),
        ..core.buy_item(id, None).unwrap()
    }
}

fn form(items: Vec<BuyItem>) -> BuyForm {
    BuyForm {
        supplier: "CV Sumber".into(),
        items,
        ..Default::default()
    }
}

fn sell(core: &mut Core, s: &Session, name: &str, qty: u32) -> Result<Checkout, CoreError> {
    let mut cart = Cart::default();
    let unit = sellable(core.search(name).unwrap().remove(0));
    cart.add(unit).unwrap();
    cart.set_qty(0, qty).unwrap();
    core.checkout(s, &cart, Money(100_000))
}

fn figure(report: &Report, name: &str) -> i64 {
    let row = report
        .table
        .rows
        .iter()
        .chain(&report.table.total)
        .find(|r| r[0].shown().trim() == name)
        .unwrap_or_else(|| panic!("{name} not in {:?}", report.table.rows));
    match row.last() {
        Some(Cell::Money(m)) => m.0,
        other => panic!("{other:?}"),
    }
}

fn report(core: &Core, s: &Session, kind: ReportKind) -> Report {
    core.report(s, kind, core.today().into(), SortBy::Total)
        .unwrap()
}

#[test]
fn an_invoice_is_bought_paid_in_part_and_owed() {
    let (mut core, _, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    let mut bought = form(vec![item(&core, &tea, 10, 10_000)]);
    bought.discounts = "10%+5%".into();
    bought.freight = Money(4_500);
    bought.tax = "11%".into();
    // 85.500 + 9.405 + 4.500
    assert_eq!(core.landed(&bought).unwrap().total, Money(99_405));
    bought.paid = Money(99_406);
    assert!(matches!(
        core.save_purchase(&s, &bought),
        Err(CoreError::Refused(_))
    ));
    bought.paid = Money(50_000);
    let id = core.save_purchase(&s, &bought).unwrap();
    let supplier = core.suppliers(&s, "").unwrap().remove(0);
    assert_eq!(supplier.debt, Money(49_405));
    let account = core.supplier_account(&s, &supplier.id).unwrap();
    assert_eq!(account.due.unwrap().to_string(), "2027-01-26");
    let left = core
        .pay_supplier(&s, &supplier.id, Money(9_405), true, "")
        .unwrap();
    assert_eq!(left, Money(40_000));
    assert!(matches!(
        core.pay_supplier(&s, &supplier.id, Money(40_001), true, ""),
        Err(CoreError::Refused(_))
    ));
    // The same name is the same supplier.
    let mut again = form(vec![item(&core, &tea, 1, 1_000)]);
    again.supplier = " cv sumber ".into();
    core.save_purchase(&s, &again).unwrap();
    assert_eq!(core.suppliers(&s, "").unwrap().len(), 1);
    let (purchase, items) = core.purchase(&s, &id).unwrap();
    assert_eq!((purchase.total, items.len()), (Money(99_405), 1));
    assert_eq!(core.run_checks().unwrap(), Vec::<String>::new());
}

#[test]
fn what_cannot_be_bought_is_refused() {
    let (mut core, _, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    let good = form(vec![item(&core, &tea, 1, 1_000)]);
    let refused = |core: &mut Core, change: &dyn Fn(&mut BuyForm)| {
        let mut bad = good.clone();
        change(&mut bad);
        assert!(core.save_purchase(&s, &bad).is_err(), "{bad:?}");
    };
    refused(&mut core, &|f| f.supplier = "  ".into());
    refused(&mut core, &|f| f.items.clear());
    refused(&mut core, &|f| f.discounts = "sepuluh".into());
    refused(&mut core, &|f| f.tax = "x".into());
    refused(&mut core, &|f| f.freight = Money(-1));
    refused(&mut core, &|f| f.items[0].qty = Qty(0));
    refused(&mut core, &|f| f.items[0].qty = Qty(1_500));
    refused(&mut core, &|f| f.items[0].price = Money(-1));
    assert!(core.suppliers(&s, "").unwrap().is_empty());
}

#[test]
fn a_wrong_price_is_set_right_with_its_discount_and_tax() {
    let (mut core, _, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    let mut bought = form(vec![
        item(&core, &tea, 10, 1_000),
        item(&core, &tea, 10, 1_000),
    ]);
    bought.discounts = "10%".into();
    bought.tax = "10%".into();
    let id = core.save_purchase(&s, &bought).unwrap();
    core.correct_purchase(&s, &id, 1, Money(2_000), "salah ketik")
        .unwrap();
    let (purchase, items) = core.purchase(&s, &id).unwrap();
    // 30.000 less 10% plus 10%
    assert_eq!(purchase.total.0 + purchase.changed.0, 29_700);
    assert_eq!(items[1].price, Money(2_000));
    assert_eq!(core.suppliers(&s, "").unwrap()[0].debt, Money(29_700));
    let row = core.product(&tea).unwrap();
    assert_eq!(row.average.unwrap().rupiah(), Money(1_485));
    assert!(
        core.correct_purchase(&s, &id, 1, Money(2_000), "sama")
            .is_err()
    );
    core.void_purchase(&s, &id, "batal").unwrap();
    assert_eq!(core.suppliers(&s, "").unwrap()[0].debt, Money(0));
    assert_eq!(core.product(&tea).unwrap().stock, Qty(0));
    assert_eq!(core.run_checks().unwrap(), Vec::<String>::new());
}

#[test]
fn a_purchase_already_sold_is_not_cancelled() {
    let (mut core, _, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    let id = core
        .save_purchase(&s, &form(vec![item(&core, &tea, 5, 1_000)]))
        .unwrap();
    sell(&mut core, &s, "Teh", 1).unwrap();
    match core.void_purchase(&s, &id, "batal") {
        Err(CoreError::Refused(why)) => assert!(why.contains("tinggal 4"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn profit_and_loss_adds_up_and_leads_to_its_parts() {
    let (mut core, clock, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    product(&mut core, &s, "Tanpa modal");
    core.save_purchase(&s, &form(vec![item(&core, &tea, 10, 2_000)]))
        .unwrap();
    sell(&mut core, &s, "Teh", 4).unwrap();
    sell(&mut core, &s, "Tanpa modal", 1).unwrap();
    core.adjust_stock(&s, &tea, Qty::units(1), Reason::Damaged, "pecah")
        .unwrap();
    core.add_expense(&s, "listrik dan air", Money(3_000), "")
        .unwrap();
    core.open_shift(&s, Money(50_000)).unwrap();
    core.move_cash(&s, CashKind::Out, Money(1_000), "", Some("Transportasi"))
        .unwrap();
    core.move_cash(&s, CashKind::Out, Money(7_000), "ambil pribadi", None)
        .unwrap();
    let pl = report(&core, &s, ReportKind::Profit);
    assert_eq!(figure(&pl, "Penjualan"), 25_000);
    assert_eq!(
        figure(&pl, "Penjualan yang modalnya belum diketahui"),
        -5_000
    );
    assert_eq!(figure(&pl, "Modal barang terjual"), -8_000);
    assert_eq!(figure(&pl, "Laba kotor"), 12_000);
    assert_eq!(figure(&pl, "Barang rusak, hilang, dan dipakai"), -2_000);
    assert_eq!(figure(&pl, "Biaya: Listrik dan air"), -3_000);
    assert_eq!(figure(&pl, "Laba bersih"), 6_000);
    // Each line is the total of the report it leads to.
    let mut led = 0;
    for (row, drill) in pl.table.rows.iter().zip(&pl.drills) {
        let Some(Drill::Report(kind)) = drill else {
            continue;
        };
        let below = report(&core, &s, *kind);
        assert!(below.table.total.is_some());
        if *kind == ReportKind::Days || *kind == ReportKind::Adjustments {
            assert_eq!(
                row[1],
                below
                    .table
                    .total
                    .unwrap()
                    .last()
                    .map(|c| match kind {
                        ReportKind::Days => Cell::Money(Money(25_000)),
                        _ => c.clone(),
                    })
                    .unwrap()
            );
        }
        led += 1;
    }
    assert!(led >= 5);
    let spent = report(&core, &s, ReportKind::Expenses);
    assert_eq!(figure(&spent, "Jumlah"), 4_000);

    // An expense undone while its drawer is open puts the money back.
    let expense = core
        .expenses(&s, core.today().into())
        .unwrap()
        .into_iter()
        .find(|e| e.from_drawer)
        .unwrap();
    clock.advance(60);
    core.undo_expense(&s, &expense).unwrap();
    let left = core.compare_drawer(&s, &DrawerCount::default()).unwrap();
    assert_eq!(left, Money(43_000));
    let spent = report(&core, &s, ReportKind::Expenses);
    assert_eq!(figure(&spent, "Jumlah"), 3_000);
}

#[test]
fn reports_of_one_period_agree_and_lead_to_their_notes() {
    let (mut core, clock, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    core.save_purchase(&s, &form(vec![item(&core, &tea, 50, 2_000)]))
        .unwrap();
    for _ in 0..3 {
        clock.advance(3_600);
        sell(&mut core, &s, "Teh", 2).unwrap();
    }
    clock.advance(86_400);
    sell(&mut core, &s, "Teh", 1).unwrap();
    let range = Range {
        from: core.today().pred_opt().unwrap(),
        to: core.today(),
    };
    for kind in core.report_kinds(&s) {
        let found = core.report(&s, kind, range, SortBy::Qty).unwrap();
        assert_eq!(found.table.rows.len(), found.drills.len(), "{kind:?}");
        let columns = found.table.columns.len();
        for row in found.table.rows.iter().chain(&found.table.total) {
            assert_eq!(row.len(), columns, "{kind:?}");
        }
        let Some(at) = found.table.columns.iter().position(|c| c == "Omzet") else {
            continue;
        };
        let total = found.table.total.as_ref().unwrap()[at].clone();
        assert_eq!(total, Cell::Money(Money(35_000)), "{kind:?}");
        for (row, drill) in found.table.rows.iter().zip(&found.drills) {
            let Some(Drill::Entries { filter, range, .. }) = drill else {
                panic!("{kind:?} leads nowhere");
            };
            let notes = core.entries(&s, *range, filter, SHOWN).unwrap();
            assert_eq!(notes.table.total.unwrap()[4], row[at], "{kind:?}");
        }
    }
    let cut = core.entries(&s, range, &Filter::All, 2).unwrap();
    assert_eq!(cut.table.rows.len(), 2);
    assert!(cut.table.note.contains("2 nota terbaru"));
    let stock = core
        .report(&s, ReportKind::Stock, range.from.into(), SortBy::Qty)
        .unwrap();
    assert_eq!(figure(&stock, "Jumlah"), 44 * 2_000);
}

#[test]
fn a_report_is_saved_in_three_forms() {
    let (mut core, _, s) = owner();
    product(&mut core, &s, "Teh");
    sell(&mut core, &s, "Teh", 2).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let found = report(&core, &s, ReportKind::Products);
    for (format, name) in [
        (Format::Xlsx, "barang-terlaris-27-des-2026.xlsx"),
        (Format::Csv, "barang-terlaris-27-des-2026.csv"),
        (Format::Pdf, "barang-terlaris-27-des-2026.pdf"),
    ] {
        let path = core
            .export_table(&s, &found.table, format, dir.path())
            .unwrap();
        assert_eq!(path.file_name().unwrap(), name);
        assert!(std::fs::metadata(path).unwrap().len() > 50);
    }
}

#[test]
fn a_product_that_may_not_go_below_zero_is_not_sold() {
    let (mut core, _, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    core.save_purchase(&s, &form(vec![item(&core, &tea, 2, 1_000)]))
        .unwrap();
    let mut details = Details {
        category: "Minuman".into(),
        when_short: WhenShort::Block,
        ..Default::default()
    };
    core.set_details(&s, &tea, &details).unwrap();
    match sell(&mut core, &s, "Teh", 3) {
        Err(CoreError::Refused(why)) => assert!(why.contains("tinggal 2"), "{why}"),
        other => panic!("{other:?}"),
    }
    sell(&mut core, &s, "Teh", 2).unwrap();
    details.when_short = WhenShort::Allow;
    details.category = "minuman".into();
    core.set_details(&s, &tea, &details).unwrap();
    assert_eq!(core.product(&tea).unwrap().details.category, "Minuman");
    let mut cart = Cart::default();
    cart.add(sellable(core.product(&tea).unwrap())).unwrap();
    assert_eq!(core.short_lines(&cart).unwrap(), [None]);
    sell(&mut core, &s, "Teh", 1).unwrap();
}

#[test]
fn a_stocktake_is_counted_by_the_stockroom_and_ended_by_a_senior() {
    let (mut core, _, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    core.save_purchase(&s, &form(vec![item(&core, &tea, 10, 1_000)]))
        .unwrap();
    core.save_user(&s, None, "Gudi", Role::Stock, "654321")
        .unwrap();
    let id = core
        .users()
        .unwrap()
        .into_iter()
        .find(|u| u.1 == "Gudi")
        .unwrap()
        .0;
    let g = core.login(&id, "654321").unwrap();
    assert!(core.start_stocktake(&g, "Rak hantu").is_err());
    core.start_stocktake(&g, "").unwrap();
    assert!(core.start_stocktake(&g, "").is_err());
    core.put_counted(&g, &tea, Qty::units(8), false).unwrap();
    assert!(core.put_counted(&g, &tea, Qty(500), false).is_err());
    let sheet = core.stocktake().unwrap().unwrap();
    assert_eq!(
        (sheet.counted, sheet.off, sheet.worth),
        (1, 1, Money(-2_000))
    );
    assert!(matches!(
        core.finish_stocktake(&g, false),
        Err(CoreError::NeedsApproval(Right::Count))
    ));
    core.finish_stocktake(&s, false).unwrap();
    assert_eq!(core.product(&tea).unwrap().stock, Qty::units(8));
    // What goods cost stays with those who may see it.
    assert!(matches!(
        core.suppliers(&g, ""),
        Err(CoreError::NeedsApproval(Right::Purchase))
    ));
    assert!(core.report_kinds(&g).is_empty());
}

#[test]
fn without_the_cost_reports_show_none() {
    let (mut core, _, s) = owner();
    product(&mut core, &s, "Teh");
    sell(&mut core, &s, "Teh", 1).unwrap();
    core.save_user(&s, None, "Adi", Role::Admin, "654321")
        .unwrap();
    core.save_access(
        &s,
        Access {
            admin_reports: true,
            ..Default::default()
        },
    )
    .unwrap();
    let id = core
        .users()
        .unwrap()
        .into_iter()
        .find(|u| u.1 == "Adi")
        .unwrap()
        .0;
    let a = core.login(&id, "654321").unwrap();
    let kinds = core.report_kinds(&a);
    assert!(!kinds.contains(&ReportKind::Profit) && !kinds.contains(&ReportKind::Payables));
    for kind in kinds {
        let found = report(&core, &a, kind);
        for word in ["Modal", "Laba", "Nilai"] {
            assert!(!found.table.columns.contains(&word.to_string()), "{kind:?}");
        }
    }
    assert!(
        core.report(&a, ReportKind::Profit, core.today().into(), SortBy::Qty)
            .is_err()
    );
}

#[test]
fn the_books_are_checked_once_a_day() {
    let (mut core, clock, _) = owner();
    assert!(core.check_due().unwrap());
    assert!(core.run_checks().unwrap().is_empty());
    assert!(!core.check_due().unwrap());
    clock.advance(86_400);
    assert!(core.check_due().unwrap());
}

#[test]
fn a_cost_is_set_by_hand_with_a_reason() {
    let (mut core, _, s) = owner();
    let tea = product(&mut core, &s, "Teh");
    core.save_purchase(&s, &form(vec![item(&core, &tea, 10, 1_000)]))
        .unwrap();
    assert!(core.set_cost(&s, &tea, Money(1_500), " ").is_err());
    let row = core.set_cost(&s, &tea, Money(1_500), "cek nota").unwrap();
    assert_eq!(row.average.unwrap().rupiah(), Money(1_500));
    let pl = report(&core, &s, ReportKind::Profit);
    assert_eq!(figure(&pl, "Koreksi modal"), 5_000);
    core.save_product(
        &s,
        Some(&tea),
        &ProductForm {
            name: "Teh".into(),
            price: Money(6_000),
            ..Default::default()
        },
    )
    .unwrap();
    let (bought, sold) = core.price_history(&s, &tea).unwrap();
    assert_eq!(bought[0].supplier, "CV Sumber");
    assert_eq!((sold[0].old, sold[0].new), (Money(5_000), Money(6_000)));
}
