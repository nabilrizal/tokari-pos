//! Reading and writing spreadsheets. Knows nothing about the database.

mod book;
mod read;
mod template;
mod write;

pub use book::*;
pub use read::*;
pub use template::template_bytes;
pub use write::csv_bytes;
