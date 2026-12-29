//! Newer versions of the program: finding them, making sure they are genuine,
//! and going back when one does not start.

mod install;
mod release;

use std::fmt;

pub use install::*;
pub use release::*;
pub use tokari_signed::VerifyingKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    NotRelease,
    /// Not signed by the key this program trusts, or changed since.
    BadSignature,
    /// The installer is not the one that was described.
    Damaged,
    NotReachable(String),
    File(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UpdateError::NotRelease => write!(f, "Keterangan rilisnya tidak terbaca."),
            UpdateError::BadSignature => write!(
                f,
                "Tanda tangan rilis tidak sah. Berkas ini bukan dari Tokari atau sudah diubah."
            ),
            UpdateError::Damaged => write!(
                f,
                "Installer yang diunduh tidak utuh. Coba unduh lagi nanti."
            ),
            UpdateError::NotReachable(cause) => write!(
                f,
                "Pembaruan tidak bisa diunduh. Periksa internetnya. ({cause})"
            ),
            UpdateError::File(cause) => write!(f, "Berkas pembaruan gagal ditulis: {cause}"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<std::io::Error> for UpdateError {
    fn from(e: std::io::Error) -> Self {
        UpdateError::File(e.to_string())
    }
}
