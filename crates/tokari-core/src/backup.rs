use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use tokari_data::{DataError, audit, backup, drafts, sales, settings};

use crate::{Core, CoreError, Right, Session};

/// Kept regardless of age.
const NEWEST: usize = 10;
/// The last backup of each of this many days is kept too.
const DAYS: usize = 14;
const EVERY_HOURS: i64 = 4;

const FOLDER: &str = "backup_folder";
/// Contents of the marker file that shows the folder is the one that was chosen.
const TOKEN: &str = "backup_token";
/// Names this installation's files, so it never deletes another's.
const ID: &str = "backup_id";
const LOCAL_LAST: &str = "backup_last";
const LOCAL_ERROR: &str = "backup_local_error";
const EXTERNAL_LAST: &str = "backup_external_last";
const EXTERNAL_ERROR: &str = "backup_external_error";
/// Written into the data before copying, so a copy knows when it was made.
const MADE_AT: &str = "backup_made_at";
/// These describe this PC, so a restore does not replace them.
const THIS_PC: [&str; 8] = [
    FOLDER,
    TOKEN,
    ID,
    LOCAL_LAST,
    LOCAL_ERROR,
    EXTERNAL_LAST,
    EXTERNAL_ERROR,
    MADE_AT,
];
const MARKER: &str = "tokari-folder.id";

#[derive(Debug, Clone)]
pub struct BackupReport {
    /// The copy on this PC, or why there is none.
    pub local: Result<PathBuf, String>,
    /// The same for the chosen folder; `None` when no folder is chosen.
    pub external: Option<Result<PathBuf, String>>,
}

#[derive(Debug, Clone, Default)]
pub struct BackupStatus {
    pub folder: Option<String>,
    pub local_last: Option<DateTime<Utc>>,
    pub local_error: Option<String>,
    /// Last copy that reached the chosen folder.
    pub external_last: Option<DateTime<Utc>>,
    pub external_error: Option<String>,
}

/// What restoring a file would do.
#[derive(Debug, Clone)]
pub struct RestorePreview {
    /// The `store` setting inside the file.
    pub store: Option<String>,
    pub sales: i64,
    pub last_sale: Option<DateTime<Utc>>,
    pub made_at: Option<DateTime<Utc>>,
    /// `None` when the current data cannot be read.
    pub current_sales: Option<i64>,
    /// Sales saved now that the file does not have.
    pub lost: Option<usize>,
}

fn describe(e: DataError) -> String {
    match e {
        DataError::DiskFull => "penyimpanan penuh".into(),
        DataError::File(cause) => cause,
        DataError::Corrupt => "data gagal diperiksa".into(),
        DataError::NewerSchema(_) => "dibuat oleh Tokari yang lebih baru".into(),
        _ => "tidak bisa ditulis, periksa apakah disk masih terpasang".into(),
    }
}

fn parse_time(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

fn random_id() -> Result<String, CoreError> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes)
        .map_err(|_| CoreError::InvalidInput("Backup tidak bisa disiapkan."))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn read_marker(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(MARKER)).ok()?;
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

/// The folder's marker, writing one if it has none. A folder already shared
/// with another installation keeps its marker.
fn mark(dir: &Path) -> Result<String, CoreError> {
    if let Some(token) = read_marker(dir) {
        return Ok(token);
    }
    let token = random_id()?;
    fs::write(dir.join(MARKER), &token)
        .map_err(|e| CoreError::File(format!("folder tidak bisa ditulis: {e}")))?;
    Ok(token)
}

impl Core {
    fn text(&self, key: &str) -> Result<Option<String>, CoreError> {
        Ok(settings::get(self.db.read(), key)?.filter(|v| !v.is_empty()))
    }

    /// Bookkeeping about a backup must not stop the backup: a full disk fails
    /// here first.
    fn note(&mut self, key: &str, value: &str) {
        let _ = self.db.write(|c| settings::set(c, key, value));
    }

    /// The folder the user picked for a second copy.
    pub fn backup_folder(&self) -> Result<Option<String>, CoreError> {
        self.text(FOLDER)
    }

