mod common;

use common::*;
use tokari_core::*;
use tokari_data::shifts::CashKind;
use tokari_domain::{Cart, Money, Qty, SellableUnit};
use tokari_print::Paper;

struct Shop {
    core: Core,
    clock: TestClock,
    s: Session,
    mie: SellableUnit,
}

fn shop() -> Shop {
    let (mut core, clock, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    let mie = core.add_product(&s, "Mie", Money(3500), "").unwrap();
    Shop {
        core,
        clock,
        s,
        mie,
    }
}

impl Shop {
    fn sell(&mut self, units: u32) -> String {
        let mut cart = Cart::default();
        cart.add(self.mie.clone()).unwrap();
        cart.set_qty(0, units).unwrap();
        let total = cart.total().unwrap();
        self.core.checkout(&self.s, &cart, total).unwrap().sale.id
    }

    fn some(&self, sale: &str, units: u32) -> Correction {
        let item = self.core.returnable(sale).unwrap()[0].item_id.clone();
        Correction::Return {
            lines: vec![(item, Qty::units(units))],
            restocked: true,
        }
    }

    fn correct(&mut self, sale: &str, what: &Correction) -> Result<Money, CoreError> {
        self.core
            .correct(&self.s, "123456", sale, what, "salah barang")
            .map(|r| r.total)
    }

    fn require_shift(&mut self) {
        let mut store = self.core.store().unwrap();
        store.require_shift = true;
        self.core
            .save_settings(&self.s, store, PrinterConfig::None)
            .unwrap();
    }

    fn text(&self, sale: &str) -> String {
        joined(&self.core.receipt_lines(sale, true).unwrap())
    }
}

fn joined(lines: &[tokari_print::Line]) -> String {
    lines.iter().map(|l| l.text.clone() + "\n").collect()
}

#[test]
fn cancelling_needs_the_pin_and_a_reason() {
    let mut shop = shop();
    let sale = shop.sell(2);
    let (core, s) = (&mut shop.core, &shop.s);
    assert!(matches!(
        core.correct(s, "123456", &sale, &Correction::Void, "  "),
        Err(CoreError::InvalidInput(_))
    ));
    for _ in 0..4 {
        assert!(matches!(
            core.correct(s, "000000", &sale, &Correction::Void, "salah"),
            Err(CoreError::WrongPin)
        ));
    }
    assert!(matches!(
        core.correct(s, "000000", &sale, &Correction::Void, "salah"),
        Err(CoreError::Locked { .. })
    ));
    assert_eq!(
        core.day_report(&shop.s, core.today())
            .unwrap()
            .summary
            .unwrap()
            .voids,
        0
    );
    shop.clock.advance(31);
    assert_eq!(shop.correct(&sale, &Correction::Void).unwrap(), Money(7000));
    assert!(audit_actions(&shop.core).contains(&"sale.voided".to_string()));
    let text = shop.text(&sale);
    assert!(text.contains("DIBATALKAN"), "{text}");
    assert!(text.contains("Batal K01-261227-R001"), "{text}");
}

#[test]
fn an_old_sale_is_returned_and_not_cancelled() {
    let mut shop = shop();
    let sale = shop.sell(3);
    let today = shop.core.correctable(&sale).unwrap();
    assert_eq!((today.void, today.returns), (true, true));
    shop.clock.advance(24 * 3600);
    let later = shop.core.correctable(&sale).unwrap();
    assert_eq!((later.void, later.returns), (false, true));
    assert!(shop.correct(&sale, &Correction::Void).is_err());
    let two = shop.some(&sale, 2);
    assert_eq!(shop.core.refund(&sale, &two).unwrap(), Money(7000));
    assert_eq!(shop.correct(&sale, &two).unwrap(), Money(7000));
    // The second press of Enter asks for two when one is left.
    assert!(shop.correct(&sale, &two).is_err());
    let text = shop.text(&sale);
    assert!(!text.contains("DIBATALKAN"), "{text}");
    assert!(text.contains("Retur K01-261228-R001"), "{text}");
    assert!(text.contains("-7.000"), "{text}");
}

#[test]
fn the_customer_gets_a_slip() {
    let mut shop = shop();
    let sale = shop.sell(3);
    let what = shop.some(&sale, 1);
    let made = shop
        .core
        .correct(&shop.s, "123456", &sale, &what, "rusak")
        .unwrap();
    let slip = |core: &Core, s: &Session| core.print_correction(s, &sale, &what, &made).unwrap();
    assert!(slip(&shop.core, &shop.s).is_none());
    let printer = PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port: 1,
        paper: Paper::Mm58,
    };
    let store = shop.core.store().unwrap();
    shop.core.save_settings(&shop.s, store, printer).unwrap();
    let job = slip(&shop.core, &shop.s).unwrap();
    assert!(job.job_id.is_empty());
    let text = joined(&job.lines);
    for part in [
        "NOTA RETUR",
        "Nota asal: K01-261227-0001",
        "1 pcs x 3.500",
        "Alasan: rusak",
        "UANG KEMBALI",
    ] {
        assert!(text.contains(part), "{part} missing in {text}");
    }
}

