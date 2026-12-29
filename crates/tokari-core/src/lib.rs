//! Application flows: setup, login, products, checkout, and printing.

mod access;
mod auth;
mod backup;
mod bulk;
mod cash;
mod catalog;
mod check;
mod checkout;
mod clock;
mod config;
mod corrections;
mod customers;
mod expenses;
mod files;
mod import;
mod labels;
mod notes;
mod openings;
mod practice;
mod pricing;
mod printing;
mod purchases;
mod reference;
mod report;
mod reports;
mod stock;
mod upkeep;

use std::sync::Arc;

use tokari_data::{DataError, Db};
use tokari_domain::DomainError;

pub use access::{Access, Right, Role, UserInfo};
pub use auth::{Session, SetupInput, SetupStep};
pub use backup::{BackupReport, BackupStatus, RestorePreview};
pub use bulk::{BulkItem, BulkPlan, BulkWhat, label_name};
pub use cash::{DENOMINATIONS, DrawerCount, signed_rupiah};
pub use catalog::*;
pub use checkout::Checkout;
pub use clock::*;
pub use config::*;
pub use corrections::{Correctable, Correction, Exchange};
pub use customers::Account;
pub use expenses::EXPENSES;
pub use import::{Extras, ImportAction, ImportFailure, ImportItem, ImportPlan, unlikely_cost};
pub use labels::{LabelPaper, label_of};
pub use practice::Progress;
pub use pricing::{Due, UnitForm};
pub use printing::PrintJob;
pub use purchases::{BuyForm, BuyItem, SupplierAccount};
pub use reference::CatalogInfo;
pub use report::DayReport;
pub use reports::{
    Drill, Format, Period, Report, ReportKind, SHOWN, SortBy, day_name, period_name,
};
pub use stock::{Reason, StocktakeSheet};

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
    /// Someone with this right has to allow it.
    NeedsApproval(Right),
    /// A file could not be written.
    File(String),
    /// Holds a message for the cashier, with details.
    Refused(String),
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
    clock: Arc<dyn Clock>,
    /// `None` until it is opened, and when it cannot be.
    catalog: Option<tokari_catalog::Store>,
    /// A copy to practise on; see [`Core::practice`].
    practice: bool,
}

impl Core {
    pub fn new(db: Db, clock: Box<dyn Clock>) -> Core {
        Core {
            db,
            clock: clock.into(),
            catalog: None,
            practice: false,
        }
    }

    /// Audit entries as `(action, detail)`, oldest first.
    pub fn audit_entries(&self) -> Result<Vec<(String, Option<String>)>, CoreError> {
        Ok(tokari_data::audit::entries(self.db.read())?)
    }

    /// Audit action names, oldest first.
    pub fn audit_actions(&self) -> Result<Vec<String>, CoreError> {
        Ok(self.audit_entries()?.into_iter().map(|(a, _)| a).collect())
    }
}
