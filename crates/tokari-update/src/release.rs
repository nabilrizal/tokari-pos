use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokari_signed::{
    Fetcher, SealError, SigningKey, VerifyingKey, hex, is_newer, is_plain, read_public, seal,
    unseal, version_parts,
};

use crate::UpdateError;

const OPENING: &str = "TOKARI-RILIS 1";
/// Name of the file that describes the latest version.
pub const LATEST: &str = "terbaru.tokari";
/// An installer larger than this is not fetched.
const MOST_BYTES: u64 = 200 * 1024 * 1024;

/// Whose releases are installed. Not the key of the catalog, so that whoever
/// holds that one cannot replace the program.
const PUBLIC_KEY: &str = include_str!("../kunci-publik.txt");

pub fn trusted_key() -> Result<VerifyingKey, UpdateError> {
    read_public(PUBLIC_KEY).ok_or(UpdateError::BadSignature)
}

/// Where to look. Whatever comes from there is worth nothing without the
/// signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sources {
    /// Holds [`LATEST`].
    pub news: String,
    /// Holds a folder per version, with its installer.
    pub installers: String,
}

impl Default for Sources {
    fn default() -> Self {
        Sources {
            news: "https://raw.githubusercontent.com/nabilrizal/tokari-pos/main/rilis/".into(),
            installers: "https://github.com/nabilrizal/tokari-pos/releases/download/".into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// Of the shop's database once this version has opened it.
    pub schema: i64,
    pub file: String,
    pub size: u64,
    pub sha256: String,
    /// What is new, in plain words.
    pub notes: Vec<String>,
}

impl Release {
    /// Describes an installer and signs that.
    pub fn publish(
        version: &str,
        schema: i64,
        notes: Vec<String>,
        installer: &[u8],
        key: &SigningKey,
    ) -> Result<Vec<u8>, UpdateError> {
        let release = Release {
            version: version.into(),
            schema,
            file: format!("tokari-pos-{version}-setup.exe"),
            size: installer.len() as u64,
            sha256: hex(&Sha256::digest(installer)),
            notes,
        };
        let text = serde_json::to_vec(&release).map_err(|_| UpdateError::NotRelease)?;
        let file = seal(OPENING, &text, key);
        // What is published can be read back.
        Release::read(&file, &key.verifying_key())?;
        Ok(file)
    }

    pub fn read(file: &[u8], trusted: &VerifyingKey) -> Result<Release, UpdateError> {
        let (text, _) = unseal(OPENING, file, trusted).map_err(|e| match e {
            SealError::Unknown => UpdateError::NotRelease,
            SealError::BadSignature => UpdateError::BadSignature,
        })?;
        serde_json::from_slice(text)
            .ok()
            .filter(|r: &Release| version_parts(&r.version).is_some() && is_plain(&r.file))
            .ok_or(UpdateError::NotRelease)
    }

    /// Whether `installer` is the one described.
    pub fn matches(&self, installer: &[u8]) -> bool {
        installer.len() as u64 == self.size && hex(&Sha256::digest(installer)) == self.sha256
    }
}

/// The latest version with its signed description, or `None` if `current` is
/// not older.
pub fn newer(
    from: &Sources,
    current: &str,
    trusted: &VerifyingKey,
) -> Result<Option<(Release, Vec<u8>)>, UpdateError> {
    let file = Fetcher::default()
        .get(&format!("{}{LATEST}", from.news), 1024 * 1024)
        .map_err(UpdateError::NotReachable)?;
    let release = Release::read(&file, trusted)?;
    Ok(is_newer(&release.version, current).then_some((release, file)))
}

/// Fetches the installer into `dir` and returns where it is.
pub fn download(from: &Sources, release: &Release, dir: &Path) -> Result<PathBuf, UpdateError> {
    let path = dir.join(&release.file);
    // Left from an earlier attempt that was put off.
    if fs::read(&path).is_ok_and(|bytes| release.matches(&bytes)) {
        return Ok(path);
    }
    let url = format!("{}v{}/{}", from.installers, release.version, release.file);
    let bytes = Fetcher::default()
        .get(&url, MOST_BYTES)
        .map_err(UpdateError::NotReachable)?;
    if !release.matches(&bytes) {
        return Err(UpdateError::Damaged);
    }
    fs::create_dir_all(dir)?;
    let part = path.with_extension("part");
    fs::write(&part, bytes)?;
    fs::rename(part, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    fn published() -> Vec<u8> {
        Release::publish("0.12.0", 9, vec!["Lebih cepat".into()], b"exe", &key(1)).unwrap()
    }

    #[test]
    fn a_release_describes_its_installer() {
        let release = Release::read(&published(), &key(1).verifying_key()).unwrap();
        assert_eq!(release.file, "tokari-pos-0.12.0-setup.exe");
        assert_eq!((release.schema, release.size), (9, 3));
        assert!(release.matches(b"exe"));
        assert!(!release.matches(b"exf") && !release.matches(b"exee"));
    }

    #[test]
    fn a_release_signed_by_another_or_changed_is_refused() {
        let trusted = key(1).verifying_key();
        let other = Release::publish("0.12.0", 9, Vec::new(), b"exe", &key(2)).unwrap();
        assert_eq!(
            Release::read(&other, &trusted),
            Err(UpdateError::BadSignature)
        );
        let text = String::from_utf8(published()).unwrap();
        let changed = text.replace("0.12.0", "0.13.0");
        assert_eq!(
            Release::read(changed.as_bytes(), &trusted),
            Err(UpdateError::BadSignature)
        );
        assert_eq!(
            Release::read(b"<html>", &trusted),
            Err(UpdateError::NotRelease)
        );
    }

    #[test]
    fn an_installer_name_cannot_point_elsewhere() {
        let odd = Release {
            version: "1.0".into(),
            file: "../../x.exe".into(),
            ..Default::default()
        };
        let file = seal(OPENING, &serde_json::to_vec(&odd).unwrap(), &key(1));
        assert_eq!(
            Release::read(&file, &key(1).verifying_key()),
            Err(UpdateError::NotRelease)
        );
    }
}
