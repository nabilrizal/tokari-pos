//! Newer versions of Tokari itself, everything the shop recorded in one file,
//! and the file for someone who helps.

use std::path::PathBuf;

use tokari_core::{CoreError, Report, Session};
use tokari_data::SCHEMA_VERSION;
use tokari_domain::Cell;
use tokari_update::{Job, Release, Task, VerifyingKey, WayBack, Workshop};

use super::office::{Doubt, Page, push, table};
use super::{App, Dialog, Effect, message};
use crate::diagnosis;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The installed program, and where it is replaced from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub workshop: Workshop,
    pub app: PathBuf,
    pub database: PathBuf,
    /// Versions are only taken from whoever holds the other half.
    pub trusted: VerifyingKey,
}

#[derive(Default)]
pub(super) struct Renewal {
    /// `None` when this copy cannot be replaced from within.
    place: Option<Place>,
    /// Someone waits for the answer, or Tokari looks by itself.
    asked: Option<bool>,
    found: Option<Release>,
    fetching: bool,
    failure: String,
}

/// Something that takes a while, done once the screen says so.
pub(super) enum Work {
    Export,
    /// With the installer that was fetched.
    Install(PathBuf),
}

impl Work {
    pub fn label(&self) -> &'static str {
        match self {
            Work::Export => "Menulis semua data ke Excel, tunggu sebentar.",
            Work::Install(_) => "Membuat backup sebelum memperbarui, tunggu sebentar.",
        }
    }
}

impl App {
    /// Lets Tokari replace itself, and tells how that went the last time.
    pub fn set_place(&mut self, place: Place) {
        if let Some(outcome) = place.workshop.take_outcome() {
            let failed = !outcome.failure.is_empty();
            let why = failed.then_some(outcome.failure.as_str());
            // Not being able to write this down is no reason to keep it quiet.
            let _ = self.core.after_update(&outcome.version, why);
            self.notice = match why {
                None => format!("Kembali memakai Tokari {}.", outcome.version),
                Some(why) => format!(
                    "Pergantian versi tidak jadi: {why}. Tokari {} tetap dipakai dan datanya \
                     seperti semula.",
                    outcome.version
                ),
            };
            self.renewal.failure = outcome.failure;
        }
        let kept = place.workshop.kept_release(VERSION, &place.trusted);
        self.renewal.found = kept.map(|(release, _)| release);
        self.renewal.place = Some(place);
    }

    /// Said by a version that was just put in place.
    pub fn renewed(&mut self) {
        let _ = self.core.after_update(VERSION, None);
        self.notice = format!("Tokari sudah diperbarui ke versi {VERSION}.");
    }

    /// The version found, if it is not in use yet.
    pub(super) fn newer_version(&self) -> Option<&str> {
        self.renewal.found.as_ref().map(|r| r.version.as_str())
    }

    fn way_back(&self) -> Option<WayBack> {
        self.renewal.place.as_ref()?.workshop.way_back(VERSION)
    }

    pub(super) fn renewal_page(&self) -> Result<Report, CoreError> {
        let r = &self.renewal;
        let mut report = table("Pembaruan", &["Bagian", "Versi", "Keterangan"]);
        let mut row = |part: &str, version: String, what: String| {
            let cells = vec![Cell::text(part), Cell::Text(version), Cell::Text(what)];
            push(&mut report, cells, None);
        };
        row(
            "Aplikasi",
            VERSION.into(),
            match &r.found {
                Some(new) => format!("Versi {} tersedia", new.version),
                None => String::new(),
            },
        );
        row(
            "Data toko",
            SCHEMA_VERSION.to_string(),
            match &r.found {
                Some(new) if new.schema != SCHEMA_VERSION => {
                    "Disesuaikan otomatis saat memperbarui".into()
                }
                _ => String::new(),
            },
        );
        let catalog = match self.core.catalog_info()?.version {
            version if version.is_empty() => "tidak ada".into(),
            version => version,
        };
        row(
            "Katalog barcode",
            catalog,
            "Diperbarui di Toko, Katalog barcode".into(),
        );
        for new in r.found.iter() {
            for note in &new.notes {
                row("Yang baru", new.version.clone(), note.clone());
            }
        }
        let mut note: Vec<String> = Vec::new();
        if r.place.is_none() {
            note.push(
                "Salinan ini tidak dipasang lewat installer, jadi versi baru dipasang sendiri."
                    .into(),
            );
        }
        let (checks, checked) = self.core.update_checks()?;
        if r.asked.is_some() {
            note.push("Sedang memeriksa.".into());
        } else if r.fetching {
            note.push("Sedang mengunduh. Tokari tetap bisa dipakai.".into());
        } else {
            note.push(match checks {
                true => "Diperiksa sekali sehari lewat internet.".into(),
                false => "Tidak diperiksa otomatis.".into(),
            });
            if let Some(at) = checked {
                note.push(format!("Terakhir diperiksa {}.", self.core.local_time(at)));
            }
        }
        if !r.failure.is_empty() {
            note.push(format!("Yang terakhir gagal. {}", r.failure));
        }
        if let Some(way) = self.way_back() {
            note.push(format!("Versi {} masih disimpan.", way.from));
        }
        report.table.note = note.join(" ");
        Ok(report)
    }

