//! A new shop: the questions it begins with, what is left to do, what was owed
//! before, and practising.

use tokari_core::{Core, CoreError, Report, Right, Session, SetupInput, SetupStep, StoreProfile};
use tokari_core::{Trade, day_name};
use tokari_data::openings::Party;
use tokari_data::products::ProductRow;
use tokari_domain::{Cell, Money, format_rupiah};

use super::form::{Form, FormKind, text, typed_date};
use super::office::{Doubt, Office, Page, push, table};
use super::pricing::typed_qty;
use super::stock::stock_text;
use super::{App, Dialog, Screen, message};

/// The questions of the first screen, one page each.
#[derive(Default)]
pub(super) struct Wizard {
    step: usize,
    trade: Option<usize>,
    store: StoreProfile,
    /// Counts what a trade filled in, so that changes are not overwritten.
    loads: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetupView {
    /// Position in [`SetupStep::ALL`].
    pub step: usize,
    pub store: StoreProfile,
    pub loads: u32,
}

/// The shop itself, put aside while someone practises on a copy.
pub(super) struct Aside {
    core: Core,
    session: Session,
    office: Office,
    unprinted: Vec<(String, String)>,
}

/// What the start page leads to, in the order shown.
#[derive(Clone, Copy)]
enum Step {
    Products,
    Openings,
    Practice,
    Backup,
    Printer,
    Users,
    Sale,
}

const STEPS: [Step; 7] = [
    Step::Products,
    Step::Openings,
    Step::Practice,
    Step::Backup,
    Step::Printer,
    Step::Users,
    Step::Sale,
];

impl App {
    pub(super) fn setup_view(&self) -> SetupView {
        SetupView {
            step: self.wizard.step,
            store: self.wizard.store.clone(),
            loads: self.wizard.loads,
        }
    }

    /// Goes on to the next page if the answers on this one make sense.
    pub(super) fn setup_next(&mut self, trade: usize, input: SetupInput) -> Result<(), CoreError> {
        let step = SetupStep::ALL[self.wizard.step];
        input.check(step)?;
        // Coming back to look must not undo what was changed since.
        if step == SetupStep::Trade && self.wizard.trade != Some(trade) {
            let chosen = Trade::ALL.get(trade).copied().unwrap_or(Trade::Other);
            self.wizard.trade = Some(trade);
            self.wizard.store = chosen.applied(input.store);
            self.wizard.loads += 1;
        }
        self.wizard.step = (self.wizard.step + 1).min(SetupStep::ALL.len() - 1);
        Ok(())
    }

    pub(super) fn setup_back(&mut self) {
        self.wizard.step = self.wizard.step.saturating_sub(1);
    }

    pub(super) fn start_page(&self) -> Result<Report, CoreError> {
        let p = self.core.progress()?;
        let mut report = table("Langkah awal", &["Langkah", "Keadaan", "Gunanya"]);
        for step in STEPS {
            let (name, done, count, what) = match step {
                Step::Products => (
                    "Isi barang",
                    p.products > 0,
                    format!(", {} barang", format_rupiah(Money(p.products as i64))),
                    "Ketik satu per satu, atau impor dari Excel dengan Ctrl+I",
                ),
                Step::Openings => (
                    "Saldo awal",
                    p.openings > 0,
                    format!(", {} utang piutang", p.openings),
                    "Kasbon pelanggan, utang supplier, dan stok sebelum memakai Tokari",
                ),
                Step::Practice => (
                    "Latihan jualan",
                    p.practised,
                    String::new(),
                    "Coba menjual tanpa takut salah. Tidak masuk laporan",
                ),
                Step::Backup => (
                    "Folder backup",
                    p.folder,
                    String::new(),
                    "Salinan data di flashdisk, untuk kalau PC rusak",
                ),
                Step::Printer => (
                    "Printer struk",
                    p.printer,
                    String::new(),
                    "Boleh tanpa printer. Struk bisa disimpan sebagai PDF",
                ),
                Step::Users => (
                    "Pengguna lain",
                    p.users > 1,
                    format!(", {} orang", p.users),
                    "Kasir dengan PIN dan hak masing-masing",
                ),
                Step::Sale => (
                    "Penjualan pertama",
                    p.sold,
                    String::new(),
                    "Buka layar jual dan mulai",
                ),
            };
            let state = match done {
                true => format!("Sudah{count}"),
                false => "Belum".into(),
            };
            push(
                &mut report,
                vec![Cell::text(name), Cell::Text(state), Cell::text(what)],
                None,
            );
        }
        report.table.note =
            "Pilih dengan panah, buka dengan Enter. Urutannya bebas dan boleh dikerjakan nanti."
                .into();
        Ok(report)
    }

