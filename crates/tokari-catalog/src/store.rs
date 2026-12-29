//! The catalog installed on this PC.

use std::fs;
use std::path::{Path, PathBuf};

use ed25519_dalek::VerifyingKey;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params_from_iter};
use tokari_domain::normalize_barcode;

use crate::package::is_newer;
use crate::{
    CatalogError, Change, Entry, FORMAT, MOST_BYTES, Manifest, read_manifest, read_public, unpack,
    version_parts,
};

/// The catalog this program came with.
pub const BUILT_IN: &[u8] = include_bytes!("../bawaan.katalog");
const PUBLIC_KEY: &str = include_str!("../kunci-publik.txt");

const CURRENT: &str = "katalog.db";
const PREVIOUS: &str = "katalog.lama.db";
/// Being built; worth nothing until it has been renamed.
const COMING: &str = "katalog.baru.db";
/// The current one, while it changes places with the previous one.
const ASIDE: &str = "katalog.tukar.db";

const SCHEMA: &str = "
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT, WITHOUT ROWID;
    CREATE TABLE entry (
      gtin TEXT PRIMARY KEY, name TEXT NOT NULL, short_name TEXT NOT NULL,
      brand TEXT NOT NULL, variant TEXT NOT NULL, content TEXT NOT NULL,
      category TEXT NOT NULL, unit TEXT NOT NULL, parent_gtin TEXT NOT NULL,
      per_parent INTEGER NOT NULL, discontinued INTEGER NOT NULL,
      source TEXT NOT NULL, updated TEXT NOT NULL
    ) STRICT, WITHOUT ROWID;";
const COLUMNS: &str = "gtin, name, short_name, brand, variant, content, category, unit,
    parent_gtin, per_parent, discontinued, source, updated";

/// The key whose packages are accepted. Its other half is kept by the owner of
/// the project and is not in the program or its source.
pub fn trusted_key() -> Result<VerifyingKey, CatalogError> {
    read_public(PUBLIC_KEY).ok_or(CatalogError::BadSignature)
}

pub struct Store {
    dir: PathBuf,
    trusted: VerifyingKey,
    /// Version of this program.
    app: String,
    /// Closed only while files change places.
    conn: Option<Connection>,
}

fn from_row(r: &Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        gtin: r.get(0)?,
        name: r.get(1)?,
        short_name: r.get(2)?,
        brand: r.get(3)?,
        variant: r.get(4)?,
        content: r.get(5)?,
        category: r.get(6)?,
        unit: r.get(7)?,
        parent_gtin: r.get(8)?,
        per_parent: r.get(9)?,
        discontinued: r.get(10)?,
        source: r.get(11)?,
        updated: r.get(12)?,
    })
}

fn meta(conn: &Connection, key: &str) -> Result<Option<String>, CatalogError> {
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<(), CatalogError> {
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
        [key, value],
    )?;
    Ok(())
}

/// Opens a catalog that is whole, and never makes an empty one.
fn open_whole(path: &Path) -> Result<Connection, CatalogError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    let version = meta(&conn, "version")?;
    if check != "ok" || version.is_none_or(|v| version_parts(&v).is_none()) {
        return Err(CatalogError::Damaged);
    }
    Ok(conn)
}

fn version_of(path: &Path) -> Option<String> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    meta(&conn, "version").ok()?
}

fn remove(path: &Path) -> Result<(), CatalogError> {
    let journal = PathBuf::from(format!("{}-journal", path.display()));
    for file in [path, &journal] {
        if file.exists() {
            fs::remove_file(file)?;
        }
    }
    Ok(())
}

/// Ends what a power cut interrupted: the version from before is in use again.
fn mend(dir: &Path) -> Result<(), CatalogError> {
    let [current, previous, aside] = [CURRENT, PREVIOUS, ASIDE].map(|n| dir.join(n));
    remove(&dir.join(COMING))?;
    if !current.exists() {
        // Trading places stopped half way; the one put aside was in use.
        if aside.exists() {
            fs::rename(&aside, &current)?;
        } else if previous.exists() {
            fs::rename(&previous, &current)?;
        }
    }
    if aside.exists() {
        if previous.exists() {
            remove(&aside)?;
        } else {
            fs::rename(&aside, &previous)?;
        }
    }
    Ok(())
}

