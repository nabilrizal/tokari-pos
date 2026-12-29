//! Looking for a newer catalog. Only ever asks for files; nothing about the
//! shop is sent.

use std::time::Duration;

use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::package::is_newer;
use crate::{CatalogError, INDEX, Index, MOST_BYTES};

/// Where the packages are published.
pub const HOME: &str =
    "https://raw.githubusercontent.com/nabilrizal/tokari-pos/main/katalog/terbit/";

/// A name that cannot lead anywhere else.
fn is_plain(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn get(agent: &Agent, url: &str, most: u64) -> Result<Vec<u8>, CatalogError> {
    let failed = |e: ureq::Error| CatalogError::NotReachable(e.to_string());
    agent
        .get(url)
        .call()
        .map_err(failed)?
        .body_mut()
        .with_config()
        .limit(most)
        .read_to_vec()
        .map_err(failed)
}

/// The package that takes `current` to the latest version, or `None` if there
/// is nothing newer or only `skip`. It is not checked here.
pub fn newer(
    home: &str,
    current: &str,
    skip: Option<&str>,
) -> Result<Option<Vec<u8>>, CatalogError> {
    let config = Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent("Tokari")
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build();
    let agent = Agent::new_with_config(config);
    let index = get(&agent, &format!("{home}{INDEX}"), 1024 * 1024)?;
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
    get(&agent, &format!("{home}{file}"), MOST_BYTES).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_leads_nowhere_else() {
        assert!(is_plain("id-retail_2026.12.29.katalog"));
        for name in ["", "../x", "a/b", "a\\b", ".x", "http://x", "a b", "a?b"] {
            assert!(!is_plain(name), "{name}");
        }
    }
}
