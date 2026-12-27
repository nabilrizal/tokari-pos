//! Sending bytes to printers.

mod lan;
mod spooler;

use std::fmt;

pub use lan::send_lan;
pub use spooler::{send_windows, windows_printers};

#[derive(Debug)]
pub enum DeviceError {
    Network(std::io::Error),
    /// A Windows print spooler call failed.
    Spooler(&'static str, std::io::Error),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeviceError::Network(e) => write!(f, "printer jaringan tidak bisa dihubungi: {e}"),
            DeviceError::Spooler(call, e) => write!(f, "printer Windows gagal ({call}): {e}"),
        }
    }
}

impl std::error::Error for DeviceError {}
