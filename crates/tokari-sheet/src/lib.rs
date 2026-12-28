//! Reading and writing spreadsheets. Knows nothing about the database.

mod read;
mod template;
mod write;

pub use read::*;
pub use template::template_bytes;
pub use write::csv_bytes;
