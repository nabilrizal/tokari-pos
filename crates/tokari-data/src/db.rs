use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, TransactionBehavior};
use tokari_domain::DomainError;

pub const SCHEMA_VERSION: i64 = 1;

#[derive(Debug)]
pub enum DataError {
    /// The database was written by a newer version of Tokari.
    NewerSchema(i64),
    Corrupt,
    DiskFull,
    DuplicateBarcode,
    NotFound,
    EmptySale,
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
        self.write(|c| {
            c.execute_batch(include_str!("schema.sql"))?;
            c.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            Ok(())
        })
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
