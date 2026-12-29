use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use tokari_domain::{is_gtin, is_shop_barcode, normalize_barcode};

/// One product, as everyone who sells it would call it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Entry {
    /// Normalized: a UPC-A has 13 digits here.
    pub gtin: String,
    pub name: String,
    /// For a narrow receipt.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub short_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub brand: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub variant: String,
    /// What is in it, such as `350 ml`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub content: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// What it is sold by, such as `pcs`.
    pub unit: String,
    /// The box it comes in, and how many are in one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub parent_gtin: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub per_parent: u32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub discontinued: bool,
    /// Where this was found. Nothing is taken in without it.
    pub source: String,
    /// The day it was last looked at, as `2026-12-29`.
    pub updated: String,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Entry {
    /// Why this may not be in a catalog.
    pub fn check(&self) -> Result<(), String> {
        let long = |text: &str, most: usize| text.chars().count() > most;
        let gtin = |code: &str, what: &str| -> Result<(), String> {
            if !is_gtin(code) || code.len() == 12 {
                return Err(format!("{what} {code:?} bukan GTIN yang sah."));
            }
            if is_shop_barcode(code) {
                return Err(format!("{what} {code} adalah kode internal toko."));
            }
            Ok(())
        };
        gtin(&self.gtin, "Barcode")?;
        if self.name.trim().is_empty() || long(&self.name, 100) {
            return Err("Nama harus diisi, paling banyak 100 huruf.".into());
        }
        if long(&self.short_name, 32) {
            return Err("Nama pendek paling banyak 32 huruf.".into());
        }
        if self.unit.trim().is_empty() || long(&self.unit, 12) {
            return Err("Satuan jual harus diisi, paling banyak 12 huruf.".into());
        }
        if long(&self.brand, 40) || long(&self.category, 40) {
            return Err("Merek dan kategori paling banyak 40 huruf.".into());
        }
        if !self.parent_gtin.is_empty() {
            gtin(&self.parent_gtin, "Barcode induk")?;
            if self.per_parent < 2 {
                return Err("Isi per induk paling sedikit 2.".into());
            }
        }
        if self.source.trim().is_empty() {
            return Err("Sumber harus diisi. Data tanpa asal tidak diterima.".into());
        }
        if NaiveDate::parse_from_str(&self.updated, "%Y-%m-%d").is_err() {
            return Err("Tanggal diperbarui harus seperti 2026-12-29.".into());
        }
        Ok(())
    }
}

const REQUIRED: [&str; 5] = [
    "gtin",
    "nama_baku",
    "satuan_jual",
    "sumber",
    "diperbarui_pada",
];
const OPTIONAL: [&str; 8] = [
    "nama_pendek_struk",
    "merek",
    "varian",
    "isi_bersih",
    "kategori",
    "gtin_induk",
    "isi_per_induk",
    "status",
];

/// Reads the curator's list. Every line with a mistake is named, so that they
/// can be mended in one go.
pub fn read_csv(text: &str) -> Result<Vec<Entry>, Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let headings: HashMap<String, usize> = match reader.headers() {
        Ok(found) => found
            .iter()
            .enumerate()
            .map(|(i, h)| (h.trim().to_lowercase(), i))
            .collect(),
        Err(e) => return Err(vec![e.to_string()]),
    };
    let mut mistakes: Vec<String> = REQUIRED
        .iter()
        .filter(|h| !headings.contains_key(**h))
        .map(|h| format!("Kolom {h} tidak ada."))
        .collect();
    let known = |h: &&String| REQUIRED.contains(&h.as_str()) || OPTIONAL.contains(&h.as_str());
    let mut unknown: Vec<String> = headings
        .keys()
        .filter(|h| !known(h))
        .map(|h| format!("Kolom {h:?} tidak dikenal."))
        .collect();
    unknown.sort();
    mistakes.append(&mut unknown);
    if !mistakes.is_empty() {
        return Err(mistakes);
    }
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for record in reader.records() {
        let record = match record {
            Ok(record) => record,
            Err(e) => {
                mistakes.push(e.to_string());
                continue;
            }
        };
        let line = record.position().map_or(0, |p| p.line());
        let text = |heading: &str| -> String {
            let at = headings.get(heading);
            at.and_then(|i| record.get(*i))
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut refuse = |why: String| mistakes.push(format!("Baris {line}: {why}"));
        let code = |heading: &str| normalize_barcode(&text(heading)).unwrap_or_default();
        let per_parent = match text("isi_per_induk").as_str() {
            "" => 0,
            n => match n.parse() {
                Ok(n) => n,
                Err(_) => {
                    refuse("Isi per induk bukan angka.".into());
                    continue;
                }
            },
        };
        let discontinued = match text("status").to_lowercase().as_str() {
            "" | "aktif" => false,
            "berhenti" => true,
            _ => {
                refuse("Status harus aktif atau berhenti.".into());
                continue;
            }
        };
        let entry = Entry {
            gtin: code("gtin"),
            name: text("nama_baku"),
            short_name: text("nama_pendek_struk"),
            brand: text("merek"),
            variant: text("varian"),
            content: text("isi_bersih"),
            category: text("kategori"),
            unit: text("satuan_jual").to_lowercase(),
            parent_gtin: code("gtin_induk"),
            per_parent,
            discontinued,
            source: text("sumber"),
            updated: text("diperbarui_pada"),
        };
        if let Err(why) = entry.check() {
            refuse(why);
        } else if !seen.insert(entry.gtin.clone()) {
            refuse(format!("Barcode {} sudah ada di baris lain.", entry.gtin));
        } else {
            entries.push(entry);
        }
    }
    if mistakes.is_empty() {
        entries.sort_by(|a, b| a.gtin.cmp(&b.gtin));
        Ok(entries)
    } else {
        Err(mistakes)
    }
}
