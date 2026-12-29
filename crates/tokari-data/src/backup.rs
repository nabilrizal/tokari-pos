//! Copies of the database that can be kept elsewhere and brought back.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, MAIN_DB, OpenFlags};

use crate::{DataError, Db, SCHEMA_VERSION, audit, export};

/// Start of every backup file name.
pub const PREFIX: &str = "tokari-backup-";
/// Where a copy that failed its check is left, so it can still be examined.
const FAILED: &str = "gagal-periksa.db";

/// What a backup holds, to show before restoring it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// The `store` setting as stored.
    pub store: Option<String>,
    pub sales: i64,
    /// Time of the latest sale, as stored.
    pub last_sale: Option<String>,
    /// When the copy was made, if it says.
    pub made_at: Option<String>,
}

fn io_error(e: std::io::Error) -> DataError {
    if e.kind() == std::io::ErrorKind::StorageFull {
        DataError::DiskFull
    } else {
        DataError::File(e.to_string())
    }
}

/// `tokari-backup-<id>-<sequence>-<stamp>`. The sequence orders the files, so a
/// PC clock that jumps cannot make a new backup look old.
pub fn file_name(id: &str, sequence: u64, stamp: &str) -> String {
    format!("{PREFIX}{id}-{sequence:06}-{stamp}")
}

/// Sequence and date of a finished backup belonging to `id`.
fn parse<'a>(name: &'a str, id: &str) -> Option<(u64, &'a str)> {
    let rest = name
        .strip_prefix(PREFIX)?
        .strip_prefix(id)?
        .strip_prefix('-')?
        .strip_suffix(".db")?;
    let mut parts = rest.split('-');
    let sequence = parts.next()?.parse().ok()?;
    Some((sequence, parts.next()?))
}

fn names(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect()
}

/// The highest sequence `id` has used in `dir`, or 0.
pub fn highest_sequence(dir: &Path, id: &str) -> u64 {
    names(dir)
        .iter()
        .filter_map(|n| parse(n, id))
        .map(|(sequence, _)| sequence)
        .max()
        .unwrap_or(0)
}

/// Copies `db` to a new `<dir>/<name>.db`, after `check` accepts the copy.
fn write(
    db: &Db,
    dir: &Path,
    name: &str,
    check: impl FnOnce(&Path) -> Result<(), DataError>,
) -> Result<PathBuf, DataError> {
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
        if let Err(e) = check(&part) {
            let kept = dir.join(FAILED);
            let _ = fs::remove_file(&kept);
            let _ = fs::rename(&part, &kept);
            return Err(e);
        }
        fs::rename(&part, &path).map_err(io_error)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written.map(|()| path)
}

/// Writes a backup and checks that it can be read back.
pub fn create(db: &Db, dir: &Path, name: &str) -> Result<PathBuf, DataError> {
    write(db, dir, name, |copy| inspect(copy).map(|_| ()))
}

/// Writes a copy without checking it: for data already known to be damaged,
/// which is still worth keeping.
pub fn copy_unchecked(db: &Db, dir: &Path, name: &str) -> Result<PathBuf, DataError> {
    write(db, dir, name, |_| Ok(()))
}

fn open_read_only(path: &Path) -> Result<Connection, DataError> {
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}

/// Opens a backup read-only and checks that it is a healthy Tokari database
/// this version can use.
pub fn inspect(path: &Path) -> Result<Info, DataError> {
    let conn = open_read_only(path)?;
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
        // 0.2.0 kept only the time of the last backup, which is this one.
        made_at: match crate::settings::get(&conn, "backup_made_at")? {
            Some(at) => Some(at),
            None => crate::settings::get(&conn, "backup_last")?,
        },
    })
}

fn sale_ids(conn: &Connection) -> Result<HashSet<String>, DataError> {
    let mut statement = conn.prepare("SELECT id FROM sale")?;
    let ids = statement.query_map([], |r| r.get(0))?;
    Ok(ids.collect::<Result<_, _>>()?)
}

/// How many sales in `db` are not in the backup at `path`.
pub fn sales_missing_from(db: &Db, path: &Path) -> Result<usize, DataError> {
    let there = sale_ids(&open_read_only(path)?)?;
    Ok(sale_ids(db.read())?.difference(&there).count())
}

