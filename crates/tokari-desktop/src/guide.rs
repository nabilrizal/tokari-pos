//! The manual, kept in `docs/panduan` so that it reads the same on the web.

/// Name, and the text of each topic. The first heading is its title.
const TOPICS: [(&str, &str); 15] = [
    ("mulai", include_str!("../../../docs/panduan/mulai.md")),
    ("jual", include_str!("../../../docs/panduan/jual.md")),
    ("bayar", include_str!("../../../docs/panduan/bayar.md")),
    ("retur", include_str!("../../../docs/panduan/retur.md")),
    ("kas", include_str!("../../../docs/panduan/kas.md")),
    ("barang", include_str!("../../../docs/panduan/barang.md")),
    ("stok", include_str!("../../../docs/panduan/stok.md")),
    ("label", include_str!("../../../docs/panduan/label.md")),
    (
        "pelanggan",
        include_str!("../../../docs/panduan/pelanggan.md"),
    ),
    ("laporan", include_str!("../../../docs/panduan/laporan.md")),
    (
        "pengguna",
        include_str!("../../../docs/panduan/pengguna.md"),
    ),
    ("printer", include_str!("../../../docs/panduan/printer.md")),
    ("backup", include_str!("../../../docs/panduan/backup.md")),
    (
        "pembaruan",
        include_str!("../../../docs/panduan/pembaruan.md"),
    ),
    ("tombol", include_str!("../../../docs/panduan/tombol.md")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Heading,
    /// One of a list.
    Item,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub text: String,
}

pub fn titles() -> Vec<String> {
    TOPICS
        .iter()
        .map(|(_, text)| {
            let first = text.lines().next().unwrap_or_default();
            plain(first.trim_start_matches('#'))
        })
        .collect()
}

pub fn topic(index: usize) -> Vec<Block> {
    TOPICS
        .get(index)
        .map(|(_, text)| blocks(text))
        .unwrap_or_default()
}

/// The topic about what is on screen.
pub fn about(screen: &str, dialog: &str) -> usize {
    let name = match (screen, dialog) {
        (_, "pay" | "pay-reference" | "pick-customer" | "done") => "bayar",
        (_, "approve" | "return-items" | "receipt" | "find-note") => "retur",
        (_, "stock-in" | "stock-count" | "stock-card") => "stok",
        ("sale", _) => "jual",
        ("products", _) => "barang",
        ("cash", _) => "kas",
        ("customers", _) => "pelanggan",
        ("report" | "office", _) => "laporan",
        ("users" | "login" | "recovery", _) => "pengguna",
        ("settings", _) => "printer",
        ("fatal", _) => "backup",
        _ => "mulai",
    };
    TOPICS.iter().position(|(n, _)| *n == name).unwrap_or(0)
}

/// The topic about a page of the back office, by its title.
pub fn about_page(title: &str) -> usize {
    let name = match title {
        "Langkah awal" | "Saldo awal" => "mulai",
        "Pembaruan" | "Data toko" => "pembaruan",
        "Label dan barcode" | "Label" | "Ubah massal" | "Katalog barcode" => "label",
        t if t.starts_with("Pembelian") || t.starts_with("Supplier") || t.starts_with("Opname") => {
            "stok"
        }
        t if t.starts_with("Kasbon") => "pelanggan",
        _ => "laporan",
    };
    TOPICS.iter().position(|(n, _)| *n == name).unwrap_or(0)
}

/// Only what the manual uses: headings, lists, and paragraphs.
fn blocks(markdown: &str) -> Vec<Block> {
    let mut found: Vec<Block> = Vec::new();
    let mut open = false;
    for line in markdown.lines().skip(1) {
        let text = line.trim();
        let (kind, rest) = match text {
            "" => {
                open = false;
                continue;
            }
            t if t.starts_with('#') => (Some(Kind::Heading), t.trim_start_matches('#')),
            t if t.starts_with("- ") => (Some(Kind::Item), &t[2..]),
            t => (None, t),
        };
        match (kind, found.last_mut()) {
            // The next line of the same paragraph.
            (None, Some(last)) if open => {
                last.text.push(' ');
                last.text.push_str(&plain(rest));
            }
            (kind, _) => found.push(Block {
                kind: kind.unwrap_or(Kind::Text),
                text: plain(rest),
            }),
        }
        open = kind != Some(Kind::Heading);
    }
    found
}

/// `text` without marks for bold, keys, and links.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text.trim();
    while let Some(at) = rest.find(['*', '`', '[']) {
        out.push_str(&rest[..at]);
        let mark = &rest[at..];
        // What is to be typed stays as it is.
        if let Some((typed, after)) = mark.strip_prefix('`').and_then(|m| m.split_once('`')) {
            out.push_str(typed);
            rest = after;
            continue;
        }
        if let Some(link) = mark.strip_prefix('[')
            && let Some((name, after)) = link.split_once("](")
            && let Some((_, after)) = after.split_once(')')
        {
            out.push_str(name);
            rest = after;
            continue;
        }
        if mark.starts_with('[') {
            out.push('[');
        }
        rest = &mark[1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_left_out_and_lines_joined() {
        let text = "# Judul\n\nSatu **tebal** dan `12*`,\nlihat [bayar](bayar.md).\n\n## Bagian\n- Satu\n  lanjut\n- Dua\n";
        let block = |kind, text: &str| Block {
            kind,
            text: text.into(),
        };
        assert_eq!(
            blocks(text),
            [
                block(Kind::Text, "Satu tebal dan 12*, lihat bayar."),
                block(Kind::Heading, "Bagian"),
                block(Kind::Item, "Satu lanjut"),
                block(Kind::Item, "Dua"),
            ]
        );
    }

    #[test]
    fn every_topic_has_a_title_and_something_to_say() {
        let titles = titles();
        assert_eq!(titles.len(), TOPICS.len());
        for (i, title) in titles.iter().enumerate() {
            // The list beside the text has room for this much.
            assert!((4..=28).contains(&title.chars().count()), "{title}");
            let found = topic(i);
            assert!(found.len() >= 3, "{title}");
            for block in found {
                assert!(!block.text.is_empty());
                assert!(!block.text.contains(['`', '|', '#']), "{}", block.text);
                assert!(!block.text.contains("**"), "{}", block.text);
            }
        }
    }

    #[test]
    fn links_between_topics_lead_somewhere() {
        for (_, text) in TOPICS {
            for link in text.split("](").skip(1) {
                let to = link.split(')').next().unwrap();
                let there = TOPICS.iter().any(|(n, _)| to == format!("{n}.md"));
                assert!(
                    there || to.starts_with("https://") || to == "README.md",
                    "{to}"
                );
            }
        }
    }

    #[test]
    fn help_opens_where_it_is_needed() {
        let title = |i: usize| titles().remove(i);
        assert_eq!(title(about("sale", "")), title(1));
        assert_eq!(about("sale", "pay"), 2);
        assert_eq!(about("setup", ""), 0);
        assert_eq!(about_page("Pembaruan"), 13);
        assert_eq!(about_page("Laba rugi"), about("report", ""));
    }
}
