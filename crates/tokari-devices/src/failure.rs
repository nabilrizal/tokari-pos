//! What Windows recorded about jobs that failed. A failed job looks the same as
//! a printed one in the queue; only this log tells them apart.

use std::time::Duration;

use windows_sys::Win32::System::EventLog::{
    EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtRender, EvtRenderEventXml,
};

use crate::spooler::wide;

struct Event(EVT_HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle came from the event log and is closed once.
        unsafe { EvtClose(self.0) };
    }
}

fn param(xml: &str, n: u32) -> Option<String> {
    let (_, rest) = xml.split_once(&format!("<Param{n}>"))?;
    let (value, _) = rest.split_once(&format!("</Param{n}>"))?;
    Some(
        value
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

/// The reason, if the event is about `printer`.
fn reason(xml: &str, printer: &str) -> Option<String> {
    if param(xml, 3)? != printer {
        return None;
    }
    let code: u32 = param(xml, 10)?.parse().unwrap_or(0);
    let hint = match param(xml, 4)?.as_str() {
        "RAW" => ". Kalau ini bukan printer struk, pilih Printer biasa (A4) di Pengaturan",
        _ => "",
    };
    Some(format!("Windows gagal mencetak (kode {code:#010X}){hint}"))
}

/// The failure recorded for `printer` within the last `age`. A log that cannot
/// be read counts as no failure.
pub(crate) fn recorded(printer: &str, age: Duration) -> Option<String> {
    let channel = wide("Microsoft-Windows-PrintService/Admin");
    let query = wide(&format!(
        "*[System[EventID=372 and TimeCreated[timediff(@SystemTime) <= {}]]]",
        age.as_millis()
    ));
    // SAFETY: both strings are NUL-terminated.
    let found = unsafe { EvtQuery(0, channel.as_ptr(), query.as_ptr(), EvtQueryChannelPath) };
    if found == 0 {
        return None;
    }
    let found = Event(found);
    loop {
        let (mut next, mut count) = (0, 0);
        // SAFETY: there is room for the one event asked for.
        if unsafe { EvtNext(found.0, 1, &mut next, 1000, 0, &mut count) } == 0 || count == 0 {
            return None;
        }
        if let Some(reason) = render(&Event(next)).and_then(|xml| reason(&xml, printer)) {
            return Some(reason);
        }
    }
}

fn render(event: &Event) -> Option<String> {
    let mut buffer = vec![0u16; 16 * 1024];
    let size = u32::try_from(buffer.len() * 2).ok()?;
    let (mut used, mut properties) = (0, 0);
    // SAFETY: the buffer holds `size` bytes.
    let ok = unsafe {
        EvtRender(
            0,
            event.0,
            EvtRenderEventXml,
            size,
            buffer.as_mut_ptr().cast(),
            &mut used,
            &mut properties,
        )
    };
    let length = buffer.iter().position(|c| *c == 0)?;
    (ok != 0).then(|| String::from_utf16_lossy(&buffer[..length]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENT: &str = "<UserData><PrintOnProcFailedEd><Param1>Print Document</Param1>\
        <Param3>Kasir &amp; Dapur</Param3><Param4>RAW</Param4>\
        <Param10>2152796175</Param10></PrintOnProcFailedEd></UserData>";

    #[test]
    fn a_failure_names_its_code_and_the_likely_fix() {
        let text = reason(EVENT, "Kasir & Dapur").unwrap();
        assert!(text.contains("0x8051100F"), "{text}");
        assert!(text.contains("Printer biasa (A4)"), "{text}");
        let sheet = reason(&EVENT.replace("RAW", "NT EMF 1.008"), "Kasir & Dapur").unwrap();
        assert!(!sheet.contains("Pengaturan"), "{sheet}");
    }

    #[test]
    fn another_printer_s_failure_is_ignored() {
        assert_eq!(reason(EVENT, "Kasir"), None);
        assert_eq!(reason("<UserData/>", "Kasir"), None);
    }
}
