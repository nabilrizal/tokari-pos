//! Updates of the program itself, everything in one file, and what to send to
//! someone who helps.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use tokari_data::{SCHEMA_VERSION, audit, backup, export, settings, shifts};
use tokari_sheet::{BigBook, Plain, SheetError};

use crate::files::reserve;
use crate::{Core, CoreError, PrinterConfig, Right, Session};

const CHECKS: &str = "update_checks";
const LAST_CHECK: &str = "update_checked";
const HOURS_BETWEEN: i64 = 24;

impl From<SheetError> for CoreError {
    fn from(e: SheetError) -> CoreError {
        CoreError::File(match e {
            SheetError::Unreadable(cause) => cause,
            _ => "tidak bisa ditulis".into(),
        })
    }
}

impl Core {
    /// Whether Tokari may look for updates by itself, and when it last did.
    pub fn update_checks(&self) -> Result<(bool, Option<DateTime<Utc>>), CoreError> {
        let read = |key| settings::get(self.db.read(), key);
        let on = read(CHECKS)?.as_deref() == Some("1");
        Ok((on, read(LAST_CHECK)?.and_then(|t| t.parse().ok())))
    }

    pub fn allow_update_checks(&mut self, s: &Session, allowed: bool) -> Result<(), CoreError> {
        self.allow(s, Right::Manage)?;
        let value = if allowed { "1" } else { "0" };
        let now = self.clock.now();
        self.db.write(|c| {
            settings::set(c, CHECKS, value)?;
            audit::append(c, now, Some(&s.user_id), "update.checks", Some(value))
        })?;
        Ok(())
    }

    pub fn update_check_due(&self) -> Result<bool, CoreError> {
        let (on, checked) = self.update_checks()?;
        let now = self.clock.now();
        // One from the future was made with the clock set wrong.
        let recent =
            checked.is_some_and(|at| at <= now && now - at < Duration::hours(HOURS_BETWEEN));
        Ok(on && !self.practice && !recent)
    }

    pub fn update_checked(&mut self) -> Result<(), CoreError> {
        let now = self.clock.now().to_rfc3339();
        Ok(self.db.write(|c| settings::set(c, LAST_CHECK, &now))?)
    }

    /// Refuses while it is no time to replace the program.
    pub fn may_update(&self, s: &Session) -> Result<(), CoreError> {
        self.allow(s, Right::Manage)?;
        if shifts::current(self.db.read())?.is_some() {
            return Err(CoreError::InvalidInput(
                "Kas masih dibuka. Tutup kas dulu, baru ganti versi.",
            ));
        }
        Ok(())
    }

    /// Puts a checked copy of the data in `dir`, to go back to if `to` fails.
    pub fn before_update(
        &mut self,
        s: &Session,
        to: &str,
        dir: &Path,
    ) -> Result<PathBuf, CoreError> {
        self.may_update(s)?;
        let now = self.clock.now();
        let detail = format!("{} -> {to}", env!("CARGO_PKG_VERSION"));
        self.db
            .write(|c| audit::append(c, now, Some(&s.user_id), "update.started", Some(&detail)))?;
        let stamp = self.clock.local(now).format("%Y%m%d-%H%M%S");
        Ok(backup::create(
            &self.db,
            dir,
            &format!("sebelum-{to}-{stamp}"),
        )?)
    }

    /// Records how replacing the program went.
    pub fn after_update(&mut self, version: &str, failure: Option<&str>) -> Result<(), CoreError> {
        let now = self.clock.now();
        let (action, detail) = match failure {
            None => ("update.installed", version.to_string()),
            Some(why) => ("update.failed", format!("{version}: {why}")),
        };
        self.db
            .write(|c| audit::append(c, now, None, action, Some(&detail)))?;
        Ok(())
    }

    /// Whether going back to `backup` would lose sales, stock, or money recorded
    /// since it was made.
    pub fn recorded_since(&self, backup: &Path) -> Result<bool, CoreError> {
        Ok(backup::records_differ(&self.db, backup)?)
    }

