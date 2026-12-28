//! Every row of the access table, allowed and refused, by really doing it.

mod common;

use common::*;
use tokari_core::*;
use tokari_data::customers::CustomerInput;
use tokari_domain::{Cart, Discount, Money, Qty};

const PIN: &str = "123456";

struct Team {
    core: Core,
    clock: TestClock,
    owner: Session,
    recovery: String,
}

fn team() -> Team {
    let (mut core, clock, user, recovery) = ready();
    let owner = core.login(&user, PIN).unwrap();
    core.save_user(&owner, Some(&user), "Pemilik", Role::Owner, "")
        .unwrap();
    for role in &Role::ALL[1..] {
        core.save_user(&owner, None, role.label(), *role, PIN)
            .unwrap_or_else(|e| panic!("{role:?} {e:?}"));
    }
    Team {
        core,
        clock,
        owner,
        recovery,
    }
}

impl Team {
    fn id(&self, name: &str) -> String {
        let users = self.core.users().unwrap();
        users.into_iter().find(|u| u.1 == name).unwrap().0
    }

    fn who(&mut self, role: Role) -> Session {
        if role == Role::Owner {
            return self.owner.clone();
        }
        let id = self.id(role.label());
        self.core.login(&id, PIN).unwrap()
    }

    fn goods(&mut self) -> String {
        let owner = self.owner.clone();
        let form = ProductForm {
            name: format!("Teh {}", self.core.search("Teh").unwrap().len()),
            price: Money(3000),
            barcode: String::new(),
            pack: None,
            min_stock: 0,
            alias: String::new(),
            quick: false,
        };
        self.core
            .save_product(&owner, None, &form)
            .unwrap()
            .product_id
    }

    fn cart(&mut self) -> Cart {
        if self.core.search("Teh").unwrap().is_empty() {
            self.goods();
        }
        let row = self.core.search("Teh").unwrap().remove(0);
        let mut cart = Cart::default();
        cart.add(sellable(row)).unwrap();
        cart
    }

    fn sale(&mut self) -> String {
        let (owner, cart) = (self.owner.clone(), self.cart());
        let done = self.core.checkout(&owner, &cart, Money(3000)).unwrap();
        done.sale.id
    }

    /// Does what `right` is about as `s`.
    fn try_it(&mut self, s: &Session, right: Right) -> Result<(), CoreError> {
        match right {
            Right::Sell => {
                let cart = self.cart();
                self.core.checkout(s, &cart, Money(3000)).map(drop)
            }
            Right::Discount => {
                let mut cart = self.cart();
                cart.discount = Discount::Percent(5_000);
                self.core.check_discount(s, &cart).map(drop)
            }
            Right::Correct => {
                let sale = self.sale();
                self.core
                    .correct(s, PIN, &sale, &Correction::Void, "salah")
                    .map(drop)
            }
            Right::OpenDrawer => {
                let owner = self.owner.clone();
                let printer = PrinterConfig::Windows {
                    name: "Struk".into(),
                    paper: tokari_print::Paper::Mm58,
                };
                let store = self.core.store()?;
                self.core.save_settings(&owner, store, printer)?;
                let job = self.core.open_drawer(s, "tukar uang")?;
                assert!(job.open_drawer && job.lines.is_empty());
                Ok(())
            }
            Right::SeeCost => {
                let today = self.core.today();
                match self.core.may(s, right) {
                    true => Ok(()),
                    false => {
                        assert!(!self.core.day_report(s, today)?.profit);
                        Err(CoreError::NeedsApproval(right))
                    }
                }
            }
            Right::ChangePrice => {
                let id = self.goods();
                self.core.update_product(s, &id, "Kopi", Money(4000), "")
            }
            Right::Receive => {
                let id = self.goods();
                self.core
                    .receive_stock(s, &id, Qty::units(1), false, None)
                    .map(drop)
            }
            Right::Count => {
                let id = self.goods();
                self.core.count_stock(s, &id, 0, Qty::units(5)).map(drop)
            }
            Right::Purchase => self.core.add_expense(s, "Sewa", Money(1_000), ""),
            Right::Reports => {
                let dir = tempfile::tempdir().unwrap();
                let today = self.core.today();
                let seen = self.core.day_report(s, today)?.summary.is_some();
                let written = self.core.export_day(s, today, dir.path()).map(drop);
                assert_eq!(seen, written.is_ok());
                written
            }
            Right::CashReports => self.core.shift_history(s).map(drop),
            Right::Credit => {
                let input = CustomerInput {
                    name: format!("Budi {}", self.core.customers("").unwrap().len()),
                    phone: String::new(),
                    limit: Some(Money(50_000)),
                };
                self.core.save_customer(s, None, &input).map(drop)
            }
            Right::Manage => {
                let store = self.core.store()?;
                let printer = self.core.printer()?;
                self.core.save_settings(s, store, printer)
            }
        }
    }
}

