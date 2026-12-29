use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use chrono::Duration;
use tokari_data::{audit, settings, users};

use crate::access::Grant;
use crate::config::to_json;
use crate::{Core, CoreError, PrinterConfig, Role, StoreProfile};

const MAX_ATTEMPTS: u32 = 5;
const LOCK_SECONDS: i64 = 30;
/// No 0, 1, I, or O, which are easy to confuse on paper.
const CODE_ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

#[derive(Debug, Clone, Default)]
pub struct SetupInput {
    pub store: StoreProfile,
    pub admin_name: String,
    pub pin: String,
    pub printer: PrinterConfig,
}

/// The questions a new shop answers, one screen each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStep {
    Trade,
    Store,
    Money,
    Printer,
    Owner,
}

impl SetupStep {
    pub const ALL: [SetupStep; 5] = [
        SetupStep::Trade,
        SetupStep::Store,
        SetupStep::Money,
        SetupStep::Printer,
        SetupStep::Owner,
    ];
}

impl SetupInput {
    /// Checks the answers of one screen.
    pub fn check(&self, step: SetupStep) -> Result<(), CoreError> {
        match step {
            SetupStep::Trade => Ok(()),
            SetupStep::Store => self.store.clone().named().map(|_| ()),
            SetupStep::Money => self.store.clone().priced().map(|_| ()),
            SetupStep::Printer => self.printer.validated(),
            SetupStep::Owner => {
                owner_name(&self.admin_name)?;
                check_pin_format(&self.pin)
            }
        }
    }
}

fn owner_name(name: &str) -> Result<&str, CoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 50 {
        return Err(CoreError::InvalidInput(
            "Isi nama pengguna, paling banyak 50 huruf.",
        ));
    }
    Ok(name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub user_id: String,
    pub user_name: String,
    pub(crate) grant: Option<Grant>,
}

#[derive(Clone, Copy)]
pub(crate) enum Secret {
    Pin,
    Recovery,
}

pub(crate) fn check_pin_format(pin: &str) -> Result<(), CoreError> {
    if pin.len() == 6 && pin.bytes().all(|b| b.is_ascii_digit()) {
        Ok(())
    } else {
        Err(CoreError::InvalidPin)
    }
}

pub(crate) fn hash(secret: &str) -> Result<String, CoreError> {
    Argon2::default()
        .hash_password(secret.as_bytes())
        .map(|h| h.to_string())
        .map_err(|_| CoreError::InvalidInput("PIN tidak bisa diproses."))
}

fn new_recovery_code() -> Result<String, CoreError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| CoreError::InvalidInput("Kode pemulihan tidak bisa dibuat."))?;
    Ok(bytes
        .iter()
        .map(|b| CODE_ALPHABET[usize::from(b % 32)] as char)
        .collect())
}

fn plain_code(input: &str) -> String {
    input
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_uppercase()
}

impl Core {
    pub fn needs_setup(&self) -> Result<bool, CoreError> {
        Ok(users::list_active(self.db.read())?.is_empty())
    }

    /// Creates the store and its owner. Returns the recovery code, which is
    /// shown once and only its hash is kept.
    pub fn setup(&mut self, input: SetupInput) -> Result<String, CoreError> {
        if !self.needs_setup()? {
            return Err(CoreError::InvalidInput("Toko sudah diatur."));
        }
        let store = input.store.validated()?;
        input.printer.validated()?;
        let name = owner_name(&input.admin_name)?.to_string();
        check_pin_format(&input.pin)?;
        let code = new_recovery_code()?;
        let user = users::UserRow {
            id: uuid::Uuid::now_v7().to_string(),
            name,
            role: Role::Owner.code().into(),
            pin_hash: hash(&input.pin)?,
            recovery_hash: Some(hash(&code)?),
            failed_count: 0,
            locked_until: None,
        };
        let (store, printer) = (to_json(&store)?, to_json(&input.printer)?);
        let now = self.clock.now();
        self.db.write(|c| {
            users::insert(c, &user)?;
            settings::set(c, "store", &store)?;
            settings::set(c, "printer", &printer)?;
            audit::append(c, now, Some(&user.id), "setup.completed", None)
        })?;
        let groups: Vec<&str> = code
            .as_bytes()
            .chunks(4)
            .filter_map(|g| std::str::from_utf8(g).ok())
            .collect();
        Ok(groups.join("-"))
    }

