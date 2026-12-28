use crate::{DomainError, Money, check_cash, rounding};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Cash,
    Qris,
    Transfer,
    Card,
    /// Owed by a customer.
    Credit,
    /// Goods brought back in exchange.
    Exchange,
}

impl Method {
    pub const ALL: [Method; 6] = [
        Method::Cash,
        Method::Qris,
        Method::Transfer,
        Method::Card,
        Method::Credit,
        Method::Exchange,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Method::Cash => "cash",
            Method::Qris => "qris",
            Method::Transfer => "transfer",
            Method::Card => "card",
            Method::Credit => "credit",
            Method::Exchange => "exchange",
        }
    }

    pub fn from_code(code: &str) -> Option<Method> {
        Method::ALL.into_iter().find(|m| m.code() == code)
    }

    pub fn label(self) -> &'static str {
        match self {
            Method::Cash => "Tunai",
            Method::Qris => "QRIS",
            Method::Transfer => "Transfer",
            Method::Card => "Kartu",
            Method::Credit => "Kasbon",
            Method::Exchange => "Tukar",
        }
    }
}

/// An amount for each method.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ByMethod([i64; 6]);

impl ByMethod {
    pub fn get(&self, method: Method) -> Money {
        Money(self.0[method as usize])
    }

    pub fn add(&mut self, method: Method, amount: Money) {
        self.0[method as usize] = self.0[method as usize].saturating_add(amount.0);
    }

    pub fn total(&self) -> Money {
        Money(self.0.iter().fold(0, |sum, n| sum.saturating_add(*n)))
    }

    /// Methods with an amount, in a fixed order.
    pub fn used(&self) -> impl Iterator<Item = (Method, Money)> {
        let amounts = *self;
        Method::ALL
            .into_iter()
            .map(move |m| (m, amounts.get(m)))
            .filter(|(_, amount)| amount.0 != 0)
    }
}

/// What a customer hands over, as entered. Cash may exceed what is due.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tender {
    pub method: Method,
    pub amount: Money,
    pub reference: String,
    /// The money has not been seen to arrive.
    pub pending: bool,
}

impl Tender {
    pub fn cash(amount: Money) -> Tender {
        Tender {
            method: Method::Cash,
            amount,
            reference: String::new(),
            pending: false,
        }
    }
}

/// A tender after settling: `amount` goes to the sale, the rest is change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paid {
    pub tender: Tender,
    pub amount: Money,
    pub change: Money,
}

/// What is still due after `tenders`.
pub fn rest(total: Money, tenders: &[Tender]) -> Result<Money, DomainError> {
    tenders
        .iter()
        .try_fold(total.0, |left, t| left.checked_sub(t.amount.0))
        .map(Money)
        .ok_or(DomainError::Overflow)
}

/// Splits `total` over the tenders. The amounts add up to it exactly, and only
/// cash gives change.
pub fn settle(total: Money, tenders: &[Tender]) -> Result<Vec<Paid>, DomainError> {
    if tenders.iter().any(|t| t.amount.0 < 0) {
        return Err(DomainError::PriceOutOfRange);
    }
    let (cash, others): (Vec<_>, Vec<_>) = tenders.iter().partition(|t| t.method == Method::Cash);
    let mut paid = Vec::new();
    let mut due = total;
    for t in others.into_iter().filter(|t| t.amount.0 > 0) {
        due = rest(due, std::slice::from_ref(t))?;
        paid.push(Paid {
            tender: t.clone(),
            amount: t.amount,
            change: Money(0),
        });
    }
    if due.0 < 0 {
        return Err(DomainError::TooMuchPaid);
    }
    let given = cash
        .iter()
        .try_fold(0i64, |sum, t| sum.checked_add(t.amount.0))
        .ok_or(DomainError::Overflow)?;
    let change = check_cash(due, Money(given))?;
    if given > 0 || paid.is_empty() {
        paid.insert(
            0,
            Paid {
                tender: Tender::cash(Money(given)),
                amount: due,
                change,
            },
        );
    }
    Ok(paid)
}

/// What rounding adds to `total` when paid so. Only the part due in cash is
/// rounded, to a multiple of `unit`.
pub fn cash_rounding(total: Money, tenders: &[Tender], unit: i64) -> Result<Money, DomainError> {
    let others: Vec<Tender> = tenders
        .iter()
        .filter(|t| t.method != Method::Cash && t.amount.0 > 0)
        .cloned()
        .collect();
    let in_cash = tenders
        .iter()
        .any(|t| t.method == Method::Cash && t.amount.0 > 0);
    if !in_cash && !others.is_empty() {
        return Ok(Money(0));
    }
    Ok(rounding(rest(total, &others)?, unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by(method: Method, amount: i64) -> Tender {
        Tender {
            method,
            ..Tender::cash(Money(amount))
        }
    }

    #[test]
    fn cash_alone_gives_change() {
        let paid = settle(Money(25_500), &[Tender::cash(Money(30_000))]).unwrap();
        assert_eq!(
            (paid[0].amount, paid[0].change),
            (Money(25_500), Money(4500))
        );
    }

    #[test]
    fn a_free_note_still_has_a_payment() {
        assert_eq!(settle(Money(0), &[]).unwrap().len(), 1);
    }

    #[test]
    fn only_cash_gives_change() {
        let parts = [by(Method::Qris, 20_000), by(Method::Cash, 10_000)];
        let paid = settle(Money(25_500), &parts).unwrap();
        assert_eq!(paid[0].change, Money(4500));
        assert_eq!(paid[1].change, Money(0));
        assert_eq!(
            settle(Money(25_500), &[by(Method::Qris, 30_000)]),
            Err(DomainError::TooMuchPaid)
        );
    }

    #[test]
    fn a_missing_part_is_refused() {
        assert_eq!(
            settle(Money(25_500), &[by(Method::Card, 25_000)]),
            Err(DomainError::NotEnoughCash)
        );
    }

    #[test]
    fn whatever_is_accepted_adds_up_to_the_total() {
        // A small fixed-seed generator, so that a failure can be repeated.
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % n
        };
        let mut accepted = 0;
        for _ in 0..20_000 {
            let total = Money(next(100_000) as i64);
            let parts: Vec<Tender> = (0..next(4))
                .map(|_| by(Method::ALL[next(5) as usize], next(60_000) as i64))
                .collect();
            if let Ok(paid) = settle(total, &parts) {
                accepted += 1;
                assert_eq!(paid.iter().map(|p| p.amount.0).sum::<i64>(), total.0);
                for p in paid {
                    assert_eq!(p.amount.0 + p.change.0, p.tender.amount.0);
                    assert!(p.change.0 >= 0);
                }
            }
        }
        assert!(accepted > 1000, "{accepted}");
    }

    #[test]
    fn only_the_part_paid_in_cash_is_rounded() {
        let tender = |method, amount| Tender {
            method,
            ..Tender::cash(Money(amount))
        };
        let round = |tenders: &[Tender]| cash_rounding(Money(10_030), tenders, 100).unwrap();
        assert_eq!(round(&[Tender::cash(Money(20_000))]), Money(-30));
        assert_eq!(round(&[tender(Method::Qris, 10_030)]), Money(0));
        let mixed = [tender(Method::Qris, 5_000), Tender::cash(Money(5_000))];
        assert_eq!(round(&mixed), Money(-30));
        assert_eq!(round(&[tender(Method::Credit, 10_030)]), Money(0));
    }
}