/// Owner, admin, supervisor, stock, cashier, with nothing optional on.
const TABLE: [(Right, [bool; 5]); 13] = [
    (Right::Sell, [true, true, true, false, true]),
    (Right::Correct, [true, true, true, false, false]),
    (Right::Discount, [true, true, true, false, false]),
    (Right::OpenDrawer, [true, true, true, false, false]),
    (Right::SeeCost, [true, false, false, false, false]),
    (Right::Purchase, [true, false, false, false, false]),
    (Right::ChangePrice, [true, true, false, false, false]),
    (Right::Receive, [true, true, true, true, false]),
    (Right::Count, [true, true, true, false, false]),
    (Right::Reports, [true, false, false, false, false]),
    (Right::CashReports, [true, true, true, false, false]),
    (Right::Credit, [true, true, true, false, false]),
    (Right::Manage, [true, true, false, false, false]),
];

#[test]
fn everyone_does_what_the_table_says_and_no_more() {
    let mut team = team();
    for (right, allowed) in TABLE {
        for (role, allowed) in Role::ALL.into_iter().zip(allowed) {
            let s = team.who(role);
            match team.try_it(&s, right) {
                Ok(()) => assert!(allowed, "{role:?} got {right:?}"),
                Err(CoreError::NeedsApproval(_)) => {
                    assert!(!allowed, "{role:?} was refused {right:?}");
                }
                Err(e) => panic!("{role:?} {right:?}: {e:?}"),
            }
        }
    }
}

#[test]
fn only_the_owner_opens_the_optional_rights() {
    let mut team = team();
    let all = Access {
        admin_cost: true,
        admin_reports: true,
        supervisor_cost: true,
        supervisor_price: true,
    };
    let (admin, supervisor) = (team.who(Role::Admin), team.who(Role::Supervisor));
    assert!(team.core.save_access(&admin, all).is_err());
    team.core.save_access(&team.owner, all).unwrap();
    for (s, right) in [
        (&admin, Right::SeeCost),
        (&admin, Right::Reports),
        (&supervisor, Right::SeeCost),
        (&supervisor, Right::ChangePrice),
    ] {
        team.try_it(s, right).unwrap();
    }
    let cashier = team.who(Role::Cashier);
    assert!(team.try_it(&cashier, Right::SeeCost).is_err());
    assert!(team.try_it(&supervisor, Right::Reports).is_err());
}

#[test]
fn leave_is_for_one_right_and_needs_someone_who_has_it() {
    let mut team = team();
    let cashier = team.who(Role::Cashier);
    let boss = team.id("Supervisor");
    let peer = team.id("Gudang");
    let ask =
        |team: &mut Team, id: &str, pin: &str| team.core.approve(&cashier, Right::Count, id, pin);
    assert!(matches!(
        ask(&mut team, &boss, "000000"),
        Err(CoreError::WrongPin)
    ));
    assert!(matches!(
        ask(&mut team, &peer, PIN),
        Err(CoreError::NeedsApproval(_))
    ));
    assert!(ask(&mut team, &cashier.user_id, PIN).is_err());
    let allowed = ask(&mut team, &boss, PIN).unwrap();
    team.try_it(&allowed, Right::Count).unwrap();
    assert!(team.try_it(&allowed, Right::Manage).is_err());
    // Without it nothing has changed.
    assert!(team.try_it(&cashier, Right::Count).is_err());
    assert!(audit_actions(&team.core).contains(&"auth.approved".to_string()));
}

