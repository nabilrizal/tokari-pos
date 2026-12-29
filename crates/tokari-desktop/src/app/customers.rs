//! The screen of customers and what they owe.

use tokari_core::{Account, CoreError, Session};
use tokari_data::customers::{Customer, CustomerInput, DebtKind};
use tokari_data::prices::Level;
use tokari_domain::{Method, Money, format_rupiah};

use super::payment::{CustomerRow, customer_row};
use super::{App, Dialog, Effect, Intent, Screen};

#[derive(Default)]
pub(super) struct Book {
    query: String,
    list: Vec<Customer>,
    selected: usize,
    /// Of the selected one; `None` while a new one is typed.
    account: Option<Account>,
    /// How a payment being entered is made.
    method: Option<Method>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebtMoveView {
    pub date: String,
    pub what: String,
    pub amount: String,
    pub balance: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomersView {
    pub rows: Vec<CustomerRow>,
    /// Past the end while a new one is typed.
    pub selected: usize,
    pub id: String,
    pub name: String,
    pub phone: String,
    pub limit: String,
    /// Everyone, member, or wholesale.
    pub level: usize,
    pub debt: String,
    pub owes: bool,
    /// Due date and age of the debt.
    pub summary: String,
    pub moves: Vec<DebtMoveView>,
    pub method: usize,
}

const WAYS: [Method; 4] = [Method::Cash, Method::Qris, Method::Transfer, Method::Card];

impl App {
    fn load_customers(&mut self, keep: Option<&str>) -> Result<(), CoreError> {
        self.book.list = self.core.customers(&self.book.query)?;
        let found = keep.and_then(|id| self.book.list.iter().position(|c| c.id == id));
        self.show_customer(found.unwrap_or(0))
    }

    fn show_customer(&mut self, index: usize) -> Result<(), CoreError> {
        self.book.selected = index.min(self.book.list.len().saturating_sub(1));
        self.book.account = match self.book.list.get(self.book.selected) {
            Some(c) => Some(self.core.account(&c.id)?),
            None => None,
        };
        self.customer_loads += 1;
        Ok(())
    }

    pub(super) fn open_customers(&mut self) -> Result<(), CoreError> {
        self.book = Book::default();
        self.load_customers(None)?;
        self.screen = Screen::Customers;
        Ok(())
    }

    pub(super) fn customers_screen(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        let open = self
            .book
            .account
            .as_ref()
            .map(|a| (a.customer.id.clone(), a.customer.debt));
        match (self.dialog.clone(), intent) {
            (Dialog::None, Intent::Escape | Intent::Back) => self.screen = Screen::Sale,
            (_, Intent::Escape) => self.dialog = Dialog::None,
            (Dialog::None, Intent::SearchCustomer(text)) => {
                self.book.query = text;
                self.load_customers(None)?;
            }
            (Dialog::None, Intent::PickCustomer(index)) => self.show_customer(index)?,
            (Dialog::None, Intent::MoveCustomer(step)) => {
                let next = match &self.book.account {
                    Some(_) => self.book.selected.saturating_add_signed(step),
                    None => 0,
                };
                self.show_customer(next)?;
            }
            (Dialog::None, Intent::OpenNewCustomer) => {
                self.book.account = None;
                self.customer_loads += 1;
            }
            (
                Dialog::None,
                Intent::SaveCustomer {
                    id,
                    name,
                    phone,
                    limit,
                },
            ) => {
                const LIMIT: &str =
                    "Isi batas dengan angka, 0 bila tidak boleh kasbon, kosong bila tanpa batas.";
                let limit = match limit.trim() {
                    "" => None,
                    text => Some(Money(self.typed_amount(text, LIMIT)?)),
                };
                let input = CustomerInput { name, phone, limit };
                let id = Some(id).filter(|id| !id.is_empty());
                let saved = self.core.save_customer(s, id.as_deref(), &input)?;
                self.book.query.clear();
                self.load_customers(Some(&saved.id))?;
                self.notice = "Pelanggan disimpan.".into();
            }
            (Dialog::None, Intent::CustomerLevel(index)) => {
                if let (Some((id, _)), Some(level)) = (open, Level::ALL.get(index)) {
                    self.core.set_customer_level(s, &id, *level)?;
                    self.load_customers(Some(&id))?;
                    self.core.price_cart(&mut self.cart)?;
                    self.notice = format!("Harga {} untuk pelanggan ini.", level.label());
                }
            }
            (Dialog::None, Intent::OpenDebtPay) => match open {
                Some((_, debt)) if debt.0 > 0 => {
                    self.book.method = None;
                    self.dialog = Dialog::DebtPay;
                }
                Some(_) => self.notice = "Pelanggan ini tidak punya kasbon.".into(),
                None => {}
            },
            (Dialog::DebtPay, Intent::DebtMethod(index)) => {
                self.book.method = WAYS.get(index).copied();
            }
            (Dialog::DebtPay, Intent::PayDebt { amount, reference }) => {
                let Some((id, debt)) = open else {
                    return Ok(Vec::new());
                };
                let amount = match amount.trim() {
                    "" => debt,
                    text => Money(
                        self.typed_amount(text, "Isi nominal dengan angka saja, contoh 50000.")?,
                    ),
                };
                let method = self.book.method.unwrap_or(Method::Cash);
                let left = self.core.pay_debt(s, &id, amount, method, &reference)?;
                self.dialog = Dialog::None;
                self.load_customers(Some(&id))?;
                self.notice = format!(
                    "Kasbon dibayar Rp {}. Sisa Rp {}.",
                    format_rupiah(amount),
                    format_rupiah(left)
                );
                let job = self.core.print_debt_payment(s, &id)?;
                return Ok(job.map(Effect::Print).into_iter().collect());
            }
            (Dialog::None, Intent::OpenDebtCard) if open.is_some() => {
                self.dialog = Dialog::DebtCard;
            }
            (Dialog::None, Intent::OpenErase) => {
                if let Some((_, debt)) = open {
                    if debt.0 != 0 {
                        return Err(CoreError::InvalidInput(
                            "Pelanggan ini masih punya kasbon. Lunasi dulu sebelum dihapus.",
                        ));
                    }
                    self.dialog = Dialog::ConfirmErase;
                }
            }
            (Dialog::ConfirmErase, Intent::ConfirmErase) => {
                self.dialog = Dialog::None;
                if let Some((id, _)) = open {
                    self.core.erase_customer(s, &id)?;
                    self.load_customers(None)?;
                    self.notice = "Data pelanggan dihapus. Notanya tetap ada tanpa nama.".into();
                }
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub(super) fn customers_view(&self) -> Option<CustomersView> {
        if self.screen != Screen::Customers {
            return None;
        }
        let rows = self.book.list.iter().map(customer_row).collect();
        let method = WAYS.iter().position(|m| Some(*m) == self.book.method);
        let Some(a) = &self.book.account else {
            return Some(CustomersView {
                rows,
                selected: self.book.list.len(),
                ..Default::default()
            });
        };
        let mut summary = Vec::new();
        if let Some(due) = a.due {
            summary.push(format!("Jatuh tempo terdekat {}.", due.format("%d/%m/%Y")));
        }
        if a.aging.overdue.0 > 0 {
            summary.push(format!(
                "Lewat jatuh tempo Rp {}.",
                format_rupiah(a.aging.overdue)
            ));
        }
        let ages = [
            "sampai 30 hari",
            "31-60 hari",
            "61-90 hari",
            "di atas 90 hari",
        ];
        for (label, amount) in ages.iter().zip(a.aging.buckets) {
            if amount.0 > 0 {
                summary.push(format!("Umur {label}: Rp {}.", format_rupiah(amount)));
            }
        }
        Some(CustomersView {
            rows,
            selected: self.book.selected,
            id: a.customer.id.clone(),
            name: a.customer.name.clone(),
            phone: a.customer.phone.clone(),
            limit: a.customer.limit.map(format_rupiah).unwrap_or_default(),
            level: Level::ALL
                .iter()
                .position(|l| *l == a.customer.level)
                .unwrap_or(0),
            debt: format_rupiah(a.customer.debt),
            owes: a.customer.debt.0 > 0,
            summary: summary.join(" "),
            moves: a
                .moves
                .iter()
                .map(|m| DebtMoveView {
                    date: self.core.local_time(m.at),
                    what: match m.kind {
                        DebtKind::Opening => "Saldo awal".into(),
                        DebtKind::Sale => format!("Kasbon {}", m.detail),
                        DebtKind::Payment => format!("Bayar, {}", m.detail),
                        DebtKind::Return => format!("Retur {}", m.detail),
                    },
                    amount: tokari_core::signed_rupiah(m.amount),
                    balance: format_rupiah(m.balance),
                })
                .collect(),
            method: method.unwrap_or(0),
        })
    }
}
