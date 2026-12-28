mod common;

use common::*;
use tokari_core::*;
use tokari_domain::{Cart, Money};

fn sell(core: &mut Core, s: &Session, names: &[&str]) {
    let mut cart = Cart::default();
    for name in names {
        let found = core.search(name).unwrap();
        let unit = match found.into_iter().next() {
            Some(row) => sellable(row),
            None => core.add_product(s, name, Money(3000), "").unwrap(),
        };
        cart.add(unit).unwrap();
    }
    core.checkout(s, &cart, Money(100_000)).unwrap();
}

#[test]
fn todays_report_matches_the_sales_made() {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    sell(&mut core, &s, &["Teh"]);
    clock.advance(86_400);
    sell(&mut core, &s, &["Teh", "Teh", "Kopi"]);
    let report = core.day_report(&s, core.today()).unwrap();
    assert_eq!(report.date.to_string(), "2026-12-28");
    let summary = report.summary.unwrap();
    assert_eq!((summary.total, summary.sales), (Money(9000), 1));
    assert_eq!(report.best[0].name, "Teh");
    assert_eq!(report.sales.len(), 1);
    let yesterday = core
        .day_report(&s, core.today().pred_opt().unwrap())
        .unwrap();
    assert_eq!(yesterday.summary.unwrap().total, Money(3000));
}

#[test]
fn export_has_one_row_per_line_and_never_overwrites() {
    let (mut core, _, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    sell(&mut core, &s, &["Teh", "Teh", "Kopi; susu"]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("laporan");
    let first = core.export_day(&s, core.today(), &out).unwrap();
    let second = core.export_day(&s, core.today(), &out).unwrap();
    assert_eq!(first.file_name().unwrap(), "penjualan-2026-12-27.csv");
    assert_eq!(second.file_name().unwrap(), "penjualan-2026-12-27-2.csv");
    assert_eq!(
        std::fs::read_to_string(first).unwrap(),
        "\u{feff}nomor;tanggal;jam;kasir;nama;satuan;qty;harga;subtotal;modal;laba;jenis;alasan;diskon;ppn\r\n\
         K01-261227-0001;2026-12-27;10:00;Admin;Teh;pcs;2;3000;6000;;;jual;;0;0\r\n\
         K01-261227-0001;2026-12-27;10:00;Admin;\"Kopi; susu\";pcs;1;3000;3000;;;jual;;0;0\r\n"
    );
}

#[test]
fn export_of_an_empty_day_has_only_the_header() {
    let (mut core, _, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = core.export_day(&s, core.today(), dir.path()).unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap().lines().count(), 1);
}
