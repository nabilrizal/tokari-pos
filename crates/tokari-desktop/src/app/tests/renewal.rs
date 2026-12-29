//! Newer versions as they appear on screen. What happens to the files is tested
//! in `tokari-update`, and with the real program by hand.

use ed25519_dalek::SigningKey;
use tokari_data::SCHEMA_VERSION;
use tokari_update::{Release, Task, Workshop};

use super::*;

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

struct Installed {
    app: App,
    dir: tempfile::TempDir,
}

/// The program as an installer leaves it.
fn installed() -> Installed {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("tokari.db");
    let mut app = app_with(
        Db::open(&database).unwrap(),
        PrinterConfig::None,
        Box::new(SystemClock),
        dir.path().join("struk"),
    );
    std::fs::write(dir.path().join("tokari.exe"), "sekarang").unwrap();
    app.set_place(place(&dir));
    app.handle(Intent::OpenOffice);
    Installed { app, dir }
}

fn place(dir: &tempfile::TempDir) -> Place {
    Place {
        workshop: Workshop(dir.path().join("pembaruan")),
        app: dir.path().join("tokari.exe"),
        database: dir.path().join("tokari.db"),
        trusted: key().verifying_key(),
    }
}

fn newer(notes: &[&str]) -> (Release, Vec<u8>) {
    let notes = notes.iter().map(|n| n.to_string()).collect();
    let described =
        Release::publish("99.0.0", SCHEMA_VERSION, notes, b"installer", &key()).unwrap();
    let release = Release::read(&described, &key().verifying_key()).unwrap();
    (release, described)
}

fn names(app: &App) -> Vec<String> {
    let actions = office(app).actions;
    actions.iter().map(|a| a.label.clone()).collect()
}

#[test]
fn nothing_is_looked_up_unless_it_is_allowed() {
    let Installed { mut app, dir: _dir } = installed();
    assert!(app.release_due().is_none());
    open_page(&mut app, "Pembaruan");
    app.handle(Intent::OfficeKey("i".into()));
    assert!(app.view().notice.contains("Data toko tidak dikirim"));
    assert!(matches!(app.release_due(), Some(Effect::FetchRelease)));
    // Not again while that is on its way, nor on the same day.
    assert!(app.release_due().is_none());
    app.release_fetched(Ok(None));
    assert!(app.release_due().is_none());
    // Nobody asked, so nobody is told.
    assert_eq!(app.view().error, "");
}

#[test]
fn a_newer_version_is_offered_and_put_in_place() {
    let Installed { mut app, dir } = installed();
    open_page(&mut app, "Pembaruan");
    assert!(!names(&app).iter().any(|n| n.contains("Pasang")));
    let effects = app.handle(Intent::OfficeKey("u".into()));
    assert!(matches!(effects[..], [Effect::FetchRelease]));
    // Impatience does not ask twice.
    assert!(app.handle(Intent::OfficeKey("u".into())).is_empty());
    app.release_fetched(Ok(Some(newer(&["Laporan baru"]))));
    assert!(
        app.view().notice.contains("99.0.0"),
        "{}",
        app.view().notice
    );
    let rows = office(&app).rows;
    assert!(rows.iter().any(|r| r[2] == "Laporan baru"), "{rows:?}");
    assert!(names(&app).iter().any(|n| n.contains("Pasang 99.0.0")));

    app.handle(Intent::OfficeKey("p".into()));
    assert!(matches!(app.view().dialog, Dialog::Confirm { .. }));
    let effects = app.handle(Intent::Accept);
    assert!(
        matches!(effects[..], [Effect::FetchInstaller(_)]),
        "{}",
        app.view().error
    );

    let installer = dir.path().join("pembaruan").join("tokari-99.0.0.exe");
    std::fs::write(&installer, "installer").unwrap();
    let effects = app.installer_fetched(Ok(installer));
    assert!(matches!(effects[..], [Effect::Work]));
    assert!(app.view().busy.contains("backup"));
    let effects = app.work();
    let [Effect::Replace { helper, job }] = &effects[..] else {
        panic!("not replaced: {}", app.view().error);
    };
    assert_eq!(std::fs::read(helper).unwrap(), b"sekarang");
    let job = Workshop::read_job(job).unwrap();
    assert_eq!(
        (job.way.from.as_str(), job.way.to.as_str()),
        (VERSION, "99.0.0")
    );
    assert!(job.way.backup.is_file());
    assert!(matches!(job.task, Task::Update { .. }));
    assert_eq!(app.view().busy, "");
}

