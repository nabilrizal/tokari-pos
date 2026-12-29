//! Replacing the program. A copy of the old one does this while the program
//! itself is closed, so that something is left to go back to.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokari_signed::{VerifyingKey, is_newer, version_parts};

use crate::{Release, UpdateError};

const JOB: &str = "tugas.json";
const WAY_BACK: &str = "kembali.json";
const OUTCOME: &str = "hasil.json";
const STARTED: &str = "berhasil.txt";
const FAILED: &str = "gagal.txt";
/// The copy that does the work.
const HELPER: &str = "pemasang.exe";
/// The signed description of the version that was found.
const RELEASE: &str = "tersedia.tokari";

/// The version before this one, for as long as it can be brought back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WayBack {
    pub from: String,
    pub to: String,
    pub old_app: PathBuf,
    /// The database as it was, made just before.
    pub backup: PathBuf,
    /// The new version stores data differently, so the old one cannot read it.
    pub schema_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Task {
    /// Holds the installer and the signed description of it.
    Update {
        installer: PathBuf,
        release: PathBuf,
    },
    /// Holds whether the database goes back as well.
    GoBack { data: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub task: Task,
    pub way: WayBack,
    /// The installed program.
    pub app: PathBuf,
    pub database: PathBuf,
}

/// How it went. Told when the program next opens, except for an update that
/// worked: the new version is open by then and says so itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub version: String,
    /// Why the update was undone; empty if all is well.
    pub failure: String,
}

/// What the work needs from outside, so that it can be tested without
/// installing anything.
pub struct Hands<'a> {
    /// Waits until the program has closed. `false` if it does not.
    pub closed: &'a dyn Fn() -> bool,
    /// Runs the installer and waits for it.
    pub install: &'a dyn Fn(&Path) -> Result<(), String>,
    /// Opens the new version and waits until it says it works.
    pub try_new: &'a dyn Fn() -> Result<(), String>,
    /// Puts the backup in place of the database.
    pub restore: &'a dyn Fn(&Path, &Path) -> Result<(), String>,
}

fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), UpdateError> {
    let text = serde_json::to_vec_pretty(value).map_err(|e| UpdateError::File(e.to_string()))?;
    let part = path.with_extension("part");
    fs::write(&part, text)?;
    Ok(fs::rename(part, path)?)
}

fn load<T: for<'a> Deserialize<'a>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// The folder all of this happens in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workshop(pub PathBuf);

impl Workshop {
    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// Copies the running program out of the way and writes down what to do.
    /// Returns the copy, to be started with the job.
    pub fn prepare(&self, running: &Path, job: &Job) -> Result<(PathBuf, PathBuf), UpdateError> {
        fs::create_dir_all(&self.0)?;
        for old in [STARTED, FAILED, OUTCOME] {
            let _ = fs::remove_file(self.at(old));
        }
        let helper = self.at(HELPER);
        fs::copy(running, &helper)?;
        if let Task::Update { installer, .. } = &job.task {
            self.tidy(&[installer, &job.way.old_app, &job.way.backup]);
            fs::copy(running, &job.way.old_app)?;
            save(&self.at(WAY_BACK), &job.way)?;
        }
        let path = self.at(JOB);
        save(&path, job)?;
        Ok((helper, path))
    }

