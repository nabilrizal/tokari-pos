use serde::{Deserialize, Serialize};

/// Width of a glyph in the embedded font, as a fraction of the font size.
const ADVANCE: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    Mm58,
    Mm80,
}

impl Paper {
    /// Characters per line in the printer's default font.
    pub fn cols(self) -> usize {
        match self {
            Paper::Mm58 => 32,
            Paper::Mm80 => 48,
        }
    }

    pub fn width_mm(self) -> f32 {
        match self {
            Paper::Mm58 => 58.0,
            Paper::Mm80 => 80.0,
        }
    }

    /// Blank space on either side of the text.
    pub fn margin_mm(self) -> f32 {
        match self {
            Paper::Mm58 => 5.0,
            Paper::Mm80 => 4.0,
        }
    }

    pub fn column_mm(self) -> f32 {
        (self.width_mm() - 2.0 * self.margin_mm()) / self.cols() as f32
    }

    /// Font size that makes a line fill the paper.
    pub fn font_mm(self) -> f32 {
        self.column_mm() / ADVANCE
    }

    pub fn line_mm(self) -> f32 {
        self.font_mm() * 1.35
    }
}
