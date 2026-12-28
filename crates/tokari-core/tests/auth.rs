mod common;

use common::*;
use tokari_core::*;
use tokari_data::Db;

fn fail_times(core: &mut Core, user: &str, n: u32) {
    for _ in 0..n {
        assert!(matches!(
            core.login(user, "000000"),
            Err(CoreError::WrongPin)
        ));
    }
}

#[test]
fn pin_must_be_6_digits() {
    for pin in ["12345", "1234567", "12345a", "١٢٣٤٥٦"] {
        let mut core = Core::new(Db::open_in_memory().unwrap(), Box::new(TestClock::new()));
        let mut input = setup_input();
        input.pin = pin.into();
        assert!(
            matches!(core.setup(input), Err(CoreError::InvalidPin)),
            "{pin}"
        );
        assert!(core.needs_setup().unwrap());
    }
}

#[test]
fn correct_pin_logs_in() {
    let (mut core, _, user, _) = ready();
    assert_eq!(core.login(&user, "123456").unwrap().user_name, "Admin");
}

#[test]
fn fifth_wrong_pin_locks_30_seconds() {
    let (mut core, clock, user, _) = ready();
    fail_times(&mut core, &user, 4);
    assert!(matches!(
        core.login(&user, "000000"),
        Err(CoreError::Locked { seconds: 30 })
    ));
    assert!(matches!(
        core.login(&user, "123456"),
        Err(CoreError::Locked { .. })
    ));
    clock.advance(31);
    core.login(&user, "123456").unwrap();
}

#[test]
fn success_resets_the_failure_count() {
    let (mut core, _, user, _) = ready();
    fail_times(&mut core, &user, 4);
    core.login(&user, "123456").unwrap();
    fail_times(&mut core, &user, 4);
}

#[test]
fn lock_survives_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokari.db");
    let clock = TestClock::new();
    let user = {
        let mut core = Core::new(Db::open(&path).unwrap(), Box::new(clock.clone()));
        core.setup(setup_input()).unwrap();
        let user = core.users().unwrap()[0].0.clone();
        fail_times(&mut core, &user, 4);
        let _ = core.login(&user, "000000");
        user
    };
    let mut core = Core::new(Db::open(&path).unwrap(), Box::new(clock));
    assert!(matches!(
        core.login(&user, "123456"),
        Err(CoreError::Locked { .. })
    ));
}

#[test]
fn recovery_code_resets_pin() {
    let (mut core, _, user, code) = ready();
    assert_eq!(code.chars().filter(char::is_ascii_alphanumeric).count(), 16);
    core.reset_pin(&user, &code.to_lowercase(), "654321")
        .unwrap();
    core.login(&user, "654321").unwrap();
    assert!(matches!(
        core.login(&user, "123456"),
        Err(CoreError::WrongPin)
    ));
}

#[test]
fn wrong_recovery_counts_toward_lock() {
    let (mut core, _, user, code) = ready();
    for _ in 0..4 {
        assert!(matches!(
            core.reset_pin(&user, "AAAA-AAAA-AAAA-AAAA", "654321"),
            Err(CoreError::WrongRecoveryCode)
        ));
    }
    assert!(matches!(
        core.reset_pin(&user, "AAAA-AAAA-AAAA-AAAA", "654321"),
        Err(CoreError::Locked { .. })
    ));
    assert!(matches!(
        core.reset_pin(&user, &code, "654321"),
        Err(CoreError::Locked { .. })
    ));
}

#[test]
fn setup_twice_rejected() {
    let (mut core, ..) = ready();
    assert!(matches!(
        core.setup(setup_input()),
        Err(CoreError::InvalidInput(_))
    ));
}

#[test]
fn terminal_must_be_1_to_4_alphanumerics() {
    for terminal in ["", "K0001", "K-1", "Ｋ１"] {
        let mut core = Core::new(Db::open_in_memory().unwrap(), Box::new(TestClock::new()));
        let mut input = setup_input();
        input.store.terminal = terminal.into();
        assert!(
            matches!(core.setup(input), Err(CoreError::InvalidInput(_))),
            "{terminal}"
        );
    }
}

#[test]
fn login_attempts_are_audited() {
    let (mut core, _, user, _) = ready();
    let _ = core.login(&user, "000000");
    core.login(&user, "123456").unwrap();
    assert_eq!(
        audit_actions(&core),
        ["setup.completed", "auth.failed", "auth.login"]
    );
}

#[test]
fn pin_reset_and_settings_change_are_audited() {
    let (mut core, _, user, code) = ready();
    core.reset_pin(&user, &code, "654321").unwrap();
    let session = core.login(&user, "654321").unwrap();
    let mut store = core.store().unwrap();
    store.name = "Toko Baru".into();
    core.save_settings(&session, store, PrinterConfig::None)
        .unwrap();
    assert_eq!(core.store().unwrap().name, "Toko Baru");
    let actions = audit_actions(&core);
    assert!(actions.contains(&"auth.pin_reset".to_string()));
    assert!(actions.contains(&"settings.changed".to_string()));
}

#[test]
fn incomplete_printer_settings_are_rejected() {
    let (mut core, _, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    let store = core.store().unwrap();
    let paper = tokari_print::Paper::Mm58;
    for printer in [
        PrinterConfig::Windows {
            name: " ".into(),
            paper,
        },
        PrinterConfig::Sheet {
            name: " ".into(),
            paper,
        },
        PrinterConfig::Lan {
            host: "".into(),
            port: 9100,
            paper,
        },
        PrinterConfig::Lan {
            host: "192.168.1.20".into(),
            port: 0,
            paper,
        },
    ] {
        assert!(
            matches!(
                core.save_settings(&s, store.clone(), printer.clone()),
                Err(CoreError::InvalidInput(_))
            ),
            "{printer:?}"
        );
    }
}

#[test]
fn a_lock_cannot_outlast_30_seconds_after_the_clock_is_corrected() {
    let (mut core, clock, user, _) = ready();
    clock.advance(3 * 365 * 86_400);
    fail_times(&mut core, &user, 4);
    let _ = core.login(&user, "000000");
    clock.advance(-3 * 365 * 86_400);
    assert!(matches!(
        core.login(&user, "123456"),
        Err(CoreError::Locked { seconds: 30 })
    ));
    clock.advance(31);
    core.login(&user, "123456").unwrap();
}
