use tokari_domain::{Money, Qty};
use tokari_print::*;

fn item(name: &str, qty: u32, price: i64) -> ReceiptItem {
    ReceiptItem {
        name: name.into(),
        qty: Qty::units(qty),
        unit_name: "pcs".into(),
        unit_price: Money(price),
        amount: Money(price * i64::from(qty)),
        ..Default::default()
    }
}

fn paid(label: &str, amount: i64, reference: &str) -> ReceiptPayment {
    ReceiptPayment {
        label: label.into(),
        amount: Money(amount),
        reference: reference.into(),
    }
}

fn receipt() -> ReceiptData {
    ReceiptData {
        store_name: "Toko Maju".into(),
        address: "Jl. Melati 1".into(),
        number: "K01-261227-0001".into(),
        time: "27/12/2026 10:00".into(),
        cashier: "Admin".into(),
        items: vec![item("Indomie Goreng", 5, 3500), item("Aqua 600ml", 2, 4000)],
        total: Money(25_500),
        customer: String::new(),
        due: String::new(),
        payments: vec![paid("Tunai", 30_000, "")],
        change: Money(4_500),
        copy: false,
        voided: false,
        returns: Vec::new(),
        ..Default::default()
    }
}

fn text(data: &ReceiptData, paper: Paper) -> Vec<String> {
    layout(data, paper).into_iter().map(|l| l.text).collect()
}

#[test]
fn golden_58mm() {
    assert_eq!(
        text(&receipt(), Paper::Mm58),
        [
            "           Toko Maju",
            "          Jl. Melati 1",
            "--------------------------------",
            "No: K01-261227-0001",
            "27/12/2026 10:00",
            "Kasir: Admin",
            "--------------------------------",
            "Indomie Goreng",
            "  5 pcs x 3.500           17.500",
            "Aqua 600ml",
            "  2 pcs x 4.000            8.000",
            "--------------------------------",
            "TOTAL                     25.500",
            "Tunai                     30.000",
            "Kembali                    4.500",
            "--------------------------------",
            "          Terima kasih",
        ]
    );
}

#[test]
fn golden_80mm_aligns_to_48_columns() {
    let lines = text(&receipt(), Paper::Mm80);
    assert_eq!(lines[0], "                   Toko Maju");
    assert_eq!(lines[2], "-".repeat(48));
    assert_eq!(lines[8], "  5 pcs x 3.500                           17.500");
    assert_eq!(
        lines[12],
        "TOTAL                                     25.500"
    );
}

#[test]
fn store_and_total_are_bold() {
    let bold: Vec<String> = layout(&receipt(), Paper::Mm58)
        .into_iter()
        .filter(|l| l.bold)
        .map(|l| l.text.trim().to_string())
        .collect();
    assert_eq!(bold, ["Toko Maju", "TOTAL                     25.500"]);
}

#[test]
fn every_line_fits_cols() {
    let mut data = receipt();
    data.store_name = "S".repeat(100);
    data.address = "Jalan ".repeat(30);
    data.cashier = "K".repeat(50);
    data.items = vec![item(&"x".repeat(100), 9_999, 1_000_000_000)];
    data.total = Money(9_999_000_000_000);
    for paper in [Paper::Mm58, Paper::Mm80] {
        for line in text(&data, paper) {
            assert!(line.chars().count() <= paper.cols(), "{line:?}");
        }
        assert!(
            text(&data, paper)
                .iter()
                .any(|l| l.ends_with("9.999.000.000.000"))
        );
    }
}

#[test]
fn long_name_wraps_without_losing_characters() {
    let mut data = receipt();
    let name = "Minyak Goreng Sawit Kemasan Refill Ekonomis Dua Liter Isi Enam";
    data.items = vec![item(name, 1, 100), item(&"z".repeat(70), 1, 100)];
    let joined = text(&data, Paper::Mm58).join(" ");
    for word in name.split(' ') {
        assert!(joined.contains(word), "{word}");
    }
    assert_eq!(joined.matches('z').count(), 70);
}

#[test]
fn non_ascii_replaced_with_question_mark() {
    let mut data = receipt();
    data.items = vec![item("Kopi Tubruk \u{2615} Pak\u{e9}", 1, 100)];
    assert!(text(&data, Paper::Mm58).contains(&"Kopi Tubruk ? Pak?".to_string()));
}

#[test]
fn control_characters_removed() {
    let mut data = receipt();
    data.items = vec![item("Gula\n\u{1b}@ Pasir", 1, 100)];
    assert!(text(&data, Paper::Mm58).contains(&"Gula@ Pasir".to_string()));
}

#[test]
fn copy_shows_salinan() {
    let mut data = receipt();
    assert!(
        !text(&data, Paper::Mm58)
            .iter()
            .any(|l| l.contains("SALINAN"))
    );
    data.copy = true;
    assert!(
        text(&data, Paper::Mm58)
            .iter()
            .any(|l| l.trim() == "SALINAN")
    );
}

#[test]
fn each_payment_has_its_line_and_the_debt_its_date() {
    let data = ReceiptData {
        customer: "Bu Siti".into(),
        due: "26/01/2027".into(),
        payments: vec![paid("QRIS", 10_000, "8812"), paid("Kasbon", 15_500, "")],
        change: Money(0),
        ..receipt()
    };
    let lines = text(&data, Paper::Mm58).join("\n");
    for part in ["Pelanggan: Bu Siti", "Ref: 8812", "Jatuh tempo: 26/01/2027"] {
        assert!(lines.contains(part), "{lines}");
    }
    assert!(!lines.contains("Tunai"));
}

#[test]
fn discounts_tax_and_rounding_lead_from_the_goods_to_the_total() {
    let mut data = receipt();
    data.items[0].discount = Money(1_750);
    data.items[0].discount_label = "10%".into();
    data.discount = Money(1_000);
    data.tax = Some(ReceiptTax {
        label: "PPN 12%".into(),
        amount: Money(2_503),
        base: Some(Money(20_854)),
        inclusive: false,
    });
    data.rounding = Money(-53);
    data.total = Money(25_200);
    let lines = text(&data, Paper::Mm58);
    let from = lines.iter().position(|l| l.contains("5 pcs")).unwrap();
    assert_eq!(
        lines[from..from + 12],
        [
            "  5 pcs x 3.500           17.500",
            "  Diskon 10%              -1.750",
            "Aqua 600ml",
            "  2 pcs x 4.000            8.000",
            "--------------------------------",
            "Subtotal                  23.750",
            "Diskon                    -1.000",
            "DPP nilai lain            20.854",
            "PPN 12%                    2.503",
            "Pembulatan                   -53",
            "TOTAL                     25.200",
            "Tunai                     30.000",
        ]
    );

    // Tax that was in the prices all along comes after the payment.
    let tax = data.tax.as_mut().unwrap();
    tax.inclusive = true;
    let lines = text(&data, Paper::Mm80);
    let at = |what: &str| lines.iter().position(|l| l.starts_with(what)).unwrap();
    assert!(at("PPN") > at("Kembali"));
}
