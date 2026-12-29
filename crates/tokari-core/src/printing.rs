use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokari_data::returns::{self, ReturnKind};
use tokari_data::{audit, sales};
use tokari_domain::{Method, Money, format_decimal};
use tokari_print::{
    Line, OPEN_DRAWER, PRACTICE, Paper, ReceiptData, ReceiptItem, ReceiptPayment, ReceiptTax,
    escpos, layout, pdf,
};

use crate::corrections::return_label;
use crate::{Core, CoreError, PrinterConfig, Session};

const LAN_TIMEOUT: Duration = Duration::from_secs(3);

/// A receipt ready for a printer. Holds no database access, so a slow printer can
/// be fed from another thread.
#[derive(Debug, Clone)]
pub struct PrintJob {
    /// What it is, for messages.
    pub title: &'static str,
    /// Empty for anything but a receipt, as only those are recorded.
    pub job_id: String,
    /// Empty for anything but a receipt.
    pub sale_id: String,
    pub target: PrinterConfig,
    /// Opens the cash drawer first, on a receipt printer.
    pub open_drawer: bool,
    pub lines: Vec<Line>,
}

impl PrintJob {
    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.open_drawer {
            out.extend_from_slice(OPEN_DRAWER);
        }
        if !self.lines.is_empty() {
            out.extend(escpos(&self.lines));
        }
        out
    }

    /// Returns the name of the printer that stood in for the chosen one, if one
    /// had to.
    pub fn send(&self) -> Result<Option<String>, String> {
        let instead = match &self.target {
            PrinterConfig::Windows { name, .. } | PrinterConfig::Sheet { name, .. } => {
                tokari_devices::stand_in(name)
            }
            _ => None,
        };
        let sent = match &self.target {
            PrinterConfig::None => return Err("Printer belum diatur.".into()),
            PrinterConfig::Windows { name, .. } => {
                let name = instead.as_ref().unwrap_or(name);
                tokari_devices::send_windows(name, &self.bytes())
            }
            PrinterConfig::Sheet { name, paper } => {
                let name = instead.as_ref().unwrap_or(name);
                tokari_devices::send_page(name, &self.lines, *paper)
            }
            PrinterConfig::Lan { host, port, .. } => {
                tokari_devices::send_lan(host, *port, &self.bytes(), LAN_TIMEOUT)
            }
        };
        sent.map(|()| instead).map_err(|e| e.to_string())
    }
}

/// Says first that none of it happened.
fn marked(lines: Vec<Line>) -> Vec<Line> {
    let first = Line {
        text: PRACTICE.into(),
        bold: true,
    };
    std::iter::once(first).chain(lines).collect()
}

fn paper_of(printer: &PrinterConfig) -> Option<Paper> {
    match printer {
        PrinterConfig::None => None,
        PrinterConfig::Windows { paper, .. }
        | PrinterConfig::Sheet { paper, .. }
        | PrinterConfig::Lan { paper, .. } => Some(*paper),
    }
}

impl Core {
    /// The receipt as laid out for the configured paper, 58 mm without a printer.
    pub fn receipt_lines(&self, sale_id: &str, copy: bool) -> Result<Vec<Line>, CoreError> {
        let paper = self.paper()?;
        Ok(layout(&self.receipt(sale_id, copy)?, paper))
    }

    pub(crate) fn paper(&self) -> Result<Paper, CoreError> {
        Ok(paper_of(&self.printer()?).unwrap_or(Paper::Mm58))
    }

    /// Something to print that is not a receipt, or `None` without a printer.
    pub(crate) fn slip_job(
        &self,
        title: &'static str,
        lines: Vec<Line>,
    ) -> Result<Option<PrintJob>, CoreError> {
        let target = self.printer()?;
        Ok((target != PrinterConfig::None).then(|| PrintJob {
            title,
            job_id: String::new(),
            sale_id: String::new(),
            target,
            open_drawer: false,
            lines: match self.practice {
                true => marked(lines),
                false => lines,
            },
        }))
    }

