use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use tokari_data::{DataError, audit, backup, sales, settings};

use crate::{Core, CoreError, Session};

const KEEP: usize = 14;
const EVERY_HOURS: i64 = 4;
const FOLDER: &str = "backup_folder";
const LAST: &str = "backup_last";

#[derive(Debug, Clone)]
pub struct BackupReport {
    /// The copy on this PC.
    pub local: PathBuf,
    /// Why the chosen folder did not get its copy.
    pub external_error: Option<String>,
}

fn describe(e: DataError) -> String {
    match e {
        DataError::DiskFull => "penyimpanan penuh".into(),
        DataError::File(cause) => cause,
        other => format!("{other:?}"),
    }
}

impl Core {
    /// The folder the user picked for a second copy.
    pub fn backup_folder(&self) -> Result<Option<String>, CoreError> {
        Ok(settings::get(self.db.read(), FOLDER)?.filter(|f| !f.is_empty()))
    }

    pub fn set_backup_folder(
        &mut self,
        s: &Session,
        folder: Option<String>,
    ) -> Result<(), CoreError> {
        let folder = folder.unwrap_or_default();
        let now = self.clock.now();
        self.db.write(|c| {
            settings::set(c, FOLDER, &folder)?;
            audit::append(
                c,
                now,
                Some(&s.user_id),
                "settings.changed",
                Some("backup folder"),
            )
        })?;
        Ok(())
    }

    pub fn last_backup(&self) -> Result<Option<DateTime<Utc>>, CoreError> {
        Ok(settings::get(self.db.read(), LAST)?
            .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
            .map(|t| t.with_timezone(&Utc)))
    }

    /// Whether four hours have passed, or the clock no longer makes sense.
    pub fn backup_due(&self) -> Result<bool, CoreError> {
        if self.needs_setup()? {
            return Ok(false);
        }
        let now = self.clock.now();
        Ok(self
            .last_backup()?
            .is_none_or(|last| last > now || now - last >= Duration::hours(EVERY_HOURS)))
    }

    /// `at` as the shop would read it.
    pub fn local_time(&self, at: DateTime<Utc>) -> String {
        self.clock.local(at).format("%d/%m/%Y %H:%M").to_string()
    }

    fn stamp(&self) -> String {
        self.clock
            .local(self.clock.now())
            .format("%Y%m%d-%H%M%S")
            .to_string()
    }

    /// Copies the data into `local`, and into the chosen folder if there is one.
    pub fn backup_now(&mut self, local: &Path) -> Result<BackupReport, CoreError> {
        let name = format!("{}{}", backup::PREFIX, self.stamp());
        // Recorded first, so that the copies know when they were made.
        let now = self.clock.now().to_rfc3339();
        let previous = settings::get(self.db.read(), LAST)?.unwrap_or_default();
        self.db.write(|c| settings::set(c, LAST, &now))?;
        let path = match backup::create(&self.db, local, &name) {
            Ok(path) => path,
            Err(e) => {
                self.db.write(|c| settings::set(c, LAST, &previous))?;
                return Err(e.into());
            }
        };
        backup::prune(local, KEEP);
        let external_error = self.backup_folder()?.and_then(|folder| {
            let dir = Path::new(&folder);
            // A missing folder usually means the drive is unplugged.
            let result = if dir.is_dir() {
                backup::create(&self.db, dir, &name).map_err(describe)
            } else {
                Err("folder tidak ditemukan".into())
            };
            match result {
                Ok(_) => {
                    backup::prune(dir, KEEP);
                    None
                }
                Err(cause) => Some(format!("{folder}: {cause}")),
            }
        });
        Ok(BackupReport {
            local: path,
            external_error,
        })
    }

    /// Replaces the shop's data with a backup. The data being replaced is first
    /// copied into `local`. A PC that has no shop yet needs no session.
    pub fn restore(
        &mut self,
        session: Option<&Session>,
        file: &Path,
        local: &Path,
    ) -> Result<(), CoreError> {
        let fresh = self.needs_setup()?;
        if !fresh && session.is_none() {
            return Err(CoreError::InvalidInput("Masuk dulu untuk memulihkan data."));
        }
        backup::inspect(file)?;
        let folder = self.backup_folder()?;
        if !fresh {
            let name = format!("sebelum-pulih-{}", self.stamp());
            backup::create(&self.db, local, &name)?;
        }
        backup::restore(&mut self.db, file)?;
        let now = self.clock.now();
        let from = file.file_name().map(|n| n.to_string_lossy().into_owned());
        self.db.write(|c| {
            // The folder belongs to this PC, not to the data.
            if let Some(folder) = &folder {
                settings::set(c, FOLDER, folder)?;
            }
            sales::fail_pending_jobs(c)?;
            audit::append(c, now, None, "backup.restored", from.as_deref())
        })?;
        Ok(())
    }
}
