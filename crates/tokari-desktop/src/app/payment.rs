//! Paying a note, in one part or several.

use tokari_core::{CoreError, Session};
use tokari_data::customers::{Customer, CustomerInput};
use tokari_domain::*;

use super::{App, BeepKind, Dialog, Effect, Intent, message};

/// Parts already entered for the note being paid.
#[derive(Default)]
pub(super) struct Paying {
    tenders: Vec<Tender>,
    /// Who owes the part on credit.
    customer: Option<Customer>,
    /// Shown while picking one.
    pub(super) found: Vec<Customer>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PayView {
    pub rest: String,
    /// The discount, rounding, or goods brought back that made it so.
    pub note: String,
    /// Label and amount of each part entered so far.
    pub parts: Vec<(String, String)>,
    pub customers: Vec<CustomerRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomerRow {
    pub name: String,
    pub phone: String,
    pub debt: String,
}

pub(super) fn customer_row(c: &Customer) -> CustomerRow {
    CustomerRow {
        name: super::pricing::customer_name(c),
        phone: c.phone.clone(),
        debt: format_rupiah(c.debt),
    }
}

impl App {
    fn rest_due(&self) -> Result<Money, CoreError> {
        let tenders = self.all_tenders()?;
        Ok(rest(self.core.due(&self.cart, &tenders)?.total, &tenders)?)
    }

    /// What is due when nothing more is paid in cash.
    fn rest_unrounded(&self) -> Result<Money, CoreError> {
        let total = self.core.quote(&self.cart)?.total;
        Ok(rest(total, &self.all_tenders()?)?)
    }

    /// The parts entered, and any goods brought back in exchange.
    fn all_tenders(&self) -> Result<Vec<Tender>, CoreError> {
        let swapped = self
            .core
            .exchange_tender(&self.cart, self.exchange.as_ref())?;
        Ok(swapped
            .into_iter()
            .chain(self.paying.tenders.iter().cloned())
            .collect())
    }

    /// The amount typed for a part; empty means all that is still due.
    fn part_amount(&self, text: &str) -> Result<Money, CoreError> {
        let due = self.rest_due()?;
        if text.trim().is_empty() {
            return Ok(due);
        }
        let amount = self.typed_amount(text, "Isi uang dengan angka saja, contoh 50000.")?;
        if amount == 0 {
            return Err(CoreError::InvalidInput("Isi nominal lebih dari 0."));
        }
        Ok(Money(amount))
    }

    /// Everything that happens between F12 and a saved sale.
    pub(super) fn pay_dialog(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        match (self.dialog.clone(), intent) {
            (Dialog::Pay, Intent::Escape) => match self.paying.tenders.pop() {
                None => self.dialog = Dialog::None,
                Some(t) if t.method == Method::Credit => self.paying.customer = None,
                Some(_) => {}
            },
            (Dialog::PayReference { .. } | Dialog::PickCustomer { .. }, Intent::Escape) => {
                self.dialog = Dialog::Pay;
            }
            (Dialog::NewCustomer { amount }, Intent::Escape) => {
                self.dialog = Dialog::PickCustomer { amount };
            }
            (Dialog::Pay, Intent::Pay(text)) => {
                // The second half of a double Enter must not pay the rest.
                if text.trim().is_empty() && !self.paying.tenders.is_empty() {
                    return Err(CoreError::InvalidInput(
                        "Ketik uang tunainya, atau pilih cara bayar untuk sisanya.",
                    ));
                }
                let amount = self.part_amount(&text)?;
                check_cash(self.rest_due()?, amount)?;
                // Goods brought back may have paid for all of it.
                if amount.0 > 0 {
                    self.paying.tenders.push(Tender::cash(amount));
                }
                return self.save_sale(s);
            }
            (Dialog::Pay, Intent::PayPartCash(text)) => {
                let amount = self.part_amount(&text)?;
                let due = self.rest_due()?;
                if amount >= due {
                    check_cash(due, amount)?;
                    self.paying.tenders.push(Tender::cash(amount));
                    return self.save_sale(s);
                }
                self.paying.tenders.push(Tender::cash(amount));
            }
            (Dialog::Pay, Intent::PayWith { method, amount }) => {
                // Only cash is rounded, so all of the rest is less or more here.
                let all = self.rest_unrounded()?;
                let amount = match self.part_amount(&amount)? {
                    amount if amount == self.rest_due()? => all,
                    amount => amount,
                };
                if amount > all {
                    return Err(DomainError::TooMuchPaid.into());
                }
                self.dialog = match method {
                    Method::Cash => return Ok(Vec::new()),
                    Method::Credit => {
                        if self.paying.customer.is_some() {
                            return Err(CoreError::InvalidInput(
                                "Kasbon sudah ada di nota ini. Tekan Esc untuk mengubahnya.",
                            ));
                        }
                        if let Some(buyer) = &self.cart.buyer {
                            let customer = self.core.customer(&buyer.id)?;
                            return self.owe(s, customer, amount);
                        }
                        self.paying.found = self.core.customers("")?;
                        Dialog::PickCustomer { amount }
                    }
                    _ => Dialog::PayReference {
                        method,
                        amount,
                        pending: false,
                    },
                };
            }
            (
                Dialog::PayReference {
                    method: Method::Transfer,
                    amount,
                    pending,
                },
                Intent::TogglePending,
            ) => {
                self.dialog = Dialog::PayReference {
                    method: Method::Transfer,
                    amount,
                    pending: !pending,
                };
            }
            (
                Dialog::PayReference {
                    method,
                    amount,
                    pending,
                },
                Intent::PayReference(reference),
            ) => {
                let tender = Tender {
                    method,
                    amount,
                    reference,
                    pending,
                };
                self.core.check_tender(&tender)?;
                return self.add_part(s, tender);
            }
            (Dialog::PickCustomer { .. }, Intent::SearchCustomer(text)) => {
                self.paying.found = self.core.customers(&text)?;
            }
            (Dialog::PickCustomer { amount }, Intent::PickCustomer(index)) => {
                if let Some(customer) = self.paying.found.get(index).cloned() {
                    return self.owe(s, customer, amount);
                }
            }
            (Dialog::PickCustomer { amount }, Intent::OpenNewCustomer) => {
                self.dialog = Dialog::NewCustomer { amount };
            }
            (Dialog::NewCustomer { amount }, Intent::NewCustomer { name, phone }) => {
                let input = CustomerInput {
                    name,
                    phone,
                    limit: None,
                };
                let customer = self.core.save_customer(s, None, &input)?;
                return self.owe(s, customer, amount);
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    fn owe(
        &mut self,
        s: &Session,
        customer: Customer,
        amount: Money,
    ) -> Result<Vec<Effect>, CoreError> {
        self.core.check_limit(&customer, amount)?;
        self.paying.customer = Some(customer);
        let tender = Tender {
            method: Method::Credit,
            ..Tender::cash(amount)
        };
        self.add_part(s, tender)
    }

    fn add_part(&mut self, s: &Session, tender: Tender) -> Result<Vec<Effect>, CoreError> {
        self.paying.tenders.push(tender);
        self.dialog = Dialog::Pay;
        if self.rest_due()?.0 > 0 {
            return Ok(Vec::new());
        }
        self.save_sale(s)
    }

    fn save_sale(&mut self, s: &Session) -> Result<Vec<Effect>, CoreError> {
        let Paying {
            tenders, customer, ..
        } = std::mem::take(&mut self.paying);
        let customer_id = customer.as_ref().map(|c| c.id.as_str());
        let unused = self.unused_exchange();
        let saved = match &self.exchange {
            None => self
                .core
                .checkout_with(s, &self.cart, &tenders, customer_id),
            Some(exchange) => {
                self.core
                    .checkout_exchange(s, &self.cart, &tenders, customer_id, exchange)
            }
        };
        let checkout = match saved {
            Ok(checkout) => checkout,
            Err(e) => {
                self.dialog = Dialog::Error {
                    message: format!("Transaksi belum tersimpan. {}", message(&e)),
                };
                return Ok(vec![Effect::Beep(BeepKind::Refused)]);
            }
        };
        self.empty_note();
        // A practised sale leaves the shop as new as it was.
        self.fresh &= self.aside.is_some();
        let sale = checkout.sale;
        // The sale is saved, so the screen says so even if what follows fails.
        self.dialog = Dialog::Done {
            sale_id: sale.id.clone(),
            change: Money(sale.change.0 + unused.0),
            preview: self.core.receipt_lines(&sale.id, false).unwrap_or_default(),
        };
        if let (Some(name), Some(due)) = (&sale.customer, sale.due) {
            self.notice = format!(
                "Kasbon {name} dicatat, jatuh tempo {}.",
                due.format("%d/%m/%Y")
            );
        }
        if checkout.clock_rolled_back {
            self.notice = "Jam komputer lebih awal dari transaksi sebelumnya. \
                           Periksa tanggal dan jam Windows."
                .into();
        }
        match self.core.prepare_print(s, &sale.id, false) {
            Ok(Some(job)) => Ok(vec![Effect::Print(job)]),
            Ok(None) => Ok(Vec::new()),
            Err(e) => {
                self.notice = format!("Struk tidak tercetak. {} Tekan F9.", message(&e));
                Ok(Vec::new())
            }
        }
    }

    fn pay_note(&self) -> String {
        if self.dialog != Dialog::Pay {
            return String::new();
        }
        let due = self
            .all_tenders()
            .and_then(|t| self.core.due(&self.cart, &t))
            .unwrap_or_default();
        let mut parts = Vec::new();
        if let Some(e) = &self.exchange {
            parts.push(format!(
                "Barang dari {} bernilai Rp {}.",
                e.number,
                format_rupiah(e.worth)
            ));
            let unused = self.unused_exchange();
            if unused.0 > 0 {
                parts.push(format!(
                    "Sisanya Rp {} dikembalikan tunai.",
                    format_rupiah(unused)
                ));
            } else if let Ok(rest) = self.rest_due() {
                parts.push(format!("Tinggal dibayar Rp {}.", format_rupiah(rest)));
            }
        }
        if due.rounding.0 != 0 {
            parts.push(format!(
                "Tunai dibulatkan {}, total menjadi Rp {}.",
                tokari_core::signed_rupiah(due.rounding),
                format_rupiah(due.total)
            ));
        }
        parts.join(" ")
    }

    pub(super) fn pay_view(&self) -> PayView {
        PayView {
            rest: self.rest_due().map(format_rupiah).unwrap_or_default(),
            note: self.pay_note(),
            parts: self
                .paying
                .tenders
                .iter()
                .map(|t| {
                    let label = match (&self.paying.customer, t.method, t.pending) {
                        (Some(c), Method::Credit, _) => format!("Kasbon {}", c.name),
                        (_, Method::Transfer, true) => "Transfer (menunggu)".into(),
                        _ => t.method.label().into(),
                    };
                    (label, format_rupiah(t.amount))
                })
                .collect(),
            customers: self.paying.found.iter().map(customer_row).collect(),
        }
    }
}
