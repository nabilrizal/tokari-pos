//! A report on A4 pages.

use krilla::Document;
use krilla::geom::Point;
use krilla::page::PageSettings;
use krilla::text::{Font, TextDirection};
use tokari_domain::{Cell, Table};

use crate::pdf::POINTS_PER_MM;
use crate::{BOLD, PrintError, REGULAR};

const SHORT_MM: f32 = 210.0;
const LONG_MM: f32 = 297.0;
const MARGIN_MM: f32 = 14.0;
const FONT: f32 = 8.5;
const LINE: f32 = 12.0;
/// Width of a glyph as a fraction of the font size.
const ADVANCE: f32 = 0.6;
/// Characters between columns.
const GAP: usize = 2;
/// A name is not cut shorter than this to fit an upright page.
const NAME: usize = 24;

/// Characters that fit on a line of a page this wide.
fn fits(width_mm: f32) -> usize {
    let points = (width_mm - 2.0 * MARGIN_MM) * POINTS_PER_MM;
    (points / (FONT * ADVANCE)) as usize
}

pub(crate) fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.into();
    }
    let kept: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// Breaks at spaces so that no line is longer than `width`.
pub(crate) fn wrapped(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(cut(word, width)),
        }
    }
    lines
}

/// The width of each column, narrowing the widest text until all fit in `room`.
fn widths(table: &Table, room: usize) -> Vec<usize> {
    let mut found: Vec<usize> = (0..table.columns.len())
        .map(|c| {
            let cells = table.rows.iter().chain(&table.total);
            cells
                .filter_map(|row| row.get(c))
                .map(|cell| cell.shown().chars().count())
                .max()
                .unwrap_or(0)
                .max(table.columns[c].chars().count())
        })
        .collect();
    let texts: Vec<usize> = (0..found.len()).filter(|c| !table.is_figure(*c)).collect();
    let gaps = GAP * found.len().saturating_sub(1);
    while found.iter().sum::<usize>() + gaps > room {
        let widest = texts.iter().copied().max_by_key(|c| found[*c]);
        match widest.filter(|c| found[*c] > 4) {
            Some(c) => found[c] -= 1,
            None => break,
        }
    }
    found
}

fn line(table: &Table, cells: &[String], widths: &[usize]) -> String {
    let parts: Vec<String> = cells
        .iter()
        .zip(widths)
        .enumerate()
        .map(|(c, (text, width))| {
            let text = cut(text, *width);
            match table.is_figure(c) {
                true => format!("{text:>width$}"),
                false => format!("{text:<width$}"),
            }
        })
        .collect();
    parts.join(&" ".repeat(GAP)).trim_end().to_string()
}

struct Page {
    /// Text and whether it is bold.
    lines: Vec<(String, bool)>,
}

/// The pages as text, each with the heading of the columns.
fn pages(table: &Table, shop: &str, room: usize, height: usize) -> Vec<Page> {
    let widths = widths(table, room);
    let rule = "-".repeat(widths.iter().sum::<usize>() + GAP * widths.len().saturating_sub(1));
    let shown = |row: &[Cell]| -> Vec<String> { row.iter().map(Cell::shown).collect() };
    let mut body: Vec<(String, bool)> = table
        .rows
        .iter()
        .map(|row| (line(table, &shown(row), &widths), false))
        .collect();
    if body.is_empty() {
        body.push(("Tidak ada data.".into(), false));
    }
    if let Some(total) = &table.total {
        body.push((rule.clone(), false));
        body.push((line(table, &shown(total), &widths), true));
    }
    if !table.note.is_empty() {
        body.push((String::new(), false));
        body.extend(wrapped(&table.note, room).into_iter().map(|l| (l, false)));
    }
    let heading = [
        (cut(shop, room), true),
        (
            cut(&format!("{}, {}", table.title, table.period), room),
            true,
        ),
        (String::new(), false),
        (line(table, &table.columns, &widths), true),
        (rule, false),
    ];
    // Two lines at the foot are for the page number.
    let count = height.saturating_sub(heading.len() + 2).max(1);
    let total = body.len().div_ceil(count);
    body.chunks(count)
        .enumerate()
        .map(|(n, chunk)| {
            let mut lines = heading.to_vec();
            lines.extend_from_slice(chunk);
            lines.resize(height - 1, (String::new(), false));
            lines.push((format!("Halaman {} dari {total}", n + 1), false));
            Page { lines }
        })
        .collect()
}

