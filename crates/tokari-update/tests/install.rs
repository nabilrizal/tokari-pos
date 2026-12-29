//! What is left in place after an update that works, fails, or is undone.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use tokari_signed::SigningKey;
use tokari_update::{Hands, Job, Outcome, Release, Task, WayBack, Workshop};

struct Shop {
    _dir: tempfile::TempDir,
    workshop: Workshop,
    job: Job,
    key: SigningKey,
    /// What was done, in order.
    log: RefCell<Vec<String>>,
}

/// Version 1.0.0 is installed, and the installer of 1.1.0 has been fetched.
fn shop() -> Shop {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let key = SigningKey::from_bytes(&[7; 32]);
    let workshop = Workshop(at("pembaruan"));
    fs::create_dir_all(&workshop.0).unwrap();
    fs::write(at("tokari.exe"), "lama").unwrap();
    fs::write(at("tokari.db"), "data").unwrap();
    let (installer, release) = (workshop.0.join("s.exe"), workshop.0.join("r"));
    fs::write(&installer, "installer").unwrap();
    let described = Release::publish("1.1.0", 9, Vec::new(), b"installer", &key).unwrap();
    fs::write(&release, described).unwrap();
    let way = WayBack {
        from: "1.0.0".into(),
        to: "1.1.0".into(),
        old_app: workshop.old_app("1.0.0"),
        backup: workshop.0.join("sebelum-1.1.0.db"),
        schema_changed: true,
    };
    fs::write(&way.backup, "data").unwrap();
    let job = Job {
        task: Task::Update { installer, release },
        way,
        app: at("tokari.exe"),
        database: at("tokari.db"),
    };
    Shop {
        _dir: dir,
        workshop,
        job,
        key,
        log: RefCell::default(),
    }
}

impl Shop {
    fn run(&self, installs: bool, starts: bool) -> Outcome {
        let said = |what: &str| self.log.borrow_mut().push(what.into());
        let (helper, job) = self.workshop.prepare(&self.job.app, &self.job).unwrap();
        assert!(helper.is_file());
        let job = Workshop::read_job(&job).unwrap();
        assert_eq!(job, self.job);
        self.workshop.carry_out(
            &job,
            &self.key.verifying_key(),
            &Hands {
                closed: &|| true,
                install: &|_| {
                    said("install");
                    fs::write(&self.job.app, "baru").unwrap();
                    installs.then_some(()).ok_or("installer gagal".into())
                },
                try_new: &|| {
                    said("try");
                    fs::write(&self.job.database, "diubah").unwrap();
                    starts.then_some(()).ok_or("tidak mau terbuka".into())
                },
                restore: &|database: &Path, backup: &Path| {
                    said("restore");
                    fs::copy(backup, database).unwrap();
                    Ok(())
                },
            },
        )
    }

