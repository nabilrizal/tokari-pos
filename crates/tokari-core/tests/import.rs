mod common;

use common::*;
use tokari_core::*;
use tokari_data::Db;
use tokari_data::products::Details;
use tokari_domain::{Money, Qty, UnitCost};
use tokari_sheet::{Cell, Row};

fn text(s: &str) -> Cell {
    if s.is_empty() {
        Cell::Empty
    } else {
        Cell::Text(s.into())
    }
}

fn rows(cells: &[(&str, &str, &str)]) -> Vec<Row> {
    cells
        .iter()
        .enumerate()
        .map(|(i, (name, price, barcode))| Row {
            number: i as u32 + 2,
            name: text(name),
            price: text(price),
            barcode: text(barcode),
            ..Default::default()
        })
        .collect()
}

fn shop() -> (Core, Session) {
    let (mut core, _, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    core.add_product(&s, "Indomie", Money(3500), "089686010947")
        .unwrap();
    (core, s)
}

fn counts(p: &ImportPlan) -> (usize, usize, usize, usize) {
    (p.added(), p.updated(), p.skipped(), p.failures.len())
}

fn price(core: &Core, name: &str) -> i64 {
    core.search(name).unwrap()[0].price.0
}

#[test]
fn new_rows_are_added_and_importing_again_adds_nothing() {
    let (mut core, s) = shop();
    let file = rows(&[("Teh", "6.000", "8992761002015"), ("Es batu", "2000", "")]);
    let plan = core.plan_import(&file, false).unwrap();
    assert_eq!(counts(&plan), (2, 0, 0, 0));
    assert!(
        core.search("Teh").unwrap().is_empty(),
        "a plan saves nothing"
    );
    core.run_import(&s, "a.xlsx", &file, false).unwrap();
    assert_eq!(price(&core, "Teh"), 6000);
    assert!(matches!(
        core.scan("8992761002015").unwrap(),
        Scan::Found(_)
    ));
    let again = core.run_import(&s, "a.xlsx", &file, false).unwrap();
    assert_eq!(counts(&again), (0, 0, 2, 0));
}

#[test]
fn an_existing_barcode_is_skipped_unless_updating() {
    let (mut core, s) = shop();
    // The same product as a 12-digit scan.
    let file = rows(&[("Indomie Goreng", "4000", "0089686010947")]);
    let plan = core.run_import(&s, "a.csv", &file, false).unwrap();
    assert_eq!(counts(&plan), (0, 0, 1, 0));
    assert_eq!(price(&core, "Indomie"), 3500);
    let plan = core.run_import(&s, "a.csv", &file, true).unwrap();
    assert_eq!(counts(&plan), (0, 1, 0, 0));
    assert_eq!(price(&core, "Indomie Goreng"), 4000);
    assert!(core.audit_entries().unwrap().iter().any(|(a, d)| {
        a == "product.updated" && d.as_deref().unwrap_or("").contains("3500 -> 4000")
    }));
    // Nothing left to change.
    let plan = core.plan_import(&file, true).unwrap();
    assert_eq!(counts(&plan), (0, 0, 1, 0));
}

#[test]
fn a_known_name_without_barcode_is_the_same_product_ignoring_case() {
    let (core, _) = shop();
    let file = rows(&[
        ("INDOMIE", "1000", ""),
        ("Teh", "1000", ""),
        ("teh", "2000", ""),
    ]);
    assert_eq!(
        counts(&core.plan_import(&file, false).unwrap()),
        (1, 0, 1, 1),
        "a name repeated in the file is reported, not dropped"
    );
    // Goods without a barcode can only be told by their name.
    assert_eq!(
        counts(&core.plan_import(&file, true).unwrap()),
        (1, 1, 0, 1)
    );
}

#[test]
fn bad_rows_fail_with_their_row_number_and_do_not_stop_the_rest() {
    let (mut core, s) = shop();
    let long = "a".repeat(101);
    let file = rows(&[
        ("Teh", "6000", "8992761002015"),
        ("Teh lagi", "6000", "8992761002015"),
        ("Gratis", "0", ""),
        ("", "1000", ""),
        (&long, "1000", ""),
        ("Sabun", "abc", ""),
        ("Kopi", "", ""),
        ("Gula", "1000", "8,99E+12"),
        ("Mahal", "2000000000", ""),
        ("Garam", "1500", ""),
    ]);
    let plan = core.run_import(&s, "a.csv", &file, false).unwrap();
    assert_eq!(counts(&plan), (2, 0, 0, 8));
    let failed: Vec<u32> = plan.failures.iter().map(|f| f.row).collect();
    assert_eq!(failed, [3, 4, 5, 6, 7, 8, 9, 10]);
    assert!(plan.failures[0].reason.contains("Barcode"));
    assert!(plan.failures[1].reason.contains("Harga 0"));
    assert!(plan.failures[6].reason.contains("teks"));
    assert_eq!(price(&core, "Garam"), 1500);
}

#[test]
fn prices_as_people_and_excel_write_them() {
    let (core, _) = shop();
    let plan_of = |cell: Cell| {
        let row = Row {
            number: 2,
            name: text("X"),
            price: cell,
            barcode: Cell::Empty,
            ..Default::default()
        };
        let plan = core.plan_import(&[row], false).unwrap();
        plan.items.first().map(|i| i.price.0)
    };
    for ok in [
        "3500", "3.500", "Rp 3.500", "Rp3.500", "rp. 3500", "3.500,00",
    ] {
        assert_eq!(plan_of(text(ok)), Some(3500), "{ok}");
    }
    assert_eq!(plan_of(Cell::Number(3500.0)), Some(3500));
    for bad in ["3500,5", "3,500", "3.5", "-3500"] {
        assert_eq!(plan_of(text(bad)), None, "{bad}");
    }
    for bad in [3500.5, -1.0, f64::NAN, 1e300] {
        assert_eq!(plan_of(Cell::Number(bad)), None, "{bad}");
    }
}

#[test]
fn numeric_barcodes_keep_their_digits() {
    let (core, _) = shop();
    let code = |n: f64| {
        let row = Row {
            number: 2,
            name: text("X"),
            price: text("1000"),
            barcode: Cell::Number(n),
            ..Default::default()
        };
        let plan = core.plan_import(&[row], false).unwrap();
        plan.items.first().and_then(|i| i.barcode.clone())
    };
    assert_eq!(code(8_992_761_002_015.0).as_deref(), Some("8992761002015"));
    // Excel dropped the zero of the UPC 089686386219.
    assert_eq!(code(89_686_386_219.0).as_deref(), Some("0089686386219"));
    assert_eq!(code(89_686_386_210.0).as_deref(), Some("89686386210"));
    assert_eq!(code(1.5), None);
}

#[test]
fn the_plan_is_remade_when_saving() {
    let (mut core, s) = shop();
    let file = rows(&[("Teh", "6000", "8992761002015")]);
    assert_eq!(core.plan_import(&file, false).unwrap().added(), 1);
    core.add_product(&s, "Teh Botol", Money(5000), "8992761002015")
        .unwrap();
    let plan = core.run_import(&s, "a.csv", &file, false).unwrap();
    assert_eq!(counts(&plan), (0, 0, 1, 0));
}

#[test]
fn a_failure_while_saving_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let mut core = Core::new(Db::open(&path).unwrap(), Box::new(TestClock::new()));
    core.setup(setup_input()).unwrap();
    let user = core.users().unwrap()[0].0.clone();
    let s = core.login(&user, "123456").unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER boom BEFORE INSERT ON product WHEN NEW.name = 'Kopi'
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    let file = rows(&[("Teh", "6000", ""), ("Kopi", "3000", "")]);
    assert!(core.run_import(&s, "a.csv", &file, false).is_err());
    assert!(core.search("Teh").unwrap().is_empty());
    assert!(!audit_actions(&core).contains(&"product.imported".to_string()));
}

