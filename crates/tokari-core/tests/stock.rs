mod common;

use common::*;
use tokari_core::*;
use tokari_domain::{Cart, Money, Qty, UnitCost};

fn form(name: &str, barcode: &str, pack: Option<PackForm>) -> ProductForm {
    ProductForm {
        name: name.into(),
        price: Money(3500),
        barcode: barcode.into(),
        pack,
        min_stock: 0,
        alias: String::new(),
        quick: false,
    }
}

fn dus(barcode: &str) -> PackForm {
    PackForm {
        name: "dus".into(),
        size: 40,
        price: Money(130_000),
        barcode: barcode.into(),
    }
}

fn shop() -> (Core, Session, String) {
    let (mut core, _, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    let row = core
        .save_product(&s, None, &form("Indomie", "111", Some(dus("222"))))
        .unwrap();
    (core, s, row.product_id)
}

fn scanned(core: &Core, code: &str) -> tokari_domain::SellableUnit {
    match core.scan(code).unwrap() {
        Scan::Found(unit) => unit,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_box_is_scanned_as_a_box() {
    let (core, ..) = shop();
    let unit = scanned(&core, "222");
    assert_eq!(
        (unit.unit_name.as_str(), unit.factor_milli, unit.price),
        ("dus", 40_000, Money(130_000))
    );
    assert_eq!(scanned(&core, "111").unit_name, "pcs");
}

#[test]
fn a_product_is_saved_whole_or_not_at_all() {
    let (mut core, s, id) = shop();
    let clash = form("Teh", "", Some(dus("111")));
    assert!(core.save_product(&s, None, &clash).is_err());
    assert!(core.search("Teh").unwrap().is_empty());
    let mut changed = form("Indomie Goreng", "111", None);
    changed.min_stock = 12;
    let row = core.save_product(&s, Some(&id), &changed).unwrap();
    assert_eq!((row.pack, row.min_stock), (None, Qty::units(12)));
}

#[test]
fn a_pack_needs_a_name_and_a_sensible_size() {
    let (mut core, s, _) = shop();
    for (name, size) in [
        ("", 40),
        ("pcs", 40),
        ("abcdefghijklm", 40),
        ("dus", 1),
        ("dus", 10_001),
    ] {
        let pack = PackForm {
            name: name.into(),
            size,
            price: Money(1000),
            barcode: "".into(),
        };
        assert!(
            matches!(
                core.save_product(&s, None, &form("Teh", "", Some(pack))),
                Err(CoreError::InvalidInput(_))
            ),
            "{name} {size}"
        );
    }
}

#[test]
fn receiving_boxes_sets_stock_and_cost_per_piece() {
    let (mut core, s, id) = shop();
    let row = core
        .receive_stock(&s, &id, Qty::units(3), true, Some(Money(110_000)))
        .unwrap();
    assert_eq!(
        (row.stock, row.average),
        (Qty::units(120), Some(UnitCost(27_500_000)))
    );
    let row = core
        .receive_stock(&s, &id, Qty::units(5), false, None)
        .unwrap();
    assert_eq!(
        (row.stock, row.average),
        (Qty::units(125), Some(UnitCost(27_500_000)))
    );
    assert!(audit_actions(&core).contains(&"stock.received".to_string()));
    for count in [0, 100_000] {
        assert!(
            core.receive_stock(&s, &id, Qty::units(count), false, None)
                .is_err()
        );
    }
}

#[test]
fn counting_adds_boxes_and_pieces() {
    let (mut core, s, id) = shop();
    let row = core.count_stock(&s, &id, 2, Qty::units(39)).unwrap();
    assert_eq!(row.stock, Qty::units(119));
    let card = core.stock_card(&id).unwrap();
    assert_eq!((card.len(), card[0].balance), (1, Qty::units(119)));
    assert!(audit_actions(&core).contains(&"stock.counted".to_string()));
}

#[test]
fn lines_that_exceed_the_stock_are_known_before_paying() {
    let (mut core, s, id) = shop();
    let mut cart = Cart::default();
    cart.add(scanned(&core, "222")).unwrap();
    assert_eq!(core.short_lines(&cart).unwrap(), [None], "not counted yet");
    core.count_stock(&s, &id, 1, Qty::units(1)).unwrap();
    cart.add(scanned(&core, "111")).unwrap();
    assert_eq!(core.short_lines(&cart).unwrap(), [None, None]);
    // Forty-one on the shelf, forty-two asked for across both units.
    cart.add(scanned(&core, "111")).unwrap();
    let left = Some(Qty::units(41));
    assert_eq!(core.short_lines(&cart).unwrap(), [left, left]);
    core.checkout(&s, &cart, Money(200_000)).unwrap();
    assert_eq!(core.low_stock().unwrap()[0].stock, Qty(-1000));
}

#[test]
fn import_brings_opening_stock_and_cost() {
    use tokari_sheet::{Cell, Row};
    let (mut core, s, _) = shop();
    let row = |number, name: &str, barcode: &str, stock: Cell, cost: Cell| Row {
        number,
        name: Cell::Text(name.into()),
        price: Cell::Number(6000.0),
        barcode: if barcode.is_empty() {
            Cell::Empty
        } else {
            Cell::Text(barcode.into())
        },
        stock,
        cost,
        ..Row::default()
    };
    let text = |t: &str| Cell::Text(t.into());
    let rows = [
        row(2, "Teh", "", Cell::Number(12.0), Cell::Number(4500.0)),
        row(3, "Kopi", "", Cell::Empty, text("Rp 1.250")),
        row(4, "Gula", "", text("0"), Cell::Empty),
        row(5, "Rugi", "", Cell::Empty, Cell::Number(7000.0)),
        row(6, "Salah", "", text("banyak"), Cell::Empty),
        row(7, "Salah", "", Cell::Number(-1.0), Cell::Empty),
        row(8, "Salah", "", Cell::Empty, text("abc")),
        row(9, "Dus", "222", Cell::Empty, Cell::Empty),
    ];
    let plan = core.run_import(&s, "a.xlsx", &rows, true).unwrap();
    let failed: Vec<u32> = plan.failures.iter().map(|f| f.row).collect();
    assert_eq!((plan.added(), failed), (4, vec![6, 7, 8, 9]));
    let doubtful: Vec<&str> = plan.doubtful_costs().map(|i| i.name.as_str()).collect();
    assert_eq!(doubtful, ["Rugi"]);
    let find = |name: &str| core.search(name).unwrap()[0].clone();
    let tea = find("Teh");
    assert_eq!(
        (tea.tracked, tea.stock, tea.average),
        (true, Qty::units(12), Some(UnitCost(45_000_000)))
    );
    let coffee = find("Kopi");
    assert_eq!(
        (coffee.tracked, coffee.average),
        (false, Some(UnitCost(12_500_000)))
    );
    assert!(find("Gula").tracked);
}

#[test]
fn a_product_without_barcode_is_not_doubled_when_the_file_has_one() {
    use tokari_sheet::{Cell, Row};
    let (mut core, s, _) = shop();
    core.save_product(&s, None, &form("Teh", "", None)).unwrap();
    let row = |number, code: &str| Row {
        number,
        name: Cell::Text("TEH".into()),
        price: Cell::Number(3500.0),
        barcode: Cell::Text(code.into()),
        ..Default::default()
    };
    let plan = core.plan_import(&[row(2, "777")], false).unwrap();
    assert_eq!((plan.added(), plan.skipped()), (0, 1));
    let plan = core
        .run_import(&s, "a.csv", &[row(2, "777"), row(3, "888")], true)
        .unwrap();
    assert_eq!(
        (plan.updated(), plan.added()),
        (1, 1),
        "only one row can be it"
    );
    assert_eq!(scanned(&core, "777").name, "TEH");
}

#[test]
fn the_export_has_cost_and_profit_where_known() {
    let (mut core, s, id) = shop();
    core.receive_stock(&s, &id, Qty::units(1), true, Some(Money(110_000)))
        .unwrap();
    core.save_product(&s, None, &form("Teh", "333", None))
        .unwrap();
    let mut cart = Cart::default();
    cart.add(scanned(&core, "111")).unwrap();
    cart.add(scanned(&core, "333")).unwrap();
    core.checkout(&s, &cart, Money(7000)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = core.export_day(&s, core.today(), dir.path()).unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[0].ends_with("nama;satuan;qty;harga;subtotal;modal;laba;jenis;alasan;diskon;ppn")
    );
    assert!(
        lines[1].ends_with("Indomie;pcs;1;3500;3500;2750;750;jual;;0;0"),
        "{}",
        lines[1]
    );
    assert!(
        lines[2].ends_with("Teh;pcs;1;3500;3500;;;jual;;0;0"),
        "{}",
        lines[2]
    );
}

#[test]
fn a_barcode_is_not_a_pack_name_and_a_carton_code_not_a_price() {
    let (mut core, s, id) = shop();
    let mut pack = dus("");
    pack.name = "089686010947".into();
    assert!(
        core.save_product(&s, Some(&id), &form("Indomie", "111", Some(pack)))
            .is_err()
    );
    assert!(
        core.receive_stock(&s, &id, Qty::units(1), false, Some(Money(1_234_567_890)))
            .is_err()
    );
}

#[test]
fn a_cost_worked_out_by_a_formula_is_rounded() {
    use tokari_sheet::{Cell, Row};
    let (core, ..) = shop();
    let row = Row {
        number: 2,
        name: Cell::Text("Kopi".into()),
        price: Cell::Number(6000.0),
        cost: Cell::Number(100_000.0 / 24.0),
        ..Default::default()
    };
    let plan = core.plan_import(&[row], false).unwrap();
    assert_eq!(plan.items[0].cost, Some(Money(4167)));
}

#[test]
fn an_open_note_follows_a_corrected_product() {
    let (mut core, s, id) = shop();
    let mut cart = Cart::default();
    cart.add(scanned(&core, "222")).unwrap();
    cart.add(scanned(&core, "111")).unwrap();
    assert!(!core.refresh_cart(&mut cart).unwrap(), "nothing changed");
    let pack = PackForm {
        size: 24,
        price: Money(80_000),
        ..dus("222")
    };
    core.save_product(&s, Some(&id), &form("Mie", "111", Some(pack)))
        .unwrap();
    assert!(core.refresh_cart(&mut cart).unwrap());
    let unit = &cart.lines()[0].unit;
    assert_eq!((unit.factor_milli, unit.price), (24_000, Money(80_000)));
    assert_eq!(cart.lines()[1].unit.name, "Mie");
    // A pack taken off sale stays on the note as it was.
    core.save_product(&s, Some(&id), &form("Mie", "111", None))
        .unwrap();
    assert!(!core.refresh_cart(&mut cart).unwrap());
    assert_eq!(cart.lines().len(), 2);
}
