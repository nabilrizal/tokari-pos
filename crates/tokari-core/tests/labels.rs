//! Which goods get a label, and the file that comes out.

mod common;

use common::*;
use tokari_core::*;
use tokari_data::products::{Details, Goods, Label};
use tokari_domain::{Money, is_shop_barcode};
use tokari_print::LabelSheet;

fn shop() -> (Core, Session, TestClock) {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    for (name, price, barcode) in [("Teh", 3_000, "8992761002015"), ("Es batu", 2_000, "")] {
        let form = ProductForm {
            name: name.into(),
            price: Money(price),
            barcode: barcode.into(),
            pack: (name == "Teh").then(|| PackForm {
                name: "dus".into(),
                size: 24,
                price: Money(70_000),
                barcode: String::new(),
            }),
            ..ProductForm::default()
        };
        let row = core.save_product(&s, None, &form).unwrap();
        let details = Details {
            shelf: "A1".into(),
            ..Details::default()
        };
        core.set_details(&s, &row.product_id, &details).unwrap();
    }
    (core, s, clock)
}

fn names(rows: &[tokari_data::products::GoodsRow]) -> Vec<String> {
    rows.iter()
        .map(|r| format!("{} {}", r.name, r.unit_name))
        .collect()
}

#[test]
fn a_shelf_gives_its_smallest_units() {
    let (core, ..) = shop();
    let rows = core
        .label_goods(&Goods::In(Label::Shelf, "A1".into()))
        .unwrap();
    assert_eq!(names(&rows), ["Es batu pcs", "Teh pcs"]);
    let label = label_of(&rows[1]);
    assert_eq!((label.price.as_str(), label.unit.as_str()), ("3.000", ""));
    assert_eq!(label.code.as_deref(), Some("8992761002015"));
}

#[test]
fn what_changed_lately_needs_a_new_label() {
    let (mut core, s, clock) = shop();
    assert_eq!(core.changed_goods(0).unwrap().len(), 3, "all new today");
    clock.advance(5 * 86_400);
    assert!(core.changed_goods(1).unwrap().is_empty());
    let teh = core.search("Teh").unwrap().remove(0);
    core.update_product(&s, &teh.product_id, "Teh", Money(3_500), "8992761002015")
        .unwrap();
    assert_eq!(names(&core.changed_goods(1).unwrap()), ["Teh pcs"]);
    clock.advance(86_400);
    assert_eq!(names(&core.changed_goods(1).unwrap()), ["Teh pcs"]);
    assert!(core.changed_goods(0).unwrap().is_empty());
}

#[test]
fn goods_without_a_barcode_get_one_once() {
    let (mut core, s, _) = shop();
    let ice = core.search("Es batu").unwrap().remove(0);
    let tea = core.search("Teh").unwrap().remove(0);
    let units = [ice.unit_id.as_str(), tea.unit_id.as_str()];
    assert_eq!(core.give_barcodes(&s, &units).unwrap(), 1);
    let code = core.search("Es batu").unwrap()[0].barcode.clone().unwrap();
    assert!(is_shop_barcode(&code));
    assert!(matches!(core.scan(&code).unwrap(), Scan::Found(u) if u.name == "Es batu"));
    assert_eq!(
        core.search("Teh").unwrap()[0].barcode.as_deref(),
        Some("8992761002015")
    );
    assert_eq!(core.give_barcodes(&s, &units).unwrap(), 0);
    assert_eq!(core.search("Es batu").unwrap()[0].barcode, Some(code));
    assert!(audit_actions(&core).contains(&"product.barcode".to_string()));
}

#[test]
fn labels_are_written_as_a_pdf_that_replaces_nothing() {
    let (core, ..) = shop();
    let dir = tempfile::tempdir().unwrap();
    let rows = core.label_goods(&Goods::All).unwrap();
    let labels: Vec<_> = rows.iter().map(|r| (label_of(r), 2)).collect();
    let paper = LabelPaper {
        sheet: LabelSheet::Barcode,
        used: 3,
        guides: true,
    };
    let first = core.save_labels(&labels, paper, dir.path()).unwrap();
    let second = core.save_labels(&labels, paper, dir.path()).unwrap();
    assert_ne!(first, second);
    assert!(std::fs::read(&first).unwrap().starts_with(b"%PDF"));
    let none = [(labels[0].0.clone(), 0)];
    assert!(core.save_labels(&none, paper, dir.path()).is_err());
}
