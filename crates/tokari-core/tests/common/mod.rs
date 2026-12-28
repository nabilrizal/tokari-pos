#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, NaiveDateTime, TimeZone, Utc};
use tokari_core::*;
use tokari_data::Db;

/// Clock the tests move by hand. Local time equals UTC.
#[derive(Clone)]
pub struct TestClock(Arc<Mutex<DateTime<Utc>>>);

impl TestClock {
    pub fn new() -> TestClock {
        TestClock(Arc::new(Mutex::new(
            Utc.with_ymd_and_hms(2026, 12, 27, 10, 0, 0).unwrap(),
        )))
    }
    pub fn advance(&self, seconds: i64) {
        *self.0.lock().unwrap() += Duration::seconds(seconds);
    }
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
    fn local(&self, at: DateTime<Utc>) -> NaiveDateTime {
        at.naive_utc()
    }
}

pub fn setup_input() -> SetupInput {
    SetupInput {
        store: StoreProfile {
            name: "Toko Maju".into(),
            address: "Jl. Melati 1".into(),
            terminal: "K01".into(),
            require_shift: false,
            credit_days: 30,
            auto_drawer: false,
            ..Default::default()
        },
        admin_name: "Admin".into(),
        pin: "123456".into(),
        printer: PrinterConfig::None,
    }
}

/// A set-up core with its clock, the admin id, and the recovery code.
pub fn ready() -> (Core, TestClock, String, String) {
    let clock = TestClock::new();
    let mut core = Core::new(Db::open_in_memory().unwrap(), Box::new(clock.clone()));
    let recovery = core.setup(setup_input()).unwrap();
    let user = core.users().unwrap()[0].0.clone();
    (core, clock, user, recovery)
}

pub fn audit_actions(core: &Core) -> Vec<String> {
    core.audit_actions().unwrap()
}
