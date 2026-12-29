//! Price and barcode labels on A4 sheets.

use krilla::Document;
use krilla::geom::{PathBuilder, Point, Rect};
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::text::{Font, TextDirection};

use crate::bars::bars;
use crate::pdf::POINTS_PER_MM;
use crate::table::wrapped;
use crate::{BOLD, PrintError, REGULAR};

const PAGE_WIDTH: f32 = 210.0;
const PAGE_HEIGHT: f32 = 297.0;
/// Width of a glyph as a fraction of the font size.
const ADVANCE: f32 = 0.6;
/// Thinner bars than this run together on an office printer.
const THINNEST: f32 = 0.25;
/// The size the standard was made for.
const NORMAL: f32 = 0.33;
const MOST_PAGES: usize = 500;

/// What is written on one label.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    /// Shown after the price, such as `dus`. Empty for goods sold by the piece.
    pub unit: String,
    /// As shown, without `Rp`.
    pub price: String,
    pub code: Option<String>,
    pub shelf: String,
}

/// The kinds of sheet, in sizes that sticker paper is sold in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LabelSheet {
    #[default]
    Shelf,
    Barcode,
    Promo,
}

/// Sizes in millimetres.
struct Grid {
    columns: usize,
    rows: usize,
    width: f32,
    height: f32,
    /// Between columns.
    gap: f32,
}

impl LabelSheet {
    pub const ALL: [LabelSheet; 3] = [LabelSheet::Shelf, LabelSheet::Barcode, LabelSheet::Promo];

    pub fn label(self) -> &'static str {
        match self {
            LabelSheet::Shelf => "Rak 70 x 37 mm, 24 per lembar",
            LabelSheet::Barcode => "Barcode 38 x 21 mm, 65 per lembar",
            LabelSheet::Promo => "Promo 105 x 74 mm, 8 per lembar",
        }
    }

    fn grid(self) -> Grid {
        let (columns, rows, width, height, gap) = match self {
            LabelSheet::Shelf => (3, 8, 70.0, 37.0, 0.0),
            LabelSheet::Barcode => (5, 13, 38.1, 21.2, 2.5),
            LabelSheet::Promo => (2, 4, 105.0, 74.0, 0.0),
        };
        Grid {
            columns,
            rows,
            width,
            height,
            gap,
        }
    }

    pub fn per_page(self) -> usize {
        let grid = self.grid();
        grid.columns * grid.rows
    }

    /// Whether `code` fits on this label wide enough to be scanned.
    pub fn holds(self, code: &str) -> bool {
        module(code, self.grid().width - 2.0 * self.padding()).is_some()
    }

    fn padding(self) -> f32 {
        match self {
            // Office printers leave some millimetres at the edge of the page.
            LabelSheet::Shelf => 4.0,
            LabelSheet::Barcode => 1.5,
            LabelSheet::Promo => 6.0,
        }
    }
}

impl Grid {
    /// The top left corner of a label on its page.
    fn corner(&self, index: usize) -> (f32, f32) {
        let across = self.columns as f32;
        let used = across * self.width + (across - 1.0) * self.gap;
        let left = (PAGE_WIDTH - used) / 2.0;
        let top = (PAGE_HEIGHT - self.rows as f32 * self.height) / 2.0;
        let (row, column) = (index / self.columns, index % self.columns);
        (
            left + column as f32 * (self.width + self.gap),
            top + row as f32 * self.height,
        )
    }
}

/// Something drawn, in millimetres from the corner of the label.
#[derive(Debug, Clone, PartialEq)]
enum Mark {
    Text {
        x: f32,
        /// Of the line the letters stand on.
        y: f32,
        /// In points.
        size: f32,
        bold: bool,
        text: String,
    },
    Bar {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
}

/// Millimetres that `text` takes at `size` points.
fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * ADVANCE * size / POINTS_PER_MM
}

/// The width of one module, or `None` when the bars would be too thin.
fn module(code: &str, room: f32) -> Option<f32> {
    let bars = bars(code)?;
    let width = room / (bars.modules.len() + 2 * bars.quiet) as f32;
    (width >= THINNEST).then_some(width.min(NORMAL))
}

/// Fills a label from the top down.
struct Pen {
    marks: Vec<Mark>,
    left: f32,
    room: f32,
    y: f32,
}

