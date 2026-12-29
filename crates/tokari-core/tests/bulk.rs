//! Changing many products at once, seen from the counter.

mod common;

use common::*;
use tokari_core::*;
use tokari_data::prices::{Level, Who};
use tokari_data::products::{Details, Goods, Label};
use tokari_domain::{Money, Qty, Shift};

const UP_TEN: BulkWhat = BulkWhat::Price {
    shift: Shift::Percent(1_000),
    round_to: 500,
};

fn add(core: &mut Core, s: &Session, name: &str, price: i64, category: &str) -> String {
    let form = ProductForm {
        name: name.into(),
        price: Money(price),
        ..ProductForm::default()
    };
    let row = core.save_product(s, None, &form).unwrap();
    let details = Details {
        category: category.into(),
        ..Details::default()
    };
    core.set_details(s, &row.product_id, &details).unwrap();
    row.product_id
}

fn shop() -> (Core, Session, TestClock) {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    add(&mut core, &s, "Teh", 3_000, "Minuman");
    add(&mut core, &s, "Kopi", 2_000, "Minuman");
    add(&mut core, &s, "Sabun", 4_000, "Mandi");
    (core, s, clock)
}

fn price(core: &Core, name: &str) -> i64 {
    core.search(name).unwrap()[0].price.0
}

fn drinks() -> Goods {
    Goods::In(Label::Category, "Minuman".into())
}

#[test]
fn a_category_goes_up_and_comes_back() {
    let (mut core, s, _) = shop();
    let plan = core.plan_bulk(&s, &drinks(), &UP_TEN).unwrap();
    assert_eq!(plan.title, "Naik 10%, kategori Minuman");
    let seen: Vec<_> = plan
        .items
        .iter()
        .map(|i| (i.name.as_str(), i.old.as_str(), i.new.as_str()))
        .collect();
    assert_eq!(
        seen,
        [("Kopi", "2.000", "2.500"), ("Teh", "3.000", "3.500")]
    );
    assert_eq!(price(&core, "Teh"), 3_000, "a plan saves nothing");
    assert_eq!(core.run_bulk(&s, &plan).unwrap(), 0);
    assert_eq!((price(&core, "Teh"), price(&core, "Kopi")), (3_500, 2_500));
    assert_eq!(price(&core, "Sabun"), 4_000);
    let done = core.bulk_changes().unwrap();
    assert_eq!((done.len(), done[0].items), (1, 2));
    assert_eq!(done[0].title, plan.title);
    // One of them has moved on in the meantime and stays there.
    let kopi = core.search("Kopi").unwrap().remove(0);
    core.update_product(&s, &kopi.product_id, "Kopi", Money(2_700), "")
        .unwrap();
    let undone = core.undo_bulk(&s, &done[0].id).unwrap();
    assert_eq!((undone.back, undone.left), (1, 1));
    assert_eq!((price(&core, "Teh"), price(&core, "Kopi")), (3_000, 2_700));
    assert!(core.undo_bulk(&s, &done[0].id).is_err(), "only once");
    let actions = audit_actions(&core);
    assert!(actions.contains(&"product.bulk".to_string()));
    assert!(actions.contains(&"product.bulk_undone".to_string()));
}

#[test]
fn a_row_can_be_left_out_and_a_change_in_between_wins() {
    let (mut core, s, _) = shop();
    let mut plan = core.plan_bulk(&s, &Goods::All, &UP_TEN).unwrap();
    plan.items.retain(|i| i.name != "Sabun");
    let teh = core.search("Teh").unwrap().remove(0);
    core.update_product(&s, &teh.product_id, "Teh", Money(9_000), "")
        .unwrap();
    assert_eq!(core.run_bulk(&s, &plan).unwrap(), 1, "one had moved");
    assert_eq!((price(&core, "Teh"), price(&core, "Sabun")), (9_000, 4_000));
    assert_eq!(price(&core, "Kopi"), 2_500);
}

#[test]
fn rupiah_are_for_pieces_and_percent_for_boxes_too() {
    let (mut core, s, _) = shop();
    let id = core.search("Teh").unwrap()[0].product_id.clone();
    let form = ProductForm {
        name: "Teh".into(),
        price: Money(3_000),
        pack: Some(PackForm {
            name: "dus".into(),
            size: 24,
            price: Money(70_000),
            barcode: String::new(),
        }),
        ..ProductForm::default()
    };
    core.save_product(&s, Some(&id), &form).unwrap();
    let units = |what: &BulkWhat| {
        let plan = core.plan_bulk(&s, &drinks(), what).unwrap();
        plan.items
            .iter()
            .map(|i| format!("{} {} {}", i.name, i.unit_name, i.new))
            .collect::<Vec<_>>()
    };
    let amount = BulkWhat::Price {
        shift: Shift::Amount(500),
        round_to: 0,
    };
    assert_eq!(units(&amount), ["Kopi pcs 2.500", "Teh pcs 3.500"]);
    assert_eq!(
        units(&UP_TEN),
        ["Kopi pcs 2.500", "Teh pcs 3.500", "Teh dus 77.000"]
    );
}

