//! One line layout shared by the preview, ESC/POS, and PDF.

use tokari_domain::{Money, Qty, format_rupiah};

use crate::Paper;

#[derive(Debug, Clone)]
pub struct ReceiptData {
    /// Empty without one.
    pub customer: String,
    /// When the part on credit is due, or empty.
    pub due: String,
    pub store_name: String,
    pub address: String,
    pub number: String,
    /// Already formatted in local time.
    pub time: String,
    pub cashier: String,
    pub items: Vec<ReceiptItem>,
    pub total: Money,
    pub payments: Vec<ReceiptPayment>,
    pub change: Money,
    pub copy: bool,
    pub voided: bool,
    /// What was paid back later, as label and amount.
    pub returns: Vec<(String, Money)>,
}

/// A line of a slip that is not a receipt.
#[derive(Debug, Clone)]
pub enum Row {
    Rule,
    Left(String),
    /// Text and whether it is bold.
    Center(String, bool),
    /// Label, amount, and whether they are bold.
    Pair(String, String, bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptPayment {
    pub label: String,
    pub amount: Money,
    pub reference: String,
}

#[derive(Debug, Clone)]
pub struct ReceiptItem {
    pub name: String,
    pub qty: Qty,
    pub unit_name: String,
    pub unit_price: Money,
    pub subtotal: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub bold: bool,
}

struct Sheet {
    cols: usize,
    lines: Vec<Line>,
}

impl Sheet {
    fn push(&mut self, text: String, bold: bool) {
        self.lines.push(Line { text, bold });
    }

    fn left(&mut self, text: &str) {
        for part in wrap(&clean(text), self.cols) {
            self.push(part, false);
        }
    }

    fn center(&mut self, text: &str, bold: bool) {
        for part in wrap(&clean(text), self.cols) {
            let pad = (self.cols - part.len()) / 2;
            self.push(format!("{}{part}", " ".repeat(pad)), bold);
        }
    }

    fn rule(&mut self) {
        self.push("-".repeat(self.cols), false);
    }

    /// Label on the left and amount on the right, on two lines if they collide.
    fn pair(&mut self, label: &str, amount: &str, bold: bool) {
        let cols = self.cols;
        let label = clean(label);
        if label.len() + 1 + amount.len() <= cols {
            let width = cols - amount.len();
            self.push(format!("{label:<width$}{amount}"), bold);
        } else {
            for part in wrap(&label, cols) {
                self.push(part, bold);
            }
            self.push(format!("{amount:>cols$}"), bold);
        }
    }
}

/// Printable ASCII only, so every character is one column on any printer.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect()
}

/// Wraps at spaces, splitting words longer than a line.
fn wrap(text: &str, cols: usize) -> Vec<String> {
    if text.len() <= cols {
        return if text.trim().is_empty() {
            Vec::new()
        } else {
            vec![text.trim_end().to_string()]
        };
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && current.len() + 1 + word.len() > cols {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
        while current.len() > cols {
            let rest = current.split_off(cols);
            lines.push(std::mem::replace(&mut current, rest));
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn quantity(qty: Qty) -> String {
    if qty.0 % 1000 == 0 {
        (qty.0 / 1000).to_string()
    } else {
        format!("{},{:03}", qty.0 / 1000, qty.0 % 1000)
    }
}

pub fn slip(rows: &[Row], paper: Paper) -> Vec<Line> {
    let mut sheet = Sheet {
        cols: paper.cols(),
        lines: Vec::new(),
    };
    for row in rows {
        match row {
            Row::Rule => sheet.rule(),
            Row::Left(text) => sheet.left(text),
            Row::Center(text, bold) => sheet.center(text, *bold),
            Row::Pair(label, amount, bold) => sheet.pair(label, amount, *bold),
        }
    }
    sheet.lines
}

pub fn layout(data: &ReceiptData, paper: Paper) -> Vec<Line> {
    let mut sheet = Sheet {
        cols: paper.cols(),
        lines: Vec::new(),
    };
    sheet.center(&data.store_name, true);
    sheet.center(&data.address, false);
    sheet.rule();
    sheet.left(&format!("No: {}", data.number));
    sheet.left(&data.time);
    sheet.left(&format!("Kasir: {}", data.cashier));
    if !data.customer.is_empty() {
        sheet.left(&format!("Pelanggan: {}", data.customer));
    }
    if data.copy {
        sheet.center("SALINAN", true);
    }
    if data.voided {
        sheet.center("DIBATALKAN", true);
    }
    sheet.rule();
    for item in &data.items {
        sheet.left(&item.name);
        sheet.pair(
            &format!(
                "  {} {} x {}",
                quantity(item.qty),
                item.unit_name,
                format_rupiah(item.unit_price)
            ),
            &format_rupiah(item.subtotal),
            false,
        );
    }
    sheet.rule();
    sheet.pair("TOTAL", &format_rupiah(data.total), true);
    for p in &data.payments {
        sheet.pair(&p.label, &format_rupiah(p.amount), false);
        if !p.reference.is_empty() {
            sheet.left(&format!("  Ref: {}", p.reference));
        }
    }
    sheet.pair("Kembali", &format_rupiah(data.change), false);
    if !data.due.is_empty() {
        sheet.left(&format!("Jatuh tempo: {}", data.due));
    }
    if !data.returns.is_empty() {
        sheet.rule();
    }
    for (label, total) in &data.returns {
        sheet.pair(label, &format_rupiah(Money(-total.0)), false);
    }
    sheet.rule();
    sheet.center("Terima kasih", false);
    sheet.lines
}