impl Pen {
    /// Up to `lines` lines of `text`, in room for that many.
    fn name(&mut self, text: &str, size: f32, lines: usize) {
        let step = size * 1.15 / POINTS_PER_MM;
        let fits = (self.room / text_width("x", size)) as usize;
        let mut found = wrapped(text, fits);
        if found.len() > lines {
            let rest = found[lines - 1..].join(" ");
            found.truncate(lines - 1);
            found.push(crate::table::cut(&rest, fits));
        }
        for (i, line) in found.into_iter().enumerate() {
            self.text(
                self.left,
                i as f32 * step + size * 0.8 / POINTS_PER_MM,
                size,
                true,
                line,
            );
        }
        self.y += step * lines as f32;
    }

    fn text(&mut self, x: f32, down: f32, size: f32, bold: bool, text: String) {
        if !text.trim().is_empty() {
            self.marks.push(Mark::Text {
                x,
                y: self.y + down,
                size,
                bold,
                text,
            });
        }
    }

    /// The price as large as fits, with its unit behind it.
    fn price(&mut self, label: &Label, largest: f32) {
        let price = format!("Rp {}", label.price);
        let unit = match label.unit.as_str() {
            "" => String::new(),
            unit => format!(" /{unit}"),
        };
        // Smaller than the price, but not too small to read.
        let smaller = if largest < 10.0 { 0.7 } else { 0.4 };
        let share = price.chars().count() as f32 + smaller * unit.chars().count() as f32;
        let size = largest.min(self.room * POINTS_PER_MM / (ADVANCE * share));
        let down = largest * 0.8 / POINTS_PER_MM;
        let behind = self.left + text_width(&price, size);
        self.text(self.left, down, size, true, price);
        self.text(behind, down, size * smaller, false, unit);
        self.y += largest * 0.95 / POINTS_PER_MM;
    }

    /// The bars with their number below, or the number alone when the bars
    /// would be too thin to scan. Returns the width taken.
    fn code(&mut self, code: &str, height: f32, size: f32) -> f32 {
        let digits = size / POINTS_PER_MM;
        let mut taken = text_width(code, size);
        if let (Some(width), Some(bars)) = (module(code, self.room), bars(code)) {
            let start = self.left + bars.quiet as f32 * width;
            let mut at = 0;
            for run in bars.modules.chunk_by(|a, b| a == b) {
                if run[0] {
                    self.marks.push(Mark::Bar {
                        x: start + at as f32 * width,
                        y: self.y,
                        width: run.len() as f32 * width,
                        height,
                    });
                }
                at += run.len();
            }
            taken = (at + 2 * bars.quiet) as f32 * width;
            let middle = start + (at as f32 * width - text_width(code, size)) / 2.0;
            self.text(
                middle.max(self.left),
                height + digits,
                size,
                false,
                code.into(),
            );
        } else {
            let fits = (self.room / text_width("x", size)) as usize;
            let text = crate::table::cut(code, fits);
            self.text(self.left, height + digits, size, false, text);
        }
        taken
    }
}

/// What to draw for one label.
fn marks(label: &Label, sheet: LabelSheet) -> Vec<Mark> {
    let grid = sheet.grid();
    let padding = sheet.padding();
    let mut pen = Pen {
        marks: Vec::new(),
        left: padding,
        room: grid.width - 2.0 * padding,
        y: padding,
    };
    let code = label.code.as_deref().unwrap_or_default();
    match sheet {
        LabelSheet::Shelf => {
            pen.name(&label.name, 10.0, 2);
            pen.price(label, 26.0);
            pen.y += 1.8;
            let mut taken = 0.0;
            if !code.is_empty() {
                taken = pen.code(code, 7.5, 7.0);
            }
            shelf(&mut pen, &label.shelf, taken, 7.5, 7.0);
        }
        LabelSheet::Barcode => {
            pen.name(&label.name, 6.5, 2);
            if !code.is_empty() {
                pen.code(code, 7.0, 6.0);
            }
            pen.y += 7.0 + 3.1;
            pen.price(label, 8.5);
        }
        LabelSheet::Promo => {
            pen.name(&label.name, 20.0, 2);
            pen.y += 2.0;
            pen.price(label, 60.0);
            pen.y += 3.0;
            let mut taken = 0.0;
            if !code.is_empty() {
                taken = pen.code(code, 11.0, 9.0);
            }
            shelf(&mut pen, &label.shelf, taken, 11.0, 9.0);
        }
    }
    pen.marks
}

