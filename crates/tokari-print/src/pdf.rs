//! Receipt as a single PDF page the width of the paper.

use std::fmt;

use krilla::Document;
use krilla::geom::Point;
use krilla::page::PageSettings;
use krilla::text::{Font, TextDirection};

use crate::{Line, Paper};

/// The NL variant has no ligatures, so rules such as `----` stay as typed.
const REGULAR: &[u8] = include_bytes!("../fonts/JetBrainsMonoNL-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../fonts/JetBrainsMonoNL-Bold.ttf");
/// Every glyph is this wide, as a fraction of the font size.
const ADVANCE: f32 = 0.6;
const POINTS_PER_MM: f32 = 72.0 / 25.4;

#[derive(Debug)]
pub struct PrintError(String);

impl fmt::Display for PrintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PDF tidak bisa dibuat: {}", self.0)
    }
}

impl std::error::Error for PrintError {}

pub fn pdf(lines: &[Line], paper: Paper) -> Result<Vec<u8>, PrintError> {
    let (page_mm, printable_mm) = match paper {
        Paper::Mm58 => (58.0, 48.0),
        Paper::Mm80 => (80.0, 72.0),
    };
    let width = page_mm * POINTS_PER_MM;
    let size = printable_mm * POINTS_PER_MM / (paper.cols() as f32 * ADVANCE);
    let left = (page_mm - printable_mm) / 2.0 * POINTS_PER_MM;
    let line_height = size * 1.35;
    let margin = 4.0 * POINTS_PER_MM;
    let height = margin * 2.0 + line_height * lines.len().max(1) as f32;

    let font = |data: &'static [u8]| {
        Font::new(data.to_vec().into(), 0).ok_or_else(|| PrintError("font tidak terbaca".into()))
    };
    let (regular, bold) = (font(REGULAR)?, font(BOLD)?);
    let settings = PageSettings::from_wh(width, height)
        .ok_or_else(|| PrintError("ukuran halaman tidak sah".into()))?;

    let mut document = Document::new();
    let mut page = document.start_page_with(settings);
    let mut surface = page.surface();
    for (i, line) in lines.iter().enumerate() {
        if line.text.trim().is_empty() {
            continue;
        }
        let baseline = margin + line_height * i as f32 + size;
        surface.draw_text(
            Point::from_xy(left, baseline),
            if line.bold {
                bold.clone()
            } else {
                regular.clone()
            },
            size,
            &line.text,
            false,
            TextDirection::Auto,
        );
    }
    surface.finish();
    page.finish();
    document.finish().map_err(|e| PrintError(format!("{e:?}")))
}
