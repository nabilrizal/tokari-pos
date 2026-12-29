//! Only ever asks for files; nothing about the shop is sent.

use std::time::Duration;

use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// A file name that cannot lead anywhere else.
pub fn is_plain(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Fetches over HTTPS, trusting what Windows trusts.
pub struct Fetcher(Agent);

impl Default for Fetcher {
    fn default() -> Self {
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
        Fetcher(Agent::new_with_config(config))
    }
}

impl Fetcher {
    /// Fails if the file is larger than `most` bytes.
    pub fn get(&self, url: &str, most: u64) -> Result<Vec<u8>, String> {
        let failed = |e: ureq::Error| e.to_string();
        self.0
            .get(url)
            .call()
            .map_err(failed)?
            .body_mut()
            .with_config()
            .limit(most)
            .read_to_vec()
            .map_err(failed)
    }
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
