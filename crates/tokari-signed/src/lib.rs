//! Files that say who made them, and fetching them. Used for the catalog and
//! for newer versions of the program.
//!
//! A sealed file starts with three lines:
//!
//! ```text
//! TOKARI-KATALOG 1
//! {"catalog":"id-retail", ... }
//! <signature of the two lines above, in hexadecimal>
//! ```

mod fetch;

use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::Path;

use ed25519_dalek::{Signature, Signer};
pub use ed25519_dalek::{SigningKey, VerifyingKey};

pub use fetch::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealError {
    /// Not a file of this kind.
    Unknown,
    /// Not signed by the key that is trusted, or changed since.
    BadSignature,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, b| {
        // Writing to a string cannot fail.
        let _ = write!(text, "{b:02x}");
        text
    })
}

pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != 2 * N || !text.is_ascii() {
        return None;
    }
    let mut bytes = [0; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(bytes)
}

/// The key as kept in a file.
pub fn key_text(key: &SigningKey) -> String {
    hex(&key.to_bytes())
}

pub fn public_text(key: &VerifyingKey) -> String {
    hex(key.as_bytes())
}

pub fn read_key(text: &str) -> Option<SigningKey> {
    unhex(text).map(|bytes| SigningKey::from_bytes(&bytes))
}

pub fn read_public(text: &str) -> Option<VerifyingKey> {
    VerifyingKey::from_bytes(&unhex(text)?).ok()
}

/// Makes a key and keeps it at `path`, never over one that is already there.
pub fn create_key(path: &Path) -> io::Result<SigningKey> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| io::Error::other(e.to_string()))?;
    let key = SigningKey::from_bytes(&seed);
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    writeln!(file, "{}", key_text(&key))?;
    Ok(key)
}

/// The three lines for `text`, which must not hold a line break.
pub fn seal(opening: &str, text: &[u8], key: &SigningKey) -> Vec<u8> {
    let mut file = [opening.as_bytes(), b"\n", text, b"\n"].concat();
    let signature = key.sign(&file);
    file.extend(hex(&signature.to_bytes()).bytes());
    file.push(b'\n');
    file
}

/// The signed text and whatever follows the three lines. Nothing inside is
/// looked at before the signature has been checked.
pub fn unseal<'a>(
    opening: &str,
    file: &'a [u8],
    trusted: &VerifyingKey,
) -> Result<(&'a [u8], &'a [u8]), SealError> {
    let line = |from: usize| -> Result<usize, SealError> {
        let length = file[from..].iter().position(|b| *b == b'\n');
        length.map(|n| from + n + 1).ok_or(SealError::Unknown)
    };
    let text = opening.len() + 1;
    if !file.starts_with(opening.as_bytes()) || file.get(opening.len()) != Some(&b'\n') {
        return Err(SealError::Unknown);
    }
    let signed = line(text)?;
    let rest = line(signed)?;
    let signature = std::str::from_utf8(&file[signed..rest])
        .ok()
        .and_then(unhex)
        .ok_or(SealError::BadSignature)?;
    trusted
        .verify_strict(&file[..signed], &Signature::from_bytes(&signature))
        .map_err(|_| SealError::BadSignature)?;
    Ok((&file[text..signed - 1], &file[rest..]))
}

/// `2026.12.29` as numbers, so that it can be compared. `None` if it is not a
/// version.
pub fn version_parts(version: &str) -> Option<Vec<u32>> {
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| (2..=4).contains(&p.len()))
}

pub fn is_newer(version: &str, than: &str) -> bool {
    version_parts(version) > version_parts(than)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    #[test]
    fn what_was_sealed_comes_back_with_what_follows() {
        let mut file = seal("UJI 1", b"{\"a\":1}", &key(1));
        file.extend(b"isi\nlain");
        let (text, rest) = unseal("UJI 1", &file, &key(1).verifying_key()).unwrap();
        assert_eq!((text, rest), (&b"{\"a\":1}"[..], &b"isi\nlain"[..]));
    }

    #[test]
    fn a_changed_or_foreign_file_is_refused() {
        let file = seal("UJI 1", b"{\"a\":1}", &key(1));
        let trusted = key(1).verifying_key();
        let refused = |file: &[u8]| unseal("UJI 1", file, &trusted).unwrap_err();
        let mut changed = file.clone();
        changed[10] ^= 1;
        assert_eq!(refused(&changed), SealError::BadSignature);
        assert_eq!(
            unseal("UJI 1", &file, &key(2).verifying_key()),
            Err(SealError::BadSignature)
        );
        // The same text sealed as another kind of file is no use here.
        assert_eq!(
            refused(&seal("LAIN 1", b"{\"a\":1}", &key(1))),
            SealError::Unknown
        );
        for cut in [0, 3, 6, 12, file.len() - 1] {
            assert!(unseal("UJI 1", &file[..cut], &trusted).is_err(), "{cut}");
        }
    }

    #[test]
    fn a_key_file_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.key");
        let made = create_key(&path).unwrap();
        let kept = read_key(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(key_text(&made), key_text(&kept));
        assert!(create_key(&path).is_err());
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(is_newer("0.11.0", "0.9.0"));
        assert!(!is_newer("0.11.0", "0.11.0"));
        assert!(!is_newer("x", "0.1.0"));
    }
}
