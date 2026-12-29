//! What the curator does: turning a list into packages.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use crate::package::is_newer;
use crate::{CatalogError, Change, Entry, FORMAT, Manifest, Package, pack};

/// The file that says which packages there are.
pub const INDEX: &str = "indeks.json";
/// Shops further behind than this many versions get the whole catalog.
pub const UPDATES_KEPT: usize = 5;
const CATALOG: &str = "id-retail";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub latest: String,
    /// File name of the whole catalog.
    pub full: String,
    pub updates: Vec<Update>,
}

/// Takes one earlier version to the latest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Update {
    pub from: String,
    pub file: String,
}

fn stopped(entries: &[Entry]) -> u32 {
    entries.iter().filter(|e| e.discontinued).count() as u32
}

/// A package with every product.
pub fn full(
    entries: &[Entry],
    version: &str,
    min_app: &str,
    key: &SigningKey,
) -> Result<Vec<u8>, CatalogError> {
    let manifest = Manifest {
        catalog: CATALOG.into(),
        from_version: None,
        to_version: version.into(),
        schema_version: FORMAT,
        min_app_version: min_app.into(),
        added: entries.len() as u32,
        changed: 0,
        discontinued: stopped(entries),
        products: entries.len() as u32,
        sha256: String::new(),
    };
    let changes: Vec<Change> = entries
        .iter()
        .map(|e| Change::Put(Box::new(e.clone())))
        .collect();
    pack(&manifest, &changes, key)
}

/// A package with only what is different from an earlier whole catalog.
pub fn update(
    earlier: &Package,
    entries: &[Entry],
    version: &str,
    min_app: &str,
    key: &SigningKey,
) -> Result<Vec<u8>, CatalogError> {
    let from = &earlier.manifest.to_version;
    if !is_newer(version, from) {
        return Err(CatalogError::NotNewer(from.clone()));
    }
    let mut old: BTreeMap<&str, &Entry> = earlier
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Put(e) => Some((e.gtin.as_str(), e.as_ref())),
            Change::Drop(_) => None,
        })
        .collect();
    let (mut added, mut changed, mut discontinued) = (0, 0, 0);
    let mut changes = Vec::new();
    for entry in entries {
        let before = old.remove(entry.gtin.as_str());
        if before == Some(entry) {
            continue;
        }
        match before {
            None => added += 1,
            Some(b) if entry.discontinued && !b.discontinued => discontinued += 1,
            Some(_) => changed += 1,
        }
        changes.push(Change::Put(Box::new(entry.clone())));
    }
    changes.extend(old.keys().map(|gtin| Change::Drop(gtin.to_string())));
    let manifest = Manifest {
        catalog: CATALOG.into(),
        from_version: Some(from.clone()),
        to_version: version.into(),
        schema_version: FORMAT,
        min_app_version: min_app.into(),
        added,
        changed,
        discontinued,
        products: entries.len() as u32,
        sha256: String::new(),
    };
    pack(&manifest, &changes, key)
}
