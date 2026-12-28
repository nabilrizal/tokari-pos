//! Reports for any period. Each is a table whose rows lead to what they are made
//! of, so one screen and one export serve them all.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, Utc};
use tokari_data::reports::{self, Entry, Filter, Group, Range, Sums};
use tokari_data::returns::ReturnKind;
use tokari_data::stock::MoveKind;
use tokari_data::{customers, expenses, purchases, users};
use tokari_domain::{Cell, Money, Qty, Table};
use tokari_print::table_pdf;
use tokari_sheet::{table_csv, table_xlsx};

use crate::files::write_new;
use crate::{Core, CoreError, Right, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    Days,
    Hours,
    Months,
    Cashiers,
    Methods,
    Notes,
    Products,
    Categories,
    Brands,
    Profit,
    Expenses,
    Purchases,
    Stock,
    Adjustments,
    Receivables,
    Payables,
    Watch,
}

impl ReportKind {
    pub const ALL: [ReportKind; 17] = [
        ReportKind::Days,
        ReportKind::Hours,
        ReportKind::Months,
        ReportKind::Cashiers,
        ReportKind::Methods,
        ReportKind::Notes,
        ReportKind::Products,
        ReportKind::Categories,
        ReportKind::Brands,
        ReportKind::Profit,
        ReportKind::Expenses,
        ReportKind::Purchases,
        ReportKind::Stock,
        ReportKind::Adjustments,
        ReportKind::Receivables,
        ReportKind::Payables,
        ReportKind::Watch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReportKind::Days => "Penjualan per hari",
            ReportKind::Hours => "Penjualan per jam",
            ReportKind::Months => "Penjualan per bulan",
            ReportKind::Cashiers => "Penjualan per kasir",
            ReportKind::Methods => "Penjualan per cara bayar",
            ReportKind::Notes => "Penjualan per nota",
            ReportKind::Products => "Barang terlaris",
            ReportKind::Categories => "Penjualan per kategori",
            ReportKind::Brands => "Penjualan per merek",
            ReportKind::Profit => "Laba rugi",
            ReportKind::Expenses => "Biaya",
            ReportKind::Purchases => "Pembelian",
            ReportKind::Stock => "Nilai stok",
            ReportKind::Adjustments => "Penyesuaian stok",
            ReportKind::Receivables => "Kasbon pelanggan",
            ReportKind::Payables => "Utang supplier",
            ReportKind::Watch => "Batal, retur, dan laci",
        }
    }

    /// Nothing is left of it without the costs.
    fn needs_cost(self) -> bool {
        matches!(
            self,
            ReportKind::Profit
                | ReportKind::Expenses
                | ReportKind::Purchases
                | ReportKind::Stock
                | ReportKind::Adjustments
                | ReportKind::Payables
        )
    }

    /// Can be put in order of quantity, turnover, or profit.
    pub fn sorts(self) -> bool {
        matches!(
            self,
            ReportKind::Products | ReportKind::Categories | ReportKind::Brands
        )
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Qty,
    Total,
    Profit,
}

impl SortBy {
    pub fn label(self) -> &'static str {
        match self {
            SortBy::Qty => "jumlah",
            SortBy::Total => "omzet",
            SortBy::Profit => "laba",
        }
    }
}

/// What a row is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drill {
    Entries {
        filter: Filter,
        range: Range,
        title: String,
    },
    Report(ReportKind),
    Sale(String),
    Return(String),
    Purchase(String),
    /// The stock card of a product.
    Product(String),
    Customer(String),
    Supplier(String),
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub table: Table,
    /// One for each row.
    pub drills: Vec<Option<Drill>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Xlsx,
    Csv,
    Pdf,
}

/// Periods offered besides typed dates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    Today,
    Yesterday,
    Week,
    Month,
    LastMonth,
    Year,
}

