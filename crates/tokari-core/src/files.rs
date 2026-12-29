use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::CoreError;

/// Writes `<dir>/<name>.<extension>`, or `<name>-2` and so on if that exists.
pub(crate) fn write_new(
    dir: &Path,
    name: &str,
    extension: &str,
    bytes: &[u8],
) -> Result<PathBuf, CoreError> {
    let failed = |e: std::io::Error| CoreError::File(e.to_string());
    fs::create_dir_all(dir).map_err(failed)?;
    for n in 1..1000 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let path = dir.join(format!("{name}{suffix}.{extension}"));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(failed(e)),
        };
        let written = file.write_all(bytes).map_err(failed);
        drop(file);
        if written.is_err() {
            let _ = fs::remove_file(&path);
        }
        return written.map(|()| path);
    }
    Err(CoreError::File("terlalu banyak berkas bernama sama".into()))
}

/// A name in `dir` that is free, and one beside it to write to until the file
/// is whole.
pub(crate) fn reserve(
    dir: &Path,
    name: &str,
    extension: &str,
) -> Result<(PathBuf, PathBuf), CoreError> {
    fs::create_dir_all(dir).map_err(|e| CoreError::File(e.to_string()))?;
    let mut path = dir.join(format!("{name}.{extension}"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{name}-{n}.{extension}"));
    }
    let part = path.with_extension("part");
    Ok((path, part))
}
