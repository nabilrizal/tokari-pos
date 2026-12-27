mod common;

use std::path::{Path, PathBuf};

use common::*;
use tokari_core::*;
use tokari_data::Db;
use tokari_domain::{Cart, Money};

fn shop() -> (Core, TestClock, Session) {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    (core, clock, s)
}

/// A shop stored in a file, so it can be reopened or damaged.
fn shop_at(path: &Path) -> (Core, TestClock, Session) {
    let clock = TestClock::new();
    let mut core = Core::new(Db::open(path).unwrap(), Box::new(clock.clone()));
    core.setup(setup_input()).unwrap();
    let user = core.users().unwrap()[0].0.clone();
    let s = core.login(&user, "123456").unwrap();
    (core, clock, s)
}

fn sell(core: &mut Core, s: &Session) {
    let unit = core.add_product(s, "Teh", Money(3000), "").unwrap();
    let mut cart = Cart::default();
    cart.add(unit).unwrap();
    core.checkout(s, &cart, Money(3000)).unwrap();
}

/// Backup files in `dir`, without the folder marker.
fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n != "tokari-folder.id")
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

struct Places {
    _dir: tempfile::TempDir,
    local: PathBuf,
    stick: PathBuf,
}

fn places() -> Places {
    let dir = tempfile::tempdir().unwrap();
    let (local, stick) = (dir.path().join("local"), dir.path().join("stick"));
    std::fs::create_dir(&stick).unwrap();
    Places {
        _dir: dir,
        local,
        stick,
    }
}

fn choose(core: &mut Core, s: &Session, folder: &Path) {
    core.set_backup_folder(s, Some(folder.display().to_string()))
        .unwrap();
}

fn made(result: &Result<PathBuf, String>) -> &PathBuf {
    result.as_ref().unwrap()
}

#[test]
fn backup_goes_to_the_pc_and_to_the_chosen_folder() {
    let (mut core, _, s) = shop();
    let p = places();
    choose(&mut core, &s, &p.stick);
    let report = core.backup_now(&p.local).unwrap();
    assert_eq!(
        made(&report.local).file_name(),
        made(report.external.as_ref().unwrap()).file_name()
    );
    assert_eq!(files(&p.local), files(&p.stick));
    let status = core.backup_status().unwrap();
    assert!(status.local_last.is_some() && status.external_last.is_some());
    assert_eq!(status.external_error, None);
}

#[test]
fn a_failed_copy_is_still_known_after_reopening() {
    let p = places();
    let db = p.local.with_file_name("tokari.db");
    {
        let (mut core, _, s) = shop_at(&db);
        choose(&mut core, &s, &p.stick);
        std::fs::remove_dir_all(&p.stick).unwrap();
        let report = core.backup_now(&p.local).unwrap();
        assert!(report.local.is_ok());
        assert!(report.external.unwrap().is_err());
    }
    let core = Core::new(Db::open(&db).unwrap(), Box::new(TestClock::new()));
    let status = core.backup_status().unwrap();
    assert!(status.external_error.unwrap().contains("tidak ditemukan"));
    assert_eq!(status.external_last, None);
    assert!(!p.stick.exists(), "a missing drive is not recreated");
}

#[test]
fn choosing_a_folder_forgets_the_old_folders_history() {
    let (mut core, _, s) = shop();
    let p = places();
    choose(&mut core, &s, &p.stick);
    core.backup_now(&p.local).unwrap();
    let other = p.local.with_file_name("other");
    std::fs::create_dir(&other).unwrap();
    choose(&mut core, &s, &other);
    let status = core.backup_status().unwrap();
    assert_eq!(status.external_last, None);
    assert!(core.backup_due().unwrap(), "the new folder has no copy yet");
}

#[test]
fn a_backup_is_due_after_four_hours_or_a_clock_change() {
    let (mut core, clock, _) = shop();
    let p = places();
    assert!(core.backup_due().unwrap());
    core.backup_now(&p.local).unwrap();
    assert!(!core.backup_due().unwrap());
    clock.advance(4 * 3600);
    assert!(core.backup_due().unwrap());
    core.backup_now(&p.local).unwrap();
    clock.advance(-86_400);
    assert!(core.backup_due().unwrap());
}