impl Period {
    pub const ALL: [Period; 6] = [
        Period::Today,
        Period::Yesterday,
        Period::Week,
        Period::Month,
        Period::LastMonth,
        Period::Year,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Period::Today => "Hari ini",
            Period::Yesterday => "Kemarin",
            Period::Week => "7 hari",
            Period::Month => "Bulan ini",
            Period::LastMonth => "Bulan lalu",
            Period::Year => "Tahun ini",
        }
    }

    pub fn range(self, today: NaiveDate) -> Range {
        let first = today.with_day(1).unwrap_or(today);
        match self {
            Period::Today => today.into(),
            Period::Yesterday => (today - Days::new(1)).into(),
            Period::Week => Range {
                from: today - Days::new(6),
                to: today,
            },
            Period::Month => Range {
                from: first,
                to: today,
            },
            Period::LastMonth => Range {
                from: first - Months::new(1),
                to: first - Days::new(1),
            },
            Period::Year => Range {
                from: first.with_month(1).unwrap_or(first),
                to: today,
            },
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
];
const DAYS: [&str; 7] = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];
const DEBTORS: usize = 10_000;
/// Notes shown at once; an export has them all.
pub const SHOWN: usize = 500;

/// `28 Des 2026`.
pub fn day_name(day: NaiveDate) -> String {
    format!(
        "{} {} {}",
        day.day(),
        MONTHS[day.month0() as usize],
        day.year()
    )
}

/// `1 Des 2026 - 28 Des 2026`, or a single day.
pub fn period_name(range: Range) -> String {
    match range.from == range.to {
        true => day_name(range.from),
        false => format!("{} - {}", day_name(range.from), day_name(range.to)),
    }
}

const UNKNOWN: &str = "Laba belum termasuk penjualan yang modal barangnya belum diketahui: Rp ";

fn unknown_note(sums: &Sums, cost: bool) -> String {
    match sums.without_cost.0 {
        n if n != 0 && cost => {
            format!("{UNKNOWN}{}.", tokari_domain::format_rupiah(Money(n)))
        }
        _ => String::new(),
    }
}

/// Builds rows of turnover, with or without what they earned.
struct Sales {
    cost: bool,
    report: Report,
    all: Sums,
}

impl Sales {
    /// `lead` names the columns before the figures; `count` is the first figure.
    fn new(lead: &str, count: &str, cost: bool) -> Sales {
        let mut columns: Vec<String> = [lead, count, "Diskon", "Omzet"].map(String::from).into();
        if cost {
            columns.extend(["PPN", "Modal", "Laba"].map(String::from));
        }
        let table = Table {
            columns,
            ..Default::default()
        };
        Sales {
            cost,
            report: Report {
                table,
                drills: Vec::new(),
            },
            all: Sums::default(),
        }
    }

    fn figures(&self, count: Cell, sums: &Sums) -> Vec<Cell> {
        let mut row = vec![count, Cell::Money(sums.discounts), Cell::Money(sums.total)];
        if self.cost {
            row.extend([
                Cell::Money(sums.tax),
                Cell::Money(sums.cost),
                Cell::Money(sums.profit),
            ]);
        }
        row
    }

    fn add(&mut self, name: String, count: Cell, sums: &Sums, drill: Option<Drill>) {
        let mut row = vec![Cell::Text(name)];
        row.extend(self.figures(count, sums));
        self.report.table.rows.push(row);
        self.report.drills.push(drill);
        self.all.add(sums);
    }

    fn done(mut self, count: Cell) -> Report {
        let mut total = vec![Cell::text("Jumlah")];
        total.extend(self.figures(count, &self.all));
        self.report.table.total = Some(total);
        self.report.table.note = unknown_note(&self.all, self.cost);
        self.report
    }
}

impl Core {
    /// The reports `s` may see. Empty for those who only look up notes.
    pub fn report_kinds(&self, s: &Session) -> Vec<ReportKind> {
        if !self.may(s, Right::Reports) {
            return Vec::new();
        }
        let cost = self.may(s, Right::SeeCost);
        ReportKind::ALL
            .into_iter()
            .filter(|kind| cost || !kind.needs_cost())
            .collect()
    }

