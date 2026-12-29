mod common;

use std::io::Read;
use std::net::TcpListener;

use common::*;
use tokari_core::*;
use tokari_domain::{Cart, Money};
use tokari_print::Paper;

fn lan(port: u16) -> PrinterConfig {
    PrinterConfig::Lan {
        host: "127.0.0.1".into(),
        port,
        paper: Paper::Mm58,
    }
}

/// A shop with one saved sale, printed to `printer`.
fn sold(printer: PrinterConfig) -> (Core, Session, String) {
    let (mut core, _, user, _) = ready();
    let s = core.login(&user, "123456").unwrap();
    let store = core.store().unwrap();
    core.save_settings(&s, store, printer).unwrap();
    let unit = core.add_product(&s, "Indomie", Money(3500), "").unwrap();
    let mut cart = Cart::default();
    cart.add(unit).unwrap();
    let id = core.checkout(&s, &cart, Money(5000)).unwrap().sale.id;
    (core, s, id)
}

/// Nothing listens on port 1, and it is never handed out as a free port. A port
/// obtained and released instead can go to a test running alongside, which then
/// accepts the connection.
fn closed_port() -> u16 {
    1
}

fn joined(core: &Core, id: &str, copy: bool) -> String {
    let lines = core.receipt_lines(id, copy).unwrap();
    lines.into_iter().map(|l| l.text + "\n").collect()
}

fn text_of(job: &PrintJob) -> String {
    job.lines.iter().map(|l| l.text.clone() + "\n").collect()
}

#[test]
fn an_ordinary_printer_is_kept_and_gets_the_receipt() {
    let printer = PrinterConfig::Sheet {
        name: "Epson".into(),
        paper: Paper::Mm80,
    };
    let (mut core, s, id) = sold(printer.clone());
    assert_eq!(core.printer().unwrap(), printer);
    let job = core.prepare_print(&s, &id, false).unwrap().unwrap();
    assert_eq!(job.target, printer);
    assert!(text_of(&job).contains("Indomie"));
    assert!(job.lines.iter().any(|l| l.text.len() == Paper::Mm80.cols()));
}

#[test]
fn receipt_lines_come_from_the_saved_sale() {
    let (core, _, id) = sold(PrinterConfig::None);
    let text = joined(&core, &id, false);
    for part in [
        "Toko Maju",
        "K01-261227-0001",
        "27/12/2026 10:00",
        "Kasir: Admin",
        "1 pcs x 3.500",
        "Kembali",
        "1.500",
    ] {
        assert!(text.contains(part), "{part} missing in {text}");
    }
}

#[test]
fn no_printer_means_no_job() {
    let (mut core, s, id) = sold(PrinterConfig::None);
    assert!(core.prepare_print(&s, &id, false).unwrap().is_none());
}

#[test]
fn print_sends_the_receipt_and_marks_the_job_done() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let mut got = Vec::new();
        listener.accept().unwrap().0.read_to_end(&mut got).unwrap();
        String::from_utf8_lossy(&got).into_owned()
    });
    let (mut core, s, id) = sold(lan(port));
    let job = core.prepare_print(&s, &id, false).unwrap().unwrap();
    assert!(!job.job_id.is_empty());
    let result = job.send().map(|_| ());
    core.finish_print(&job.job_id, result).unwrap();
    assert!(server.join().unwrap().contains("Indomie"));
    assert_eq!(core.pending_print_jobs().unwrap(), 0);
}

#[test]
fn failed_print_keeps_the_sale_and_allows_a_copy() {
    let (mut core, s, id) = sold(lan(closed_port()));
    let job = core.prepare_print(&s, &id, false).unwrap().unwrap();
    let result = job.send().map(|_| ());
    assert!(result.is_err());
    core.finish_print(&job.job_id, result).unwrap();
    assert_eq!(core.last_sale_id().unwrap(), Some(id.clone()));
    let copy = core.prepare_print(&s, &id, true).unwrap().unwrap();
    assert!(text_of(&copy).contains("SALINAN"));
    assert!(audit_actions(&core).contains(&"sale.reprint".to_string()));
}

#[test]
fn interrupted_jobs_are_marked_failed_at_start() {
    let (mut core, ..) = sold(lan(closed_port()));
    assert_eq!(core.pending_print_jobs().unwrap(), 1);
    core.fail_pending_print_jobs().unwrap();
    assert_eq!(core.pending_print_jobs().unwrap(), 0);
}

#[test]
fn save_pdf_never_overwrites() {
    let (core, _, id) = sold(PrinterConfig::None);
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("struk");
    let first = core.save_pdf(&id, &target).unwrap();
    let second = core.save_pdf(&id, &target).unwrap();
    let third = core.save_pdf(&id, &target).unwrap();
    assert_eq!(first.file_name().unwrap(), "K01-261227-0001.pdf");
    assert_eq!(second.file_name().unwrap(), "K01-261227-0001-salinan.pdf");
    assert_eq!(third.file_name().unwrap(), "K01-261227-0001-salinan-2.pdf");
    assert!(std::fs::read(first).unwrap().starts_with(b"%PDF"));
}

#[test]
fn test_print_reaches_the_printer() {
    let (core, ..) = sold(PrinterConfig::None);
    assert!(core.test_print(&PrinterConfig::None).is_err());
    let job = core.test_print(&lan(9100)).unwrap();
    assert!(job.job_id.is_empty());
    assert!(text_of(&job).contains("Tes cetak"));
}