    fn receipt(&self, sale_id: &str, copy: bool) -> Result<ReceiptData, CoreError> {
        let sale = sales::load(self.db.read(), sale_id)?;
        let store = self.store()?;
        let corrections = returns::of_sale(self.db.read(), sale_id)?;
        let note_discount = sale.items.iter().map(|i| i.note_discount.0).sum();
        let tax = sale.tax.map(|rule| ReceiptTax {
            label: match rule.inclusive {
                true => format!("Termasuk PPN {}%", format_decimal(rule.rate.into(), 2)),
                false => format!("PPN {}%", format_decimal(rule.rate.into(), 2)),
            },
            amount: Money(sale.items.iter().map(|i| i.tax.0).sum()),
            base: rule.is_partial().then(|| {
                let taxed = sale.items.iter().filter(|i| i.tax.0 > 0);
                let net = taxed.map(|i| i.subtotal.0 - i.tax.0).sum();
                Money((rule.base(Money(net)) + 50) / 100)
            }),
            inclusive: rule.inclusive,
        });
        Ok(ReceiptData {
            voided: corrections.iter().any(|r| r.kind == ReturnKind::Void),
            returns: corrections
                .into_iter()
                .map(|r| (format!("{} {}", return_label(r.kind), r.number), r.total))
                .collect(),
            store_name: store.name,
            address: store.address,
            number: sale.number,
            time: self
                .clock
                .local(sale.created_at)
                .format("%d/%m/%Y %H:%M")
                .to_string(),
            cashier: sale.cashier,
            items: sale
                .items
                .into_iter()
                .map(|i| ReceiptItem {
                    amount: i.gross(),
                    name: i.name,
                    qty: i.qty,
                    unit_name: i.unit_name,
                    unit_price: i.unit_price,
                    discount: i.discount,
                    discount_label: i.discount_label,
                })
                .collect(),
            discount: Money(note_discount),
            discount_label: sale.discount.label(),
            tax,
            rounding: sale.rounding,
            total: sale.total,
            customer: sale.customer.unwrap_or_default(),
            due: sale
                .due
                .map(|d| d.format("%d/%m/%Y").to_string())
                .unwrap_or_default(),
            payments: sale
                .payments
                .into_iter()
                .map(|p| ReceiptPayment {
                    label: match p.pending {
                        true => format!("{} (menunggu)", p.method.label()),
                        false => p.method.label().into(),
                    },
                    amount: p.tendered,
                    reference: p.reference,
                })
                .collect(),
            change: sale.change,
            copy,
            practice: self.practice,
        })
    }

    /// Records a print job and returns it, or `None` without a printer.
    pub fn prepare_print(
        &mut self,
        s: &Session,
        sale_id: &str,
        copy: bool,
    ) -> Result<Option<PrintJob>, CoreError> {
        let target = self.printer()?;
        if target == PrinterConfig::None {
            return Ok(None);
        }
        let lines = self.receipt_lines(sale_id, copy)?;
        let sale = sales::load(self.db.read(), sale_id)?;
        let open_drawer = !copy
            && self.store()?.auto_drawer
            && sale.payments.iter().any(|p| p.method == Method::Cash);
        let queued = sale.print_job_id;
        let now = self.clock.now();
        let job_id = self.db.write(|c| {
            if copy {
                audit::append(c, now, Some(&s.user_id), "sale.reprint", Some(sale_id))?;
            }
            match queued {
                Some(id) if !copy => Ok(id),
                _ => sales::add_print_job(c, sale_id, now),
            }
        })?;
        Ok(Some(PrintJob {
            title: "Struk",
            job_id,
            sale_id: sale_id.to_string(),
            target,
            open_drawer,
            lines,
        }))
    }

    pub fn finish_print(
        &mut self,
        job_id: &str,
        result: Result<(), String>,
    ) -> Result<(), CoreError> {
        if job_id.is_empty() {
            return Ok(());
        }
        self.db
            .write(|c| sales::set_print_result(c, job_id, result.err().as_deref()))?;
        Ok(())
    }

    pub fn pending_print_jobs(&self) -> Result<u32, CoreError> {
        Ok(sales::pending_jobs(self.db.read())?)
    }

    /// Call at start: a job still pending then was cut off and is not resent.
    pub fn fail_pending_print_jobs(&mut self) -> Result<(), CoreError> {
        self.db.write(sales::fail_pending_jobs)?;
        Ok(())
    }

    pub fn last_sale_id(&self) -> Result<Option<String>, CoreError> {
        Ok(sales::last(self.db.read())?.map(|s| s.id))
    }

    pub fn test_print(&self, printer: &PrinterConfig) -> Result<PrintJob, CoreError> {
        let paper = paper_of(printer).ok_or(CoreError::InvalidInput("Pilih printer dulu."))?;
        let line = |text: String| Line { text, bold: false };
        let lines = vec![
            line("Tes cetak Tokari".into()),
            line("-".repeat(paper.cols())),
            line(format!("Lebar {} huruf", paper.cols())),
        ];
        Ok(PrintJob {
            title: "Tes cetak",
            job_id: String::new(),
            sale_id: String::new(),
            target: printer.clone(),
            open_drawer: false,
            lines,
        })
    }

    /// Writes the receipt into `dir` without replacing an earlier file.
    pub fn save_pdf(&self, sale_id: &str, dir: &Path) -> Result<PathBuf, CoreError> {
        let paper = self.paper()?;
        let mut data = self.receipt(sale_id, false)?;
        let file_error = |e: std::io::Error| CoreError::File(e.to_string());
        fs::create_dir_all(dir).map_err(file_error)?;
        for attempt in 0..1000 {
            let suffix = match attempt {
                0 => String::new(),
                1 => "-salinan".into(),
                n => format!("-salinan-{n}"),
            };
            let path = dir.join(format!("{}{suffix}.pdf", data.number));
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(file_error(e)),
            };
            data.copy = attempt > 0;
            let bytes =
                pdf(&layout(&data, paper), paper).map_err(|e| CoreError::File(e.to_string()));
            let written = bytes.and_then(|b| file.write_all(&b).map_err(file_error));
            if written.is_err() {
                let _ = fs::remove_file(&path);
            }
            return written.map(|()| path);
        }
        Err(CoreError::File("terlalu banyak salinan".into()))
    }
}