impl Store {
    /// Opens the catalog in `dir`. One that is missing, broken, or older than
    /// `built_in` is replaced by that. `app` is the version of this program.
    pub fn open(
        dir: &Path,
        built_in: &[u8],
        trusted: VerifyingKey,
        app: &str,
    ) -> Result<Store, CatalogError> {
        fs::create_dir_all(dir)?;
        mend(dir)?;
        let mut store = Store {
            dir: dir.into(),
            trusted,
            app: app.into(),
            conn: open_whole(&dir.join(CURRENT)).ok(),
        };
        let own = read_manifest(built_in, &trusted)?;
        let wanted = match store.version() {
            Some(version) => {
                is_newer(&own.to_version, &version)
                    && store.skipped().as_deref() != Some(&own.to_version)
            }
            None => true,
        };
        if wanted && store.install(built_in).is_err() && store.conn.is_none() {
            // Nothing usable is there, so nothing is lost by starting over.
            for name in [CURRENT, PREVIOUS] {
                remove(&dir.join(name))?;
            }
            store.install(built_in)?;
        }
        Ok(store)
    }

    fn conn(&self) -> Result<&Connection, CatalogError> {
        self.conn
            .as_ref()
            .ok_or(CatalogError::Database("tidak ada".into()))
    }

    pub fn version(&self) -> Option<String> {
        meta(self.conn.as_ref()?, "version").ok()?
    }

    /// The version that [`Store::roll_back`] goes to.
    pub fn previous(&self) -> Option<String> {
        version_of(&self.dir.join(PREVIOUS))
    }

    /// A newer version that was turned away by going back.
    pub fn skipped(&self) -> Option<String> {
        meta(self.conn.as_ref()?, "skip").ok()?
    }

    pub fn count(&self) -> Result<usize, CatalogError> {
        let n: i64 = self
            .conn()?
            .query_row("SELECT count(*) FROM entry", [], |r| r.get(0))?;
        Ok(n as usize)
    }

    pub fn find(&self, code: &str) -> Result<Option<Entry>, CatalogError> {
        let Some(code) = normalize_barcode(code) else {
            return Ok(None);
        };
        Ok(self
            .conn()?
            .prepare_cached(&format!("SELECT {COLUMNS} FROM entry WHERE gtin = ?1"))?
            .query_row([code], from_row)
            .optional()?)
    }