    pub(super) fn renewal_actions(&self) -> Vec<(&'static str, String)> {
        let r = &self.renewal;
        let mut found = vec![("u", "Cek pembaruan".to_string())];
        let on = matches!(self.core.update_checks(), Ok((true, _)));
        let switch = if on {
            "Matikan otomatis"
        } else {
            "Cek otomatis"
        };
        found.push(("i", switch.into()));
        if let (Some(new), Some(_), false) = (&r.found, &r.place, r.fetching) {
            found.push(("p", format!("Pasang {}", new.version)));
        }
        if let Some(way) = self.way_back() {
            found.push(("b", format!("Kembali ke {}", way.from)));
        }
        found
    }

    pub(super) fn renewal_key(&mut self, s: &Session, key: &str) -> Result<Vec<Effect>, CoreError> {
        match key {
            "u" => {
                let running = self.renewal.asked.replace(true).is_some();
                self.rebuild(s)?;
                if !running {
                    return Ok(vec![Effect::FetchRelease]);
                }
            }
            "i" => {
                let allowed = !self.core.update_checks()?.0;
                self.core.allow_update_checks(s, allowed)?;
                self.renewal.failure.clear();
                self.rebuild(s)?;
                self.notice = match allowed {
                    true => "Tokari akan memeriksa versi baru sekali sehari lewat internet. Data \
                             toko tidak dikirim, dan memasangnya tetap menunggu Anda."
                        .into(),
                    false => "Tokari tidak memeriksa versi baru sendiri.".into(),
                };
            }
            "p" => {
                self.ready_to_renew(s)?;
                if let Some(new) = &self.renewal.found {
                    let title = format!(
                        "Pasang versi {}? Tokari membuat backup, menutup, lalu terbuka lagi \
                         sendiri. Bila versi baru tidak mau terbuka, versi ini dikembalikan.",
                        new.version
                    );
                    self.confirm(Doubt::InstallUpdate, title, "Pasang");
                }
            }
            _ => {
                self.ready_to_renew(s)?;
                if let Some(way) = self.way_back() {
                    if way.schema_changed && self.core.recorded_since(&way.backup)? {
                        return Err(CoreError::InvalidInput(
                            "Sudah ada yang dicatat dengan versi ini, dan versi lama tidak bisa \
                             membacanya. Jadi tidak bisa kembali.",
                        ));
                    }
                    let title = format!(
                        "Kembali ke versi {}? Tokari menutup, lalu terbuka lagi sendiri.",
                        way.from
                    );
                    self.confirm(Doubt::PreviousVersion, title, "Kembali");
                }
            }
        }
        Ok(Vec::new())
    }

    /// Refuses while something is going on that a restart would cut short.
    fn ready_to_renew(&self, s: &Session) -> Result<(), CoreError> {
        self.core.may_update(s)?;
        if !self.cart.lines().is_empty() || self.exchange.is_some() {
            return Err(CoreError::InvalidInput(
                "Selesaikan atau kosongkan nota dulu, baru ganti versi.",
            ));
        }
        if self.office.buying.is_some() {
            return Err(CoreError::InvalidInput(
                "Ada faktur pembelian yang belum disimpan. Simpan atau buang dulu.",
            ));
        }
        Ok(())
    }

    /// Goes ahead with what was asked on this page.
    pub(super) fn settle_renewal(
        &mut self,
        s: &Session,
        doubt: &Doubt,
    ) -> Result<Vec<Effect>, CoreError> {
        self.ready_to_renew(s)?;
        if *doubt == Doubt::InstallUpdate {
            let Some(release) = self.renewal.found.clone() else {
                return Ok(Vec::new());
            };
            self.renewal.fetching = true;
            self.renewal.failure.clear();
            self.rebuild(s)?;
            return Ok(vec![Effect::FetchInstaller(release)]);
        }
        let Some(way) = self.way_back() else {
            return Ok(Vec::new());
        };
        let data = way.schema_changed;
        self.replace(Task::GoBack { data }, way)
    }

    /// Looks for a newer version if that is allowed and it is time.
    pub fn release_due(&mut self) -> Option<Effect> {
        let r = &mut self.renewal;
        if r.asked.is_some() || r.fetching || !matches!(self.core.update_check_due(), Ok(true)) {
            return None;
        }
        r.asked = Some(false);
        Some(Effect::FetchRelease)
    }

    /// What came of looking: a version with its signed description, or nothing
    /// newer.
    pub fn release_fetched(&mut self, result: Result<Option<(Release, Vec<u8>)>, String>) {
        let waited = self.renewal.asked.take() == Some(true);
        let waiting = waited && self.on_renewal_page();
        self.renewal.failure.clear();
        match result {
            Err(reason) => {
                if waiting {
                    self.error = reason.clone();
                }
                self.renewal.failure = reason;
            }
            Ok(found) => {
                // At worst it is asked again sooner than needed.
                let _ = self.on_shop(|app| app.core.update_checked());
                if waiting {
                    self.notice = match &found {
                        Some((new, _)) => format!("Versi {} tersedia.", new.version),
                        None => "Tokari sudah versi terbaru.".into(),
                    };
                }
                if let (Some((_, described)), Some(place)) = (&found, &self.renewal.place)
                    && let Err(e) = place.workshop.keep_release(described)
                {
                    self.renewal.failure = e.to_string();
                }
                self.renewal.found = found.map(|(release, _)| release);
            }
        }
        self.renewal_moved();
    }