#[test]
fn nothing_is_due_before_setup() {
    let core = Core::new(Db::open_in_memory().unwrap(), Box::new(TestClock::new()));
    assert!(!core.backup_due().unwrap());
}

#[test]
fn setting_the_clock_back_keeps_the_new_backup() {
    let (mut core, clock, _) = shop();
    let p = places();
    for _ in 0..16 {
        clock.advance(60);
        core.backup_now(&p.local).unwrap();
    }
    clock.advance(-365 * 86_400);
    let report = core.backup_now(&p.local).unwrap();
    assert!(made(&report.local).exists());
}

#[test]
fn many_backups_in_one_day_do_not_erase_earlier_days() {
    let (mut core, clock, _) = shop();
    let p = places();
    core.backup_now(&p.local).unwrap();
    let first = files(&p.local)[0].clone();
    clock.advance(86_400);
    for _ in 0..20 {
        clock.advance(60);
        core.backup_now(&p.local).unwrap();
    }
    assert!(files(&p.local).contains(&first));
    assert_eq!(files(&p.local).len(), 11, "ten newest and yesterday's");
}

#[test]
fn a_different_drive_on_the_same_path_is_not_written_to() {
    let (mut core, _, s) = shop();
    let p = places();
    choose(&mut core, &s, &p.stick);
    std::fs::remove_file(p.stick.join("tokari-folder.id")).unwrap();
    let report = core.backup_now(&p.local).unwrap();
    assert!(report.external.unwrap().unwrap_err().contains("bukan"));
    assert!(files(&p.stick).is_empty());
}

#[test]
fn two_shops_sharing_a_folder_keep_their_own_files() {
    let p = places();
    let (mut first, _, s1) = shop();
    choose(&mut first, &s1, &p.stick);
    first.backup_now(&p.local).unwrap();
    let theirs = files(&p.stick);

    let (mut second, clock, s2) = shop();
    let other_local = p.local.with_file_name("local2");
    choose(&mut second, &s2, &p.stick);
    for _ in 0..30 {
        clock.advance(60);
        second.backup_now(&other_local).unwrap();
    }
    assert!(files(&p.stick).contains(&theirs[0]));
}

#[test]
fn a_folder_chosen_by_0_2_0_keeps_working() {
    let p = places();
    let db = p.local.with_file_name("tokari.db");
    let (mut core, _, _) = shop_at(&db);
    // 0.2.0 stored only the folder.
    tokari_data::settings::set(
        Db::open(&db).unwrap().read(),
        "backup_folder",
        &p.stick.display().to_string(),
    )
    .unwrap();
    let report = core.backup_now(&p.local).unwrap();
    assert!(report.external.unwrap().is_ok());
}

#[test]
fn a_local_failure_still_copies_to_the_folder() {
    let (mut core, _, s) = shop();
    let p = places();
    choose(&mut core, &s, &p.stick);
    std::fs::write(&p.local, "a file, not a folder").unwrap();
    let report = core.backup_now(&p.local).unwrap();
    assert!(report.local.is_err());
    assert!(report.external.unwrap().is_ok());
    assert!(core.backup_status().unwrap().local_error.is_some());
}

#[test]
fn restore_saves_the_current_data_first_and_keeps_this_pcs_settings() {
    let (mut core, clock, s) = shop();
    let p = places();
    let saved = core.backup_now(&p.local).unwrap().local.unwrap();
    sell(&mut core, &s);
    choose(&mut core, &s, &p.stick);
    clock.advance(60);

    let warning = core.restore(Some(&s), &saved, &p.local).unwrap();

    assert_eq!(warning, None);
    assert_eq!(core.last_sale_id().unwrap(), None);
    assert_eq!(audit_actions(&core).last().unwrap(), "backup.restored");
    assert_eq!(
        core.backup_folder().unwrap(),
        Some(p.stick.display().to_string())
    );
    let safety = p.local.join("sebelum-pulih-20261227-100100.db");
    assert_eq!(tokari_data::backup::inspect(&safety).unwrap().sales, 1);
}