#[test]
fn what_the_change_does_not_cover_is_told() {
    let (mut core, s, _) = shop();
    let teh = core.search("Teh").unwrap().remove(0);
    core.set_offer(
        &s,
        &teh.unit_id,
        Qty::units(12),
        &Who::Level(Level::Normal),
        Money(2_800),
    )
    .unwrap();
    core.receive_stock(
        &s,
        &teh.product_id,
        Qty::units(1),
        false,
        Some(Money(2_900)),
    )
    .unwrap();
    let down = |shift| BulkWhat::Price { shift, round_to: 0 };
    let plan = core
        .plan_bulk(&s, &drinks(), &down(Shift::Percent(-1_000)))
        .unwrap();
    assert_eq!(plan.title, "Turun 10%, kategori Minuman");
    assert_eq!(plan.offers, 1);
    let losses: Vec<_> = plan.items.iter().map(|i| i.loss).collect();
    assert_eq!(losses, [false, true], "tea would sell below its cost");
    let plan = core
        .plan_bulk(&s, &drinks(), &down(Shift::Amount(-2_000)))
        .unwrap();
    assert_eq!(
        (plan.items.len(), plan.refused),
        (1, 1),
        "coffee for nothing"
    );
}

#[test]
fn goods_move_to_another_shelf_under_its_usual_name() {
    let (mut core, s, _) = shop();
    let to = |to: &str| BulkWhat::Move {
        label: Label::Category,
        to: to.into(),
    };
    let plan = core.plan_bulk(&s, &drinks(), &to(" mandi ")).unwrap();
    assert_eq!(plan.title, "Pindah ke kategori Mandi, kategori Minuman");
    assert_eq!(
        (plan.items[0].old.as_str(), plan.items[0].new.as_str()),
        ("Minuman", "Mandi")
    );
    core.run_bulk(&s, &plan).unwrap();
    assert_eq!(core.labels(Label::Category).unwrap(), ["Mandi"]);
    let plan = core.plan_bulk(&s, &Goods::All, &to("Mandi")).unwrap();
    assert_eq!((plan.items.len(), plan.unchanged), (0, 3));
    assert!(core.run_bulk(&s, &plan).is_err(), "nothing to do");
    let id = core.bulk_changes().unwrap()[0].id.clone();
    core.undo_bulk(&s, &id).unwrap();
    assert_eq!(core.labels(Label::Category).unwrap(), ["Mandi", "Minuman"]);
    assert!(core.plan_bulk(&s, &drinks(), &to(&"x".repeat(41))).is_err());
}

#[test]
fn a_cashier_cannot_and_costs_stay_hidden() {
    let (mut core, s, _) = shop();
    let teh = core.search("Teh").unwrap().remove(0);
    core.receive_stock(
        &s,
        &teh.product_id,
        Qty::units(1),
        false,
        Some(Money(9_000)),
    )
    .unwrap();
    let access = Access {
        supervisor_price: true,
        ..Access::default()
    };
    core.save_access(&s, access).unwrap();
    for (name, role) in [("Kasir", Role::Cashier), ("Sari", Role::Supervisor)] {
        core.save_user(&s, None, name, role, "123456").unwrap();
    }
    let users = core.users().unwrap();
    let id = |name: &str| users.iter().find(|u| u.1 == name).unwrap().0.clone();
    let cashier = core.login(&id("Kasir"), "123456").unwrap();
    assert!(core.plan_bulk(&cashier, &Goods::All, &UP_TEN).is_err());
    let plan = core.plan_bulk(&s, &Goods::All, &UP_TEN).unwrap();
    assert!(core.run_bulk(&cashier, &plan).is_err());
    assert!(plan.items.iter().any(|i| i.loss));
    let sari = core.login(&id("Sari"), "123456").unwrap();
    let plan = core.plan_bulk(&sari, &Goods::All, &UP_TEN).unwrap();
    assert!(plan.items.iter().all(|i| !i.loss));
    core.run_bulk(&sari, &plan).unwrap();
    let done = core.bulk_changes().unwrap();
    assert!(core.undo_bulk(&cashier, &done[0].id).is_err());
}

#[test]
fn nothing_found_is_said() {
    let (core, s, _) = shop();
    let none = Goods::In(Label::Shelf, "Z9".into());
    assert!(matches!(
        core.plan_bulk(&s, &none, &UP_TEN),
        Err(CoreError::InvalidInput("Tidak ada barang yang cocok."))
    ));
}