    /// Removes what earlier updates left, except `needed`.
    fn tidy(&self, needed: &[&PathBuf]) {
        let Ok(found) = fs::read_dir(&self.0) else {
            return;
        };
        for path in found.flatten().map(|entry| entry.path()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let ours = (name.starts_with("tokari-") && name.ends_with(".exe"))
                || (name.starts_with("sebelum-") && name.ends_with(".db"));
            if ours && !needed.contains(&&path) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// Where the old program is kept.
    pub fn old_app(&self, version: &str) -> PathBuf {
        self.at(&format!("tokari-{version}.exe"))
    }

    /// Remembers the version that was found, by its signed description.
    pub fn keep_release(&self, described: &[u8]) -> Result<PathBuf, UpdateError> {
        fs::create_dir_all(&self.0)?;
        fs::write(self.at(RELEASE), described)?;
        Ok(self.at(RELEASE))
    }

    /// The version found before, with the file that describes it, as long as
    /// `current` is older.
    pub fn kept_release(
        &self,
        current: &str,
        trusted: &VerifyingKey,
    ) -> Option<(Release, PathBuf)> {
        let path = self.at(RELEASE);
        let release = Release::read(&fs::read(&path).ok()?, trusted).ok()?;
        is_newer(&release.version, current).then_some((release, path))
    }

    /// The version `current` replaced, if it can still be brought back.
    pub fn way_back(&self, current: &str) -> Option<WayBack> {
        load(&self.at(WAY_BACK)).filter(|w: &WayBack| w.to == current && w.old_app.is_file())
    }

    /// Said by a version that was opened to see whether it works.
    pub fn report(&self, result: Result<(), &str>) {
        // Whoever waits for this sees its absence as a failure.
        let _ = match result {
            Ok(()) => fs::write(self.at(STARTED), ""),
            Err(why) => fs::write(self.at(FAILED), why),
        };
    }

    /// What the version being tried has said so far.
    pub fn reported(&self) -> Option<Result<(), String>> {
        if let Ok(why) = fs::read_to_string(self.at(FAILED)) {
            return Some(Err(why));
        }
        self.at(STARTED).is_file().then_some(Ok(()))
    }

    /// What the last change of versions came to, if it still has to be told.
    pub fn take_outcome(&self) -> Option<Outcome> {
        let path = self.at(OUTCOME);
        let outcome = load(&path);
        let _ = fs::remove_file(path);
        outcome
    }

    pub fn read_job(path: &Path) -> Option<Job> {
        load(path).filter(|j: &Job| {
            version_parts(&j.way.from).is_some() && version_parts(&j.way.to).is_some()
        })
    }

    /// Does the job and returns how it went. Whatever happens, a program that
    /// works is in place at the end if there was one before.
    pub fn carry_out(&self, job: &Job, trusted: &VerifyingKey, hands: &Hands) -> Outcome {
        let _ = fs::remove_file(self.at(JOB));
        let outcome = match &job.task {
            Task::Update { installer, release } => {
                match self.update(job, installer, release, trusted, hands) {
                    Ok(()) => {
                        let _ = fs::remove_file(installer);
                        Outcome {
                            version: job.way.to.clone(),
                            failure: String::new(),
                        }
                    }
                    Err(failure) => Outcome {
                        version: job.way.from.clone(),
                        failure,
                    },
                }
            }
            Task::GoBack { data } => match self.go_back(job, *data, hands) {
                Ok(()) => Outcome {
                    version: job.way.from.clone(),
                    failure: String::new(),
                },
                Err(failure) => Outcome {
                    version: job.way.to.clone(),
                    failure,
                },
            },
        };
        if !outcome.failure.is_empty() || matches!(job.task, Task::GoBack { .. }) {
            let _ = save(&self.at(OUTCOME), &outcome);
        }
        outcome
    }

    fn update(
        &self,
        job: &Job,
        installer: &Path,
        release: &Path,
        trusted: &VerifyingKey,
        hands: &Hands,
    ) -> Result<(), String> {
        if !(hands.closed)() {
            return Err("Tokari tidak mau tertutup".into());
        }
        // Looked at again: it has been lying on the disk since it was fetched.
        let text = |e: UpdateError| e.to_string();
        let described = fs::read(release).map_err(|e| text(e.into()))?;
        let release = Release::read(&described, trusted).map_err(text)?;
        let bytes = fs::read(installer).map_err(|e| text(e.into()))?;
        if release.version != job.way.to || !release.matches(&bytes) {
            return Err(text(UpdateError::Damaged));
        }
        let tried = (hands.install)(installer).and_then(|()| (hands.try_new)());
        let Err(why) = tried else {
            return Ok(());
        };
        let undone = self.put_back(job, true, hands);
        match undone {
            Ok(()) => Err(why),
            Err(also) => Err(format!("{why}. {also}")),
        }
    }

    fn go_back(&self, job: &Job, data: bool, hands: &Hands) -> Result<(), String> {
        if !(hands.closed)() {
            return Err("Tokari tidak mau tertutup".into());
        }
        self.put_back(job, data, hands)?;
        let _ = fs::remove_file(self.at(WAY_BACK));
        Ok(())
    }

    fn put_back(&self, job: &Job, data: bool, hands: &Hands) -> Result<(), String> {
        if data {
            (hands.restore)(&job.database, &job.way.backup)
                .map_err(|e| format!("Data tidak bisa dikembalikan: {e}"))?;
        }
        replace(&job.app, &job.way.old_app)
            .map_err(|e| format!("Versi lama tidak bisa dikembalikan: {e}"))
    }
}

/// Puts a copy of `with` at `path`. A cut in between leaves one of the two.
fn replace(path: &Path, with: &Path) -> std::io::Result<()> {
    let part = path.with_extension("part");
    fs::copy(with, &part)?;
    fs::rename(&part, path).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })
}
