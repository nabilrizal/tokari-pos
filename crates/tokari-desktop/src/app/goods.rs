//! Back office pages for many goods at once: labels, bulk changes, and the
//! catalog of barcodes.

use std::collections::HashSet;
use std::path::Path;

use tokari_core::{
    BulkPlan, BulkWhat, CoreError, LabelPaper, Report, Right, Session, label_name, label_of,
};
use tokari_data::bulk;
use tokari_data::products::{Goods, GoodsRow, Label};
use tokari_domain::{Cell, Money, Shift, format_rupiah, parse_amount, parse_decimal};
use tokari_print::LabelSheet;

use super::form::{Form, FormKind, pick, text};
use super::office::{Doubt, Page, push, table};
use super::{App, Dialog, Effect, message};

const ALL: &str = "Semua barang";
const CHANGED: &str = "Baru atau harganya berubah";
/// How one group is chosen, by the label it has.
const GROUPS: [(&str, Label); 3] = [
    ("Satu kategori", Label::Category),
    ("Satu merek", Label::Brand),
    ("Satu rak", Label::Shelf),
];
const UP: &str = "Naikkan harga";
const DOWN: &str = "Turunkan harga";
const MOVES: [(&str, Label); 3] = [
    ("Pindah kategori", Label::Category),
    ("Pindah merek", Label::Brand),
    ("Pindah rak", Label::Shelf),
];
const ROUNDS: [(&str, i64); 4] = [
    ("Tidak dibulatkan", 0),
    ("Kelipatan 100", 100),
    ("Kelipatan 500", 500),
    ("Kelipatan 1.000", 1_000),
];
const STICKERS: &str = "Tidak, kertas stiker";
const PLAIN: &str = "Ya, kertas biasa";
/// Labels of one product at once.
const MOST_COPIES: u32 = 500;
/// Entries of the catalog on one page.
const LISTED: usize = 200;
/// Characters of a source shown; the name needs the room.
const SOURCE: usize = 22;

/// Labels to print, and how.
#[derive(Default)]
pub(super) struct LabelList {
    pub rows: Vec<(GoodsRow, u32)>,
    pub paper: LabelPaper,
}

/// Looking for a newer catalog.
#[derive(Default)]
pub(super) struct Updates {
    /// Someone waits for the answer, or Tokari looks by itself.
    asked: Option<bool>,
    /// Found by Tokari itself; installed once no note is open.
    found: Option<Vec<u8>>,
    failure: String,
}

fn counted(n: usize) -> String {
    format_rupiah(Money(n as i64))
}

/// What a bulk change changes; a box and a piece have a price each.
fn kind(plan: &BulkPlan) -> &'static str {
    match plan.field {
        bulk::Field::Price => "harga",
        _ => "barang",
    }
}

fn names(options: &[(&str, Label)]) -> impl Iterator<Item = String> {
    options.iter().map(|(name, _)| name.to_string())
}