    pub fn set_backup_folder(
        &mut self,
        s: &Session,
        folder: Option<String>,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::Manage)?;
        let folder = folder.unwrap_or_default();
        let token = if folder.is_empty() {
            String::new()
        } else if Path::new(&folder).is_dir() {
            mark(Path::new(&folder))?
        } else {
            return Err(CoreError::File("folder tidak ditemukan".into()));
        };
        let now = self.clock.now();
        self.db.write(|c| {
            settings::set(c, FOLDER, &folder)?;
            settings::set(c, TOKEN, &token)?;
            settings::set(c, EXTERNAL_LAST, "")?;
            settings::set(c, EXTERNAL_ERROR, "")?;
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

    pub fn backup_status(&self) -> Result<BackupStatus, CoreError> {
        Ok(BackupStatus {
            folder: self.text(FOLDER)?,
            local_last: self.text(LOCAL_LAST)?.and_then(|t| parse_time(&t)),
            local_error: self.text(LOCAL_ERROR)?,
            external_last: self.text(EXTERNAL_LAST)?.and_then(|t| parse_time(&t)),
            external_error: self.text(EXTERNAL_ERROR)?,
        })
    }

    /// Whether four hours have passed, the clock no longer makes sense, or the
    /// chosen folder has never had a copy.
    pub fn backup_due(&self) -> Result<bool, CoreError> {
        if self.practice || self.needs_setup()? {
            return Ok(false);
        }
        let now = self.clock.now();
        let status = self.backup_status()?;
        let stale = status
            .local_last
            .is_none_or(|last| last > now || now - last >= Duration::hours(EVERY_HOURS));
        let untried = status.folder.is_some()
            && status.external_last.is_none()
            && status.external_error.is_none();
        Ok(stale || untried)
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

    fn backup_id(&mut self) -> Result<String, CoreError> {
        if let Some(id) = self.text(ID)? {
            return Ok(id);
        }
        let id = random_id()?;
        self.note(ID, &id);
        Ok(id)
    }

    fn copy_to_folder(&mut self, folder: &str, name: &str, id: &str) -> Result<PathBuf, String> {
        let dir = Path::new(folder);
        // A missing folder usually means the drive is unplugged.
        if !dir.is_dir() {
            return Err("folder tidak ditemukan".into());
        }
        let expected = self.text(TOKEN).ok().flatten();
        match expected {
            // Chosen by 0.2.0, which did not mark folders.
            None => {
                let token = mark(dir).map_err(|_| "folder tidak bisa ditulis".to_string())?;
                self.note(TOKEN, &token);
            }
            Some(token) if read_marker(dir) != Some(token.clone()) => {
                return Err("ini bukan folder yang dipilih, pilih lagi bila memang ganti".into());
            }
            Some(_) => {}
        }
        let path = backup::create(&self.db, dir, name).map_err(describe)?;
        backup::prune(dir, id, NEWEST, DAYS);
        Ok(path)
    }

    /// Copies the data into `local`, and into the chosen folder if there is
    /// one. Each copy is attempted whatever happens to the other.
    pub fn backup_now(&mut self, local: &Path) -> Result<BackupReport, CoreError> {
        self.not_in_practice()?;
        let id = self.backup_id()?;
        let folder = self.backup_folder()?;
        // Counted from the files, so it keeps rising even after a restore.
        let sequence = backup::highest_sequence(local, &id).max(
            folder
                .as_deref()
                .map_or(0, |f| backup::highest_sequence(Path::new(f), &id)),
        ) + 1;
        let name = backup::file_name(&id, sequence, &self.stamp());
        let now = self.clock.now().to_rfc3339();
        self.note(MADE_AT, &now);

        let local_copy = backup::create(&self.db, local, &name).map_err(describe);
        match &local_copy {
            Ok(_) => {
                backup::prune(local, &id, NEWEST, DAYS);
                self.note(LOCAL_LAST, &now);
                self.note(LOCAL_ERROR, "");
            }
            Err(cause) => self.note(LOCAL_ERROR, cause),
        }
        let external = folder.map(|folder| {
            let result = self.copy_to_folder(&folder, &name, &id);
            match &result {
                Ok(_) => {
                    self.note(EXTERNAL_LAST, &now);
                    self.note(EXTERNAL_ERROR, "");
                }
                Err(cause) => self.note(EXTERNAL_ERROR, cause),
            }
            result
        });
        Ok(BackupReport {
            local: local_copy,
            external,
        })
    }

    pub fn preview_restore(&self, file: &Path) -> Result<RestorePreview, CoreError> {
        if self.db.is_at(file) {
            return Err(CoreError::File("itu data yang sedang dipakai".into()));
        }
        let info = backup::inspect(file)?;
        let fresh = self.needs_setup()?;
        Ok(RestorePreview {
            store: info.store,
            sales: info.sales,
            last_sale: info.last_sale.as_deref().and_then(parse_time),
            made_at: info.made_at.as_deref().and_then(parse_time),
            // Damage in the current data is no reason to refuse the backup.
            current_sales: if fresh {
                Some(0)
            } else {
                sales::count(self.db.read()).ok()
            },
            lost: if fresh {
                Some(0)
            } else {
                backup::sales_missing_from(&self.db, file).ok()
            },
        })
    }

    /// Replaces the shop's data with a backup. The data being replaced is first
    /// copied into `local`. A PC that has no shop yet needs no session.
    ///
    /// An error means nothing was replaced. A returned message means the data
    /// was replaced but something after it failed.
    pub fn restore(
        &mut self,
        session: Option<&Session>,
        file: &Path,
        local: &Path,
    ) -> Result<Option<String>, CoreError> {
        self.not_in_practice()?;
        let fresh = self.needs_setup()?;
        match session {
            Some(s) if !fresh => {
                self.allow(s, Right::Manage)?;
            }
            None if !fresh => {
                return Err(CoreError::InvalidInput("Masuk dulu untuk memulihkan data."));
            }
            _ => {}
        }
        backup::inspect(file)?;
        let mut kept = Vec::new();
        for key in THIS_PC {
            kept.push((key, settings::get(self.db.read(), key)?.unwrap_or_default()));
        }
        if !fresh {
            let stamp = self.stamp();
            // Damaged data is the reason to restore, so failing the check must
            // not stop one; keeping no copy at all must.
            if backup::create(&self.db, local, &format!("sebelum-pulih-{stamp}")).is_err() {
                backup::copy_unchecked(&self.db, local, &format!("rusak-{stamp}"))?;
            }
        }
        backup::restore(&mut self.db, file)?;
        let now = self.clock.now();
        let from = file.file_name().map(|n| n.to_string_lossy().into_owned());
        let after = self.db.write(|c| {
            for (key, value) in &kept {
                settings::set(c, key, value)?;
            }
            // The note open when the copy was made is long finished.
            drafts::clear_open(c)?;
            sales::fail_pending_jobs(c)?;
            audit::append(c, now, None, "backup.restored", from.as_deref())
        });
        Ok(after.err().map(describe))
    }
}
