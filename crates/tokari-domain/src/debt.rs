use chrono::NaiveDate;

use crate::Money;

/// Goods taken on credit and not paid for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owed {
    pub since: NaiveDate,
    pub due: NaiveDate,
    pub amount: Money,
}

/// What is owed, by age in days: up to 30, 60, 90, and more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Aging {
    pub buckets: [Money; 4],
    pub overdue: Money,
}

/// The part of `debts`, oldest first, that `paid` does not cover.
pub fn outstanding(debts: &[Owed], paid: Money) -> Vec<Owed> {
    let mut paid = paid.0;
    let mut left = Vec::new();
    for debt in debts {
        let covered = paid.clamp(0, debt.amount.0.max(0));
        paid -= covered;
        if debt.amount.0 > covered {
            left.push(Owed {
                amount: Money(debt.amount.0 - covered),
                ..*debt
            });
        }
    }
    left
}

pub fn aging(left: &[Owed], today: NaiveDate) -> Aging {
    let mut found = Aging::default();
    for debt in left {
        let index = match (today - debt.since).num_days() {
            ..=30 => 0,
            31..=60 => 1,
            61..=90 => 2,
            _ => 3,
        };
        found.buckets[index].0 += debt.amount.0;
        if debt.due < today {
            found.overdue.0 += debt.amount.0;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(n: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + chrono::Duration::days(n)
    }

    fn owed(n: i64, amount: i64) -> Owed {
        Owed {
            since: day(n),
            due: day(n + 30),
            amount: Money(amount),
        }
    }

    #[test]
    fn the_oldest_debt_is_paid_first() {
        let debts = [owed(0, 10_000), owed(50, 20_000)];
        assert_eq!(outstanding(&debts, Money(15_000)), [owed(50, 15_000)]);
        assert_eq!(outstanding(&debts, Money(4_000))[0].amount, Money(6_000));
        assert!(outstanding(&debts, Money(30_000)).is_empty());
    }

    #[test]
    fn debts_are_grouped_by_age() {
        let debts = [owed(0, 1), owed(9, 2), owed(40, 4), owed(70, 8)];
        let found = aging(&debts, day(100));
        assert_eq!(found.buckets, [Money(8), Money(4), Money(0), Money(3)]);
        // Due on day 100 is not late yet.
        assert_eq!(found.overdue, Money(3 + 4));
        assert_eq!(aging(&[owed(70, 8)], day(100)).overdue, Money(0));
    }
}
