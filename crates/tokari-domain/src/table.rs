//! A report as rows and columns, whatever it is shown or saved as.

use crate::{Money, Qty, format_qty, format_rupiah};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Text(String),
    Money(Money),
    Qty(Qty),
    Count(i64),
    /// Not known, or does not apply.
    Empty,
}

impl Cell {
    pub fn text(text: impl Into<String>) -> Cell {
        Cell::Text(text.into())
    }

    /// As people read it.
    pub fn shown(&self) -> String {
        match self {
            Cell::Text(text) => text.clone(),
            Cell::Money(m) => format_rupiah(*m),
            Cell::Qty(q) => format_qty(*q),
            Cell::Count(n) => format_rupiah(Money(*n)),
            Cell::Empty => String::new(),
        }
    }

    /// For another program: numbers without separators.
    pub fn plain(&self) -> String {
        match self {
            Cell::Money(m) => m.0.to_string(),
            Cell::Count(n) => n.to_string(),
            other => other.shown(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    pub title: String,
    /// The period, or the day it was made.
    pub period: String,
    /// Names of the columns. The first holds text; one is wide if its text is.
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// Shown below the rows.
    pub total: Option<Vec<Cell>>,
    /// What a reader has to know about the figures.
    pub note: String,
}

impl Table {
    /// Whether a column holds figures, which line up on the right.
    pub fn is_figure(&self, column: usize) -> bool {
        self.rows
            .iter()
            .chain(&self.total)
            .filter_map(|row| row.get(column))
            .any(|cell| !matches!(cell, Cell::Text(_) | Cell::Empty))
    }
}