#[test]
fn restore_on_a_new_pc_needs_no_login_and_inherits_no_folder() {
    let (mut old, _, s) = shop();
    let p = places();
    choose(&mut old, &s, &p.stick);
    sell(&mut old, &s);
    let saved = old.backup_now(&p.local).unwrap().local.unwrap();

    let mut new = Core::new(Db::open_in_memory().unwrap(), Box::new(TestClock::new()));
    new.restore(None, &saved, &p.local).unwrap();
    assert!(!new.needs_setup().unwrap());
    assert_eq!(new.store().unwrap().name, "Toko Maju");
    assert_eq!(new.backup_folder().unwrap(), None);
    let user = new.users().unwrap()[0].0.clone();
    new.login(&user, "123456").unwrap();
}

#[test]
fn restore_over_a_shop_needs_a_login() {
    let (mut core, _, _) = shop();
    let p = places();
    let saved = core.backup_now(&p.local).unwrap().local.unwrap();
    assert!(core.restore(None, &saved, &p.local).is_err());
}

#[test]
fn damaged_current_data_can_still_be_restored_over() {
    let p = places();
    let db = p.local.with_file_name("tokari.db");
    let (mut core, _, s) = shop_at(&db);
    let saved = core.backup_now(&p.local).unwrap().local.unwrap();
    sell(&mut core, &s);
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("UPDATE audit_log SET detail = 'x' WHERE action = 'sale.completed';")
        .unwrap();
    assert!(core.backup_now(&p.local).unwrap().local.is_err());

    core.restore(Some(&s), &saved, &p.local).unwrap();

    assert!(files(&p.local).iter().any(|n| n.starts_with("rusak-")));
    assert_eq!(core.last_sale_id().unwrap(), None);
}

#[test]
fn the_preview_says_what_would_be_lost() {
    let (mut core, clock, s) = shop();
    let p = places();
    sell(&mut core, &s);
    let saved = core.backup_now(&p.local).unwrap().local.unwrap();
    clock.advance(3600);
    sell(&mut core, &s);
    sell(&mut core, &s);
    let preview = core.preview_restore(&saved).unwrap();
    assert_eq!(
        (preview.sales, preview.current_sales, preview.lost),
        (1, Some(3), Some(2))
    );
    assert_eq!(
        preview.made_at.map(|t| core.local_time(t)),
        Some("27/12/2026 10:00".to_string())
    );
    assert!(preview.last_sale.is_some());
}

#[test]
fn the_database_in_use_is_refused_before_asking() {
    let p = places();
    let db = p.local.with_file_name("tokari.db");
    let (core, _, _) = shop_at(&db);
    assert!(core.preview_restore(&db).is_err());
}

#[test]
fn unreadable_current_sales_do_not_condemn_the_backup() {
    let p = places();
    let db = p.local.with_file_name("tokari.db");
    let (mut core, _, _) = shop_at(&db);
    let saved = core.backup_now(&p.local).unwrap().local.unwrap();
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("PRAGMA foreign_keys = OFF; ALTER TABLE sale RENAME TO gone;")
        .unwrap();
    let preview = core.preview_restore(&saved).unwrap();
    assert_eq!((preview.current_sales, preview.lost), (None, None));
}

#[test]
fn a_restore_goes_ahead_when_the_current_data_cannot_be_checked() {
    let p = places();
    let db = p.local.with_file_name("tokari.db");
    let (mut core, _, s) = shop_at(&db);
    let saved = core.backup_now(&p.local).unwrap().local.unwrap();
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("PRAGMA foreign_keys = OFF; ALTER TABLE sale RENAME TO gone;")
        .unwrap();
    core.restore(Some(&s), &saved, &p.local).unwrap();
    assert_eq!(core.last_sale_id().unwrap(), None);
    assert!(files(&p.local).iter().any(|n| n.starts_with("rusak-")));
}
