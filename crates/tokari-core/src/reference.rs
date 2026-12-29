//! The catalog of barcodes, as the shop uses it. Trouble with it never stands
//! in the way of a sale.

use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use tokari_catalog::{BUILT_IN, CatalogError, Entry, Manifest, Store, trusted_key};
use tokari_data::{audit, settings};

use crate::{Core, CoreError, Right, Session};

const CHECKS: &str = "catalog_checks";
const LAST_CHECK: &str = "catalog_checked";
const HOURS_BETWEEN: i64 = 24;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogInfo {
    /// Empty when there is no catalog.
    pub version: String,
    pub products: usize,
    /// The version to go back to.
    pub previous: Option<String>,
    /// Tokari may look for updates by itself.
    pub checks: bool,
    pub checked: Option<DateTime<Utc>>,
}

impl From<CatalogError> for CoreError {
    fn from(e: CatalogError) -> Self {
        CoreError::Refused(e.to_string())
    }
}

impl Core {
    /// Opens the catalog kept in `dir`, or puts there the one that came along.
    pub fn open_catalog(&mut self, dir: &Path) -> Result<(), CoreError> {
        let app = env!("CARGO_PKG_VERSION");
        self.set_catalog(Store::open(dir, BUILT_IN, trusted_key()?, app)?);
        Ok(())
    }

    pub fn set_catalog(&mut self, catalog: Store) {
        self.catalog = Some(catalog);
    }

    /// What the catalog calls a barcode. Nothing, if it cannot be read.
    pub fn catalog_entry(&self, code: &str) -> Option<Entry> {
        self.catalog.as_ref()?.find(code).ok()?
    }

    pub fn catalog_search(&self, text: &str, limit: usize) -> Result<Vec<Entry>, CoreError> {
        match &self.catalog {
            Some(catalog) => Ok(catalog.search(text, limit)?),
            None => Ok(Vec::new()),
        }
    }

    pub fn catalog_info(&self) -> Result<CatalogInfo, CoreError> {
        let read = |key| settings::get(self.db.read(), key);
        let info = CatalogInfo {
            checks: read(CHECKS)?.as_deref() == Some("1"),
            checked: read(LAST_CHECK)?.and_then(|t| t.parse().ok()),
            ..CatalogInfo::default()
        };
        let Some(catalog) = &self.catalog else {
            return Ok(info);
        };
        Ok(CatalogInfo {
            version: catalog.version().unwrap_or_default(),
            products: catalog.count()?,
            previous: catalog.previous(),
            ..info
        })
    }

    /// A version that was turned away and is not to come back by itself.
    pub fn catalog_skipped(&self) -> Option<String> {
        self.catalog.as_ref()?.skipped()
    }

    fn catalog_mut(&mut self) -> Result<&mut Store, CoreError> {
        self.catalog
            .as_mut()
            .ok_or(CoreError::InvalidInput("Katalog tidak bisa dibuka."))
    }

    /// Checks a package without installing it.
    pub fn look_at_catalog(&self, file: &[u8]) -> Result<Manifest, CoreError> {
        let catalog = self.catalog.as_ref();
        let catalog = catalog.ok_or(CoreError::InvalidInput("Katalog tidak bisa dibuka."))?;
        Ok(catalog.look_at(file)?)
    }

    /// Installs a package chosen by `s`, or found by Tokari itself.
    pub fn install_catalog(
        &mut self,
        s: Option<&Session>,
        file: &[u8],
    ) -> Result<Manifest, CoreError> {
        if let Some(s) = s {
            self.allow(s, Right::Manage)?;
        }
        let was = self.catalog.as_ref().and_then(Store::version);
        let manifest = self.catalog_mut()?.install(file)?;
        let detail = format!("{} -> {}", was.unwrap_or_default(), manifest.to_version);
        self.note_catalog(s, "catalog.installed", &detail)?;
        Ok(manifest)
    }

    /// Returns the version now in use.
    pub fn roll_back_catalog(&mut self, s: &Session) -> Result<String, CoreError> {
        self.allow(s, Right::Manage)?;
        let version = self.catalog_mut()?.roll_back()?;
        self.note_catalog(Some(s), "catalog.rolled_back", &version)?;
        Ok(version)
    }

    pub fn allow_catalog_checks(&mut self, s: &Session, allowed: bool) -> Result<(), CoreError> {
        self.allow(s, Right::Manage)?;
        let value = if allowed { "1" } else { "0" };
        self.db.write(|c| settings::set(c, CHECKS, value))?;
        self.note_catalog(Some(s), "catalog.checks", value)
    }

    /// Whether it is time for Tokari to look for an update by itself.
    pub fn catalog_check_due(&self) -> Result<bool, CoreError> {
        let info = self.catalog_info()?;
        let now = self.clock.now();
        let recent = info.checked.is_some_and(|at| {
            // One from the future was made with the clock set wrong.
            at <= now && now - at < Duration::hours(HOURS_BETWEEN)
        });
        Ok(info.checks && !info.version.is_empty() && !recent)
    }

    /// Remembers that a look was taken, whatever came of it.
    pub fn catalog_checked(&mut self) -> Result<(), CoreError> {
        let now = self.clock.now().to_rfc3339();
        Ok(self.db.write(|c| settings::set(c, LAST_CHECK, &now))?)
    }

    fn note_catalog(
        &mut self,
        s: Option<&Session>,
        action: &str,
        detail: &str,
    ) -> Result<(), CoreError> {
        let now = self.clock.now();
        let user = s.map(|s| s.user_id.as_str());
        Ok(self
            .db
            .write(|c| audit::append(c, now, user, action, Some(detail)))?)
    }
}
