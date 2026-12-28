use chrono::Utc;
use tokari_data::products::{self, ProductInput, ProductRow};
use tokari_data::{DataError, Db};
use tokari_domain::Money;

fn input(name: &str, price: i64, barcode: Option<&str>) -> ProductInput {
    ProductInput {
        name: name.into(),
        price: Money(price),
        barcode: barcode.map(String::from),
    }
}

fn add(db: &mut Db, name: &str, barcode: Option<&str>) -> Result<ProductRow, DataError> {
    db.write(|c| products::insert(c, &input(name, 1000, barcode), Utc::now()))
}

fn names(db: &Db, query: &str) -> Vec<String> {
    products::search(db.read(), query, 50)
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect()
}

#[test]
fn insert_creates_base_unit_pcs() {
    let mut db = Db::open_in_memory().unwrap();
    let row = add(&mut db, "Aqua", Some("123")).unwrap();
    let unit: (String, i64, i64) = db
        .read()
        .query_row(
            "SELECT name, factor_milli, is_base FROM product_unit WHERE id = ?1",
            [&row.unit_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(unit, ("pcs".to_string(), 1000, 1));
    assert_eq!(
        products::find_by_barcode(db.read(), "123").unwrap(),
        Some(row)
    );
}

#[test]
fn duplicate_active_barcode_rejected() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, "A", Some("123")).unwrap();
    assert!(matches!(
        add(&mut db, "B", Some("123")),
        Err(DataError::DuplicateBarcode)
    ));
    assert_eq!(names(&db, ""), ["A"]);
}

#[test]
fn archived_product_not_found_and_barcode_reusable() {
    let mut db = Db::open_in_memory().unwrap();
    let old = add(&mut db, "Old", Some("123")).unwrap();
    db.write(|c| products::archive(c, &old.product_id, Utc::now()))
        .unwrap();
    assert_eq!(products::find_by_barcode(db.read(), "123").unwrap(), None);
    assert!(names(&db, "").is_empty());
    add(&mut db, "New", Some("123")).unwrap();
}

#[test]
fn update_keeps_unit_id() {
    let mut db = Db::open_in_memory().unwrap();
    let old = add(&mut db, "A", Some("123")).unwrap();
    let new = db
        .write(|c| {
            products::update(
                c,
                &old.product_id,
                &input("B", 2000, Some("123")),
                Utc::now(),
            )
        })
        .unwrap();
    assert_eq!(new.unit_id, old.unit_id);
    assert_eq!((new.name.as_str(), new.price), ("B", Money(2000)));
}

#[test]
fn update_cannot_take_another_products_barcode() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, "A", Some("1")).unwrap();
    let b = add(&mut db, "B", Some("2")).unwrap();
    let result =
        db.write(|c| products::update(c, &b.product_id, &input("B", 1000, Some("1")), Utc::now()));
    assert!(matches!(result, Err(DataError::DuplicateBarcode)));
}

#[test]
fn unknown_product_is_not_found() {
    let mut db = Db::open_in_memory().unwrap();
    let result = db.write(|c| products::archive(c, "nope", Utc::now()));
    assert!(matches!(result, Err(DataError::NotFound)));
}

#[test]
fn search_treats_percent_and_underscore_literally() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, "Susu 100%", None).unwrap();
    add(&mut db, "Teh_Kotak", None).unwrap();
    add(&mut db, "Biasa", None).unwrap();
    assert_eq!(names(&db, "%"), ["Susu 100%"]);
    assert_eq!(names(&db, "_"), ["Teh_Kotak"]);
}

#[test]
fn search_matches_barcode_and_name_case_insensitive() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, "Indomie Goreng", Some("0089686010947")).unwrap();
    assert_eq!(names(&db, "indomie"), ["Indomie Goreng"]);
    assert_eq!(names(&db, "010947"), ["Indomie Goreng"]);
}

#[test]
fn words_match_in_any_order_and_in_other_names() {
    let mut db = Db::open_in_memory().unwrap();
    let mie = add(&mut db, "Indomie Goreng 85g", Some("8991")).unwrap();
    add(&mut db, "Mie Sedaap Goreng", None).unwrap();
    add(&mut db, "Teh 100% Asli", None).unwrap();
    products::set_alias(db.read(), &mie.product_id, "supermi, mi instan").unwrap();
    assert_eq!(names(&db, "goreng indomie"), ["Indomie Goreng 85g"]);
    assert_eq!(names(&db, "MI INSTAN"), ["Indomie Goreng 85g"]);
    assert_eq!(names(&db, "899"), ["Indomie Goreng 85g"]);
    assert_eq!(names(&db, "100%"), ["Teh 100% Asli"]);
    assert_eq!(names(&db, "").len(), 3);
}

#[test]
fn a_mistyped_name_is_guessed_only_when_nothing_matches() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, "Indomie Goreng", None).unwrap();
    add(&mut db, "Indomilk", None).unwrap();
    add(&mut db, "Telur Ayam", None).unwrap();
    assert_eq!(names(&db, "indomei"), ["Indomie Goreng", "Indomilk"]);
    assert_eq!(names(&db, "indomi"), ["Indomie Goreng", "Indomilk"]);
    assert_eq!(names(&db, "telor"), ["Telur Ayam"]);
    assert_eq!(names(&db, "sabun"), Vec::<String>::new());
}

#[test]
fn quick_products_keep_the_order_they_were_chosen_in() {
    let mut db = Db::open_in_memory().unwrap();
    let ids: Vec<String> = ["C", "A", "B"]
        .iter()
        .map(|n| add(&mut db, n, None).unwrap().product_id)
        .collect();
    for id in &ids {
        products::set_quick(db.read(), id, true).unwrap();
    }
    products::set_quick(db.read(), &ids[1], true).unwrap();
    products::set_quick(db.read(), &ids[0], false).unwrap();
    let order: Vec<String> = products::quick(db.read())
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(order, ["A", "B"]);
}