#[test]
fn one_import_is_one_audit_entry() {
    let (mut core, s) = shop();
    let file = rows(&[("Teh", "6000", ""), ("Kopi", "3000", ""), ("X", "0", "")]);
    core.run_import(&s, "daftar.xlsx", &file, false).unwrap();
    let entries = core.audit_entries().unwrap();
    let imports: Vec<_> = entries
        .iter()
        .filter(|(a, _)| a == "product.imported")
        .collect();
    assert_eq!(imports.len(), 1);
    assert_eq!(
        imports[0].1.as_deref(),
        Some("daftar.xlsx added=2 updated=0 skipped=0 failed=1")
    );
}

#[test]
fn failures_can_be_saved() {
    let (core, _) = shop();
    let plan = core.plan_import(&rows(&[("X", "0", "")]), false).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = core.save_failures(&plan, dir.path()).unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.starts_with("\u{feff}baris;alasan\r\n2;"), "{text}");
}

#[test]
fn ten_thousand_rows_within_30_seconds() {
    let (mut core, s) = shop();
    let file: Vec<Row> = (0..10_000)
        .map(|i| Row {
            number: i + 2,
            name: text(&format!("Barang {i}")),
            price: Cell::Number(1000.0),
            barcode: text(&format!("KODE-{i}")),
            ..Default::default()
        })
        .collect();
    let start = std::time::Instant::now();
    let plan = core.run_import(&s, "a.xlsx", &file, false).unwrap();
    assert_eq!(plan.added(), 10_000);
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

fn cells(name: Cell, price: Cell, barcode: Cell) -> Row {
    Row {
        number: 2,
        name,
        price,
        barcode,
        ..Default::default()
    }
}

fn failure(core: &Core, row: Row) -> &'static str {
    let plan = core.plan_import(&[row], true).unwrap();
    plan.failures.first().map_or("accepted", |f| f.reason)
}

