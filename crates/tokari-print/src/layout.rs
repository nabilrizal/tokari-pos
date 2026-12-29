//! One line layout shared by the preview, ESC/POS, and PDF.

use tokari_domain::{Money, Qty, format_qty, format_rupiah};

use crate::Paper;

/// Heads whatever is printed while practising.
pub const PRACTICE: &str = "LATIHAN, BUKAN BUKTI BAYAR";

#[derive(Debug, Clone, Default)]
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
    /// Off the whole note.
    pub discount: Money,
    pub discount_label: String,
    /// `None` for a store that charges none.
    pub tax: Option<ReceiptTax>,
    pub rounding: Money,
    pub total: Money,
    pub payments: Vec<ReceiptPayment>,
    pub change: Money,
    pub copy: bool,
    pub voided: bool,
    /// Nothing was sold; see [`PRACTICE`].
    pub practice: bool,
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

#[derive(Debug, Clone, Default)]
pub struct ReceiptItem {
    pub name: String,
    pub qty: Qty,
    pub unit_name: String,
    pub unit_price: Money,
    /// Price times quantity.
    pub amount: Money,
    pub discount: Money,
    /// Such as `10%`, or empty.
    pub discount_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptTax {
    pub label: String,
    pub amount: Money,
    /// The part of the price that was taxed, if not all of it.
    pub base: Option<Money>,
    /// Already in the prices.
    pub inclusive: bool,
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

impl Sheet {
    fn minus(&mut self, what: &str, label: &str, amount: Money) {
        let text = format!("{what} {label}");
        self.pair(text.trim_end(), &format_rupiah(Money(-amount.0)), false);
    }

    fn tax(&mut self, tax: &ReceiptTax) {
        if let Some(base) = tax.base {
            self.pair("DPP nilai lain", &format_rupiah(base), false);
        }
        self.pair(&tax.label, &format_rupiah(tax.amount), false);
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
    if data.practice {
        sheet.center(PRACTICE, true);
    }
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
                format_qty(item.qty),
                item.unit_name,
                format_rupiah(item.unit_price)
            ),
            &format_rupiah(item.amount),
            false,
        );
        if item.discount.0 > 0 {
            sheet.minus("  Diskon", &item.discount_label, item.discount);
        }
    }
    sheet.rule();
    let added = data.tax.as_ref().filter(|t| !t.inclusive);
    if data.discount.0 > 0 || data.rounding.0 != 0 || added.is_some() {
        let goods: i64 = data.items.iter().map(|i| i.amount.0 - i.discount.0).sum();
        sheet.pair("Subtotal", &format_rupiah(Money(goods)), false);
    }
    if data.discount.0 > 0 {
        sheet.minus("Diskon", &data.discount_label, data.discount);
    }
    if let Some(tax) = added {
        sheet.tax(tax);
    }
    if data.rounding.0 != 0 {
        sheet.pair("Pembulatan", &format_rupiah(data.rounding), false);
    }
    sheet.pair("TOTAL", &format_rupiah(data.total), true);
    for p in &data.payments {
        sheet.pair(&p.label, &format_rupiah(p.amount), false);
        if !p.reference.is_empty() {
            sheet.left(&format!("  Ref: {}", p.reference));
        }
    }
    sheet.pair("Kembali", &format_rupiah(data.change), false);
    if let Some(tax) = data.tax.as_ref().filter(|t| t.inclusive) {
        sheet.tax(tax);
    }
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