    /// Opens what the start page says at `index`.
    pub(super) fn start_step(&mut self, s: &Session, index: usize) -> Result<(), CoreError> {
        let Some(step) = STEPS.get(index) else {
            return Ok(());
        };
        match step {
            Step::Openings => return self.go(s, Page::Openings),
            Step::Practice => return self.start_practice(s),
            Step::Products => self.open_products()?,
            Step::Backup | Step::Printer => self.screen = Screen::Settings,
            Step::Users => {
                self.load_users(s, None)?;
                self.screen = Screen::Users;
            }
            Step::Sale => self.screen = Screen::Sale,
        }
        self.office.pages.clear();
        Ok(())
    }

    pub(super) fn openings_page(&self, s: &Session) -> Result<Report, CoreError> {
        let columns = ["Nama", "Jenis", "Jatuh tempo", "Jumlah"];
        let mut report = table("Saldo awal", &columns);
        for found in self.core.openings(s)? {
            let row = vec![
                Cell::Text(found.name),
                Cell::text(match found.party {
                    Party::Customer => "Kasbon pelanggan",
                    Party::Supplier => "Utang ke supplier",
                }),
                Cell::text(day_name(found.due)),
                Cell::Money(found.amount),
            ];
            push(&mut report, row, None);
        }
        report.table.note = "Utang piutang dari sebelum memakai Tokari. Ikut ditagih, tidak \
                             dihitung sebagai penjualan atau pembelian. Untuk stok awal satu \
                             barang, scan barangnya di atas."
            .into();
        Ok(report)
    }

    pub(super) fn openings_key(&mut self, s: &Session, key: &str) -> Result<(), CoreError> {
        match key {
            "k" => self.ask_opening(Party::Customer)?,
            "t" => self.ask_opening(Party::Supplier)?,
            _ => {
                let index = self.selected_row();
                if let Some(found) = self.core.openings(s)?.into_iter().nth(index) {
                    let title = format!(
                        "Batalkan saldo awal {} Rp {}?",
                        found.name,
                        format_rupiah(found.amount)
                    );
                    let doubt = Doubt::UndoOpening(found.party, found.id);
                    self.confirm(doubt, title, "Batalkan saldo");
                }
            }
        }
        Ok(())
    }

    fn ask_opening(&mut self, party: Party) -> Result<(), CoreError> {
        let (title, name, since) = match party {
            Party::Customer => (
                "Kasbon pelanggan sebelum memakai Tokari",
                "Nama pelanggan",
                "Tanggal kasbon, boleh kosong",
            ),
            Party::Supplier => (
                "Utang ke supplier sebelum memakai Tokari",
                "Nama supplier",
                "Tanggal faktur, boleh kosong",
            ),
        };
        let fields = vec![
            text(name, ""),
            text("Sisa yang belum dibayar", ""),
            text(since, ""),
        ];
        let days = self.core.store()?.credit_days;
        self.ask_form(
            Form::new(FormKind::Opening(party), title, fields, "Simpan").hint(format!(
                "Jatuh tempo {days} hari sejak tanggal itu. Nama yang belum ada ditambahkan."
            )),
        );
        Ok(())
    }