    /// How far the shop's clock is ahead of UTC, in minutes.
    fn offset(&self) -> i32 {
        let now = self.clock.now();
        (self.clock.local(now) - now.naive_utc()).num_minutes() as i32
    }

    /// When a day begins in the shop.
    pub(crate) fn day_start(&self, day: NaiveDate) -> DateTime<Utc> {
        let there = day.and_time(NaiveTime::MIN).and_utc();
        // The offset of that day, which may not be today's.
        there - (self.clock.local(there) - there.naive_utc())
    }

    fn bounds(&self, range: Range) -> (DateTime<Utc>, DateTime<Utc>) {
        (
            self.day_start(range.from),
            self.day_start(range.to + Days::new(1)),
        )
    }

    pub fn report(
        &self,
        s: &Session,
        kind: ReportKind,
        range: Range,
        sort: SortBy,
    ) -> Result<Report, CoreError> {
        self.allow(s, Right::Reports)?;
        let cost = self.may(s, Right::SeeCost);
        if kind.needs_cost() && !cost {
            return Err(CoreError::NeedsApproval(Right::SeeCost));
        }
        let mut report = match kind {
            ReportKind::Hours | ReportKind::Days | ReportKind::Months | ReportKind::Cashiers => {
                self.by_time(kind, range, cost)?
            }
            ReportKind::Methods => self.by_method(range)?,
            ReportKind::Notes => self.entries(s, range, &Filter::All, SHOWN)?,
            ReportKind::Products => self.products_sold(range, sort, cost)?,
            ReportKind::Categories | ReportKind::Brands => {
                self.labels_sold(kind, range, sort, cost)?
            }
            ReportKind::Profit => self.profit_and_loss(range)?,
            ReportKind::Expenses => self.expense_list(range)?,
            ReportKind::Purchases => self.purchase_list(range)?,
            ReportKind::Stock => self.stock_value(range.to)?,
            ReportKind::Adjustments => self.adjustment_list(range)?,
            ReportKind::Receivables => self.receivables()?,
            ReportKind::Payables => self.payables(s)?,
            ReportKind::Watch => self.watch(range)?,
        };
        report.table.title = kind.label().into();
        report.table.period = match kind {
            ReportKind::Stock => format!("Akhir {}", day_name(range.to)),
            ReportKind::Receivables | ReportKind::Payables => {
                format!("Per {}", day_name(self.today()))
            }
            _ => period_name(range),
        };
        Ok(report)
    }

    fn names(&self) -> Result<HashMap<String, String>, CoreError> {
        let all = users::all(self.db.read())?;
        Ok(all.into_iter().map(|(u, _)| (u.id, u.name)).collect())
    }

    fn by_time(&self, kind: ReportKind, range: Range, cost: bool) -> Result<Report, CoreError> {
        let offset = self.offset();
        let group = match kind {
            ReportKind::Hours => Group::Hour { offset },
            ReportKind::Months => Group::Month,
            ReportKind::Cashiers => Group::Cashier,
            _ => Group::Day,
        };
        let names = self.names()?;
        let lead = match kind {
            ReportKind::Hours => "Jam",
            ReportKind::Months => "Bulan",
            ReportKind::Cashiers => "Kasir",
            _ => "Tanggal",
        };
        let mut table = Sales::new(lead, "Nota", cost);
        for (key, sums) in reports::grouped(self.db.read(), range, group)? {
            let (name, filter, within) = match kind {
                ReportKind::Hours => (
                    format!("{key}.00 - {key}.59"),
                    Filter::Hour { hour: key, offset },
                    range,
                ),
                ReportKind::Cashiers => (
                    names.get(&key).cloned().unwrap_or_default(),
                    Filter::Cashier(key),
                    range,
                ),
                ReportKind::Months => {
                    let first = NaiveDate::parse_from_str(&format!("{key}-01"), "%Y-%m-%d")
                        .unwrap_or(range.from);
                    let last = first + Months::new(1) - Days::new(1);
                    let within = Range {
                        from: first.max(range.from),
                        to: last.min(range.to),
                    };
                    let name = format!("{} {}", MONTHS[first.month0() as usize], first.year());
                    (name, Filter::All, within)
                }
                _ => {
                    let day = key.parse().unwrap_or(range.from);
                    let week = DAYS[day.weekday().num_days_from_monday() as usize];
                    (
                        format!("{week}, {}", day_name(day)),
                        Filter::All,
                        day.into(),
                    )
                }
            };
            let drill = Drill::Entries {
                filter,
                range: within,
                title: format!("Nota {name}"),
            };
            table.add(name, Cell::Count(sums.notes), &sums, Some(drill));
        }
        let notes = Cell::Count(table.all.notes);
        Ok(table.done(notes))
    }