/// Upright, or on its side when names would be cut too short.
pub fn table_pdf(table: &Table, shop: &str) -> Result<Vec<u8>, PrintError> {
    let upright = fits(SHORT_MM);
    let wide = {
        let natural = widths(table, usize::MAX);
        let narrowed = widths(table, upright);
        let gaps = GAP * narrowed.len().saturating_sub(1);
        narrowed.iter().sum::<usize>() + gaps > upright
            || natural
                .iter()
                .zip(&narrowed)
                .any(|(full, now)| now < full && *now < NAME)
    };
    let (width_mm, height_mm) = match wide {
        true => (LONG_MM, SHORT_MM),
        false => (SHORT_MM, LONG_MM),
    };
    let height = ((height_mm - 2.0 * MARGIN_MM) * POINTS_PER_MM / LINE) as usize;
    let font = |data: &'static [u8]| {
        Font::new(data.to_vec().into(), 0).ok_or_else(|| PrintError("font tidak terbaca".into()))
    };
    let (regular, bold) = (font(REGULAR)?, font(BOLD)?);
    let margin = MARGIN_MM * POINTS_PER_MM;
    let mut document = Document::new();
    for content in pages(table, shop, fits(width_mm), height) {
        let settings = PageSettings::from_wh(width_mm * POINTS_PER_MM, height_mm * POINTS_PER_MM)
            .ok_or_else(|| PrintError("ukuran halaman tidak sah".into()))?;
        let mut page = document.start_page_with(settings);
        let mut surface = page.surface();
        for (i, (text, strong)) in content.lines.iter().enumerate() {
            if text.trim().is_empty() {
                continue;
            }
            surface.draw_text(
                Point::from_xy(margin, margin + LINE * i as f32 + FONT),
                if *strong {
                    bold.clone()
                } else {
                    regular.clone()
                },
                FONT,
                text,
                false,
                TextDirection::Auto,
            );
        }
        surface.finish();
        page.finish();
    }
    document.finish().map_err(|e| PrintError(format!("{e:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokari_domain::Money;

    fn table(rows: usize) -> Table {
        Table {
            title: "Per produk".into(),
            period: "1 Des 2026".into(),
            columns: vec!["Barang".into(), "Omzet".into()],
            rows: (0..rows)
                .map(|n| {
                    vec![
                        Cell::text(format!("Barang {n} {}", "panjang ".repeat(20))),
                        Cell::Money(Money(1_000_000 * n as i64)),
                    ]
                })
                .collect(),
            total: Some(vec![Cell::text("Jumlah"), Cell::Money(Money(9))]),
            note: "Laba belum termasuk barang tanpa modal.".into(),
        }
    }

    #[test]
    fn every_page_has_the_heading_and_no_line_runs_off() {
        let found = pages(&table(100), "Toko", 90, 40);
        assert_eq!(found.len(), 4);
        let mut rows = 0;
        for page in &found {
            assert_eq!(page.lines.len(), 40);
            assert!(page.lines[3].0.starts_with("Barang"));
            assert!(page.lines.iter().all(|(l, _)| l.chars().count() <= 90));
            rows += page
                .lines
                .iter()
                .filter(|(l, _)| l.starts_with("Barang ") && l.ends_with("000"))
                .count();
        }
        // The first is worth nothing and so ends in a single zero.
        assert_eq!(rows, 99);
        assert_eq!(found[3].lines[39].0, "Halaman 4 dari 4");
    }

    #[test]
    fn makes_a_pdf_even_without_rows() {
        for rows in [0, 3, 200] {
            assert!(
                table_pdf(&table(rows), "Toko")
                    .unwrap()
                    .starts_with(b"%PDF")
            );
        }
    }
}
