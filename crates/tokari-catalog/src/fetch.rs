//! Looking for a newer catalog.

use tokari_signed::{Fetcher, is_newer, is_plain};

use crate::{CatalogError, INDEX, Index, MOST_BYTES};

/// Where the packages are published.
pub const HOME: &str =
    "https://raw.githubusercontent.com/nabilrizal/tokari-pos/main/katalog/terbit/";

/// The package that takes `current` to the latest version, or `None` if there
/// is nothing newer or only `skip`. It is not checked here.
pub fn newer(
    home: &str,
    current: &str,
    skip: Option<&str>,
) -> Result<Option<Vec<u8>>, CatalogError> {
    let fetcher = Fetcher::default();
    let get = |url: String, most| fetcher.get(&url, most).map_err(CatalogError::NotReachable);
    let index = get(format!("{home}{INDEX}"), 1024 * 1024)?;
    let odd = || CatalogError::NotReachable("daftar paket tidak terbaca".into());
    let index: Index = serde_json::from_slice(&index).map_err(|_| odd())?;
    if !is_newer(&index.latest, current) || skip == Some(&index.latest) {
        return Ok(None);
    }
    let update = index.updates.iter().find(|u| u.from == current);
    let file = update.map_or(&index.full, |u| &u.file);
    if !is_plain(file) {
        return Err(odd());
    }
    get(format!("{home}{file}"), MOST_BYTES).map(Some)
}
