//! Cancelling a sale and taking goods back.

use chrono::NaiveDate;
use tokari_data::returns::{self, Goods, NewReturn, Refund, ReturnHead, ReturnKind, Returnable};
use tokari_data::sales;
use tokari_data::stock::By;
use tokari_domain::{Cart, Method, Money, Qty, Tender, format_qty, format_rupiah};
use tokari_print::{Row, slip};

use crate::cash::checked_reason;
use crate::{Core, CoreError, PrintJob, Right, Session, StoreProfile};

/// What is to be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Correction {
    /// The whole sale, on the day it was made.
    Void,
    /// Some lines, by item id. Goods not `restocked` are written off.
    Return {
        lines: Vec<(String, Qty)>,
        restocked: bool,
    },
}

/// Goods allowed to come back in exchange for others. Nothing is recorded
/// until those are paid for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    sale_id: String,
    /// Number of the note the goods are from.
    pub number: String,
    lines: Vec<(String, Qty)>,
    restocked: bool,
    reason: String,
    approved_by: Option<String>,
    /// What they count for.
    pub worth: Money,
}

impl Exchange {
    pub(crate) fn to_return<'a>(
        &'a self,
        store: &'a StoreProfile,
        business_date: NaiveDate,
        by: By<'a>,
        used: Money,
    ) -> NewReturn<'a> {
        NewReturn {
            terminal: &store.terminal,
            business_date,
            by,
            approved_by: self.approved_by.as_deref(),
            sale_id: &self.sale_id,
            reason: &self.reason,
            goods: Goods::Some {
                lines: &self.lines,
                restocked: self.restocked,
            },
            method: Method::Cash,
            exchange: used,
        }
    }
}

/// What can still be done to a sale.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Correctable {
    pub void: bool,
    pub returns: bool,
}

pub(crate) fn return_label(kind: ReturnKind) -> &'static str {
    match kind {
        ReturnKind::Void => "Batal",
        ReturnKind::Return => "Retur",
    }
}

impl Core {
    pub fn returnable(&self, sale_id: &str) -> Result<Vec<Returnable>, CoreError> {
        Ok(returns::lines(self.db.read(), sale_id)?)
    }

    pub fn correctable(&self, sale_id: &str) -> Result<Correctable, CoreError> {
        let lines = self.returnable(sale_id)?;
        let sold_on = sales::load(self.db.read(), sale_id)?.business_date;
        Ok(Correctable {
            void: sold_on == self.today() && lines.iter().all(|l| l.returned.0 == 0),
            returns: lines.iter().any(|l| l.left().0 > 0),
        })
    }

    /// How `total` would be given back: off a debt first, then as money.
    pub fn split_refund(&self, sale_id: &str, total: Money) -> Result<Refund, CoreError> {
        Ok(returns::split_refund(self.db.read(), sale_id, total)?)
    }

    /// Ways to hand money back: cash, and those the sale was paid with.
    pub fn refund_methods(&self, sale_id: &str) -> Result<Vec<Method>, CoreError> {
        let mut found = vec![Method::Cash];
        for p in sales::load(self.db.read(), sale_id)?.payments {
            if !matches!(p.method, Method::Credit | Method::Exchange)
                && !p.pending
                && !found.contains(&p.method)
            {
                found.push(p.method);
            }
        }
        Ok(found)
    }

    /// What the goods to be undone were sold for.
    pub fn refund(&self, sale_id: &str, what: &Correction) -> Result<Money, CoreError> {
        match what {
            Correction::Void => Ok(sales::load(self.db.read(), sale_id)?.total),
            Correction::Return { lines, .. } => {
                let sold = self.returnable(sale_id)?;
                let chosen: Vec<_> = lines
                    .iter()
                    .filter_map(|(id, qty)| {
                        let line = sold.iter().find(|l| l.item_id == *id)?;
                        Some((line, *qty))
                    })
                    .collect();
                let (goods, rounding) = returns::worth(self.db.read(), sale_id, &chosen)?;
                Ok(Money(goods.0 + rounding.0))
            }
        }
    }

    /// Lets goods of a sale go back for others, if the approver may.
    pub fn begin_exchange(
        &mut self,
        s: &Session,
        (approver_id, pin): (&str, &str),
        sale_id: &str,
        what: &Correction,
        reason: &str,
    ) -> Result<Exchange, CoreError> {
        let Correction::Return { lines, restocked } = what else {
            return Err(CoreError::InvalidInput("Pilih barang yang ditukar."));
        };
        let reason = checked_reason(reason)?;
        self.check_drawer()?;
        let worth = self
            .split_refund(sale_id, self.refund(sale_id, what)?)?
            .money;
        if worth.0 <= 0 {
            return Err(CoreError::InvalidInput(
                "Nilai barang ini memotong kasbon, jadi tidak ada yang bisa ditukar. Pakai retur biasa.",
            ));
        }
        let s = self.approve(s, Right::Correct, approver_id, pin)?;
        let approved_by = self.allow(&s, Right::Correct)?;
        Ok(Exchange {
            sale_id: sale_id.into(),
            number: sales::load(self.db.read(), sale_id)?.number,
            lines: lines.clone(),
            restocked: *restocked,
            reason: reason.into(),
            approved_by,
            worth,
        })
    }

