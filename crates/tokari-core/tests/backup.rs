mod common;

use common::*;
use tokari_core::*;
use tokari_data::Db;
use tokari_domain::{Cart, Money};

fn shop() -> (Core, TestClock, Session) {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    (core, clock, s)
}

fn sell(core: &mut Core, s: &Session) {
    let unit = core.add_product(s, "Teh", Money(3000), "").unwrap();
    let mut cart = Cart::default();
    cart.add(unit).unwrap();
    core.checkout(s, &cart, Money(3000)).unwrap();
}

fn files(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

#[test]
fn backup_goes_to_the_pc_and_to_the_chosen_folder() {
    let (mut core, _, s) = shop();
    let dir = tempfile::tempdir().unwrap();
    let (local, stick) = (dir.path().join("local"), dir.path().join("stick"));
    std::fs::create_dir(&stick).unwrap();
    core.set_backup_folder(&s, Some(stick.display().to_string()))
        .unwrap();
    let report = core.backup_now(&local).unwrap();
    assert_eq!(report.external_error, None);
    assert_eq!(files(&local), ["tokari-backup-20261227-100000.db"]);
    assert_eq!(files(&stick), files(&local));
}

#[test]
fn a_missing_folder_is_reported_and_the_local_copy_still_made() {
    let (mut core, _, s) = shop();
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("pulled-out");
    core.set_backup_folder(&s, Some(gone.display().to_string()))
        .unwrap();
    let local = dir.path().join("local");
    let report = core.backup_now(&local).unwrap();
    assert!(report.external_error.unwrap().contains("pulled-out"));
    assert_eq!(files(&local).len(), 1);
    assert!(!gone.exists(), "a missing drive is not recreated");
}

#[test]
fn a_backup_is_due_after_four_hours_or_a_clock_change() {
    let (mut core, clock, _) = shop();
    let dir = tempfile::tempdir().unwrap();
    assert!(core.backup_due().unwrap());
    core.backup_now(dir.path()).unwrap();
    assert!(!core.backup_due().unwrap());
    clock.advance(4 * 3600);
    assert!(core.backup_due().unwrap());
    core.backup_now(dir.path()).unwrap();
    clock.advance(-86_400);
    assert!(core.backup_due().unwrap());
}

#[test]
fn nothing_is_due_before_setup() {
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(TestClock::new()));
    assert!(!core.backup_due().unwrap());
}

#[test]
fn only_14_backups_are_kept() {
    let (mut core, clock, _) = shop();
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..16 {
        clock.advance(1);
        core.backup_now(dir.path()).unwrap();
    }
    assert_eq!(files(dir.path()).len(), 14);
}

#[test]
fn restore_saves_the_current_data_first_and_is_audited() {
    let (mut core, clock, s) = shop();
    let dir = tempfile::tempdir().unwrap();
    let saved = core.backup_now(dir.path()).unwrap().local;
    sell(&mut core, &s);
    let stick = dir.path().display().to_string();
    core.set_backup_folder(&s, Some(stick.clone())).unwrap();
    clock.advance(60);

    core.restore(Some(&s), &saved, dir.path()).unwrap();

    assert_eq!(core.last_sale_id().unwrap(), None);
    assert_eq!(audit_actions(&core).last().unwrap(), "backup.restored");
    // This PC keeps its own folder choice.
    assert_eq!(core.backup_folder().unwrap(), Some(stick));
    let safety = dir.path().join("sebelum-pulih-20261227-100100.db");
    assert_eq!(tokari_data::backup::inspect(&safety).unwrap().sales, 1);
}

#[test]
fn restore_on_a_new_pc_needs_no_login() {
    let (mut old, _, s) = shop();
    sell(&mut old, &s);
    let dir = tempfile::tempdir().unwrap();
    let saved = old.backup_now(dir.path()).unwrap().local;

    let mut new = Core::new(Db::open_in_memory().unwrap(), Box::new(TestClock::new()));
    new.restore(None, &saved, dir.path()).unwrap();
    assert!(!new.needs_setup().unwrap());
    assert_eq!(new.store().unwrap().name, "Toko Maju");
    let user = new.users().unwrap()[0].0.clone();
    new.login(&user, "123456").unwrap();
}

#[test]
fn restore_over_a_shop_needs_a_login() {
    let (mut core, _, _) = shop();
    let dir = tempfile::tempdir().unwrap();
    let saved = core.backup_now(dir.path()).unwrap().local;
    assert!(core.restore(None, &saved, dir.path()).is_err());
}
