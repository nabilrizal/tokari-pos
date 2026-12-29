//! One file holding a catalog, or what changed in it, signed as a whole.
//!
//! ```text
//! TOKARI-KATALOG 1
//! {"catalog":"id-retail","to_version":"2026.12.29", ... ,"sha256":"..."}
//! <signature of the two lines above, in hexadecimal>
//! <the changes, one JSON per line, compressed>
//! ```

use std::io::{Read, Write};

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{CatalogError, Entry};

/// How a package and the database it becomes are laid out.
pub const FORMAT: u32 = 1;
const OPENING: &str = "TOKARI-KATALOG 1\n";
/// A package larger than this is not read.
pub const MOST_BYTES: u64 = 64 * 1024 * 1024;
const MOST_UNPACKED: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub catalog: String,
    /// `None` for a whole catalog.
    pub from_version: Option<String>,
    pub to_version: String,
    pub schema_version: u32,
    pub min_app_version: String,
    pub added: u32,
    pub changed: u32,
    pub discontinued: u32,
    /// How many products there are once it is installed.
    pub products: u32,
    /// Of the changes, compressed.
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    /// New, or in place of what was there.
    Put(Box<Entry>),
    /// Holds the barcode of what should never have been there.
    Drop(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub manifest: Manifest,
    pub changes: Vec<Change>,
}

/// `2026.12.29` as numbers, so that it can be compared. `None` if it is not a
/// version.
pub fn version_parts(version: &str) -> Option<Vec<u32>> {
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| (2..=4).contains(&p.len()))
}

pub(crate) fn is_newer(version: &str, than: &str) -> bool {
    version_parts(version) > version_parts(than)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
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

/// Makes the file. The hash in the manifest is filled in here.
pub fn pack(
    manifest: &Manifest,
    changes: &[Change],
    key: &SigningKey,
) -> Result<Vec<u8>, CatalogError> {
    let written = |e: serde_json::Error| CatalogError::File(e.to_string());
    let mut body = GzEncoder::new(Vec::new(), Compression::best());
    for change in changes {
        serde_json::to_writer(&mut body, change).map_err(written)?;
        body.write_all(b"\n")?;
    }
    let body = body.finish()?;
    let manifest = Manifest {
        sha256: hex(&Sha256::digest(&body)),
        ..manifest.clone()
    };
    let mut file = OPENING.as_bytes().to_vec();
    serde_json::to_writer(&mut file, &manifest).map_err(written)?;
    file.push(b'\n');
    let signature = key.sign(&file);
    file.extend(hex(&signature.to_bytes()).bytes());
    file.push(b'\n');
    file.extend(body);
    Ok(file)
}

/// Checks who signed the file and that it is whole. Nothing inside is looked
/// at before that.
fn open<'a>(file: &'a [u8], trusted: &VerifyingKey) -> Result<(Manifest, &'a [u8]), CatalogError> {
    if !file.starts_with(OPENING.as_bytes()) {
        return Err(CatalogError::NotPackage);
    }
    let line = |from: usize| -> Result<usize, CatalogError> {
        let length = file[from..].iter().position(|b| *b == b'\n');
        length.map(|n| from + n + 1).ok_or(CatalogError::NotPackage)
    };
    let signed = line(OPENING.len())?;
    let start = line(signed)?;
    let signature = std::str::from_utf8(&file[signed..start])
        .ok()
        .and_then(unhex)
        .ok_or(CatalogError::BadSignature)?;
    trusted
        .verify_strict(&file[..signed], &Signature::from_bytes(&signature))
        .map_err(|_| CatalogError::BadSignature)?;
    let manifest: Manifest = serde_json::from_slice(&file[OPENING.len()..signed])
        .map_err(|_| CatalogError::NotPackage)?;
    let body = &file[start..];
    if hex(&Sha256::digest(body)) != manifest.sha256 {
        return Err(CatalogError::Damaged);
    }
    Ok((manifest, body))
}

/// What a package says about itself, once it has been checked.
pub fn read_manifest(file: &[u8], trusted: &VerifyingKey) -> Result<Manifest, CatalogError> {
    Ok(open(file, trusted)?.0)
}

pub fn unpack(file: &[u8], trusted: &VerifyingKey) -> Result<Package, CatalogError> {
    let (manifest, body) = open(file, trusted)?;
    let mut text = String::new();
    GzDecoder::new(body)
        .take(MOST_UNPACKED)
        .read_to_string(&mut text)
        .map_err(|_| CatalogError::Damaged)?;
    let changes = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()
        .map_err(|_| CatalogError::Damaged)?;
    Ok(Package { manifest, changes })
}