#[test]
fn whoever_went_on_selling_is_not_cut_short() {
    let Installed { mut app, dir } = installed();
    open_page(&mut app, "Pembaruan");
    app.handle(Intent::OfficeKey("u".into()));
    app.release_fetched(Ok(Some(newer(&[]))));
    app.handle(Intent::OfficeKey("p".into()));
    app.handle(Intent::Accept);
    app.handle(Intent::Escape);
    app.handle(Intent::Escape);
    assert_eq!(app.view().screen, Screen::Sale);
    scan(&mut app, INDOMIE);
    assert!(
        app.installer_fetched(Ok(dir.path().join("x.exe")))
            .is_empty()
    );
    assert_eq!((app.view().rows.len(), app.view().busy.as_str()), (1, ""));

    // With a note on the counter it is refused.
    app.handle(Intent::OpenOffice);
    if app.view().screen == Screen::Office {
        open_page(&mut app, "Pembaruan");
        app.handle(Intent::OfficeKey("p".into()));
        assert!(app.view().error.contains("nota"));
    }
}

#[test]
fn a_version_found_is_remembered_and_told_when_signing_in() {
    let Installed { mut app, dir } = installed();
    open_page(&mut app, "Pembaruan");
    app.handle(Intent::OfficeKey("u".into()));
    app.release_fetched(Ok(Some(newer(&[]))));
    drop(app);

    let db = Db::open(&dir.path().join("tokari.db")).unwrap();
    let mut app = App::new(Core::new(db, Box::new(SystemClock)), dir.path().into()).unwrap();
    app.set_place(place(&dir));
    let user_id = app.view().users[0].0.clone();
    app.handle(Intent::Login {
        user_id,
        pin: "123456".into(),
    });
    assert!(
        app.view().notice.contains("Versi 99.0.0"),
        "{}",
        app.view().notice
    );
}

#[test]
fn a_failure_is_shown_to_whoever_asked() {
    let Installed { mut app, dir: _dir } = installed();
    open_page(&mut app, "Pembaruan");
    app.handle(Intent::OfficeKey("u".into()));
    app.release_fetched(Err("Pembaruan tidak bisa diunduh.".into()));
    assert!(app.view().error.contains("tidak bisa diunduh"));
    assert!(office(&app).note.contains("Yang terakhir gagal"));
}

#[test]
fn a_copy_without_an_installer_is_not_replaced() {
    let mut app = app();
    app.handle(Intent::OpenOffice);
    open_page(&mut app, "Pembaruan");
    assert!(office(&app).note.contains("tidak dipasang lewat installer"));
    app.handle(Intent::OfficeKey("u".into()));
    app.release_fetched(Ok(Some(newer(&[]))));
    assert!(!names(&app).iter().any(|n| n.contains("Pasang")));
}

#[test]
fn everything_is_written_to_one_file_and_the_diagnosis_names_nobody() {
    let Installed { mut app, dir } = installed();
    open_page(&mut app, "Data toko");
    assert!(office(&app).rows.len() > 5);
    let effects = app.handle(Intent::OfficeKey("s".into()));
    assert!(matches!(effects[..], [Effect::Work]));
    assert!(app.view().busy.contains("Excel"));
    assert!(app.work().is_empty());
    assert!(app.view().notice.contains(".xlsx"), "{}", app.view().error);

    app.handle(Intent::OfficeKey("g".into()));
    let notice = app.view().notice;
    let path = notice
        .strip_prefix("Disimpan: ")
        .unwrap_or_else(|| panic!("{}", app.view().error));
    assert!(path.starts_with(&dir.path().display().to_string()));
    let text = std::fs::read_to_string(path).unwrap();
    for private in ["Toko Maju", "Admin", "Indomie", INDOMIE] {
        assert!(!text.contains(private), "{private} in {text}");
    }
}
