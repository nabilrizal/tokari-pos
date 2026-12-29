use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use tokari_data::customers::{self, CustomerInput, DebtKind, DebtPayment};
use tokari_data::openings::{self, NewOpening, Party};
use tokari_data::products::{self, ProductInput};
use tokari_data::stock::{self, By};
use tokari_data::{DataError, Db, audit, purchases, settings, users};
use tokari_domain::*;

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 30, 3, 0, 0).unwrap() + Duration::minutes(minutes)
}

fn by(minutes: i64) -> By<'static> {
    By {
        user_id: "u1",
        now: at(minutes),
    }
}

fn day(n: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, n).unwrap()
}

struct Shop {
    db: Db,
    siti: String,
    supplier: String,
}

fn shop() -> Shop {
    let db = Db::open_in_memory().unwrap();
    let owner = users::UserRow {
        id: "u1".into(),
        name: "Admin".into(),
        role: "owner".into(),
        pin_hash: "h".into(),
        recovery_hash: None,
        failed_count: 0,
        locked_until: None,
    };
    users::insert(db.read(), &owner).unwrap();
    let siti = CustomerInput {
        name: "Bu Siti".into(),
        phone: String::new(),
        limit: None,
    };
    let siti = customers::insert(db.read(), &siti, by(0)).unwrap().id;
    let supplier = purchases::save_supplier(db.read(), None, "CV Sumber", "", by(0)).unwrap();
    Shop { db, siti, supplier }
}

impl Shop {
    fn add(&self, party: Party, amount: i64, due: u32) {
        let party_id = match party {
            Party::Customer => &self.siti,
            Party::Supplier => &self.supplier,
        };
        let new = NewOpening {
            party,
            party_id,
            amount: Money(amount),
            date: day(10),
            due: day(due),
        };
        openings::add(self.db.read(), &new, by(1)).unwrap();
    }

    fn ids(&self, party: Party) -> Vec<String> {
        let found = openings::list(self.db.read(), party).unwrap();
        found.into_iter().map(|o| o.id).collect()
    }

    fn undo(&self, party: Party, id: &str) -> Result<(), DataError> {
        openings::undo(self.db.read(), party, id, day(30), by(5))
    }

    fn left(&self, party: Party) -> Vec<(i64, NaiveDate)> {
        let (owed, paid) = match party {
            Party::Customer => customers::debts(self.db.read(), &self.siti),
            Party::Supplier => purchases::debts(self.db.read(), &self.supplier),
        }
        .unwrap();
        let left = outstanding(&owed, paid);
        left.iter().map(|o| (o.amount.0, o.due)).collect()
    }
}

#[test]
fn debts_from_before_are_owed_on_both_sides() {
    let shop = shop();
    for party in [Party::Customer, Party::Supplier] {
        shop.add(party, 50_000, 15);
        shop.add(party, 20_000, 20);
        assert_eq!(shop.left(party), [(50_000, day(15)), (20_000, day(20))]);
    }
    let siti = customers::get(shop.db.read(), &shop.siti).unwrap();
    assert_eq!(siti.debt, Money(70_000));
    let moves = customers::moves(shop.db.read(), &shop.siti).unwrap();
    assert_eq!(moves[0].kind, DebtKind::Opening);
    let listed = openings::list(shop.db.read(), Party::Supplier).unwrap();
    assert_eq!(listed[0].name, "CV Sumber");
    assert!(audit::verify(shop.db.read()).is_ok());
}

#[test]
fn one_taken_back_leaves_the_others_as_they_were() {
    let shop = shop();
    for party in [Party::Customer, Party::Supplier] {
        shop.add(party, 50_000, 15);
        shop.add(party, 20_000, 20);
        let ids = shop.ids(party);
        shop.undo(party, &ids[1]).unwrap();
        // Not taken off the oldest, as a payment would be.
        assert_eq!(shop.left(party), [(50_000, day(15))]);
        assert_eq!(shop.ids(party), ids[..1]);
        assert!(matches!(shop.undo(party, &ids[1]), Err(DataError::Stale)));
    }
    assert!(matches!(
        shop.undo(Party::Customer, "nothing"),
        Err(DataError::Stale)
    ));
}

#[test]
fn one_already_paid_cannot_be_taken_back() {
    let shop = shop();
    shop.add(Party::Customer, 50_000, 15);
    let payment = DebtPayment {
        customer_id: &shop.siti,
        amount: Money(10_000),
        method: Method::Transfer,
        reference: "",
        business_date: day(12),
    };
    customers::pay(shop.db.read(), &payment, by(2)).unwrap();
    let id = shop.ids(Party::Customer).remove(0);
    assert!(matches!(
        shop.undo(Party::Customer, &id),
        Err(DataError::Stale)
    ));
    assert_eq!(shop.left(Party::Customer), [(40_000, day(15))]);
}

#[test]
fn practice_has_the_goods_but_none_of_the_money() {
    let mut shop = shop();
    let input = ProductInput {
        name: "Teh".into(),
        price: Money(5_000),
        barcode: Some("8991".into()),
    };
    let teh = products::insert(shop.db.read(), &input, at(0)).unwrap();
    let cost = Some(UnitCost(30_000_000));
    stock::receive(shop.db.read(), &teh.product_id, Qty::units(4), cost, by(1)).unwrap();
    shop.add(Party::Customer, 50_000, 15);
    shop.db
        .write(|c| {
            settings::set(c, "store", "{\"name\":\"Toko\"}")?;
            settings::set(c, "backup_folder", "E:/")
        })
        .unwrap();

    let practice = shop.db.practice().unwrap();
    let there = practice.read();
    let copy = products::get(there, &teh.product_id).unwrap();
    assert_eq!((copy.name.as_str(), copy.price), ("Teh", Money(5_000)));
    assert_eq!(
        stock::level(there, &teh.product_id).unwrap().stock,
        Qty::units(4)
    );
    assert_eq!(settings::get(there, "backup_folder").unwrap(), None);
    assert!(settings::get(there, "store").unwrap().is_some());
    assert!(customers::search(there, "", 9).unwrap().is_empty());

    stock::receive(there, &teh.product_id, Qty::units(1), None, by(2)).unwrap();
    assert_eq!(
        stock::level(shop.db.read(), &teh.product_id).unwrap().stock,
        Qty::units(4)
    );
}
