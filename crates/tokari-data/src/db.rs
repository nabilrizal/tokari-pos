use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior};
use tokari_domain::DomainError;

pub const SCHEMA_VERSION: i64 = 9;

/// Step `n` takes the database from version `n` to `n + 1`.
const MIGRATIONS: [&str; SCHEMA_VERSION as usize] = [
    include_str!("schema.sql"),
    include_str!("schema_v2.sql"),
    include_str!("schema_v3.sql"),
    include_str!("schema_v4.sql"),
    include_str!("schema_v5.sql"),
    include_str!("schema_v6.sql"),
    include_str!("schema_v7.sql"),
    include_str!("schema_v8.sql"),
    include_str!("schema_v9.sql"),
];

#[derive(Debug)]
pub enum DataError {
    /// The database was written by a newer version of Tokari.
    NewerSchema(i64),
    Corrupt,
    DiskFull,
    /// A file could not be read or written.
    File(String),
    DuplicateBarcode,
    NotFound,
    EmptySale,
    /// What was asked no longer fits what is stored, such as goods returned twice.
    Stale,
    Invalid(DomainError),
    Sqlite(rusqlite::Error),
}

impl From<rusqlite::Error> for DataError {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(ErrorCode::DiskFull) => DataError::DiskFull,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => DataError::Corrupt,
            _ => DataError::Sqlite(e),
        }
    }
}

impl From<DomainError> for DataError {
    fn from(e: DomainError) -> Self {
        DataError::Invalid(e)
    }
}

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open(path: &Path) -> Result<Db, DataError> {
        Self::prepare(Connection::open(path)?, Some(path))
    }

    pub fn open_in_memory() -> Result<Db, DataError> {
        Self::prepare(Connection::open_in_memory()?, None)
    }

    /// Runs `f` in an immediate transaction; an error rolls everything back.
    pub fn write<T>(
        &mut self,
        f: impl FnOnce(&Connection) -> Result<T, DataError>,
    ) -> Result<T, DataError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = f(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    /// Whether `path` is the file this database is stored in.
    pub fn is_at(&self, path: &Path) -> bool {
        let own = self.conn.path().filter(|p| !p.is_empty());
        match (own.map(fs::canonicalize), fs::canonicalize(path)) {
            (Some(Ok(own)), Ok(other)) => own == other,
            _ => false,
        }
    }

    /// Overwrites this database with the one at `path`, keeping the same
    /// connection open.
    pub(crate) fn restore_from(&mut self, path: &Path) -> Result<(), DataError> {
        // Read-only, so a file that has just vanished is an error and is not
        // created empty and copied over the shop.
        let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: i64 = source.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        // A backup from an older version is brought up to date on the side, so
        // that one that cannot be leaves this database as it was.
        let source = if version < SCHEMA_VERSION {
            let mut upgraded = Db {
                conn: Connection::open_in_memory()?,
            };
            copy_all(&source, &mut upgraded.conn)?;
            upgraded.apply_migrations(version)?;
            upgraded.conn
        } else {
            source
        };
        copy_all(&source, &mut self.conn)?;

        // The copy brought the backup's journal mode with it. Failing to set it
        // is not a failed restore; the next open sets it again.
        let _ = self
            .conn
            .query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));

        Ok(())
    }

    pub fn read(&self) -> &Connection {
        &self.conn
    }

    fn prepare(conn: Connection, path: Option<&Path>) -> Result<Db, DataError> {
        conn.busy_timeout(Duration::from_secs(5))?;
        // Everything up to the version check only reads, so a damaged or newer
        // file is left exactly as it was.
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(DataError::NewerSchema(version));
        }
        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(DataError::Corrupt);
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let mut db = Db { conn };
        if version < SCHEMA_VERSION {
            db.migrate(path, version)?;
        }
        Ok(db)
    }

    fn migrate(&mut self, path: Option<&Path>, from: i64) -> Result<(), DataError> {
        let tables: i64 = self.conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
            [],
            |r| r.get(0),
        )?;
        if let Some(path) = path.filter(|_| tables > 0) {
            self.conn.backup(
                "main",
                backup_path(path, from),
                None::<fn(rusqlite::backup::Progress)>,
            )?;
        }
        self.apply_migrations(from)
    }

    /// Foreign keys are off meanwhile, as SQLite asks for when a table that
    /// others point to is built again, and checked before anything is kept.
    fn apply_migrations(&mut self, from: i64) -> Result<(), DataError> {
        self.conn.pragma_update(None, "foreign_keys", false)?;
        let done = self.write(|c| {
            for step in &MIGRATIONS[from.max(0) as usize..] {
                c.execute_batch(step)?;
            }
            let broken: i64 =
                c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                    r.get(0)
                })?;
            if broken > 0 {
                return Err(DataError::Corrupt);
            }
            c.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            Ok(())
        });
        self.conn.pragma_update(None, "foreign_keys", true)?;
        done
    }
}

/// First free `<db>.bak-v<from>` name, so an earlier backup is never overwritten.
fn backup_path(db: &Path, from: i64) -> PathBuf {
    let base = format!("{}.bak-v{from}", db.display());
    let mut candidate = PathBuf::from(&base);
    let mut n = 1;
    while candidate.exists() {
        n += 1;
        candidate = PathBuf::from(format!("{base}-{n}"));
    }
    candidate
}

fn copy_all(from: &Connection, to: &mut Connection) -> Result<(), DataError> {
    if Backup::new(from, to)?.step(-1)? != StepResult::Done {
        return Err(DataError::File("database sedang dipakai".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restoring_a_file_that_is_gone_changes_nothing() {
        let mut db = Db::open_in_memory().unwrap();
        crate::settings::set(db.read(), "store", "mine").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone.db");
        assert!(db.restore_from(&gone).is_err());
        assert!(!gone.exists());
        assert_eq!(
            crate::settings::get(db.read(), "store").unwrap().as_deref(),
            Some("mine")
        );
    }
}