    /// Active users as `(id, name)`.
    pub fn users(&self) -> Result<Vec<(String, String)>, CoreError> {
        Ok(users::list_active(self.db.read())?
            .into_iter()
            .map(|u| (u.id, u.name))
            .collect())
    }

    pub fn login(&mut self, user_id: &str, pin: &str) -> Result<Session, CoreError> {
        let user = self.verify(user_id, pin, Secret::Pin)?;
        let now = self.clock.now();
        self.db
            .write(|c| audit::append(c, now, Some(&user.id), "auth.login", None))?;
        Ok(Session {
            user_id: user.id,
            user_name: user.name,
            grant: None,
        })
    }

    pub fn reset_pin(
        &mut self,
        user_id: &str,
        recovery: &str,
        new_pin: &str,
    ) -> Result<(), CoreError> {
        check_pin_format(new_pin)?;
        if users::get(self.db.read(), user_id)?.recovery_hash.is_none() {
            return Err(CoreError::InvalidInput(
                "Pengguna ini tidak punya kode pemulihan. Minta pemilik atau admin mengganti PIN \
                 di Pengaturan, Pengguna.",
            ));
        }
        let user = self.verify(user_id, &plain_code(recovery), Secret::Recovery)?;
        let pin_hash = hash(new_pin)?;
        let now = self.clock.now();
        self.db.write(|c| {
            users::set_pin(c, &user.id, &pin_hash)?;
            audit::append(c, now, Some(&user.id), "auth.pin_reset", None)
        })?;
        Ok(())
    }

    /// Checks a PIN or recovery code. Both share one failure counter and lock.
    pub(crate) fn verify(
        &mut self,
        user_id: &str,
        given: &str,
        kind: Secret,
    ) -> Result<users::UserRow, CoreError> {
        let user = users::get(self.db.read(), user_id)?;
        let now = self.clock.now();
        if let Some(until) = user.locked_until.filter(|until| *until > now) {
            // A lock written while the PC clock ran ahead would last for years.
            if until - now > Duration::seconds(LOCK_SECONDS) {
                let until = now + Duration::seconds(LOCK_SECONDS);
                self.db
                    .write(|c| users::set_failures(c, &user.id, 0, Some(until)))?;
                return Err(CoreError::Locked {
                    seconds: LOCK_SECONDS,
                });
            }
            let seconds = (until - now).num_milliseconds().div_euclid(1000).max(1);
            return Err(CoreError::Locked { seconds });
        }
        let stored = match kind {
            Secret::Pin => Some(user.pin_hash.as_str()),
            Secret::Recovery => user.recovery_hash.as_deref(),
        };
        let matches = stored.is_some_and(|stored| {
            Argon2::default()
                .verify_password(given.as_bytes(), stored)
                .is_ok()
        });
        if matches {
            self.db
                .write(|c| users::set_failures(c, &user.id, 0, None))?;
            return Ok(user);
        }
        let failures = user.failed_count + 1;
        let lock = failures >= MAX_ATTEMPTS;
        let until = lock.then(|| now + Duration::seconds(LOCK_SECONDS));
        self.db.write(|c| {
            users::set_failures(c, &user.id, if lock { 0 } else { failures }, until)?;
            audit::append(c, now, Some(&user.id), "auth.failed", None)
        })?;
        Err(match (lock, kind) {
            (true, _) => CoreError::Locked {
                seconds: LOCK_SECONDS,
            },
            (false, Secret::Pin) => CoreError::WrongPin,
            (false, Secret::Recovery) => CoreError::WrongRecoveryCode,
        })
    }
}
