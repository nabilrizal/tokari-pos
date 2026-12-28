use std::path::Path;

use chrono::{NaiveDate, Utc};
use tokari_data::sales::{self, NewSale};
use tokari_data::{Db, audit, backup, settings, users};
use tokari_domain::{CartLine, Money, Qty, SellableUnit, Tender};

/// A shop with `sales` sales in a database file.
fn shop(path: &Path, sales_wanted: u32) -> Db {
    let mut db = Db::open(path).unwrap();
    users::insert(
        db.read(),
        &users::UserRow {
            id: "u1".into(),
            name: "Admin".into(),
            role: "owner".into(),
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
            ..Default::default()
        },
        qty: Qty::units(1),
        ..Default::default()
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
            tenders: &[Tender::cash(Money(3000))],
            customer: None,
            queue_print: false,
            terms: Default::default(),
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
fn the_database_in_use_cannot_be_restored_onto_itself() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("a.db");
    let mut db = shop(&live, 1);
    let started = std::time::Instant::now();
    assert!(backup::restore(&mut db, &live).is_err());
    assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
    assert_eq!(count(&db), 1);
}

fn touch(dir: &Path, name: &str) {
    std::fs::write(dir.join(name), "x").unwrap();
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn numbered(seq: u64, day: u32) -> String {
    format!(
        "{}.db",
        backup::file_name("aaaa", seq, &format!("202612{day:02}-100000"))
    )
}

#[test]
fn pruning_keeps_the_newest_and_the_last_of_each_recent_day() {
    let dir = tempfile::tempdir().unwrap();
    // Two backups a day for five days, sequence 1 to 10.
    for seq in 1..=10u64 {
        touch(dir.path(), &numbered(seq, (seq as u32).div_ceil(2)));
    }
    backup::prune(dir.path(), "aaaa", 2, 3);
    let mut expected = [
        numbered(6, 3),
        numbered(8, 4),
        numbered(9, 5),
        numbered(10, 5),
    ];
    expected.sort();
    assert_eq!(listing(dir.path()), expected);
}

#[test]
fn pruning_goes_by_sequence_not_by_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    for seq in 1..=4u64 {
        touch(dir.path(), &numbered(seq, 20));
    }
    // The clock was set back: the newest backup carries the oldest date.
    touch(dir.path(), &numbered(5, 1));
    backup::prune(dir.path(), "aaaa", 2, 1);
    assert!(listing(dir.path()).contains(&numbered(5, 1)));
    assert_eq!(backup::highest_sequence(dir.path(), "aaaa"), 5);
}

#[test]
fn pruning_touches_only_its_own_files() {
    let dir = tempfile::tempdir().unwrap();
    let others = [
        "catatan.txt",
        "sebelum-pulih-20261201-000000.db",
        "tokari-backup-20261201-000000.db",
        "tokari-backup-bbbb-000001-20261201-000000.db",
        "tokari-backup-bbbb-000002-20261202-000000.part",
    ];
    for name in others {
        touch(dir.path(), name);
    }
    touch(dir.path(), &numbered(1, 1));
    touch(dir.path(), &numbered(2, 2));
    touch(dir.path(), "tokari-backup-aaaa-000003-20261203-000000.part");
    backup::prune(dir.path(), "aaaa", 1, 1);
    let mut expected: Vec<String> = others.iter().map(|s| s.to_string()).collect();
    expected.push(numbered(2, 2));
    expected.sort();
    assert_eq!(listing(dir.path()), expected);
}

fn tamper(path: &Path) {
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch("UPDATE audit_log SET detail = 'x' WHERE action = 'sale.completed';")
        .unwrap();
}

#[test]
fn a_backup_that_fails_the_check_is_kept_under_another_name() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("a.db");
    let db = shop(&live, 1);
    tamper(&live);
    let out = dir.path().join("out");
    for _ in 0..2 {
        assert!(backup::create(&db, &out, "tokari-backup-x").is_err());
    }
    assert_eq!(listing(&out), ["gagal-periksa.db"]);
    let raw = backup::copy_unchecked(&db, &out, "rusak-1").unwrap();
    assert!(raw.exists());
}

#[test]
fn counts_the_sales_a_restore_would_drop() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = shop(&dir.path().join("a.db"), 1);
    let saved = backup::create(&db, dir.path(), "tokari-backup-a").unwrap();
    assert_eq!(backup::sales_missing_from(&db, &saved).unwrap(), 0);
    let unit: String = db
        .read()
        .query_row("SELECT id FROM product_unit", [], |r| r.get(0))
        .unwrap();
    sell(&mut db, &unit);
    sell(&mut db, &unit);
    assert_eq!(backup::sales_missing_from(&db, &saved).unwrap(), 2);
}

#[test]
fn a_damaged_database_file_can_be_replaced_and_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("tokari.db");
    let db = shop(&live, 2);
    let saved = backup::create(&db, &dir.path().join("out"), "tokari-backup-a").unwrap();
    drop(db);
    std::fs::write(&live, b"garbage, not a database").unwrap();
    let aside = dir.path().join("aside");

    let bad = dir.path().join("nonsense.db");
    std::fs::write(&bad, b"x").unwrap();
    assert!(backup::replace_damaged(&live, &bad, &aside, "1").is_err());
    assert_eq!(std::fs::read(&live).unwrap(), b"garbage, not a database");

    backup::replace_damaged(&live, &saved, &aside, "1").unwrap();
    assert_eq!(count(&Db::open(&live).unwrap()), 2);
    assert_eq!(
        std::fs::read(aside.join("rusak-1.db")).unwrap(),
        b"garbage, not a database"
    );
}

#[test]
fn replacing_a_damaged_file_keeps_what_is_still_in_the_wal() {
    let dir = tempfile::tempdir().unwrap();
    // Left open, so its sales are still in the -wal file beside it.
    let other = shop(&dir.path().join("other.db"), 2);
    let live = dir.path().join("tokari.db");
    std::fs::write(&live, b"garbage").unwrap();
    backup::replace_damaged(
        &live,
        &dir.path().join("other.db"),
        &dir.path().join("aside"),
        "1",
    )
    .unwrap();
    drop(other);
    assert_eq!(count(&Db::open(&live).unwrap()), 2);
}

#[test]
fn a_backup_made_by_0_2_0_still_tells_when() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = shop(&dir.path().join("a.db"), 1);
    let at = "2026-12-27T10:00:00.000Z";
    db.write(|c| settings::set(c, "backup_last", at)).unwrap();
    let path = backup::create(&db, dir.path(), "tokari-backup-old").unwrap();
    assert_eq!(backup::inspect(&path).unwrap().made_at.as_deref(), Some(at));
}
