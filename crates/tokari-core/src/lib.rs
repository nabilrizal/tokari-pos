//! Application flows: setup, login, products, checkout, and printing.

mod auth;
mod clock;
mod config;

use tokari_data::{DataError, Db};
use tokari_domain::DomainError;

pub use auth::{Session, SetupInput};
pub use clock::*;
pub use config::*;

#[derive(Debug)]
pub enum CoreError {
    Data(DataError),
    Domain(DomainError),
    InvalidPin,
    /// Holds a message for the cashier.
    InvalidInput(&'static str),
    WrongPin,
    Locked {
        seconds: i64,
    },
    WrongRecoveryCode,
}

impl From<DataError> for CoreError {
    fn from(e: DataError) -> Self {
        CoreError::Data(e)
    }
}

impl From<DomainError> for CoreError {
    fn from(e: DomainError) -> Self {
        CoreError::Domain(e)
    }
}

pub struct Core {
    db: Db,
    clock: Box<dyn Clock>,
}

impl Core {
    pub fn new(db: Db, clock: Box<dyn Clock>) -> Core {
        Core { db, clock }
    }

    /// Audit action names, oldest first.
    pub fn audit_actions(&self) -> Result<Vec<String>, CoreError> {
        Ok(tokari_data::audit::actions(self.db.read())?)
    }
}
