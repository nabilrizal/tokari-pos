use chrono::{TimeZone, Utc};
use tokari_data::{DataError, Db, audit, settings, users};

fn at() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 27, 3, 0, 0).unwrap()
}

fn with_three_entries() -> Db {
    let mut db = Db::open_in_memory().unwrap();
    for detail in ["a", "b", "c"] {
        db.write(|c| audit::append(c, at(), None, "test", Some(detail)))
            .unwrap();
    }
    db
}

#[test]
fn chain_verifies_after_appends() {
    assert_eq!(audit::verify(with_three_entries().read()), Ok(()));
}

#[test]
fn editing_detail_is_detected() {
    let db = with_three_entries();
    db.read()
        .execute("UPDATE audit_log SET detail='x' WHERE seq=2", [])
        .unwrap();
    assert_eq!(audit::verify(db.read()), Err(2));
}

#[test]
fn deleting_middle_row_is_detected() {
    let db = with_three_entries();
    db.read()
        .execute("DELETE FROM audit_log WHERE seq=2", [])
        .unwrap();
    assert_eq!(audit::verify(db.read()), Err(3));
}

#[test]
fn moving_text_between_fields_is_detected() {
    let mut db = Db::open_in_memory().unwrap();
    db.write(|c| audit::append(c, at(), None, "ab", Some("c")))
        .unwrap();
    db.read()
        .execute("UPDATE audit_log SET action='a', detail='bc'", [])
        .unwrap();
    assert_eq!(audit::verify(db.read()), Err(1));
}

#[test]
fn write_rolls_back_on_error() {
    let mut db = Db::open_in_memory().unwrap();
    let result: Result<(), DataError> = db.write(|c| {
        settings::set(c, "k", "v")?;
        Err(DataError::NotFound)
    });
    assert!(result.is_err());
    assert_eq!(settings::get(db.read(), "k").unwrap(), None);
}

#[test]
fn settings_overwrite() {
    let db = Db::open_in_memory().unwrap();
    settings::set(db.read(), "k", "1").unwrap();
    settings::set(db.read(), "k", "2").unwrap();
    assert_eq!(settings::get(db.read(), "k").unwrap().as_deref(), Some("2"));
}

#[test]
fn user_round_trip_and_lock_fields() {
    let db = Db::open_in_memory().unwrap();
    let user = users::UserRow {
        id: "u1".into(),
        name: "Admin".into(),
        role: "admin".into(),
        pin_hash: "h1".into(),
        recovery_hash: Some("r".into()),
        failed_count: 0,
        locked_until: None,
    };
    users::insert(db.read(), &user).unwrap();
    users::set_failures(db.read(), "u1", 5, Some(at())).unwrap();
    users::set_pin(db.read(), "u1", "h2").unwrap();
    let got = users::get(db.read(), "u1").unwrap();
    assert_eq!(
        (got.failed_count, got.locked_until, got.pin_hash.as_str()),
        (5, Some(at()), "h2")
    );
    assert_eq!(users::list_active(db.read()).unwrap().len(), 1);
    assert!(matches!(
        users::get(db.read(), "nope"),
        Err(DataError::NotFound)
    ));
}