#[test]
fn a_note_is_found_by_its_number_or_its_last_digits() {
    let mut shop = shop();
    let today = shop.core.today();
    assert_eq!(shop.core.find_sale("", today).unwrap(), None);
    let first = shop.sell(1);
    shop.clock.advance(24 * 3600);
    let second = shop.sell(1);
    let find = |text: &str, day| shop.core.find_sale(text, day).unwrap().map(|f| f.0);
    assert_eq!(find(" k01-261227-0001 ", today), Some(first.clone()));
    assert_eq!(find("1", today), Some(first));
    assert_eq!(find("0001", shop.core.today()), Some(second.clone()));
    assert_eq!(find("", today), Some(second));
    assert_eq!(find("9", today), None);
    assert_eq!(find("K01", today), None);
}

#[test]
fn a_shop_can_insist_on_an_open_drawer() {
    let mut shop = shop();
    shop.sell(1);
    shop.require_shift();
    let mut cart = Cart::default();
    cart.add(shop.mie.clone()).unwrap();
    assert!(shop.core.checkout(&shop.s, &cart, Money(3500)).is_err());
    shop.core.open_shift(&shop.s, Money(50_000)).unwrap();
    shop.sell(1);
    let count = DrawerCount([0, 1, 0, 0, 0, 1, 1, 1, 0, 0]);
    shop.core.close_shift(&shop.s, &count, "").unwrap();
    let last = shop.core.last_sale_id().unwrap().unwrap();
    assert!(shop.correct(&last, &Correction::Void).is_err());
}

#[test]
fn a_difference_is_explained_and_printed() {
    let mut shop = shop();
    shop.core.open_shift(&shop.s, Money(50_000)).unwrap();
    let sale = shop.sell(4);
    let one = shop.some(&sale, 1);
    shop.correct(&sale, &one).unwrap();
    shop.core
        .move_cash(&shop.s, CashKind::Out, Money(10_000), "beli galon", None)
        .unwrap();
    assert!(
        shop.core
            .move_cash(&shop.s, CashKind::Out, Money(10_000), " ", None)
            .is_err()
    );
    // 50.000 + 14.000 - 3.500 - 10.000 = 50.500; 50.000 is there.
    let count = DrawerCount([0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        shop.core.compare_drawer(&shop.s, &count).unwrap(),
        Money(50_500)
    );
    assert!(shop.core.close_shift(&shop.s, &count, "").is_err());
    let id = shop
        .core
        .close_shift(&shop.s, &count, "kembalian kurang")
        .unwrap();
    let text = joined(&shop.core.shift_lines(&shop.s, &id).unwrap());
    for part in [
        "TUTUP KAS",
        "Penjualan (1 nota)",
        "-3.500",
        "beli galon",
        "50.500",
        "-500",
        "Alasan: kembalian kurang",
        "50.000 x 1",
    ] {
        assert!(text.contains(part), "{part} missing in {text}");
    }
    assert!(shop.core.shift().unwrap().is_none());
    assert_eq!(shop.core.shift_history(&shop.s).unwrap().len(), 1);
    assert!(audit_actions(&shop.core).contains(&"shift.counted".to_string()));
}

#[test]
fn the_export_lists_corrections_with_their_reason() {
    let mut shop = shop();
    let sale = shop.sell(2);
    shop.correct(&sale, &Correction::Void).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = shop
        .core
        .export_day(&shop.s, shop.core.today(), dir.path())
        .unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    let last = text.trim_end().lines().last().unwrap();
    assert!(last.contains("K01-261227-R001"), "{last}");
    assert!(last.contains("-7000"), "{last}");
    assert!(
        last.contains("batal") && last.contains("salah barang"),
        "{last}"
    );
}
