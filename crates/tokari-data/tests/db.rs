use rusqlite::Connection;
use tokari_data::{DataError, Db, SCHEMA_VERSION};

fn pragma(db: &Db, name: &str) -> String {
    db.read()
        .query_row(&format!("PRAGMA {name}"), [], |r| {
            r.get::<_, rusqlite::types::Value>(0)
        })
        .map(|v| match v {
            rusqlite::types::Value::Integer(i) => i.to_string(),
            rusqlite::types::Value::Text(t) => t,
            other => format!("{other:?}"),
        })
        .unwrap()
}

#[test]
fn creates_schema_with_version_1() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("tokari.db")).unwrap();
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(pragma(&db, "user_version"), "1");
    let tables: i64 = db
        .read()
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN
             ('setting','user','product','product_unit','product_barcode','sale',
              'sale_item','payment','print_job','audit_log')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 10);
}

#[test]
fn sets_wal_full_and_foreign_keys() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("tokari.db")).unwrap();
    assert_eq!(pragma(&db, "journal_mode"), "wal");
    assert_eq!(pragma(&db, "synchronous"), "2");
    assert_eq!(pragma(&db, "foreign_keys"), "1");
}

#[test]
fn rejects_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 2)
        .unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(Db::open(&path), Err(DataError::NewerSchema(2))));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn corrupt_file_is_reported_and_left_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let junk = b"this is not a database, but it is long enough to look like one".repeat(100);
    std::fs::write(&path, &junk).unwrap();
    assert!(matches!(Db::open(&path), Err(DataError::Corrupt)));
    assert_eq!(std::fs::read(&path).unwrap(), junk);
}

#[test]
fn backs_up_before_migrating() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE old_data (v TEXT); INSERT INTO old_data VALUES ('keep');")
        .unwrap();
    Db::open(&path).unwrap();
    let backup = Connection::open(dir.path().join("tokari.db.bak-v0")).unwrap();
    let v: String = backup
        .query_row("SELECT v FROM old_data", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, "keep");
}

#[test]
fn new_database_needs_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    Db::open(&dir.path().join("tokari.db")).unwrap();
    assert!(!dir.path().join("tokari.db.bak-v0").exists());
}