    pub(super) fn submit_opening(
        &mut self,
        s: &Session,
        party: Party,
        v: &[String],
    ) -> Result<(), CoreError> {
        const HINT: &str = "Isi sisa utang dengan angka saja, contoh 50000.";
        let amount = Money(self.typed_amount(&v[1], HINT)?);
        let since = match v[2].trim() {
            "" => None,
            day => Some(typed_date(day)?),
        };
        self.core.add_opening(s, party, &v[0], amount, since)?;
        let what = match party {
            Party::Customer => "Kasbon",
            Party::Supplier => "Utang ke",
        };
        let notice = format!(
            "{what} {} Rp {} dicatat.",
            v[0].trim(),
            format_rupiah(amount)
        );
        self.form_done(s, notice)
    }

    /// Asks how much there was of the product scanned.
    pub(super) fn ask_open_stock(&mut self, row: &ProductRow) {
        let fields = vec![
            text(&format!("Jumlah {}", row.unit_name), ""),
            text(&format!("Modal per {}, boleh kosong", row.unit_name), ""),
        ];
        let kind = FormKind::OpenStock(row.product_id.clone());
        let title = format!("Stok awal {}", row.name);
        self.ask_form(
            Form::new(kind, title, fields, "Simpan")
                .hint("Modal dipakai untuk menghitung laba. Bisa diisi nanti."),
        );
    }

    pub(super) fn submit_open_stock(
        &mut self,
        s: &Session,
        id: &str,
        v: &[String],
    ) -> Result<(), CoreError> {
        let count = typed_qty(&v[0]).ok_or(CoreError::InvalidInput("Isi jumlah stoknya."))?;
        let price = match v[1].trim() {
            "" => None,
            typed => Some(Money(
                self.typed_amount(typed, "Isi modal dengan angka saja, contoh 2900.")?,
            )),
        };
        let row = self.core.open_stock(s, id, count, price)?;
        self.form_done(
            s,
            format!("Stok {} sekarang {}.", row.name, stock_text(&row)),
        )
    }

    /// Whether the one signed in could begin to practise.
    pub(super) fn can_practise(&self) -> bool {
        self.aside.is_none() && self.rights().sell
    }

    pub(super) fn start_practice(&mut self, s: &Session) -> Result<(), CoreError> {
        if self.aside.is_some() {
            return Ok(());
        }
        if !self.core.may(s, Right::Sell) {
            return Err(CoreError::NeedsApproval(Right::Sell));
        }
        if !self.cart.lines().is_empty() || self.exchange.is_some() {
            return Err(CoreError::InvalidInput(
                "Selesaikan atau kosongkan nota dulu, baru latihan.",
            ));
        }
        let copy = self.core.practice()?;
        self.quick = copy.quick_products()?;
        let office = Office::new(copy.today());
        self.aside = Some(Aside {
            core: std::mem::replace(&mut self.core, copy),
            session: s.clone(),
            office: std::mem::replace(&mut self.office, office),
            unprinted: std::mem::take(&mut self.unprinted),
        });
        self.empty_note();
        self.dialog = Dialog::None;
        self.screen = Screen::Sale;
        Ok(())
    }

    /// Throws the copy away and goes back to the shop as it was.
    pub(super) fn end_practice(&mut self) -> Result<(), CoreError> {
        let Some(aside) = self.aside.take() else {
            return Ok(());
        };
        let copy = std::mem::replace(&mut self.core, aside.core);
        self.session = Some(aside.session);
        self.office = aside.office;
        self.office.pages.clear();
        self.unprinted = aside.unprinted;
        self.empty_note();
        self.approvers.clear();
        self.asking = None;
        self.blind = None;
        self.handing = None;
        self.counted = None;
        self.dialog = Dialog::None;
        self.screen = Screen::Sale;
        self.notice = "Latihan selesai. Tidak ada yang masuk ke data toko.".into();
        self.quick = self.core.quick_products()?;
        self.core.share_locks(&copy)?;
        if copy.last_sale_id()?.is_some() {
            self.core.note_practice()?;
        }
        Ok(())
    }