    /// What [`Core::export_everything`] writes, and how much of it there is.
    pub fn everything(&self, s: &Session) -> Result<Vec<(&'static str, i64)>, CoreError> {
        self.allow_everything(s)?;
        export::SHEETS
            .iter()
            .map(|sheet| Ok((sheet.name, export::size(self.db.read(), sheet)?)))
            .collect()
    }

    fn allow_everything(&self, s: &Session) -> Result<(), CoreError> {
        for right in [Right::Manage, Right::SeeCost, Right::Reports] {
            self.allow(s, right)?;
        }
        Ok(())
    }

    /// Writes everything the shop has recorded into one workbook in `dir`.
    pub fn export_everything(&mut self, s: &Session, dir: &Path) -> Result<PathBuf, CoreError> {
        self.allow_everything(s)?;
        let now = self.clock.now();
        let stamp = self.clock.local(now).format("%Y%m%d-%H%M");
        let (path, part) = reserve(dir, &format!("data-toko-{stamp}"), "xlsx")?;
        let mut book = BigBook::default();
        let written = export::SHEETS
            .iter()
            .try_for_each(|sheet| {
                // Both closures need the book, one after the other.
                let book = std::cell::RefCell::new(&mut book);
                export::read(
                    self.db.read(),
                    sheet,
                    |heading| Ok(book.borrow_mut().sheet(sheet.name, heading)?),
                    |cells| {
                        let cells: Vec<Plain> = cells.iter().map(plain).collect();
                        Ok(book.borrow_mut().row(&cells)?)
                    },
                )
            })
            .and_then(|()| Ok(book.save(&part)?))
            .and_then(|()| {
                std::fs::rename(&part, &path).map_err(|e| CoreError::File(e.to_string()))
            });
        if let Err(e) = written {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        self.db
            .write(|c| audit::append(c, now, Some(&s.user_id), "data.exported", None))?;
        Ok(path)
    }

    /// What helps someone find a fault and says nothing about the shop: no
    /// names, amounts, or addresses.
    pub fn diagnosis(&self) -> Result<Vec<String>, CoreError> {
        let c = self.db.read();
        let store = self.store().unwrap_or_default();
        let (found, day) = self.check_result()?;
        let status = self.backup_status()?;
        let when = |at: Option<DateTime<Utc>>| at.map_or("belum".into(), |at| self.local_time(at));
        let yes = |on: bool| if on { "ya" } else { "tidak" };
        let printer = match self.printer()? {
            PrinterConfig::None => "tidak ada",
            PrinterConfig::Windows { .. } => "printer struk lewat Windows",
            PrinterConfig::Sheet { .. } => "printer biasa A4",
            PrinterConfig::Lan { .. } => "printer struk lewat jaringan",
        };
        let mut lines = vec![
            format!("Skema data: {SCHEMA_VERSION}"),
            format!("Katalog: {}", self.catalog_info()?.version),
            format!("Printer: {printer}"),
            format!("Wajib buka kas: {}", yes(store.require_shift)),
            format!("PKP: {}", yes(store.pkp)),
            format!("Pembulatan: {}", store.round_to),
            format!("Backup di PC ini: {}", when(status.local_last)),
            format!(
                "Backup di PC ini gagal: {}",
                yes(status.local_error.is_some())
            ),
            format!("Folder backup dipilih: {}", yes(status.folder.is_some())),
            format!("Backup di folder: {}", when(status.external_last)),
            format!(
                "Backup di folder gagal: {}",
                yes(status.external_error.is_some())
            ),
            format!("Pemeriksaan data: {}", day.unwrap_or("belum".into())),
            format!("Temuan pemeriksaan: {}", found.len()),
        ];
        for (table, rows) in export::counts(c)? {
            lines.push(format!("Baris {table}: {rows}"));
        }
        Ok(lines)
    }
}

fn plain<'a>(value: &export::Value<'a>) -> Plain<'a> {
    match *value {
        export::Value::Empty => Plain::Empty,
        export::Value::Number(n) => Plain::Number(n),
        export::Value::Text(t) => Plain::Text(t),
    }
}
