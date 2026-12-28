use serde::{Deserialize, Serialize};
use tokari_data::settings;
use tokari_print::Paper;

use crate::{Core, CoreError, Right, Session};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrinterConfig {
    #[default]
    None,
    Windows {
        name: String,
        paper: Paper,
    },
    /// An ordinary printer, with the receipt in the corner of an A4 page.
    Sheet {
        name: String,
        paper: Paper,
    },
    Lan {
        host: String,
        port: u16,
        paper: Paper,
    },
}

impl PrinterConfig {
    pub(crate) fn validated(&self) -> Result<(), CoreError> {
        match self {
            PrinterConfig::Windows { name, .. } | PrinterConfig::Sheet { name, .. }
                if name.trim().is_empty() =>
            {
                Err(CoreError::InvalidInput("Pilih printer Windows."))
            }
            PrinterConfig::Lan { host, port, .. } if host.trim().is_empty() || *port == 0 => Err(
                CoreError::InvalidInput("Isi alamat dan port printer, port biasanya 9100."),
            ),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreProfile {
    pub name: String,
    pub address: String,
    /// Prefix of receipt numbers, such as `K01`.
    pub terminal: String,
    /// Nothing is sold until the cash drawer has been opened.
    #[serde(default)]
    pub require_shift: bool,
    /// Days until a debt is due.
    #[serde(default = "default_credit_days")]
    pub credit_days: u16,
    /// Open the drawer when a sale takes in cash.
    #[serde(default)]
    pub auto_drawer: bool,
}

pub fn default_credit_days() -> u16 {
    30
}

impl StoreProfile {
    /// Trims the fields and checks them.
    pub(crate) fn validated(mut self) -> Result<StoreProfile, CoreError> {
        self.name = self.name.trim().to_string();
        self.address = self.address.trim().to_string();
        self.terminal = self.terminal.trim().to_ascii_uppercase();
        if self.name.is_empty() || self.name.chars().count() > 100 {
            return Err(CoreError::InvalidInput(
                "Isi nama toko, paling banyak 100 huruf.",
            ));
        }
        if self.address.chars().count() > 200 {
            return Err(CoreError::InvalidInput("Alamat paling banyak 200 huruf."));
        }
        if !(1..=365).contains(&self.credit_days) {
            return Err(CoreError::InvalidInput(
                "Jatuh tempo kasbon 1 sampai 365 hari.",
            ));
        }
        if !(1..=4).contains(&self.terminal.len())
            || !self.terminal.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(CoreError::InvalidInput(
                "Kode kasir 1 sampai 4 huruf atau angka, contoh K01.",
            ));
        }
        Ok(self)
    }
}

impl Core {
    pub fn store(&self) -> Result<StoreProfile, CoreError> {
        self.load_json("store")?
            .ok_or(CoreError::InvalidInput("Toko belum diatur."))
    }

    pub fn printer(&self) -> Result<PrinterConfig, CoreError> {
        Ok(self.load_json("printer")?.unwrap_or_default())
    }

    pub fn save_settings(
        &mut self,
        session: &Session,
        store: StoreProfile,
        printer: PrinterConfig,
    ) -> Result<(), CoreError> {
        self.allow(session, Right::Manage)?;
        let store = store.validated()?;
        printer.validated()?;
        let (store, printer) = (to_json(&store)?, to_json(&printer)?);
        let now = self.clock.now();
        self.db.write(|c| {
            settings::set(c, "store", &store)?;
            settings::set(c, "printer", &printer)?;
            tokari_data::audit::append(c, now, Some(&session.user_id), "settings.changed", None)
        })?;
        Ok(())
    }

    pub(crate) fn load_json<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Option<T>, CoreError> {
        match settings::get(self.db.read(), key)? {
            Some(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|_| CoreError::InvalidInput("Pengaturan tersimpan tidak terbaca.")),
            None => Ok(None),
        }
    }
}

pub(crate) fn to_json(value: &impl Serialize) -> Result<String, CoreError> {
    serde_json::to_string(value)
        .map_err(|_| CoreError::InvalidInput("Pengaturan tidak bisa disimpan."))
}
