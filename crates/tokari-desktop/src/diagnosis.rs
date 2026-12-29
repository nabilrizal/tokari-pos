//! A text file for whoever helps: versions, this PC, and what went wrong.
//! Nothing in it comes from what the shop recorded.

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::app::VERSION;
use crate::platform;

/// Lines of the fault log that are taken along.
const FAULTS: usize = 60;

/// Writes the file into `dir`. `known` is what the program can say about itself.
pub fn write(dir: &Path, known: &[String]) -> io::Result<PathBuf> {
    let now = chrono::Local::now();
    let mut lines = vec![
        "Berkas diagnosa Tokari POS".to_string(),
        "Tidak berisi nama, barang, atau transaksi toko. Boleh dibaca dulu sebelum dikirim.".into(),
        String::new(),
        format!("Dibuat: {}", now.format("%d/%m/%Y %H:%M")),
        format!("Versi Tokari: {VERSION}"),
    ];
    lines.extend(platform::facts());
    lines.push(String::new());
    lines.extend(known.iter().cloned());
    lines.push(String::new());
    let log = fs::read_to_string(platform::log_dir().join("panic.log")).unwrap_or_default();
    let faults: Vec<&str> = log.lines().collect();
    lines.push(format!("Catatan galat: {} baris", faults.len()));
    let recent = faults.len().saturating_sub(FAULTS);
    lines.extend(faults[recent..].iter().map(|line| line.to_string()));

    let home = dirs::home_dir().unwrap_or_default();
    let text: Vec<String> = lines
        .iter()
        .map(|line| anonymous(line, &home.display().to_string()))
        .collect();
    fs::create_dir_all(dir)?;
    let path = dir.join(format!(
        "diagnosa-tokari-{}.txt",
        now.format("%Y%m%d-%H%M%S")
    ));
    // Notepad of older Windows needs both characters.
    fs::write(&path, text.join("\r\n"))?;
    Ok(path)
}

/// `line` without the home folder, whose name is often that of a person, and
/// without anything quoted, which may have been typed in.
fn anonymous(line: &str, home: &str) -> String {
    let mut found = line.to_string();
    if !home.is_empty() {
        for name in [home.to_string(), home.replace('\\', "\\\\")] {
            found = without(&found, &name);
        }
    }
    let mut parts = found.split('"');
    let mut out = parts.next().unwrap_or_default().to_string();
    for (i, part) in parts.enumerate() {
        out.push('"');
        out.push_str(if i % 2 == 0 { "..." } else { part });
    }
    out
}

/// Puts `~` where `name` is, whatever its capitals.
fn without(line: &str, name: &str) -> String {
    let (lower, name) = (line.to_ascii_lowercase(), name.to_ascii_lowercase());
    let mut out = String::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&name) {
        out.push_str(&line[from..from + at]);
        out.push('~');
        from += at + name.len();
    }
    out.push_str(&line[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_personal_is_left_in_a_line() {
        let home = "C:\\Users\\Budi Santoso";
        let says = |line: &str| anonymous(line, home);
        assert_eq!(
            says("open c:\\users\\budi santoso\\AppData\\tokari.db"),
            "open ~\\AppData\\tokari.db"
        );
        assert_eq!(
            says("path: C:\\\\Users\\\\Budi Santoso\\\\x"),
            "path: ~\\\\x"
        );
        assert_eq!(
            says("Err value: Named(\"Bu Siti\", 3, \"Teh\")"),
            "Err value: Named(\"...\", 3, \"...\")"
        );
        // One that never ends is hidden to the end of the line.
        assert_eq!(says("said \"Bu Siti"), "said \"...");
        assert_eq!(says("biasa saja"), "biasa saja");
    }

    #[test]
    fn the_file_says_what_helps() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), &["Skema data: 9".into()]).unwrap();
        let text = fs::read_to_string(path).unwrap();
        for part in [VERSION, "Windows: ", "Memori: ", "Layar: ", "Skema data: 9"] {
            assert!(text.contains(part), "{part} missing in {text}");
        }
        let home = dirs::home_dir().unwrap().display().to_string();
        assert!(!text.to_lowercase().contains(&home.to_lowercase()));
    }
}
