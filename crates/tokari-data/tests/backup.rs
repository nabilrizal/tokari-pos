use std::path::Path;

use chrono::{NaiveDate, Utc};
use tokari_data::sales::{self, NewSale};
use tokari_data::{Db, audit, backup, settings, users};
use tokari_domain::{CartLine, Money, Qty, SellableUnit};

/// A shop with `sales` sales in a database file.
fn shop(path: &Path, sales_wanted: u32) -> Db {
    let mut db = Db::open(path).unwrap();
    users::insert(
        db.read(),
        &users::UserRow {
            id: "u1".into(),
            name: "Admin".into(),
            role: "admin".into(),
            pin_hash: "h".into(),
            recovery_hash: None,
            failed_count: 0,
            locked_until: None,
        },
    )
    .unwrap();
    settings::set(db.read(), "store", r#"{"name":"Toko Maju"}"#).unwrap();
    let row = db
        .write(|c| {
            tokari_data::products::insert(
                c,
                &tokari_data::products::ProductInput {
                    name: "Teh".into(),
                    price: Money(3000),
                    barcode: None,
                },
                Utc::now(),
            )
        })
        .unwrap();
    for _ in 0..sales_wanted {
        sell(&mut db, &row.unit_id);
    }
    db
}

fn sell(db: &mut Db, unit_id: &str) {
    let lines = [CartLine {
        unit: SellableUnit {
            unit_id: unit_id.into(),
            name: "Teh".into(),
            unit_name: "pcs".into(),
            factor_milli: 1000,
            price: Money(3000),
        },
        qty: Qty::units(1),
    }];
    sales::save(
        db,
        &NewSale {
            terminal: "K01",
            business_date: NaiveDate::from_ymd_opt(2026, 12, 27).unwrap(),
            created_at: Utc::now(),
            user_id: "u1",
            currency: "IDR",
            lines: &lines,
            tendered: Money(3000),
            queue_print: false,
        },
    )
    .unwrap();
}

fn count(db: &Db) -> i64 {
    db.read()
        .query_row("SELECT count(*) FROM sale", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn backup_is_one_checked_file() {
    let dir = tempfile::tempdir().unwrap();
    let db = shop(&dir.path().join("a.db"), 2);
    let out = dir.path().join("out");
    let path = backup::create(&db, &out, "tokari-backup-20261227-100000").unwrap();
    assert_eq!(
        path.file_name().unwrap(),
        "tokari-backup-20261227-100000.db"
    );
    let names: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "no -wal or temporary files: {names:?}");
    let info = backup::inspect(&path).unwrap();
    assert_eq!(info.store.as_deref(), Some(r#"{"name":"Toko Maju"}"#));
    assert_eq!(info.sales, 2);
    assert!(info.last_sale.is_some());
}

#[test]
fn a_second_backup_with_the_same_name_does_not_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let db = shop(&dir.path().join("a.db"), 0);
    let first = backup::create(&db, dir.path(), "tokari-backup-x").unwrap();
    let second = backup::create(&db, dir.path(), "tokari-backup-x").unwrap();
    assert_ne!(first, second);
    assert!(first.exists() && second.exists());
}

#[test]
fn restore_brings_back_the_backed_up_sales() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("a.db");
    let mut db = shop(&live, 1);
    let saved = backup::create(&db, dir.path(), "tokari-backup-a").unwrap();
    let unit: String = db
        .read()
        .query_row("SELECT id FROM product_unit", [], |r| r.get(0))
        .unwrap();
    sell(&mut db, &unit);
    sell(&mut db, &unit);
    backup::restore(&mut db, &saved).unwrap();
    assert_eq!(count(&db), 1);
    assert_eq!(audit::verify(db.read()), Ok(()));
    let mode: String = db
        .read()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    // Still usable, and still so after reopening.
    sell(&mut db, &unit);
    drop(db);
    assert_eq!(count(&Db::open(&live).unwrap()), 2);
}

#[test]
fn files_that_are_not_a_healthy_backup_are_refused_and_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = shop(&dir.path().join("a.db"), 1);

    let garbage = dir.path().join("garbage.db");
    std::fs::write(&garbage, b"not a database").unwrap();
    let empty = dir.path().join("empty.db");
    std::fs::write(&empty, b"").unwrap();
    let other = dir.path().join("other.db");
    rusqlite::Connection::open(&other)
        .unwrap()
        .execute_batch("CREATE TABLE x (a); PRAGMA user_version = 1;")
        .unwrap();
    let newer = backup::create(&db, dir.path(), "tokari-backup-newer").unwrap();
    rusqlite::Connection::open(&newer)
        .unwrap()
        .execute_batch("PRAGMA user_version = 99;")
        .unwrap();
    let tampered = backup::create(&db, dir.path(), "tokari-backup-tampered").unwrap();
    rusqlite::Connection::open(&tampered)
        .unwrap()
        .execute_batch("UPDATE audit_log SET detail = 'x' WHERE action = 'sale.completed';")
        .unwrap();
    let missing = dir.path().join("missing.db");

    for bad in [garbage, empty, other, newer, tampered, missing.clone()] {
        assert!(backup::inspect(&bad).is_err(), "{}", bad.display());
        assert!(backup::restore(&mut db, &bad).is_err());
    }
    assert!(!missing.exists(), "looking at a file must not create it");
    assert_eq!(count(&db), 1);
}

#[test]
fn old_backups_are_pruned_and_other_files_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..5 {
        std::fs::write(
            dir.path()
                .join(format!("tokari-backup-2026120{i}-000000.db")),
            "x",
        )
        .unwrap();
    }
    for keep in ["sebelum-pulih-20261201-000000.db", "catatan.txt"] {
        std::fs::write(dir.path().join(keep), "x").unwrap();
    }
    backup::prune(dir.path(), 2);
    let mut left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "catatan.txt",
            "sebelum-pulih-20261201-000000.db",
            "tokari-backup-20261203-000000.db",
            "tokari-backup-20261204-000000.db",
        ]
    );
}

#[test]
fn the_database_in_use_cannot_be_restored_onto_itself() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("a.db");
    let mut db = shop(&live, 1);
    let started = std::time::Instant::now();
    assert!(backup::restore(&mut db, &live).is_err());
    assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
    assert_eq!(count(&db), 1);
}