    fn by_method(&self, range: Range) -> Result<Report, CoreError> {
        let sums = reports::methods(self.db.read(), range)?;
        let mut report = Report {
            table: Table {
                columns: vec!["Cara bayar".into(), "Omzet".into()],
                total: Some(vec![Cell::text("Jumlah"), Cell::Money(sums.total())]),
                ..Default::default()
            },
            drills: Vec::new(),
        };
        for (method, amount) in sums.used() {
            report
                .table
                .rows
                .push(vec![Cell::text(method.label()), Cell::Money(amount)]);
            report.drills.push(Some(Drill::Entries {
                filter: Filter::Method(method),
                range,
                title: format!("Nota dibayar {}", method.label()),
            }));
        }
        Ok(report)
    }

    /// Notes, and goods that came back with a negative amount.
    pub fn entries(
        &self,
        s: &Session,
        range: Range,
        filter: &Filter,
        limit: usize,
    ) -> Result<Report, CoreError> {
        self.allow(s, Right::Reports)?;
        let cost = self.may(s, Right::SeeCost);
        // One more than shown tells whether there are others.
        let mut found = reports::entries(self.db.read(), range, filter, limit.saturating_add(1))?;
        let more = found.len() > limit;
        found.truncate(limit);
        let mut report = Report::default();
        report.table.period = period_name(range);
        report.table.columns = ["Nomor", "Waktu", "Kasir", "Jenis", "Jumlah"]
            .map(String::from)
            .into();
        if cost {
            report.table.columns.push("Laba".into());
        }
        let (mut total, mut profit) = (0, 0);
        for entry in found {
            total += entry.amount.0;
            profit += entry.profit.map_or(0, |p| p.0);
            report.table.rows.push(self.entry_row(&entry, cost));
            report.drills.push(Some(match entry.sale_id {
                Some(id) => Drill::Sale(id),
                None => Drill::Return(entry.id),
            }));
        }
        let mut last = vec![
            Cell::text("Jumlah"),
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Money(Money(total)),
        ];
        if cost {
            last.push(Cell::Money(Money(profit)));
        }
        report.table.total = Some(last);
        if more {
            report.table.note = format!(
                "Hanya {limit} nota terbaru yang tampil, jadi jumlahnya belum lengkap. \
                 Hasil ekspor memuat semuanya."
            );
        }
        Ok(report)
    }

    fn entry_row(&self, entry: &Entry, cost: bool) -> Vec<Cell> {
        let mut row = vec![
            Cell::text(&entry.number),
            Cell::text(self.local_time(entry.at)),
            Cell::text(&entry.cashier),
            Cell::text(match entry.kind {
                None => "Jual",
                Some(ReturnKind::Void) => "Batal",
                Some(ReturnKind::Return) => "Retur",
            }),
            Cell::Money(entry.amount),
        ];
        if cost {
            row.push(match entry.profit {
                Some(profit) => Cell::Money(profit),
                None => Cell::Empty,
            });
        }
        row
    }

