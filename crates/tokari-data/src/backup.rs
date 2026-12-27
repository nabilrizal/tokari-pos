//! Copies of the database that can be kept elsewhere and brought back.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, MAIN_DB, OpenFlags};

use crate::{DataError, Db, SCHEMA_VERSION, audit};

/// Prefix of the files [`prune`] may delete.
pub const PREFIX: &str = "tokari-backup-";

/// What a backup holds, to show before restoring it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// The `store` setting as stored.
    pub store: Option<String>,
    pub sales: i64,
    /// Time of the latest sale, as stored.
    pub last_sale: Option<String>,
}

fn io_error(e: std::io::Error) -> DataError {
    if e.kind() == std::io::ErrorKind::StorageFull {
        DataError::DiskFull
    } else {
        DataError::File(e.to_string())
    }
}

/// Writes `<dir>/<name>.db`, numbered if that exists, and checks that it can be
/// read back. A file that fails the check is removed.
pub fn create(db: &Db, dir: &Path, name: &str) -> Result<PathBuf, DataError> {
    fs::create_dir_all(dir).map_err(io_error)?;
    let mut path = dir.join(format!("{name}.db"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{name}-{n}.db"));
    }
    // Written under another name, so a pulled flash drive leaves no file that
    // looks like a finished backup.
    let part = path.with_extension("part");
    let _ = fs::remove_file(&part);
    let written = (|| {
        db.read()
            .backup(MAIN_DB, &part, None::<fn(rusqlite::backup::Progress)>)?;
        // One self-contained file, without -wal and -shm beside it.
        Connection::open(&part)?.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
        inspect(&part)?;
        fs::rename(&part, &path).map_err(io_error)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written.map(|()| path)
}

/// Opens a backup read-only and checks that it is a healthy Tokari database
/// this version can use.
pub fn inspect(path: &Path) -> Result<Info, DataError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(DataError::NewerSchema(version));
    }
    if version < 1 {
        return Err(DataError::Corrupt);
    }
    let health: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if health != "ok" || audit::verify(&conn).is_err() {
        return Err(DataError::Corrupt);
    }
    let users: i64 = conn.query_row("SELECT count(*) FROM user", [], |r| r.get(0))?;
    if users == 0 {
        return Err(DataError::Corrupt);
    }
    let (sales, last_sale) =
        conn.query_row("SELECT count(*), max(created_at) FROM sale", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    Ok(Info {
        store: crate::settings::get(&conn, "store")?,
        sales,
        last_sale,
    })
}

/// Replaces the contents of `db` with the backup. Check and save the current
/// data before calling this.
pub fn restore(db: &mut Db, path: &Path) -> Result<(), DataError> {
    inspect(path)?;
    if db.is_at(path) {
        return Err(DataError::File("itu data yang sedang dipakai".into()));
    }
    db.restore_from(path)
}

/// Deletes the oldest backups in `dir`, keeping `keep`. Only files named by
/// this program are touched, and failures are ignored.
pub fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with(PREFIX) && n.ends_with(".db"))
        .collect();
    // The time is in the name, so name order is age order.
    names.sort();
    let extra = names.len().saturating_sub(keep);
    for name in &names[..extra] {
        let _ = fs::remove_file(dir.join(name));
    }
}
