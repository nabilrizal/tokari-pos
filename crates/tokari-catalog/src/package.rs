//! One file holding a catalog, or what changed in it, signed as a whole.
//!
//! ```text
//! TOKARI-KATALOG 1
//! {"catalog":"id-retail","to_version":"2026.12.29", ... ,"sha256":"..."}
//! <signature of the two lines above, in hexadecimal>
//! <the changes, one JSON per line, compressed>
//! ```

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokari_signed::{SealError, SigningKey, VerifyingKey, hex, seal, unseal};
pub use tokari_signed::{create_key, key_text, public_text, read_key, read_public, version_parts};

use crate::{CatalogError, Entry};

/// How a package and the database it becomes are laid out.
pub const FORMAT: u32 = 1;
const OPENING: &str = "TOKARI-KATALOG 1";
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
    let text = serde_json::to_vec(&manifest).map_err(written)?;
    let mut file = seal(OPENING, &text, key);
    file.extend(body);
    Ok(file)
}

/// Checks who signed the file and that it is whole. Nothing inside is looked
/// at before that.
fn open<'a>(file: &'a [u8], trusted: &VerifyingKey) -> Result<(Manifest, &'a [u8]), CatalogError> {
    let (text, body) = unseal(OPENING, file, trusted).map_err(|e| match e {
        SealError::Unknown => CatalogError::NotPackage,
        SealError::BadSignature => CatalogError::BadSignature,
    })?;
    let manifest: Manifest = serde_json::from_slice(text).map_err(|_| CatalogError::NotPackage)?;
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