    /// Adds what belongs to no product, so that the total is that of the notes.
    fn add_rounding(&self, table: &mut Sales, range: Range) -> Result<(), CoreError> {
        let rounding = reports::rounding(self.db.read(), range)?;
        if rounding.0 != 0 {
            let sums = Sums {
                total: rounding,
                profit: rounding,
                ..Default::default()
            };
            table.add("Pembulatan tunai".into(), Cell::Empty, &sums, None);
        }
        Ok(())
    }

    fn products_sold(&self, range: Range, sort: SortBy, cost: bool) -> Result<Report, CoreError> {
        let mut found = reports::by_product(self.db.read(), range)?;
        found.sort_by(|a, b| in_order(sort, &b.sums, &a.sums).then(a.name.cmp(&b.name)));
        let mut table = Sales::new("Barang", "Terjual", cost);
        table.report.table.columns.insert(1, "Satuan".into());
        for p in found {
            let drill = Drill::Entries {
                filter: Filter::Product(p.product_id),
                range,
                title: format!("Nota {}", p.name),
            };
            table.add(p.name, Cell::Qty(p.sums.qty), &p.sums, Some(drill));
            if let Some(row) = table.report.table.rows.last_mut() {
                row.insert(1, Cell::Text(p.unit_name));
            }
        }
        let sold = table.report.table.rows.len();
        self.add_rounding(&mut table, range)?;
        if let Some(row) = table.report.table.rows.get_mut(sold) {
            row.insert(1, Cell::Empty);
        }
        // Pieces and kilograms do not add up.
        let mut report = table.done(Cell::Empty);
        if let Some(total) = &mut report.table.total {
            total.insert(1, Cell::Empty);
        }
        Ok(report)
    }

    fn labels_sold(
        &self,
        kind: ReportKind,
        range: Range,
        sort: SortBy,
        cost: bool,
    ) -> Result<Report, CoreError> {
        let brands = kind == ReportKind::Brands;
        let mut groups: BTreeMap<String, Sums> = BTreeMap::new();
        for p in reports::by_product(self.db.read(), range)? {
            let label = if brands { p.brand } else { p.category };
            groups.entry(label).or_default().add(&p.sums);
        }
        let mut found: Vec<(String, Sums)> = groups.into_iter().collect();
        found.sort_by(|a, b| in_order(sort, &b.1, &a.1));
        let lead = if brands { "Merek" } else { "Kategori" };
        let mut table = Sales::new(lead, "Terjual", cost);
        for (label, sums) in found {
            let name = match label.as_str() {
                "" => format!("Tanpa {}", lead.to_lowercase()),
                _ => label.clone(),
            };
            let drill = Drill::Entries {
                filter: match brands {
                    true => Filter::Brand(label),
                    false => Filter::Category(label),
                },
                range,
                title: format!("Nota {name}"),
            };
            table.add(name, Cell::Qty(sums.qty), &sums, Some(drill));
        }
        self.add_rounding(&mut table, range)?;
        Ok(table.done(Cell::Empty))
    }