    /// What came of fetching the installer.
    pub fn installer_fetched(&mut self, result: Result<PathBuf, String>) -> Vec<Effect> {
        self.renewal.fetching = false;
        let mut effects = Vec::new();
        match result {
            Err(reason) => {
                if self.on_renewal_page() {
                    self.error = reason.clone();
                }
                self.renewal.failure = reason;
            }
            // Whoever went on to something else is not cut short. Asking again
            // finds the installer already there.
            Ok(installer) if self.on_renewal_page() => {
                self.working = Some(Work::Install(installer));
                effects.push(Effect::Work);
            }
            Ok(_) => {}
        }
        self.renewal_moved();
        effects
    }

    fn on_renewal_page(&self) -> bool {
        self.screen == super::Screen::Office
            && self.page() == Some(&Page::Renewal)
            && self.dialog == Dialog::None
    }

    fn renewal_moved(&mut self) {
        if let (Some(Page::Renewal), Some(s)) = (self.page(), self.session.clone()) {
            // The old page stays if it cannot be read again.
            let _ = self.rebuild(&s);
        }
    }

    /// Does what [`Effect::Work`] asked for.
    pub fn work(&mut self) -> Vec<Effect> {
        let (Some(work), Some(s)) = (self.working.take(), self.session.clone()) else {
            return Vec::new();
        };
        let done = match work {
            Work::Export => self.export_everything(&s).map(|()| Vec::new()),
            Work::Install(installer) => self.install_update(&s, installer),
        };
        done.unwrap_or_else(|e| {
            self.error = message(&e);
            Vec::new()
        })
    }

    /// The copy that would do the job did not start.
    pub fn not_replaced(&mut self, why: &str) {
        self.error = format!("Tokari tidak bisa diganti: {why}");
    }

    fn install_update(
        &mut self,
        s: &Session,
        installer: PathBuf,
    ) -> Result<Vec<Effect>, CoreError> {
        self.ready_to_renew(s)?;
        let Some(place) = &self.renewal.place else {
            return Ok(Vec::new());
        };
        let workshop = place.workshop.clone();
        let Some((new, release)) = workshop.kept_release(VERSION, &place.trusted) else {
            return Err(CoreError::InvalidInput("Periksa pembaruan sekali lagi."));
        };
        let backup = self.core.before_update(s, &new.version, &workshop.0)?;
        let way = WayBack {
            from: VERSION.into(),
            to: new.version,
            old_app: workshop.old_app(VERSION),
            backup,
            schema_changed: new.schema != SCHEMA_VERSION,
        };
        self.replace(Task::Update { installer, release }, way)
    }

    fn replace(&self, task: Task, way: WayBack) -> Result<Vec<Effect>, CoreError> {
        let Some(place) = &self.renewal.place else {
            return Ok(Vec::new());
        };
        let job = Job {
            task,
            way,
            app: place.app.clone(),
            database: place.database.clone(),
        };
        let prepared = place.workshop.prepare(&place.app, &job);
        let (helper, job) = prepared.map_err(refused)?;
        Ok(vec![Effect::Replace { helper, job }])
    }

    pub(super) fn data_page(&self, s: &Session) -> Result<Report, CoreError> {
        let mut report = table("Data toko", &["Isi", "Baris"]);
        // An admin may not take everything along, but can ask for help.
        let held = match self.core.everything(s) {
            Err(CoreError::NeedsApproval(_)) => Vec::new(),
            held => held?,
        };
        for (name, rows) in held {
            push(&mut report, vec![Cell::text(name), Cell::Count(rows)], None);
        }
        report.table.note = "Ekspor semua menulis satu berkas Excel, satu lembar per jenis. PIN \
                             tidak ikut. Berkas diagnosa berisi versi dan catatan galat tanpa \
                             nama atau isi data toko, untuk dikirim saat minta bantuan."
            .into();
        Ok(report)
    }

    pub(super) fn data_key(&mut self, key: &str) -> Result<Vec<Effect>, CoreError> {
        if key == "s" {
            self.working = Some(Work::Export);
            return Ok(vec![Effect::Work]);
        }
        let dir = self.output_dir();
        let path = diagnosis::write(&dir, &self.core.diagnosis()?)
            .map_err(|e| CoreError::File(e.to_string()))?;
        self.notice = format!("Disimpan: {}", path.display());
        Ok(Vec::new())
    }

    fn export_everything(&mut self, s: &Session) -> Result<(), CoreError> {
        let path = self.core.export_everything(s, &self.output_dir())?;
        self.notice = format!("Disimpan: {}", path.display());
        Ok(())
    }
}

fn refused(e: tokari_update::UpdateError) -> CoreError {
    CoreError::Refused(e.to_string())
}
