//! Sending bytes to printers.

mod failure;
mod lan;
mod page;
mod spooler;
mod twin;
mod watch;

use std::fmt;

pub use lan::send_lan;
pub use page::{send_page, send_page_to};
pub use spooler::{send_windows, stand_in, windows_printers};

#[derive(Debug)]
pub enum DeviceError {
    Network(std::io::Error),
    /// A Windows print spooler call failed.
    Spooler(&'static str, std::io::Error),
    /// Windows took the job but it did not come out.
    NotPrinted(String),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeviceError::Network(e) => write!(f, "printer jaringan tidak bisa dihubungi: {e}"),
            DeviceError::Spooler(call, e) => write!(f, "printer Windows gagal ({call}): {e}"),
            DeviceError::NotPrinted(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for DeviceError {}