/// These say what the program did, or are not finished yet.
const NOT_RECORDS: [&str; 5] = ["setting", "audit_log", "print_job", "draft", "draft_line"];

/// Whether `db` holds more or fewer sales, goods, or money moved than the
/// backup at `path`, which may be of an earlier version.
pub fn records_differ(db: &Db, path: &Path) -> Result<bool, DataError> {
    let there: HashMap<String, i64> = export::counts(&open_read_only(path)?)?
        .into_iter()
        .collect();
    Ok(export::counts(db.read())?.into_iter().any(|(table, rows)| {
        !NOT_RECORDS.contains(&table.as_str()) && there.get(&table).copied().unwrap_or(0) != rows
    }))
}

/// Replaces the contents of `db` with the backup. Save the current data before
/// calling this.
pub fn restore(db: &mut Db, path: &Path) -> Result<(), DataError> {
    inspect(path)?;
    if db.is_at(path) {
        return Err(DataError::File("itu data yang sedang dipakai".into()));
    }
    db.restore_from(path)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    PathBuf::from(name)
}

/// For a database too damaged to open: moves its files into `aside` and puts a
/// copy of the backup in its place.
pub fn replace_damaged(
    live: &Path,
    backup: &Path,
    aside: &Path,
    stamp: &str,
) -> Result<(), DataError> {
    inspect(backup)?;
    fs::create_dir_all(aside).map_err(io_error)?;
    let fresh = with_suffix(live, ".restoring");
    let _ = fs::remove_file(&fresh);
    // Copied through SQLite, not as a file: a source with a -wal beside it
    // would otherwise arrive without its latest data.
    let built = (|| {
        open_read_only(backup)?.backup(MAIN_DB, &fresh, None::<fn(rusqlite::backup::Progress)>)?;
        Connection::open(&fresh)?.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
        inspect(&fresh)?;
        fs::OpenOptions::new()
            .write(true)
            .open(&fresh)
            .and_then(|f| f.sync_all())
            .map_err(io_error)
    })();
    if built.is_err() {
        let _ = fs::remove_file(&fresh);
        return built;
    }
    let damaged = aside.join(format!("rusak-{stamp}.db"));
    let mut moved = Vec::new();
    let result = (|| {
        // The -wal and -shm files belong to the damaged database and would be
        // applied to the restored one if left behind.
        for suffix in ["", "-wal", "-shm"] {
            let from = with_suffix(live, suffix);
            if from.exists() {
                let to = with_suffix(&damaged, suffix);
                fs::rename(&from, &to).map_err(io_error)?;
                moved.push((from, to));
            }
        }
        fs::rename(&fresh, live).map_err(io_error)
    })();
    if result.is_err() {
        for (from, to) in moved {
            let _ = fs::rename(to, from);
        }
        let _ = fs::remove_file(&fresh);
    }
    result
}

/// Deletes backups of `id` in `dir`, keeping the `newest` ones and the last one
/// of each of the latest `days` days. Other files are never touched, and
/// failures are ignored.
pub fn prune(dir: &Path, id: &str, newest: usize, days: usize) {
    let all = names(dir);
    let mut backups: Vec<(u64, &str, &str)> = all
        .iter()
        .filter_map(|n| parse(n, id).map(|(sequence, day)| (sequence, day, n.as_str())))
        .collect();
    backups.sort_unstable_by_key(|b| std::cmp::Reverse(b.0));
    let mut last_of_day = HashMap::new();
    for (sequence, day, _) in &backups {
        if last_of_day.len() < days {
            last_of_day.entry(*day).or_insert(*sequence);
        }
    }
    for (rank, (sequence, day, name)) in backups.iter().enumerate() {
        if rank >= newest && last_of_day.get(day) != Some(sequence) {
            let _ = fs::remove_file(dir.join(name));
        }
    }
    // Left behind by a pulled drive or a power cut.
    let own = format!("{PREFIX}{id}-");
    for name in all
        .iter()
        .filter(|n| n.starts_with(&own) && n.ends_with(".part"))
    {
        let _ = fs::remove_file(dir.join(name));
    }
}