    fn holds(&self, path: &PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    fn said(&self) -> String {
        self.log.borrow().join(" ")
    }
}

#[test]
fn a_version_that_starts_stays_and_can_be_taken_back() {
    let mut shop = shop();
    let outcome = shop.run(true, true);
    assert_eq!(
        (outcome.version.as_str(), outcome.failure.as_str()),
        ("1.1.0", "")
    );
    assert_eq!(shop.said(), "install try");
    assert_eq!(shop.holds(&shop.job.app), "baru");
    assert_eq!(shop.workshop.take_outcome(), None, "it said so itself");
    assert_eq!(shop.workshop.way_back("1.2.0"), None, "not of this version");
    assert_eq!(shop.workshop.way_back("1.1.0"), Some(shop.job.way.clone()));

    shop.job.task = Task::GoBack { data: false };
    let outcome = shop.run(true, true);
    assert_eq!(outcome.version, "1.0.0");
    assert_eq!(shop.workshop.take_outcome(), Some(outcome));
    assert_eq!(shop.workshop.take_outcome(), None, "told once");
    assert_eq!(shop.holds(&shop.job.app), "lama");
    assert_eq!(shop.holds(&shop.job.database), "diubah", "the data stays");
    assert_eq!(shop.workshop.way_back("1.1.0"), None, "only once");

    shop.job.task = Task::GoBack { data: true };
    shop.run(true, true);
    assert_eq!(shop.holds(&shop.job.database), "data");
}

#[test]
fn a_version_that_does_not_start_is_undone_with_its_data() {
    let shop = shop();
    let outcome = shop.run(true, false);
    assert_eq!(outcome.version, "1.0.0");
    assert_eq!(outcome.failure, "tidak mau terbuka");
    assert_eq!(shop.said(), "install try restore");
    assert_eq!(shop.holds(&shop.job.app), "lama");
    assert_eq!(shop.holds(&shop.job.database), "data");
}

#[test]
fn a_failed_installer_leaves_the_old_version() {
    let shop = shop();
    assert_eq!(shop.run(false, true).failure, "installer gagal");
    assert_eq!(shop.said(), "install restore");
    assert_eq!(shop.holds(&shop.job.app), "lama");
}

#[test]
fn an_installer_changed_on_the_disk_is_never_run() {
    let shop = shop();
    let Task::Update { installer, release } = &shop.job.task else {
        unreachable!()
    };
    fs::write(installer, "INSTALLER").unwrap();
    assert!(shop.run(true, true).failure.contains("tidak utuh"));
    // Nor one that is genuine but of another version.
    let other = Release::publish("1.0.5", 9, Vec::new(), b"INSTALLER", &shop.key).unwrap();
    fs::write(release, other).unwrap();
    assert!(shop.run(true, true).failure.contains("tidak utuh"));
    let forged = SigningKey::from_bytes(&[8; 32]);
    let forged = Release::publish("1.1.0", 9, Vec::new(), b"INSTALLER", &forged).unwrap();
    fs::write(release, forged).unwrap();
    assert!(shop.run(true, true).failure.contains("tidak sah"));
    assert_eq!(shop.said(), "");
    assert_eq!(shop.holds(&shop.job.app), "lama");
}

#[test]
fn a_program_that_stays_open_is_left_alone() {
    let shop = shop();
    let outcome = shop.workshop.carry_out(
        &shop.job,
        &shop.key.verifying_key(),
        &Hands {
            closed: &|| false,
            install: &|_| unreachable!(),
            try_new: &|| unreachable!(),
            restore: &|_, _| unreachable!(),
        },
    );
    assert_eq!(outcome.version, "1.0.0");
    assert!(outcome.failure.contains("tertutup"));
}

#[test]
fn what_earlier_updates_left_is_removed() {
    let shop = shop();
    let at = |name: &str| shop.workshop.0.join(name);
    let old = [
        "tokari-0.9.0.exe",
        "tokari-pos-0.9.5-setup.exe",
        "sebelum-0.9.5.db",
    ];
    let others = ["catatan.txt", "tokari.db", "sebelum-0.9.5.txt"];
    for name in old.iter().chain(&others) {
        fs::write(at(name), "x").unwrap();
    }
    shop.run(true, true);
    assert!(old.iter().all(|name| !at(name).exists()));
    assert!(others.iter().all(|name| at(name).exists()));
    assert!(shop.job.way.backup.exists() && shop.job.way.old_app.exists());
}

#[test]
fn a_version_found_is_remembered_until_it_is_installed() {
    let shop = shop();
    let trusted = shop.key.verifying_key();
    let kept = |current| shop.workshop.kept_release(current, &trusted);
    assert_eq!(kept("1.0.0"), None);
    let described = Release::publish("1.1.0", 9, Vec::new(), b"x", &shop.key).unwrap();
    let path = shop.workshop.keep_release(&described).unwrap();
    let (release, at) = kept("1.0.0").unwrap();
    assert_eq!((release.version.as_str(), at), ("1.1.0", path.clone()));
    assert_eq!(kept("1.1.0"), None);
    fs::write(&path, "diubah").unwrap();
    assert_eq!(kept("1.0.0"), None);
}

#[test]
fn the_new_version_reports_whether_it_works() {
    let shop = shop();
    assert_eq!(shop.workshop.reported(), None);
    shop.workshop.report(Ok(()));
    assert_eq!(shop.workshop.reported(), Some(Ok(())));
    shop.workshop.report(Err("data rusak"));
    assert_eq!(shop.workshop.reported(), Some(Err("data rusak".into())));
}