/// Where the goods belong, on the right of the barcode if there is room.
fn shelf(pen: &mut Pen, shelf: &str, taken: f32, height: f32, size: f32) {
    let room = pen.room - taken - 1.0;
    let fits = (room / text_width("x", size)) as usize;
    if shelf.is_empty() || fits < 3 {
        return;
    }
    let named = shelf.to_lowercase().starts_with("rak");
    let text = if named {
        shelf.into()
    } else {
        format!("Rak {shelf}")
    };
    let text = crate::table::cut(&text, fits);
    let x = pen.left + pen.room - text_width(&text, size);
    pen.text(x, height + size / POINTS_PER_MM, size, false, text);
}

/// One page per sheet. `start` labels at the front are left empty, for a sheet
/// that has been used in part. `guides` draws where to cut plain paper.
pub fn label_pdf(
    labels: &[Label],
    sheet: LabelSheet,
    start: usize,
    guides: bool,
) -> Result<Vec<u8>, PrintError> {
    let grid = sheet.grid();
    let per_page = sheet.per_page();
    let start = start % per_page;
    if (labels.len() + start).div_ceil(per_page) > MOST_PAGES {
        return Err(PrintError(format!("lebih dari {MOST_PAGES} lembar")));
    }
    let font = |data: &'static [u8]| {
        Font::new(data.to_vec().into(), 0).ok_or_else(|| PrintError("font tidak terbaca".into()))
    };
    let (regular, bold) = (font(REGULAR)?, font(BOLD)?);
    let point = |mm: f32| mm * POINTS_PER_MM;
    let places: Vec<Option<&Label>> = std::iter::repeat_n(None, start)
        .chain(labels.iter().map(Some))
        .collect();
    let mut document = Document::new();
    for page_labels in places.chunks(per_page) {
        let settings = PageSettings::from_wh(point(PAGE_WIDTH), point(PAGE_HEIGHT))
            .ok_or_else(|| PrintError("ukuran halaman tidak sah".into()))?;
        let mut page = document.start_page_with(settings);
        let mut surface = page.surface();
        for (index, label) in page_labels.iter().enumerate() {
            let Some(label) = label else { continue };
            let (left, top) = grid.corner(index);
            let rect = |x: f32, y: f32, width: f32, height: f32| {
                let rect =
                    Rect::from_xywh(point(left + x), point(top + y), point(width), point(height))?;
                let mut path = PathBuilder::new();
                path.push_rect(rect);
                path.finish()
            };
            if guides && let Some(edge) = rect(0.0, 0.0, grid.width, grid.height) {
                surface.set_fill(None);
                surface.set_stroke(Some(Stroke {
                    width: 0.25,
                    ..Stroke::default()
                }));
                surface.draw_path(&edge);
                surface.set_stroke(None);
                surface.set_fill(Some(Fill::default()));
            }
            // The bars of one code are one shape, which keeps the file small.
            let mut path = PathBuilder::new();
            let mut barred = false;
            for mark in marks(label, sheet) {
                match mark {
                    Mark::Bar {
                        x,
                        y,
                        width,
                        height,
                    } => {
                        if let Some(bar) = Rect::from_xywh(
                            point(left + x),
                            point(top + y),
                            point(width),
                            point(height),
                        ) {
                            path.push_rect(bar);
                            barred = true;
                        }
                    }
                    Mark::Text {
                        x,
                        y,
                        size,
                        bold: strong,
                        text,
                    } => surface.draw_text(
                        Point::from_xy(point(left + x), point(top + y)),
                        if strong {
                            bold.clone()
                        } else {
                            regular.clone()
                        },
                        size,
                        &text,
                        false,
                        TextDirection::Auto,
                    ),
                }
            }
            if let Some(path) = path.finish().filter(|_| barred) {
                surface.draw_path(&path);
            }
        }
        surface.finish();
        page.finish();
    }
    document.finish().map_err(|e| PrintError(format!("{e:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(name: &str, code: &str) -> Label {
        Label {
            name: name.into(),
            unit: String::new(),
            price: "3.500".into(),
            code: Some(code.into()).filter(|c: &String| !c.is_empty()),
            shelf: "A-12".into(),
        }
    }

    fn pages(bytes: &[u8]) -> usize {
        lopdf::Document::load_mem(bytes).unwrap().get_pages().len()
    }

    #[test]
    fn labels_fill_the_page_without_overlapping() {
        for sheet in LabelSheet::ALL {
            let grid = sheet.grid();
            let last = grid.corner(sheet.per_page() - 1);
            let first = grid.corner(0);
            assert!(first.0 >= 0.0 && first.1 >= 0.0, "{sheet:?}");
            assert!(last.0 + grid.width <= PAGE_WIDTH + 0.01, "{sheet:?}");
            assert!(last.1 + grid.height <= PAGE_HEIGHT + 0.01, "{sheet:?}");
            assert!(grid.corner(1).0 >= first.0 + grid.width, "{sheet:?}");
            assert!(
                grid.corner(grid.columns).1 >= first.1 + grid.height - 0.01,
                "{sheet:?}"
            );
        }
    }

    #[test]
    fn nothing_runs_off_a_label_or_into_the_line_below() {
        let long = "Susu Kental Manis Cokelat Sachet Renceng Isi Enam Ekonomis Hemat Keluarga";
        for sheet in LabelSheet::ALL {
            let grid = sheet.grid();
            for (name, code, price, unit) in [
                ("Teh", "8886008101053", "500", ""),
                (long, "8886008101053", "1.000.000.000", "renceng isi 6"),
                (
                    "Tanpaspasi".repeat(9).as_str(),
                    "18886008101050",
                    "3.500",
                    "dus",
                ),
                (long, "KODE-YANG-SANGAT-PANJANG-SEKALI-0001", "3.500", ""),
                (long, "", "3.500", ""),
            ] {
                let label = Label {
                    price: price.into(),
                    unit: unit.into(),
                    ..label(name, code)
                };
                let mut foot = 0.0f32;
                for mark in marks(&label, sheet) {
                    let (left, right, top, bottom) = match &mark {
                        Mark::Text {
                            x, y, size, text, ..
                        } => (
                            *x,
                            x + text_width(text, *size),
                            y - size * 0.8 / POINTS_PER_MM,
                            y + size * 0.2 / POINTS_PER_MM,
                        ),
                        Mark::Bar {
                            x,
                            y,
                            width,
                            height,
                        } => (*x, x + width, *y, y + height),
                    };
                    assert!(
                        left >= 0.9 && right <= grid.width - 0.9,
                        "{sheet:?} {mark:?}"
                    );
                    assert!(top >= 0.9 && bottom <= grid.height, "{sheet:?} {mark:?}");
                    foot = foot.max(bottom);
                }
                assert!(foot > grid.height / 3.0, "{sheet:?}");
            }
        }
    }

    #[test]
    fn bars_are_never_too_thin_to_scan() {
        for sheet in LabelSheet::ALL {
            assert!(sheet.holds("8886008101053"), "{sheet:?}");
            assert!(sheet.holds("96385074"), "{sheet:?}");
            let thinnest = marks(&label("Teh", "8886008101053"), sheet)
                .into_iter()
                .filter_map(|m| match m {
                    Mark::Bar { width, .. } => Some(width),
                    Mark::Text { .. } => None,
                })
                .fold(f32::MAX, f32::min);
            assert!(
                (THINNEST..=NORMAL + 0.001).contains(&thinnest),
                "{thinnest}"
            );
        }
        // Too long for its label: written out, not drawn unreadable.
        let long = "KODE-SANGAT-PANJANG-0001";
        assert!(!LabelSheet::Barcode.holds(long));
        let drawn = marks(&label("Teh", long), LabelSheet::Barcode);
        assert!(!drawn.iter().any(|m| matches!(m, Mark::Bar { .. })));
        assert!(
            drawn
                .iter()
                .any(|m| matches!(m, Mark::Text { text, .. } if text.starts_with("KODE")))
        );
    }

    #[test]
    fn a_used_sheet_is_continued() {
        let labels = vec![label("Teh Botol", "8886008101053"); 24];
        let whole = label_pdf(&labels, LabelSheet::Shelf, 0, false).unwrap();
        assert_eq!(pages(&whole), 1);
        let later = label_pdf(&labels, LabelSheet::Shelf, 5, true).unwrap();
        assert_eq!(pages(&later), 2);
        let text = pdf_extract::extract_text_from_mem(&whole).unwrap();
        assert_eq!(text.matches("Teh Botol").count(), 24);
        assert!(text.contains("Rp 3.500") && text.contains("8886008101053"));
        assert!(text.contains("Rak A-12"));
        // Already says what it is.
        let shelf = Label {
            shelf: "Rak depan".into(),
            ..label("Teh", "")
        };
        let written = marks(&shelf, LabelSheet::Shelf);
        assert!(
            written
                .iter()
                .any(|m| matches!(m, Mark::Text { text, .. } if text == "Rak depan"))
        );
    }

    #[test]
    fn far_too_many_labels_are_refused() {
        let labels = vec![label("Teh", ""); 8 * MOST_PAGES + 1];
        assert!(label_pdf(&labels, LabelSheet::Promo, 0, false).is_err());
    }
}