#[test]
fn a_price_that_lost_its_thousands_is_refused_or_pointed_out() {
    let (core, _) = shop();
    // English Excel stores a typed 25.000 as 25, and 250.000 as 250.
    let refused = failure(&core, cells(text("Beras"), Cell::Number(25.0), Cell::Empty));
    assert!(refused.contains("Rp 100"), "{refused}");
    let plan = core
        .plan_import(
            &[
                cells(text("Semen"), Cell::Number(250.0), Cell::Empty),
                cells(text("Teh"), Cell::Number(6000.0), Cell::Empty),
            ],
            false,
        )
        .unwrap();
    let low: Vec<&str> = plan.low_prices().map(|i| i.name.as_str()).collect();
    assert_eq!((plan.added(), low), (2, vec!["Semen"]));
}

#[test]
fn an_update_remembers_the_old_price() {
    let (core, _) = shop();
    let file = rows(&[("Indomie", "4000", "089686010947")]);
    let plan = core.plan_import(&file, true).unwrap();
    assert!(matches!(
        plan.items[0].action,
        ImportAction::Update {
            old_price: Money(3500),
            ..
        }
    ));
}

#[test]
fn a_row_with_more_cells_than_headings_is_refused() {
    let (core, _) = shop();
    let mut row = cells(text("Teh"), text("3000"), text("500"));
    row.extra = true;
    assert!(failure(&core, row).contains("kolom"));
}

#[test]
fn prices_from_formulas_are_rounded() {
    let (core, _) = shop();
    let plan = core
        .plan_import(
            &[cells(text("X"), Cell::Number(3500.0 * 1.1), Cell::Empty)],
            false,
        )
        .unwrap();
    assert_eq!(plan.items[0].price, Money(3850));
}

#[test]
fn placeholders_are_no_barcode_and_formula_errors_are_refused() {
    let (core, _) = shop();
    let file = rows(&[
        ("Teh", "1000", "-"),
        ("Kopi", "1000", "-"),
        ("Gula", "1000", "--"),
    ]);
    let plan = core.plan_import(&file, false).unwrap();
    assert_eq!(plan.added(), 3);
    assert!(plan.items.iter().all(|i| i.barcode.is_none()));
    for row in [
        cells(text("Teh"), text("1000"), text("#N/A")),
        cells(text("#REF!"), text("1000"), Cell::Empty),
        cells(text("Teh"), text("#VALUE!"), Cell::Empty),
    ] {
        let reason = failure(&core, row);
        assert!(reason.contains("rumus"), "{reason}");
    }
}

#[test]
fn a_barcode_already_rounded_by_excel_is_refused() {
    let (core, _) = shop();
    let row = |n| cells(text("Teh"), text("1000"), Cell::Number(n));
    assert!(failure(&core, row(8_992_760_000_000.0)).contains("teks"));
    assert_eq!(failure(&core, row(8_992_761_002_015.0)), "accepted");
}