    /// Carries a wrong PIN over at once, in case the program is stopped.
    pub(super) fn keep_locks(&mut self) {
        if let Some(aside) = &mut self.aside {
            // Done again when practice ends.
            let _ = aside.core.share_locks(&self.core);
        }
    }

    /// Runs `what` on the shop itself, also while a copy is in use.
    pub(super) fn on_shop<T>(&mut self, what: impl FnOnce(&mut App) -> T) -> T {
        let swap = |app: &mut App| {
            if let Some(aside) = &mut app.aside {
                std::mem::swap(&mut app.core, &mut aside.core);
                std::mem::swap(&mut app.unprinted, &mut aside.unprinted);
            }
        };
        swap(self);
        let found = what(self);
        swap(self);
        found
    }

    /// What to try next, shown for as long as someone practises.
    pub(super) fn practice_hint(&self) -> String {
        if self.aside.is_none() {
            return String::new();
        }
        let sold = matches!(self.core.last_sale_id(), Ok(Some(_)));
        let hint = match (&self.screen, &self.dialog) {
            (_, Dialog::Pay) => "Ketik uang yang diterima, contoh 20000, lalu Enter.",
            (_, Dialog::Done { .. }) => "Ini kembaliannya. Enter untuk nota berikutnya.",
            (Screen::Sale, Dialog::None) if !self.cart.lines().is_empty() => {
                "F3 mengubah jumlah. F12 menerima pembayaran."
            }
            (Screen::Sale, Dialog::None) if self.core.check_drawer().is_err() => {
                "Buka kas dulu: Ctrl+K, lalu isi uang yang ada di laci."
            }
            (Screen::Sale, Dialog::None) if sold => {
                "Coba lagi dengan F5 diskon atau F10 retur, atau akhiri latihan."
            }
            (Screen::Sale, Dialog::None) if self.has_samples() => {
                "Ketik 111 lalu Enter. Barang contoh lain: 222 dan 333."
            }
            (Screen::Sale, Dialog::None) => "Scan barang, atau ketik namanya lalu Enter.",
            _ => "Esc untuk kembali ke layar jual.",
        };
        hint.into()
    }

    fn has_samples(&self) -> bool {
        matches!(self.is_registered("111"), Ok(true))
    }

    /// For the sale screen of a shop that has not sold anything yet.
    pub(super) fn welcome(&self) -> bool {
        self.fresh && self.aside.is_none() && self.rights().manage
    }

    pub(super) fn settle_opening(
        &mut self,
        s: &Session,
        party: Party,
        id: &str,
    ) -> Result<(), CoreError> {
        self.core.undo_opening(s, party, id)?;
        self.rebuild(s)?;
        self.notice = "Saldo awal dibatalkan.".into();
        Ok(())
    }

    /// Larger or smaller by one step. Leaves everything else as it is.
    pub(super) fn zoom(&mut self, step: isize) {
        let zooms = tokari_core::ZOOMS;
        let mut display = self.core.display();
        let at = zooms.iter().position(|z| *z >= display.zoom).unwrap_or(0);
        let at = at.saturating_add_signed(step).min(zooms.len() - 1);
        if zooms[at] != display.zoom {
            display.zoom = zooms[at];
            self.set_display(display);
        }
    }

    pub(super) fn set_display(&mut self, display: tokari_core::Display) {
        // Kept by the shop, so that it outlives practice.
        let kept = self.on_shop(|app| app.core.set_display(display));
        if self.aside.is_some() {
            let _ = self.core.set_display(display);
        }
        if let Err(e) = kept {
            self.error = message(&e);
        }
    }
}