fn chosen<T: Copy>(options: &[(&str, T)], name: &str) -> Option<T> {
    options.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

impl Form {
    fn label_group() -> Form {
        let mut which = vec![CHANGED.to_string()];
        which.extend(names(&GROUPS));
        which.push(ALL.into());
        let fields = vec![
            pick("Barang yang mana", which, 0),
            text("Berubah sejak berapa hari lalu", "1"),
            text("Nama kategori, merek, atau rak", ""),
        ];
        Form::new(
            FormKind::LabelGroup,
            "Tambah banyak barang",
            fields,
            "Tambah",
        )
        .hint("Pilih dengan panah kiri dan kanan. Isi hanya yang sesuai pilihannya.")
        .focus_first()
    }

    fn label_count(unit: &str, name: &str, count: u32) -> Form {
        let fields = vec![text("Jumlah label", count.to_string())];
        let kind = FormKind::LabelCount(unit.into());
        Form::new(kind, format!("Label {name}"), fields, "Simpan")
    }

    fn label_sheet(paper: LabelPaper, count: usize) -> Form {
        let sheets = LabelSheet::ALL.map(|s| s.label().to_string()).to_vec();
        let now = LabelSheet::ALL.iter().position(|s| *s == paper.sheet);
        let cut = vec![STICKERS.to_string(), PLAIN.to_string()];
        let fields = vec![
            pick("Ukuran label", sheets, now.unwrap_or(0)),
            text("Mulai dari label ke-", (paper.used + 1).to_string()),
            pick("Garis potong", cut, usize::from(paper.guides)),
        ];
        let title = format!("Simpan {} label ke PDF", counted(count));
        Form::new(FormKind::LabelSheet, title, fields, "Simpan PDF")
            .hint("Saat mencetak pilih ukuran asli atau 100%, bukan Sesuaikan halaman.")
            .focus_first()
    }

    fn bulk() -> Form {
        let mut which = vec![ALL.to_string()];
        which.extend(names(&GROUPS));
        let mut what = vec![UP.to_string(), DOWN.to_string()];
        what.extend(names(&MOVES));
        let rounds = ROUNDS.map(|r| r.0.to_string()).to_vec();
        let fields = vec![
            pick("Barang yang mana", which, 1),
            text("Nama kategori, merek, atau rak", ""),
            pick("Perubahan", what, 0),
            text("Berapa (5% atau 500), atau nama tujuan", ""),
            pick("Harga baru", rounds, 0),
        ];
        Form::new(FormKind::Bulk, "Ubah banyak barang", fields, "Lihat dulu")
            .hint(
                "Persen berlaku untuk semua satuan, rupiah untuk satuan dasar saja. \
                 Ketik - untuk yang belum punya kategori, merek, atau rak.",
            )
            .focus_first()
    }
}

impl App {
    pub(super) fn labels_page(&self) -> Report {
        let columns = ["Barang", "Satuan", "Harga", "Barcode", "Rak", "Label"];
        let mut report = table("Label dan barcode", &columns);
        let mut bare = 0;
        for (row, count) in &self.office.labels.rows {
            bare += usize::from(row.barcode.is_none());
            let cells = vec![
                Cell::text(&row.name),
                Cell::text(&row.unit_name),
                Cell::Money(row.price),
                match &row.barcode {
                    Some(code) => Cell::text(code),
                    None => Cell::text("belum ada"),
                },
                Cell::text(&row.shelf),
                Cell::Count(i64::from(*count)),
            ];
            push(&mut report, cells, None);
        }
        let count = self.label_total();
        report.table.period = match count {
            0 => String::new(),
            n => format!("{} label", counted(n)),
        };
        report.table.note = match (count, bare) {
            (0, _) => "Scan barang satu per satu, atau tekan Ctrl+T untuk mengambil banyak \
                       sekaligus."
                .into(),
            (_, 0) => "Enter mengubah jumlah label sebuah barang.".into(),
            (_, n) => format!(
                "{} barang belum punya barcode, jadi labelnya hanya berisi nama dan harga.",
                counted(n)
            ),
        };
        report
    }

    fn label_total(&self) -> usize {
        let rows = &self.office.labels.rows;
        rows.iter().map(|(_, n)| *n as usize).sum()
    }

    /// Prices and names as they are now; what is gone leaves the list.
    pub(super) fn refresh_labels(&mut self) -> Result<(), CoreError> {
        let mut fresh = Vec::new();
        for (row, count) in &self.office.labels.rows {
            let goods = Goods::Unit(row.unit_id.clone());
            if let Some(now) = self.core.label_goods(&goods)?.pop() {
                fresh.push((now, *count));
            }
        }
        self.office.labels.rows = fresh;
        Ok(())
    }

    /// One more label for a unit that was scanned or picked.
    pub(super) fn add_label(&mut self, s: &Session, unit_id: &str) -> Result<(), CoreError> {
        let goods = Goods::Unit(unit_id.into());
        let Some(row) = self.core.label_goods(&goods)?.pop() else {
            return Ok(());
        };
        let list = &mut self.office.labels.rows;
        let at = match list.iter().position(|(r, _)| r.unit_id == unit_id) {
            Some(at) => {
                let count = (list[at].1 + 1).min(MOST_COPIES);
                list[at] = (row, count);
                at
            }
            None => {
                list.push((row, 1));
                list.len() - 1
            }
        };
        self.rebuild(s)?;
        self.office_select(at);
        Ok(())
    }

    pub(super) fn bulk_page(&self) -> Result<Report, CoreError> {
        let columns = ["Waktu", "Perubahan", "Oleh", "Jumlah", "Keadaan"];
        let mut report = table("Ubah massal", &columns);
        for change in self.core.bulk_changes()? {
            let cells = vec![
                Cell::text(self.core.local_time(change.at)),
                Cell::Text(change.title),
                Cell::Text(change.user),
                Cell::Count(change.items as i64),
                Cell::text(if change.undone { "Dibatalkan" } else { "" }),
            ];
            push(&mut report, cells, None);
        }
        report.table.note = "Perubahan bisa dibatalkan. Barang yang sudah diubah lagi sesudahnya \
                             tidak ikut dikembalikan."
            .into();
        Ok(report)
    }

    pub(super) fn plan_page(&self) -> Report {
        let Some(plan) = &self.office.bulk else {
            return Report::default();
        };
        let prices = plan.field == bulk::Field::Price;
        let mut columns = vec!["Barang", "Satuan", "Semula", "Menjadi"];
        if prices {
            columns.push("Catatan");
        }
        let mut report = table(&plan.title, &columns);
        report.table.period = format!("{} {} akan berubah", counted(plan.items.len()), kind(plan));
        let value = |text: &str| match parse_amount(text) {
            Some(n) if prices => Cell::Money(Money(n)),
            _ => Cell::text(text),
        };
        for item in &plan.items {
            let mut cells = vec![
                Cell::text(&item.name),
                Cell::text(&item.unit_name),
                value(&item.old),
                value(&item.new),
            ];
            if prices {
                cells.push(Cell::text(if item.loss { "di bawah modal" } else { "" }));
            }
            push(&mut report, cells, None);
        }
        let losses = plan.items.iter().filter(|i| i.loss).count();
        let mut note = vec!["Belum disimpan.".to_string()];
        let mut say = |n: usize, what: &str| {
            if n > 0 {
                note.push(format!("{} {what}", counted(n)));
            }
        };
        say(losses, "harga jatuh di bawah modal.");
        say(plan.unchanged, "sudah sesuai, jadi tidak berubah.");
        say(
            plan.refused,
            "dilewati karena harganya jadi nol atau terlalu besar.",
        );
        say(
            plan.offers,
            "barang punya harga grosir atau khusus, dan harga itu tidak ikut berubah.",
        );
        report.table.note = note.join(" ");
        report
    }

    pub(super) fn catalog_page(&self, text: &str) -> Result<Report, CoreError> {
        let info = self.core.catalog_info()?;
        let columns = ["Barcode", "Nama", "Merek", "Kategori", "Satuan", "Sumber"];
        let mut report = table("Katalog barcode", &columns);
        report.table.period = match info.version.as_str() {
            "" => "tidak bisa dibuka".into(),
            version => format!(
                "versi {version}, {} barang",
                format_rupiah(Money(info.products as i64))
            ),
        };
        for entry in self.core.catalog_search(text, LISTED)? {
            let source: String = match entry.source.chars().count() {
                n if n > SOURCE => entry.source.chars().take(SOURCE - 1).chain(['…']).collect(),
                _ => entry.source,
            };
            let cells = vec![
                Cell::Text(entry.gtin),
                Cell::Text(entry.name),
                Cell::Text(entry.brand),
                Cell::Text(entry.category),
                Cell::Text(entry.unit),
                Cell::Text(source),
            ];
            push(&mut report, cells, None);
        }
        let mut note = vec![
            "Dipakai untuk mengisi nama saat barcode baru discan. Harga dan stok toko tidak \
             pernah diubah katalog."
                .to_string(),
        ];
        if report.table.rows.len() == LISTED {
            note.push(format!("Hanya {LISTED} barang pertama yang tampil."));
        }
        if self.updates.asked.is_some() {
            note.push("Sedang memeriksa pembaruan.".into());
        } else if info.checks {
            note.push(match info.checked {
                Some(at) => format!("Terakhir diperiksa {}.", self.core.local_time(at)),
                None => "Pembaruan belum pernah diperiksa.".into(),
            });
            if !self.updates.failure.is_empty() {
                note.push(format!("Yang terakhir gagal. {}", self.updates.failure));
            }
        }
        report.table.note = note.join(" ");
        Ok(report)
    }

    /// Keys of these pages, with what they do.
    pub(super) fn goods_actions(&self, s: &Session, page: &Page) -> Vec<(&'static str, String)> {
        let mut found = Vec::new();
        let mut add = |key, label: &str| found.push((key, label.to_string()));
        match page {
            Page::Labels => {
                add("t", "Tambah");
                let rows = &self.office.labels.rows;
                if rows.iter().any(|(r, _)| r.barcode.is_none())
                    && self.core.may(s, Right::ChangePrice)
                {
                    add("k", "Beri barcode");
                }
                if !rows.is_empty() {
                    add("d", "Hapus");
                    add("b", "Kosongkan");
                    add("s", "Simpan PDF");
                }
            }
            Page::Bulk => {
                add("n", "Ubah banyak barang");
                add("b", "Batalkan");
            }
            Page::Plan => {
                add("d", "Keluarkan baris");
                add("s", "Simpan perubahan");
            }
            Page::Catalog(_) => {
                add("u", "Cek pembaruan");
                add("n", "Dari berkas");
                if let Ok(info) = self.core.catalog_info() {
                    add(
                        "i",
                        match info.checks {
                            true => "Matikan otomatis",
                            false => "Cek otomatis",
                        },
                    );
                    if info.previous.is_some() {
                        add("b", "Versi sebelumnya");
                    }
                }
            }
            _ => {}
        }
        found
    }

    pub(super) fn goods_key(
        &mut self,
        s: &Session,
        page: &Page,
        key: &str,
    ) -> Result<Vec<Effect>, CoreError> {
        let index = self.selected_row();
        match (page, key) {
            (Page::Labels, "t") => self.ask_form(Form::label_group()),
            (Page::Labels, "k") => {
                let rows = &self.office.labels.rows;
                let bare = rows.iter().filter(|(r, _)| r.barcode.is_none()).count();
                let title = format!(
                    "Beri barcode toko untuk {} barang yang belum punya? Barcode ini hanya \
                     berlaku di toko Anda.",
                    counted(bare)
                );
                self.confirm(Doubt::GiveBarcodes, title, "Beri barcode");
            }
            (Page::Labels, "d") => {
                if index < self.office.labels.rows.len() {
                    self.office.labels.rows.remove(index);
                    self.rebuild(s)?;
                }
            }
            (Page::Labels, "b") => {
                self.confirm(Doubt::DropLabels, "Kosongkan daftar label?", "Kosongkan");
            }
            (Page::Labels, _) => {
                let form = Form::label_sheet(self.office.labels.paper, self.label_total());
                self.ask_form(form);
            }
            (Page::Bulk, "n") => self.ask_form(Form::bulk()),
            (Page::Bulk, _) => {
                if let Some(change) = self.core.bulk_changes()?.get(index) {
                    if change.undone {
                        return Err(CoreError::InvalidInput("Perubahan ini sudah dibatalkan."));
                    }
                    let title = format!(
                        "Batalkan \"{}\"? Isinya {} perubahan.",
                        change.title,
                        counted(change.items)
                    );
                    let id = change.id.clone();
                    self.confirm(Doubt::UndoBulk(id), title, "Batalkan perubahan");
                }
            }
            (Page::Plan, "d") => {
                if let Some(plan) = &mut self.office.bulk
                    && index < plan.items.len()
                {
                    plan.items.remove(index);
                    self.rebuild(s)?;
                }
            }
            (Page::Plan, _) => {
                let Some(plan) = self.office.bulk.as_ref().filter(|p| !p.items.is_empty()) else {
                    return Err(CoreError::InvalidInput("Tidak ada yang berubah."));
                };
                let losses = plan.items.iter().filter(|i| i.loss).count();
                let warning = match losses {
                    0 => String::new(),
                    n => format!(" {} di antaranya jadi di bawah modal.", counted(n)),
                };
                let title = format!(
                    "{}: ubah {} {}?{warning}",
                    plan.title,
                    counted(plan.items.len()),
                    kind(plan)
                );
                self.confirm(Doubt::RunBulk, title, "Simpan");
            }
            (Page::Catalog(_), "u") => {
                let running = self.updates.asked.replace(true).is_some();
                self.rebuild(s)?;
                if !running {
                    // Someone who asks also wants the one turned away before.
                    return Ok(vec![self.look_for_catalog(None)?]);
                }
            }
            (Page::Catalog(_), "n") => return Ok(vec![Effect::PickCatalogFile]),
            (Page::Catalog(_), "i") => {
                let allowed = !self.core.catalog_info()?.checks;
                self.core.allow_catalog_checks(s, allowed)?;
                self.updates.failure.clear();
                self.rebuild(s)?;
                self.notice = match allowed {
                    true => "Tokari akan memeriksa pembaruan sekali sehari lewat internet. Data \
                             toko tidak dikirim."
                        .into(),
                    false => "Tokari tidak memeriksa pembaruan katalog sendiri.".into(),
                };
            }
            (Page::Catalog(_), _) => {
                if let Some(previous) = self.core.catalog_info()?.previous {
                    let title = format!("Kembali ke katalog versi {previous}?");
                    self.confirm(Doubt::CatalogBack, title, "Kembali");
                }
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    /// Goes ahead with what was asked on one of these pages.
    pub(super) fn settle_goods(&mut self, s: &Session, doubt: Doubt) -> Result<(), CoreError> {
        match doubt {
            Doubt::GiveBarcodes => {
                let rows = &self.office.labels.rows;
                let bare = rows.iter().filter(|(r, _)| r.barcode.is_none());
                let units: Vec<String> = bare.map(|(r, _)| r.unit_id.clone()).collect();
                let units: Vec<&str> = units.iter().map(String::as_str).collect();
                let given = self.core.give_barcodes(s, &units)?;
                self.refresh_labels()?;
                self.rebuild(s)?;
                self.notice = format!("{} barang sekarang punya barcode toko.", counted(given));
            }
            Doubt::DropLabels => {
                self.office.labels.rows.clear();
                self.rebuild(s)?;
            }
            Doubt::RunBulk => {
                let Some(plan) = self.office.bulk.take() else {
                    return Ok(());
                };
                let missed = match self.core.run_bulk(s, &plan) {
                    Ok(missed) => missed,
                    Err(e) => {
                        self.office.bulk = Some(plan);
                        return Err(e);
                    }
                };
                // To the changes made before, now with this one on top.
                self.back(s)?;
                self.office_select(0);
                self.notice = format!(
                    "{} {} diubah.",
                    counted(plan.items.len() - missed),
                    kind(&plan)
                );
                if missed > 0 {
                    self.notice.push_str(&format!(
                        " {missed} dilewati karena sudah diubah sejak pratinjau."
                    ));
                }
                self.prices_moved()?;
            }
            Doubt::UndoBulk(id) => {
                let undone = self.core.undo_bulk(s, &id)?;
                self.rebuild(s)?;
                self.notice = format!("{} perubahan dikembalikan.", counted(undone.back));
                if undone.left > 0 {
                    self.notice.push_str(&format!(
                        " {} dibiarkan karena sudah diubah lagi.",
                        undone.left
                    ));
                }
                self.prices_moved()?;
            }
            Doubt::InstallCatalog(file) => {
                if !self.cart.lines().is_empty() {
                    return Err(CoreError::InvalidInput(
                        "Selesaikan atau kosongkan nota dulu.",
                    ));
                }
                let manifest = self.core.install_catalog(Some(s), &file)?;
                self.updates.found = None;
                self.rebuild(s)?;
                self.notice = format!("Katalog versi {} terpasang.", manifest.to_version);
            }
            Doubt::CatalogBack => {
                let version = self.core.roll_back_catalog(s)?;
                self.updates.found = None;
                self.rebuild(s)?;
                self.notice = format!("Katalog kembali ke versi {version}.");
            }
            _ => {}
        }
        Ok(())
    }

    /// The open note and the quick keys hold prices of their own.
    fn prices_moved(&mut self) -> Result<(), CoreError> {
        self.quick = self.core.quick_products()?;
        if self.core.refresh_cart(&mut self.cart)? {
            self.notice.push_str(" Isi nota yang terbuka ikut berubah.");
        }
        Ok(())
    }

    /// A group as spelled in the shop; a dash stands for goods without one.
    fn typed_group(&self, label: Label, name: &str) -> Result<String, CoreError> {
        let name = name.trim();
        if name == "-" {
            return Ok(String::new());
        }
        let known = self.core.labels(label)?;
        let same = |k: &&String| k.to_lowercase() == name.to_lowercase();
        if let Some(found) = known.iter().find(same) {
            return Ok(found.clone());
        }
        let what = label_name(label);
        Err(CoreError::Refused(match known.len() {
            0 => format!("Belum ada {what} di toko. Isi dulu di rincian barang."),
            _ => {
                let some: Vec<&str> = known.iter().take(8).map(String::as_str).collect();
                let more = if known.len() > some.len() {
                    ", dan lainnya"
                } else {
                    ""
                };
                format!("Tulis nama {what} yang ada: {}{more}.", some.join(", "))
            }
        }))
    }

    fn typed_goods(&self, which: &str, name: &str) -> Result<Goods, CoreError> {
        match chosen(&GROUPS, which) {
            Some(label) => Ok(Goods::In(label, self.typed_group(label, name)?)),
            None => Ok(Goods::All),
        }
    }

    fn typed_shift(&self, typed: &str, up: bool) -> Result<Shift, CoreError> {
        const HOW_MUCH: &str = "Isi besarnya, contoh 5% atau 500.";
        let sign = if up { 1 } else { -1 };
        let Some(percent) = typed.trim().strip_suffix('%') else {
            let amount = self.typed_amount(typed, HOW_MUCH)?;
            return match amount {
                0 => Err(CoreError::InvalidInput(HOW_MUCH)),
                n => Ok(Shift::Amount(sign * n)),
            };
        };
        // More than tenfold is a slip of the finger, and so is all of it off.
        let most = if up { 100_000 } else { 9_999 };
        parse_decimal(percent.trim(), 2)
            .filter(|n| (1..=most).contains(n))
            .map(|n| Shift::Percent(sign * n))
            .ok_or(CoreError::InvalidInput(HOW_MUCH))
    }

    fn typed_what(&self, v: &[String]) -> Result<BulkWhat, CoreError> {
        if let Some(label) = chosen(&MOVES, &v[2]) {
            let to = match v[3].trim() {
                "" => {
                    return Err(CoreError::InvalidInput(
                        "Isi nama tujuannya, atau - untuk mengosongkan.",
                    ));
                }
                "-" => String::new(),
                name => name.into(),
            };
            return Ok(BulkWhat::Move { label, to });
        }
        Ok(BulkWhat::Price {
            shift: self.typed_shift(&v[3], v[2] == UP)?,
            round_to: chosen(&ROUNDS, &v[4]).unwrap_or(0),
        })
    }

    /// Takes in a form of one of these pages.
    pub(super) fn submit_goods(
        &mut self,
        s: &Session,
        kind: FormKind,
        v: &[String],
    ) -> Result<(), CoreError> {
        match kind {
            FormKind::LabelGroup => {
                let rows = match v[0].as_str() {
                    CHANGED => {
                        let days = Self::typed_count(&v[1], "Isi jumlah harinya, contoh 7.")?;
                        self.core.changed_goods(days.unwrap_or(0).min(3_650))?
                    }
                    which => {
                        let goods = self.typed_goods(which, &v[2])?;
                        self.core.label_goods(&goods)?
                    }
                };
                if rows.is_empty() {
                    return Err(CoreError::InvalidInput("Tidak ada barang yang cocok."));
                }
                let list = &mut self.office.labels.rows;
                let known: HashSet<String> = list.iter().map(|(r, _)| r.unit_id.clone()).collect();
                let before = list.len();
                let new = rows.into_iter().filter(|r| !known.contains(&r.unit_id));
                list.extend(new.map(|r| (r, 1)));
                let added = list.len() - before;
                self.form_done(s, format!("{} barang ditambahkan.", counted(added)))?;
            }
            FormKind::LabelCount(unit) => {
                const COUNT: &str = "Isi jumlah label 1 sampai 500.";
                let count = Self::typed_count(&v[0], COUNT)?
                    .filter(|n| (1..=MOST_COPIES).contains(n))
                    .ok_or(CoreError::InvalidInput(COUNT))?;
                let rows = &mut self.office.labels.rows;
                if let Some(row) = rows.iter_mut().find(|(r, _)| r.unit_id == unit) {
                    row.1 = count;
                }
                self.form_done(s, "")?;
            }
            FormKind::LabelSheet => {
                let sheet = LabelSheet::ALL.into_iter().find(|t| t.label() == v[0]);
                let sheet = sheet.unwrap_or_default();
                let start = Self::typed_count(&v[1], "Isi nomor label pertama, contoh 1.")?;
                let used = start.unwrap_or(1).max(1) as usize - 1;
                if used >= sheet.per_page() {
                    return Err(CoreError::Refused(format!(
                        "Selembar hanya berisi {} label.",
                        sheet.per_page()
                    )));
                }
                let guides = v[2] == PLAIN;
                self.refresh_labels()?;
                let rows = &self.office.labels.rows;
                let labels: Vec<_> = rows.iter().map(|(r, n)| (label_of(r), *n)).collect();
                let long = labels
                    .iter()
                    .filter(|(l, _)| l.code.as_ref().is_some_and(|c| !sheet.holds(c)))
                    .count();
                let paper = LabelPaper {
                    sheet,
                    used,
                    guides,
                };
                let dir = self.output_dir().join("label");
                let path = self.core.save_labels(&labels, paper, &dir)?;
                // The next sheet starts whole.
                self.office.labels.paper = LabelPaper { used: 0, ..paper };
                let mut notice = format!("Disimpan: {}", path.display());
                if long > 0 {
                    notice.push_str(&format!(
                        " {long} barcode terlalu panjang untuk ukuran ini, jadi dicetak sebagai \
                         tulisan."
                    ));
                }
                self.form_done(s, notice)?;
            }
            FormKind::Bulk => {
                let what = self.typed_what(v)?;
                let goods = self.typed_goods(&v[0], &v[1])?;
                let plan: BulkPlan = self.core.plan_bulk(s, &goods, &what)?;
                if plan.items.is_empty() {
                    return Err(CoreError::InvalidInput(match plan.refused {
                        0 => "Semua barang itu sudah sesuai. Tidak ada yang berubah.",
                        _ => "Harganya jadi nol atau terlalu besar. Tidak ada yang berubah.",
                    }));
                }
                self.office.bulk = Some(plan);
                self.dialog = Dialog::None;
                self.go(s, Page::Plan)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Opens what Enter means on a row of the label list.
    pub(super) fn ask_label_count(&mut self, index: usize) {
        if let Some((row, count)) = self.office.labels.rows.get(index) {
            self.ask_form(Form::label_count(&row.unit_id, &row.name, *count));
        }
    }

    /// A package picked from disk; asks before installing it.
    pub(super) fn catalog_file(&mut self, path: &Path) -> Result<(), CoreError> {
        let file = tokari_catalog::read_file(path)?;
        self.offer_catalog(file)
    }

    fn offer_catalog(&mut self, file: Vec<u8>) -> Result<(), CoreError> {
        let m = self.core.look_at_catalog(&file)?;
        let mut what = vec![format!("{} barang baru", m.added)];
        if m.changed > 0 {
            what.push(format!("{} berubah", m.changed));
        }
        if m.discontinued > 0 {
            what.push(format!("{} dihentikan", m.discontinued));
        }
        let title = format!(
            "Pasang katalog versi {}? Isinya {}.",
            m.to_version,
            what.join(", ")
        );
        self.confirm(Doubt::InstallCatalog(file), title, "Pasang");
        Ok(())
    }

    fn look_for_catalog(&self, skip: Option<String>) -> Result<Effect, CoreError> {
        Ok(Effect::FetchCatalog {
            current: self.core.catalog_info()?.version,
            skip,
        })
    }

    /// Looks for a newer catalog if that is allowed and it is time.
    pub fn catalog_due(&mut self) -> Option<Effect> {
        if self.updates.asked.is_some()
            || self.updates.found.is_some()
            || !matches!(self.core.catalog_check_due(), Ok(true))
        {
            return None;
        }
        let effect = self.look_for_catalog(self.core.catalog_skipped()).ok()?;
        self.updates.asked = Some(false);
        Some(effect)
    }

    /// What came of looking: a package, or nothing newer.
    pub fn catalog_fetched(&mut self, result: Result<Option<Vec<u8>>, String>) {
        let waited = self.updates.asked.take() == Some(true);
        let here = matches!(self.page(), Some(Page::Catalog(_)));
        // Someone who asked and went on to something else is not disturbed.
        let waiting = waited && here && self.dialog == Dialog::None;
        self.updates.failure.clear();
        match result {
            Err(reason) => {
                if waiting {
                    self.error = reason.clone();
                }
                self.updates.failure = reason;
            }
            Ok(found) => {
                // At worst it is asked again sooner than needed.
                let _ = self.core.catalog_checked();
                match found {
                    Some(file) if waiting => {
                        if let Err(e) = self.offer_catalog(file) {
                            self.error = message(&e);
                        }
                    }
                    Some(_) if waited => {}
                    Some(file) => self.updates.found = Some(file),
                    None if waiting => self.notice = "Katalog sudah yang terbaru.".into(),
                    None => {}
                }
            }
        }
        self.catalog_moved();
    }

    /// Installs what was found by itself. `false` while a note is open.
    pub(super) fn install_found(&mut self) -> bool {
        if self.updates.found.is_none() || self.aside.is_some() {
            return true;
        }
        if !self.cart.lines().is_empty() {
            return false;
        }
        if let Some(file) = self.updates.found.take() {
            if let Err(e) = self.core.install_catalog(None, &file) {
                self.updates.failure = message(&e);
            }
            self.catalog_moved();
        }
        true
    }

    /// Shows the page as it is now, if it is open.
    fn catalog_moved(&mut self) {
        if let (Some(Page::Catalog(_)), Some(s)) = (self.page(), self.session.clone()) {
            // The old page stays if it cannot be read again.
            let _ = self.rebuild(&s);
        }
    }
}

/// Columns of a spreadsheet as people know them: A, B, up to AA and on.
pub(super) fn column_letter(mut index: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'A' + (index % 26) as u8));
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    letters.iter().rev().collect()
}

/// Choices made more than once.
pub(super) fn repeated(chosen: &[usize]) -> bool {
    let mut seen = HashSet::new();
    chosen.iter().any(|c| !seen.insert(*c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_named_as_in_a_spreadsheet() {
        for (index, name) in [
            (0, "A"),
            (25, "Z"),
            (26, "AA"),
            (27, "AB"),
            (701, "ZZ"),
            (702, "AAA"),
        ] {
            assert_eq!(column_letter(index), name);
        }
    }
}