    /// Turnover down to what is left after costs and expenses.
    fn profit_and_loss(&self, range: Range) -> Result<Report, CoreError> {
        let conn = self.db.read();
        let all = reports::grouped(conn, range, Group::All)?;
        let sums = all.into_values().next().unwrap_or_default();
        let (start, end) = self.bounds(range);
        let mut changes: BTreeMap<&str, i64> = BTreeMap::new();
        for a in reports::adjustments(conn, start, end)? {
            *changes.entry(adjustment_group(a.kind)).or_default() += a.amount.0;
        }
        let mut report = Report {
            table: Table {
                columns: vec!["Uraian".into(), "Rupiah".into()],
                ..Default::default()
            },
            drills: Vec::new(),
        };
        let mut add = |name: String, amount: i64, drill: Option<ReportKind>| {
            report
                .table
                .rows
                .push(vec![Cell::Text(name), Cell::Money(Money(amount))]);
            report.drills.push(drill.map(Drill::Report));
        };
        // Turnover without a known cost is set apart, so that it is not taken
        // for profit.
        let net = sums.total.0 - sums.tax.0;
        let unknown = net - sums.cost.0 - sums.profit.0;
        add("Penjualan".into(), sums.total.0, Some(ReportKind::Days));
        if sums.tax.0 != 0 {
            add("  PPN keluaran".into(), -sums.tax.0, None);
        }
        if unknown != 0 {
            let name = "  Penjualan yang modalnya belum diketahui";
            add(name.into(), -unknown, Some(ReportKind::Products));
        }
        add(
            "  Modal barang terjual".into(),
            -sums.cost.0,
            Some(ReportKind::Products),
        );
        add(
            "Laba kotor".into(),
            sums.profit.0,
            Some(ReportKind::Products),
        );
        let mut left = sums.profit.0;
        for (name, amount) in changes {
            if amount != 0 {
                add(format!("  {name}"), amount, Some(ReportKind::Adjustments));
                left += amount;
            }
        }
        for (category, amount) in expenses::by_category(conn, range)? {
            add(
                format!("  Biaya: {category}"),
                -amount.0,
                Some(ReportKind::Expenses),
            );
            left -= amount.0;
        }
        report.table.total = Some(vec![Cell::text("Laba bersih"), Cell::Money(Money(left))]);
        Ok(report)
    }

    fn expense_list(&self, range: Range) -> Result<Report, CoreError> {
        let mut report = Report::default();
        report.table.columns = ["Tanggal", "Kategori", "Catatan", "Dari", "Oleh", "Jumlah"]
            .map(String::from)
            .into();
        let mut total = 0;
        for e in expenses::list(self.db.read(), range)? {
            total += e.amount.0;
            report.table.rows.push(vec![
                Cell::text(day_name(e.business_date)),
                Cell::Text(e.category),
                Cell::text(match e.amount.0 < 0 {
                    true => format!("Batal {}", e.note).trim_end().to_string(),
                    false => e.note,
                }),
                Cell::text(if e.from_drawer { "Laci" } else { "Luar laci" }),
                Cell::Text(e.user),
                Cell::Money(e.amount),
            ]);
            report.drills.push(None);
        }
        report.table.total = Some(vec![
            Cell::text("Jumlah"),
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Money(Money(total)),
        ]);
        Ok(report)
    }

    fn purchase_list(&self, range: Range) -> Result<Report, CoreError> {
        let conn = self.db.read();
        let mut report = Report::default();
        report.table.columns = ["Nomor", "Tanggal", "Supplier", "Faktur", "Status", "Jumlah"]
            .map(String::from)
            .into();
        let mut listed = 0;
        for p in purchases::list(conn, range)? {
            let now = p.total.0 + p.changed.0;
            listed += now;
            report.table.rows.push(vec![
                Cell::text(&p.number),
                Cell::text(day_name(p.business_date)),
                Cell::Text(p.supplier),
                Cell::Text(p.invoice),
                Cell::text(match (p.voided, p.changed.0) {
                    (true, _) => "Batal",
                    (_, 0) => "",
                    _ => "Dikoreksi",
                }),
                Cell::Money(Money(now)),
            ]);
            report.drills.push(Some(Drill::Purchase(p.id)));
        }
        report.table.total = Some(vec![
            Cell::text("Jumlah"),
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Money(Money(listed)),
        ]);
        report.table.note = "Nilai faktur setelah koreksi, menurut tanggal faktur dicatat.".into();
        Ok(report)
    }