    /// Products whose name, brand, or barcode holds every word, by name.
    pub fn search(&self, text: &str, limit: usize) -> Result<Vec<Entry>, CatalogError> {
        let words: Vec<String> = text
            .split_whitespace()
            .map(|w| {
                let w = w.replace('\\', "\\\\");
                format!("%{}%", w.replace('%', "\\%").replace('_', "\\_"))
            })
            .collect();
        let holds = (1..=words.len())
            .map(|n| {
                format!(
                    " AND (name LIKE ?{n} ESCAPE '\\' OR brand LIKE ?{n} ESCAPE '\\'
                      OR gtin LIKE ?{n} ESCAPE '\\')"
                )
            })
            .collect::<String>();
        let mut stmt = self.conn()?.prepare(&format!(
            "SELECT {COLUMNS} FROM entry WHERE 1{holds}
             ORDER BY name COLLATE NOCASE, gtin LIMIT {limit}"
        ))?;
        let rows = stmt.query_map(params_from_iter(words), from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Checks a package against what is installed. Changes nothing.
    pub fn look_at(&self, file: &[u8]) -> Result<Manifest, CatalogError> {
        let manifest = read_manifest(file, &self.trusted)?;
        if manifest.schema_version > FORMAT || is_newer(&manifest.min_app_version, &self.app) {
            return Err(CatalogError::NewerApp(manifest.min_app_version));
        }
        let Some(has) = self.version() else {
            return match &manifest.from_version {
                None => Ok(manifest),
                Some(needs) => Err(CatalogError::WrongBase {
                    needs: needs.clone(),
                    has: "-".into(),
                }),
            };
        };
        if !is_newer(&manifest.to_version, &has) {
            return Err(CatalogError::NotNewer(has));
        }
        match &manifest.from_version {
            Some(needs) if *needs != has => Err(CatalogError::WrongBase {
                needs: needs.clone(),
                has,
            }),
            _ => Ok(manifest),
        }
    }

    /// Installs a package, wholly or not at all. The version until now is kept
    /// for [`Store::roll_back`].
    pub fn install(&mut self, file: &[u8]) -> Result<Manifest, CatalogError> {
        let manifest = self.look_at(file)?;
        let package = unpack(file, &self.trusted)?;
        let coming = self.dir.join(COMING);
        remove(&coming)?;
        if manifest.from_version.is_some() {
            fs::copy(self.dir.join(CURRENT), &coming)?;
        }
        if let Err(e) = build(&coming, &manifest, &package.changes) {
            let _ = remove(&coming);
            return Err(e);
        }
        let [current, previous] = [CURRENT, PREVIOUS].map(|n| self.dir.join(n));
        // Windows does not rename a file that is open.
        self.conn = None;
        let swapped = (|| -> Result<(), CatalogError> {
            if current.exists() {
                fs::rename(&current, &previous)?;
            }
            fs::rename(&coming, &current)?;
            Ok(())
        })();
        self.reopen(swapped)?;
        Ok(manifest)
    }

    /// Back to the version from before, which can itself be undone the same
    /// way. Returns the version now in use.
    pub fn roll_back(&mut self) -> Result<String, CatalogError> {
        let [current, previous, aside] = [CURRENT, PREVIOUS, ASIDE].map(|n| self.dir.join(n));
        let was = self.version();
        // Checked first, so a broken one does not take the place of a good one.
        let earlier = open_whole(&previous).map_err(|_| CatalogError::NoPrevious)?;
        drop(earlier);
        self.conn = None;
        let swapped = (|| -> Result<(), CatalogError> {
            fs::rename(&current, &aside)?;
            fs::rename(&previous, &current)?;
            fs::rename(&aside, &previous)?;
            Ok(())
        })();
        self.reopen(swapped)?;
        // Or the next look for updates would bring it straight back.
        if let Some(was) = was
            && let Ok(conn) = Connection::open(&current)
        {
            let _ = set_meta(&conn, "skip", &was);
        }
        self.version().ok_or(CatalogError::Damaged)
    }

    /// Opens what is in place after files were moved, whether or not that went
    /// well.
    fn reopen(&mut self, moved: Result<(), CatalogError>) -> Result<(), CatalogError> {
        if moved.is_err() {
            mend(&self.dir)?;
        }
        self.conn = Some(open_whole(&self.dir.join(CURRENT))?);
        moved
    }
}

/// Writes the changes into the database at `path`, new or copied, and makes
/// sure that it came out as the curator said.
fn build(path: &Path, manifest: &Manifest, changes: &[Change]) -> Result<(), CatalogError> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    let tx = conn.transaction()?;
    if manifest.from_version.is_none() {
        tx.execute_batch(SCHEMA)?;
    }
    {
        let mut put = tx.prepare(&format!(
            "INSERT OR REPLACE INTO entry ({COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"
        ))?;
        let mut take = tx.prepare("DELETE FROM entry WHERE gtin = ?1")?;
        for change in changes {
            match change {
                Change::Drop(gtin) => {
                    take.execute([gtin])?;
                }
                Change::Put(e) => {
                    e.check().map_err(|_| CatalogError::Damaged)?;
                    put.execute((
                        &e.gtin,
                        &e.name,
                        &e.short_name,
                        &e.brand,
                        &e.variant,
                        &e.content,
                        &e.category,
                        &e.unit,
                        &e.parent_gtin,
                        e.per_parent,
                        e.discontinued,
                        &e.source,
                        &e.updated,
                    ))?;
                }
            }
        }
    }
    tx.execute("DELETE FROM meta", [])?;
    set_meta(&tx, "version", &manifest.to_version)?;
    set_meta(&tx, "catalog", &manifest.catalog)?;
    let products: i64 = tx.query_row("SELECT count(*) FROM entry", [], |r| r.get(0))?;
    if products != i64::from(manifest.products) {
        return Err(CatalogError::Damaged);
    }
    tx.commit()?;
    conn.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// Reads a package from a flash drive, unless it is too large to be one.
pub fn read_file(path: &Path) -> Result<Vec<u8>, CatalogError> {
    if fs::metadata(path)?.len() > MOST_BYTES {
        return Err(CatalogError::NotPackage);
    }
    Ok(fs::read(path)?)
}