#[test]
fn line_breaks_in_a_name_become_spaces() {
    let (core, _) = shop();
    let row = cells(text("Teh\n  Botol"), text("1000"), Cell::Empty);
    let plan = core.plan_import(&[row], false).unwrap();
    assert_eq!(plan.items[0].name, "Teh Botol");
}

/// A row that says everything there is to say.
fn full_row(barcode: &str, pack_barcode: &str) -> Row {
    Row {
        number: 2,
        name: text("Indomie"),
        price: text("3600"),
        barcode: text(barcode),
        stock: text("500"),
        cost: text("3000"),
        pack: text("dus"),
        pack_size: Cell::Number(40.0),
        pack_price: text("120.000"),
        pack_barcode: text(pack_barcode),
        category: text("  mi   instan "),
        brand: text("Indofood"),
        shelf: text("A1"),
        min_stock: text("80"),
        alias: text("mi goreng"),
        ..Default::default()
    }
}

#[test]
fn a_file_can_say_more_about_goods_that_are_there() {
    let (mut core, s) = shop();
    core.add_product(&s, "Kopi", Money(2000), "").unwrap();
    let other = core.search("Kopi").unwrap().remove(0);
    let labels = Details {
        category: "Mi Instan".into(),
        ..Details::default()
    };
    core.set_details(&s, &other.product_id, &labels).unwrap();
    let file = [full_row("089686010947", "8992761002015")];
    let plan = core.run_import(&s, "a.xlsx", &file, true).unwrap();
    assert_eq!(counts(&plan), (0, 1, 0, 0));
    let row = core.search("Indomie").unwrap().remove(0);
    let pack = row.pack.clone().unwrap();
    assert_eq!(
        (pack.name.as_str(), pack.size, pack.price),
        ("dus", 40, Money(120_000))
    );
    assert_eq!(pack.barcode.as_deref(), Some("8992761002015"));
    assert_eq!(row.details.category, "Mi Instan", "spelled as before");
    assert_eq!(
        (row.details.brand.as_str(), row.details.shelf.as_str()),
        ("Indofood", "A1")
    );
    assert_eq!(row.alias, "mi goreng");
    assert_eq!(row.min_stock, Qty::units(80));
    // What is on the shelf and what it cost is not up to a price list.
    assert_eq!((row.stock, row.average), (Qty(0), None));
    // The same file again changes nothing, and one that says less neither.
    let again = core.run_import(&s, "a.xlsx", &file, true).unwrap();
    assert_eq!(counts(&again), (0, 0, 1, 0));
    let less = rows(&[("Indomie", "3600", "089686010947")]);
    let plan = core.run_import(&s, "a.xlsx", &less, true).unwrap();
    assert_eq!(counts(&plan), (0, 0, 1, 0));
    assert_eq!(core.search("Indomie").unwrap()[0], row);
}

#[test]
fn new_goods_come_with_all_of_it() {
    let (mut core, s) = shop();
    let mut row = full_row("8992761002015", "");
    row.name = text("Teh");
    core.run_import(&s, "a.xlsx", &[row], false).unwrap();
    let row = core.search("Teh").unwrap().remove(0);
    assert_eq!(
        (row.stock, row.min_stock),
        (Qty::units(500), Qty::units(80))
    );
    assert_eq!(
        row.average,
        Some(UnitCost::per_base(Money(3000), 1).unwrap())
    );
    assert_eq!(row.pack.unwrap().size, 40);
    assert_eq!(row.details.category, "mi instan");
}

#[test]
fn a_larger_unit_has_to_make_sense() {
    let (core, _) = shop();
    let with = |change: &dyn Fn(&mut Row)| {
        let mut row = full_row("", "");
        row.name = text("Teh");
        change(&mut row);
        failure(&core, row)
    };
    assert!(with(&|r| r.pack = Cell::Empty).contains("Nama satuan besar"));
    assert!(with(&|r| r.pack = text("PCS")).contains("sama dengan satuan dasar"));
    assert!(with(&|r| r.pack_size = text("1")).contains("Isi satuan besar"));
    assert!(with(&|r| r.pack_price = Cell::Empty).contains("Harga satuan besar"));
    // That one belongs to the noodles.
    assert!(with(&|r| r.pack_barcode = text("089686010947")).contains("sudah dipakai"));
    let twice = with(&|r| {
        r.barcode = text("8992761002015");
        r.pack_barcode = text("8992761002015");
    });
    assert!(twice.contains("sama dengan barcode lain"));
    assert!(with(&|r| r.alias = text("8992761002015")).contains("Alias"));
    assert!(with(&|r| r.category = text(&"x".repeat(41))).contains("40 huruf"));
}