    fn stock_value(&self, day: NaiveDate) -> Result<Report, CoreError> {
        // Today's is read from the products themselves.
        let end =
            (day < self.local_day(self.clock.now())).then(|| self.day_start(day + Days::new(1)));
        let mut report = Report::default();
        report.table.columns = ["Barang", "Kategori", "Stok", "Satuan", "Modal", "Nilai"]
            .map(String::from)
            .into();
        let (mut total, mut unknown) = (0, 0);
        for w in reports::stock_worth(self.db.read(), end)? {
            let value = w.value()?;
            total += value.map_or(0, |v| v.0);
            unknown += usize::from(value.is_none());
            report.table.rows.push(vec![
                Cell::Text(w.name),
                Cell::Text(w.category),
                Cell::Qty(w.qty),
                Cell::Text(w.unit_name),
                w.average.map_or(Cell::Empty, |a| Cell::Money(a.rupiah())),
                value.map_or(Cell::Empty, Cell::Money),
            ]);
            report.drills.push(Some(Drill::Product(w.product_id)));
        }
        report.table.total = Some(vec![
            Cell::text("Jumlah"),
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Money(Money(total)),
        ]);
        if unknown > 0 {
            report.table.note = format!(
                "{unknown} barang tidak ikut dihitung karena modalnya pada tanggal itu tidak \
                 diketahui."
            );
        }
        Ok(report)
    }

    fn adjustment_list(&self, range: Range) -> Result<Report, CoreError> {
        let (start, end) = self.bounds(range);
        let mut report = Report::default();
        report.table.columns = ["Waktu", "Barang", "Sebab", "Oleh", "Jumlah", "Nilai"]
            .map(String::from)
            .into();
        let mut total = 0;
        for a in reports::adjustments(self.db.read(), start, end)? {
            total += a.amount.0;
            let why = match a.reason.as_str() {
                "" => adjustment_group(a.kind).to_string(),
                _ => a.reason,
            };
            report.table.rows.push(vec![
                Cell::text(self.local_time(a.at)),
                Cell::Text(a.name),
                Cell::Text(why),
                Cell::Text(a.user),
                match a.qty {
                    Qty(0) => Cell::Empty,
                    qty => Cell::Qty(qty),
                },
                Cell::Money(a.amount),
            ]);
            report.drills.push(Some(Drill::Product(a.product_id)));
        }
        report.table.total = Some(vec![
            Cell::text("Jumlah"),
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Empty,
            Cell::Money(Money(total)),
        ]);
        Ok(report)
    }

    fn debts(rows: Vec<(String, String, Option<NaiveDate>, Money, Drill)>, who: &str) -> Report {
        let mut report = Report::default();
        report.table.columns = [who, "Kontak", "Jatuh tempo", "Sisa"]
            .map(String::from)
            .into();
        let mut total = 0;
        for (name, phone, due, debt, drill) in rows {
            total += debt.0;
            report.table.rows.push(vec![
                Cell::Text(name),
                Cell::Text(phone),
                due.map_or(Cell::Empty, |d| Cell::text(day_name(d))),
                Cell::Money(debt),
            ]);
            report.drills.push(Some(drill));
        }
        report.table.total = Some(vec![
            Cell::text("Jumlah"),
            Cell::Empty,
            Cell::Empty,
            Cell::Money(Money(total)),
        ]);
        report
    }

    fn receivables(&self) -> Result<Report, CoreError> {
        let mut rows = Vec::new();
        for c in customers::search(self.db.read(), "", DEBTORS)? {
            if c.debt.0 != 0 {
                let due = self.account(&c.id)?.due;
                rows.push((c.name, c.phone, due, c.debt, Drill::Customer(c.id)));
            }
        }
        Ok(Self::debts(rows, "Pelanggan"))
    }

    fn payables(&self, s: &Session) -> Result<Report, CoreError> {
        let mut rows = Vec::new();
        for p in purchases::suppliers(self.db.read(), "", DEBTORS)? {
            if p.debt.0 != 0 {
                let due = self.supplier_account(s, &p.id)?.due;
                rows.push((p.name, p.phone, due, p.debt, Drill::Supplier(p.id)));
            }
        }
        let mut report = Self::debts(rows, "Supplier");
        report.table.note = "Angka minus adalah uang toko yang masih di supplier.".into();
        Ok(report)
    }

