//! The catalog of barcodes: what a product is called, before a shop has it.
//!
//! It lives in files of its own. Nothing here knows about a shop's prices or
//! stock, so an update of the catalog cannot change them.

mod entry;
mod fetch;
mod package;
mod publish;
mod store;

use std::fmt;

pub use entry::*;
pub use fetch::*;
pub use package::*;
pub use publish::*;
pub use store::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    NotPackage,
    /// Not signed by the key this program trusts, or changed since.
    BadSignature,
    Damaged,
    /// Holds the version of Tokari it needs.
    NewerApp(String),
    /// An update for another version than the one installed.
    WrongBase {
        needs: String,
        has: String,
    },
    /// Holds the version installed, which is not older.
    NotNewer(String),
    NoPrevious,
    NotReachable(String),
    File(String),
    Database(String),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CatalogError::NotPackage => write!(f, "Berkas ini bukan paket katalog Tokari."),
            CatalogError::BadSignature => write!(
                f,
                "Tanda tangan paket tidak sah. Paket ini bukan dari Tokari atau sudah diubah."
            ),
            CatalogError::Damaged => write!(f, "Isi paket rusak. Salin atau unduh ulang."),
            CatalogError::NewerApp(version) => {
                write!(f, "Paket ini membutuhkan Tokari {version} atau lebih baru.")
            }
            CatalogError::WrongBase { needs, has } => write!(
                f,
                "Paket ini untuk katalog versi {needs}, sedangkan yang terpasang versi {has}. \
                 Pakai paket penuh."
            ),
            CatalogError::NotNewer(version) => {
                write!(f, "Katalog yang terpasang sudah versi {version}.")
            }
            CatalogError::NoPrevious => write!(f, "Belum ada versi katalog sebelumnya."),
            CatalogError::NotReachable(cause) => write!(
                f,
                "Pembaruan katalog tidak bisa diunduh. Periksa internetnya. ({cause})"
            ),
            CatalogError::File(cause) => write!(f, "Berkas katalog gagal dibuka: {cause}"),
            CatalogError::Database(cause) => write!(f, "Katalog tidak bisa dibaca: {cause}"),
        }
    }
}

impl std::error::Error for CatalogError {}

impl From<rusqlite::Error> for CatalogError {
    fn from(e: rusqlite::Error) -> Self {
        CatalogError::Database(e.to_string())
    }
}

impl From<std::io::Error> for CatalogError {
    fn from(e: std::io::Error) -> Self {
        CatalogError::File(e.to_string())
    }
}