#[test]
fn a_cashier_cancels_with_the_supervisors_pin() {
    let mut team = team();
    let cashier = team.who(Role::Cashier);
    let boss = team.id("Supervisor");
    let sale = team.sale();
    let mut void = |by: &str, pin: &str| {
        let cash = tokari_domain::Method::Cash;
        let core = &mut team.core;
        core.correct_by(&cashier, (by, pin), &sale, &Correction::Void, "salah", cash)
    };
    assert!(void(&cashier.user_id, PIN).is_err());
    assert!(void(&boss, "111111").is_err());
    void(&boss, PIN).unwrap();
}

#[test]
fn goods_without_a_note_need_leave_and_print_who_gave_it() {
    let mut team = team();
    let cashier = team.who(Role::Cashier);
    let boss = team.id("Supervisor");
    let cart = team.cart();
    let mut back = |by: &str| {
        team.core
            .return_without_note(&cashier, by, PIN, &cart, "struk hilang", true)
    };
    assert!(back(&cashier.user_id).is_err());
    let made = back(&boss).unwrap();
    assert_eq!(made.head.paid_back, Money(3000));
    let text: String = team
        .core
        .return_lines(&made.id)
        .unwrap()
        .into_iter()
        .map(|l| l.text + "\n")
        .collect();
    for part in ["RETUR TANPA NOTA", "Disetujui: Supervisor", "struk hilang"] {
        assert!(text.contains(part), "{part} missing in {text}");
    }
}

#[test]
fn admins_leave_owners_alone_and_one_owner_stays() {
    let mut team = team();
    let owner = team.owner.clone();
    let admin = team.who(Role::Admin);
    let cashier = team.id("Kasir");
    let core = &mut team.core;
    let me = owner.user_id.clone();
    for refused in [
        core.save_user(&admin, Some(&me), "Pemilik", Role::Cashier, ""),
        core.save_user(&admin, Some(&me), "Pemilik", Role::Owner, "999999"),
        core.save_user(&admin, None, "Lain", Role::Admin, PIN),
        core.save_user(&admin, Some(&cashier), "Kasir", Role::Owner, ""),
        core.set_user_active(&admin, &me, false),
        core.set_user_active(&admin, &admin.user_id, false),
        core.save_user(&owner, Some(&me), "Pemilik", Role::Cashier, ""),
        core.set_user_active(&owner, &me, false),
        core.save_user(&owner, None, "kasir", Role::Cashier, PIN),
        core.save_user(&owner, None, "Lain", Role::Cashier, ""),
        core.save_user(&owner, None, "Lain", Role::Cashier, "12"),
    ] {
        assert!(refused.is_err());
    }
    core.save_user(&admin, Some(&cashier), "Sari", Role::Stock, "654321")
        .unwrap();
    assert!(core.login(&cashier, PIN).is_err());
    core.login(&cashier, "654321").unwrap();

    core.save_user(&owner, None, "Mitra", Role::Owner, PIN)
        .unwrap();
    core.save_user(&owner, Some(&me), "Pemilik", Role::Admin, "")
        .unwrap();
    assert_eq!(core.role(&owner).unwrap(), Role::Admin);
}

#[test]
fn someone_switched_off_can_do_nothing_until_switched_on() {
    let mut team = team();
    let owner = team.owner.clone();
    let cashier = team.who(Role::Cashier);
    team.core
        .set_user_active(&owner, &cashier.user_id, false)
        .unwrap();
    assert!(team.core.login(&cashier.user_id, PIN).is_err());
    assert!(team.try_it(&cashier, Right::Sell).is_err());
    assert_eq!(team.core.users().unwrap().len(), 4);
    team.core
        .set_user_active(&owner, &cashier.user_id, true)
        .unwrap();
    team.try_it(&cashier, Right::Sell).unwrap();
}

