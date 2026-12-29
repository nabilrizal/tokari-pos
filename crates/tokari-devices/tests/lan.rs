use std::io::Read;
use std::net::TcpListener;
use std::time::{Duration, Instant};

use tokari_devices::{send_lan, send_windows, windows_printers};

// Nothing listens on port 1, and it is never handed out as a free port. A port
// obtained and released instead can go to a test running alongside, which then
// accepts the connection.
const CLOSED_PORT: u16 = 1;

#[test]
fn lan_delivers_exact_bytes() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let mut got = Vec::new();
        listener.accept().unwrap().0.read_to_end(&mut got).unwrap();
        got
    });
    let bytes: Vec<u8> = (0..=255).cycle().take(100_000).collect();
    send_lan("127.0.0.1", port, &bytes, Duration::from_secs(3)).unwrap();
    assert_eq!(server.join().unwrap(), bytes);
}

#[test]
fn lan_unreachable_returns_within_timeout() {
    let port = CLOSED_PORT;
    let start = Instant::now();
    assert!(send_lan("127.0.0.1", port, b"x", Duration::from_secs(3)).is_err());
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
fn unknown_host_is_an_error() {
    assert!(send_lan("no-such-host.invalid", 9100, b"x", Duration::from_secs(3)).is_err());
}

#[test]
fn unknown_printer_is_an_error() {
    assert!(send_windows("No Such Printer 7f3a", b"x").is_err());
}

#[test]
fn printer_list_can_be_read() {
    windows_printers().unwrap();
}

#[test]
fn a_printer_windows_does_not_know_has_no_stand_in() {
    assert_eq!(tokari_devices::stand_in("No Such Printer 7f3a"), None);
}