    /// Who cancels, takes back, discounts, and opens the drawer.
    fn watch(&self, range: Range) -> Result<Report, CoreError> {
        let conn = self.db.read();
        let (start, end) = self.bounds(range);
        let watched = reports::watch(conn, range, start, end)?;
        let mut rows: BTreeMap<String, (reports::Watch, Money)> = watched
            .into_iter()
            .map(|(id, w)| (id, (w, Money(0))))
            .collect();
        for (id, sums) in reports::grouped(conn, range, Group::Cashier)? {
            rows.entry(id).or_default().1 = sums.discounts;
        }
        let names = self.names()?;
        let mut report = Report::default();
        report.table.columns = [
            "Kasir",
            "Batal",
            "Rp batal",
            "Retur",
            "Rp retur",
            "Diskon",
            "Buka laci",
        ]
        .map(String::from)
        .into();
        let mut all = (reports::Watch::default(), Money(0));
        let figures = |w: &reports::Watch, off: Money| {
            [
                Cell::Count(w.voids),
                Cell::Money(w.voided),
                Cell::Count(w.returns),
                Cell::Money(w.returned),
                Cell::Money(off),
                Cell::Count(w.drawer),
            ]
        };
        for (id, (w, off)) in rows {
            let name = names.get(&id).cloned().unwrap_or_default();
            let mut row = vec![Cell::text(&name)];
            row.extend(figures(&w, off));
            report.table.rows.push(row);
            report.drills.push(Some(Drill::Entries {
                filter: Filter::Watched(id),
                range,
                title: format!("Batal, retur, dan diskon {name}"),
            }));
            all.0.voids += w.voids;
            all.0.voided.0 += w.voided.0;
            all.0.returns += w.returns;
            all.0.returned.0 += w.returned.0;
            all.0.drawer += w.drawer;
            all.1.0 += off.0;
        }
        let mut total = vec![Cell::text("Jumlah")];
        total.extend(figures(&all.0, all.1));
        report.table.total = Some(total);
        Ok(report)
    }

    /// Writes a report as a file in `dir` and returns where.
    pub fn export_table(
        &self,
        s: &Session,
        table: &Table,
        format: Format,
        dir: &Path,
    ) -> Result<PathBuf, CoreError> {
        self.allow(s, Right::Reports)?;
        let failed = |why: String| CoreError::File(why);
        let (bytes, extension) = match format {
            Format::Csv => (table_csv(table), "csv"),
            Format::Xlsx => (
                table_xlsx(table).map_err(|_| failed("Excel tidak bisa dibuat".into()))?,
                "xlsx",
            ),
            Format::Pdf => (
                table_pdf(table, &self.store()?.name).map_err(|e| failed(e.to_string()))?,
                "pdf",
            ),
        };
        let name = format!("{} {}", table.title, table.period);
        write_new(dir, &file_name(&name), extension, &bytes)
    }
}

/// Lower case words joined by dashes, which any disk accepts.
fn file_name(text: &str) -> String {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    words.join("-").chars().take(80).collect()
}

fn in_order(sort: SortBy, a: &Sums, b: &Sums) -> std::cmp::Ordering {
    match sort {
        SortBy::Qty => a.qty.cmp(&b.qty).then(a.total.cmp(&b.total)),
        SortBy::Total => a.total.cmp(&b.total),
        SortBy::Profit => a.profit.cmp(&b.profit),
    }
}

fn adjustment_group(kind: MoveKind) -> &'static str {
    match kind {
        MoveKind::Count => "Selisih hitung stok",
        MoveKind::Adjust => "Barang rusak, hilang, dan dipakai",
        MoveKind::Cost => "Koreksi modal",
        _ => "Koreksi modal stok minus",
    }
}