#[test]
fn the_barcode_of_a_box_is_not_a_piece() {
    let (mut core, s) = shop();
    let file = [full_row("089686010947", "8992761002015")];
    core.run_import(&s, "a.xlsx", &file, true).unwrap();
    let row = rows(&[("Indomie dus", "120000", "8992761002015")]).remove(0);
    assert!(failure(&core, row).contains("satuan besar"));
}

#[test]
fn only_what_could_have_lost_a_zero_gets_one_back() {
    let (core, _) = shop();
    let code = |typed| {
        let mut row = rows(&[("X", "1000", "89686386219")]).remove(0);
        row.typed = typed;
        let plan = core.plan_import(&[row], false).unwrap();
        plan.items[0].barcode.clone().unwrap()
    };
    assert_eq!(code(false), "0089686386219", "from a CSV");
    assert_eq!(code(true), "89686386219", "typed as text in Excel");
}

#[test]
fn an_export_can_be_changed_and_imported_again() {
    let (mut core, s) = shop();
    core.run_import(
        &s,
        "a.xlsx",
        &[full_row("089686010947", "8992761002015")],
        true,
    )
    .unwrap();
    let id = core.search("Indomie").unwrap()[0].product_id.clone();
    core.receive_stock(&s, &id, Qty::units(7), false, Some(Money(3000)))
        .unwrap();
    // An odd price, below what a file may bring in.
    core.add_product(&s, "Permen", Money(50), "").unwrap();
    let before = (
        core.search("Indomie").unwrap(),
        core.search("Permen").unwrap(),
    );
    let dir = tempfile::tempdir().unwrap();
    let path = core.export_products(&s, dir.path()).unwrap();
    assert!(
        path.to_string_lossy()
            .ends_with("daftar-barang-2026-12-27.xlsx")
    );
    let mut file = tokari_sheet::read_products(&path).unwrap();
    assert_eq!((file.len(), &file[0].stock), (2, &Cell::Number(7.0)));
    assert_eq!(file[0].cost, Cell::Number(3000.0));
    let plan = core.run_import(&s, "a.xlsx", &file, true).unwrap();
    assert_eq!(counts(&plan), (0, 0, 2, 0), "{:?}", plan.failures);
    assert_eq!(
        before,
        (
            core.search("Indomie").unwrap(),
            core.search("Permen").unwrap()
        )
    );
    file[0].price = Cell::Number(3700.0);
    let plan = core.run_import(&s, "a.xlsx", &file, true).unwrap();
    assert_eq!(counts(&plan), (0, 1, 1, 0));
    assert_eq!(price(&core, "Indomie"), 3700);
    // Someone without the right to costs gets the list without them.
    let access = Access {
        supervisor_price: true,
        ..Access::default()
    };
    core.save_access(&s, access).unwrap();
    core.save_user(&s, None, "Sari", Role::Supervisor, "123456")
        .unwrap();
    let users = core.users().unwrap();
    let sari = users.iter().find(|u| u.1 == "Sari").unwrap();
    let sari = core.login(&sari.0, "123456").unwrap();
    let path = core.export_products(&sari, dir.path()).unwrap();
    assert_eq!(
        tokari_sheet::read_products(&path).unwrap()[0].cost,
        Cell::Empty
    );
}

#[test]
fn a_name_that_two_products_share_is_not_guessed() {
    let (mut core, s) = shop();
    core.add_product(&s, "Indomie", Money(4000), "8992761002015")
        .unwrap();
    let row = rows(&[("Indomie", "5000", "")]).remove(0);
    let plan = core.plan_import(std::slice::from_ref(&row), false).unwrap();
    assert_eq!(counts(&plan), (0, 0, 1, 0));
    let plan = core.plan_import(&[row], true).unwrap();
    assert!(plan.failures[0].reason.contains("Isi barcodenya"));
}