    /// How much of the goods brought back pays for `cart`.
    pub fn exchange_tender(
        &self,
        cart: &Cart,
        exchange: Option<&Exchange>,
    ) -> Result<Option<Tender>, CoreError> {
        let Some(exchange) = exchange else {
            return Ok(None);
        };
        Ok(Some(Tender {
            method: Method::Exchange,
            reference: exchange.number.clone(),
            ..Tender::cash(self.quote(cart)?.total.min(exchange.worth))
        })
        .filter(|t| t.amount.0 > 0))
    }

    /// Undoes a sale or part of it, if `pin` is the user's own. Money goes
    /// back in cash.
    pub fn correct(
        &mut self,
        s: &Session,
        pin: &str,
        sale_id: &str,
        what: &Correction,
        reason: &str,
    ) -> Result<ReturnHead, CoreError> {
        let by = s.user_id.clone();
        self.correct_by(s, (&by, pin), sale_id, what, reason, Method::Cash)
    }

    /// Like [`Core::correct`], allowed by the `(id, PIN)` of someone who may,
    /// and with money going back by `method`.
    pub fn correct_by(
        &mut self,
        s: &Session,
        (approver_id, pin): (&str, &str),
        sale_id: &str,
        what: &Correction,
        reason: &str,
        method: Method,
    ) -> Result<ReturnHead, CoreError> {
        if !self.refund_methods(sale_id)?.contains(&method) {
            return Err(CoreError::InvalidInput(
                "Nota ini tidak dibayar dengan cara itu.",
            ));
        }
        let reason = checked_reason(reason)?;
        self.check_drawer()?;
        let can = self.correctable(sale_id)?;
        let allowed = match what {
            Correction::Void => can.void,
            Correction::Return { .. } => can.returns,
        };
        if !allowed {
            return Err(CoreError::InvalidInput(
                "Nota ini tidak bisa dikoreksi seperti itu lagi. Tutup lalu buka lagi notanya.",
            ));
        }
        let s = self.approve(s, Right::Correct, approver_id, pin)?;
        let approved_by = self.allow(&s, Right::Correct)?;
        let store = self.store()?;
        let now = self.clock.now();
        let new = NewReturn {
            terminal: &store.terminal,
            business_date: self.today(),
            by: By {
                user_id: &s.user_id,
                now,
            },
            approved_by: approved_by.as_deref(),
            sale_id,
            reason,
            goods: match what {
                Correction::Void => Goods::All,
                Correction::Return { lines, restocked } => Goods::Some {
                    lines,
                    restocked: *restocked,
                },
            },
            method,
            exchange: Money(0),
        };
        Ok(self.db.write(|c| returns::save(c, &new))?)
    }

    /// Proof for the customer, or `None` without a printer.
    pub fn print_correction(
        &self,
        s: &Session,
        sale_id: &str,
        what: &Correction,
        made: &ReturnHead,
    ) -> Result<Option<PrintJob>, CoreError> {
        let store = self.store()?;
        let sale = sales::load(self.db.read(), sale_id)?;
        let title = match made.kind {
            ReturnKind::Void => "NOTA BATAL",
            ReturnKind::Return => "NOTA RETUR",
        };
        let mut rows = vec![
            Row::Center(store.name, true),
            Row::Center(title.into(), true),
            Row::Rule,
            Row::Left(format!("No: {}", made.number)),
            Row::Left(format!("Nota asal: {}", sale.number)),
            Row::Left(self.local_time(made.created_at)),
            Row::Left(format!("Kasir: {}", s.user_name)),
            Row::Left(format!("Alasan: {}", made.reason)),
            Row::Rule,
        ];
        for line in self.returnable(sale_id)? {
            let qty = match what {
                Correction::Void => line.sold,
                Correction::Return { lines, .. } => {
                    match lines.iter().find(|(id, _)| *id == line.item_id) {
                        Some((_, qty)) => *qty,
                        None => continue,
                    }
                }
            };
            // As it was before this return.
            let before = Returnable {
                returned: Qty(line.returned.0 - qty.0),
                ..line.clone()
            };
            rows.push(Row::Left(line.name.clone()));
            rows.push(Row::Pair(
                format!(
                    "  {} {} x {}",
                    format_qty(qty),
                    line.unit_name,
                    format_rupiah(line.unit_price)
                ),
                format_rupiah(before.value(qty)),
                false,
            ));
        }
        rows.extend([
            Row::Rule,
            Row::Pair("Nilai barang".into(), format_rupiah(made.total), false),
            Row::Pair("UANG KEMBALI".into(), format_rupiah(made.paid_back), true),
            Row::Rule,
        ]);
        self.slip_job("Nota retur", slip(&rows, self.paper()?))
    }

    /// The sale with this number, or the one numbered so on `date` when only
    /// the last digits are given, or the latest when nothing is.
    pub fn find_sale(
        &self,
        text: &str,
        date: NaiveDate,
    ) -> Result<Option<(String, NaiveDate)>, CoreError> {
        let text = text.trim();
        let conn = self.db.read();
        let id = if text.is_empty() {
            sales::last(conn)?.map(|s| s.id)
        } else if text.len() <= 6 && text.bytes().all(|b| b.is_ascii_digit()) {
            let terminal = self.store()?.terminal;
            let short: u32 = text.parse().unwrap_or(0);
            sales::find(
                conn,
                &format!("{terminal}-{}-{short:04}", date.format("%y%m%d")),
            )?
        } else {
            sales::find(conn, text)?
        };
        Ok(match id {
            Some(id) => {
                let sold_on = sales::load(conn, &id)?.business_date;
                Some((id, sold_on))
            }
            None => None,
        })
    }
}