#[test]
fn a_cashier_without_a_recovery_code_is_sent_to_the_owner() {
    let mut team = team();
    let cashier = team.id("Kasir");
    let code = team.recovery.clone();
    let refused = team.core.reset_pin(&cashier, &code, "222222");
    assert!(matches!(refused, Err(CoreError::InvalidInput(t)) if t.contains("pemilik")));
    let me = team.owner.user_id.clone();
    team.core.reset_pin(&me, &code, "222222").unwrap();
}

/// 100.000 opened, nothing sold.
const FULL: DrawerCount = DrawerCount([1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

#[test]
fn a_shift_is_handed_over_with_what_is_in_the_drawer() {
    let mut team = team();
    let cashier = team.who(Role::Cashier);
    let boss = team.id("Supervisor");
    let stock = team.id("Gudang");
    let core = &mut team.core;
    core.open_shift(&cashier, Money(100_500)).unwrap();
    assert!(
        core.hand_over(&cashier, &FULL, "", (&boss, PIN)).is_err(),
        "a difference needs a reason"
    );
    for (id, pin) in [
        (stock.as_str(), PIN),
        (boss.as_str(), "000000"),
        (cashier.user_id.as_str(), PIN),
    ] {
        assert!(core.hand_over(&cashier, &FULL, "receh", (id, pin)).is_err());
        assert_eq!(core.shift().unwrap().unwrap().opened_by, "Kasir");
    }
    let (next, closed) = core
        .hand_over(&cashier, &FULL, "receh", (&boss, PIN))
        .unwrap();
    let shift = core.shift().unwrap().unwrap();
    assert_eq!(
        (shift.opened_by.as_str(), shift.opening),
        ("Supervisor", Money(100_000))
    );
    assert_eq!(next.user_name, "Supervisor");
    // The one who closed it sees that report, but not those of others.
    core.shift_lines(&cashier, &closed).unwrap();
    assert!(core.shift_lines(&cashier, &shift.id).is_err());

    let balance = &core.cash_balances(&next).unwrap()[0];
    assert_eq!((balance.name.as_str(), balance.off), ("Kasir", 1));
    assert_eq!((balance.short, balance.over), (Money(-500), Money(0)));
    assert!(core.cash_balances(&cashier).is_err());
}

#[test]
fn a_shift_stays_open_while_notes_are_held() {
    let mut team = team();
    let s = team.owner.clone();
    let cart = team.cart();
    let core = &mut team.core;
    core.open_shift(&s, Money(100_000)).unwrap();
    core.hold_note(&s, "Bu Ani", &cart).unwrap();
    assert!(core.close_shift(&s, &FULL, "").is_err());
    let id = core.held_notes().unwrap()[0].id.clone();
    let row = core.search("Teh").unwrap().remove(0);
    core.update_product(&s, &row.product_id, "Teh", Money(3500), "")
        .unwrap();
    let (back, changed) = core.recall_note(&s, &id).unwrap();
    assert!(changed);
    assert_eq!(back.total().unwrap(), Money(3500));
    assert_eq!(core.open_note().unwrap().lines(), back.lines());
    core.close_shift(&s, &FULL, "").unwrap();
}

#[test]
fn sales_after_midnight_stay_with_the_open_shift() {
    let mut team = team();
    let s = team.owner.clone();
    let cart = team.cart();
    // From 10:00 to 23:00.
    team.clock.advance(13 * 3600);
    team.core.open_shift(&s, Money(0)).unwrap();
    team.clock.advance(3 * 3600);
    let sale = team.core.checkout(&s, &cart, Money(3000)).unwrap().sale;
    assert_eq!(sale.number, "K01-261227-0001");
    // And can still be cancelled in that shift.
    assert!(team.core.correctable(&sale.id).unwrap().void);
    // Forgotten since the evening before.
    team.clock.advance(17 * 3600);
    assert_eq!(team.core.today().to_string(), "2026-12-28");
}
