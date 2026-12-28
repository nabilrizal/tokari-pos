//! Receipts drawn on a page, for printers that do not know ESC/POS.

use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Instant;

use tokari_print::{BOLD, Line, Paper, REGULAR};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, CreateDCW, CreateFontW, DEVMODEW, DM_FORMNAME, DM_IN_BUFFER,
    DM_ORIENTATION, DM_OUT_BUFFER, DM_PAPERLENGTH, DM_PAPERSIZE, DM_PAPERWIDTH, DMORIENT_PORTRAIT,
    DMPAPER_A4, DeleteDC, DeleteObject, ExtTextOutW, FF_MODERN, FIXED_PITCH, GetDeviceCaps, HDC,
    HFONT, LOGPIXELSX, LOGPIXELSY, OUT_TT_ONLY_PRECIS, PHYSICALHEIGHT, PHYSICALOFFSETX,
    PHYSICALOFFSETY, RemoveFontMemResourceEx, SelectObject, SetBkMode, SetTextAlign, TA_BASELINE,
    TRANSPARENT,
};
use windows_sys::Win32::Graphics::Printing::DocumentPropertiesW;
use windows_sys::Win32::Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};

use crate::DeviceError;
use crate::spooler::{DOCUMENT, Printer, failed, follow, wide};

/// Corner of the receipt on the sheet, clear of any printer's edge.
const LEFT_MM: f32 = 15.0;
const TOP_MM: f32 = 16.0;
const MM_PER_INCH: f32 = 25.4;
const DEFAULT_CHARSET: u32 = 1;

struct Dc(HDC);

impl Drop for Dc {
    fn drop(&mut self) {
        // SAFETY: the device context came from CreateDCW and is deleted once.
        unsafe { DeleteDC(self.0) };
    }
}

struct Font(HFONT);

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: the font came from CreateFontW and is deleted once.
        unsafe { DeleteObject(self.0) };
    }
}

/// Makes an embedded font usable by this process while it lives.
struct Installed(HANDLE);

impl Installed {
    fn new(data: &[u8]) -> Result<Installed, DeviceError> {
        let length = u32::try_from(data.len()).map_err(|_| failed("AddFontMemResourceEx"))?;
        let count = 0u32;
        // SAFETY: Windows copies `length` bytes and writes the count.
        let handle =
            unsafe { AddFontMemResourceEx(data.as_ptr().cast(), length, null(), &raw const count) };
        if handle.is_null() {
            return Err(failed("AddFontMemResourceEx"));
        }
        Ok(Installed(handle))
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        // SAFETY: the handle came from AddFontMemResourceEx and is removed once.
        unsafe { RemoveFontMemResourceEx(self.0) };
    }
}

/// The printer's own settings with the paper changed to upright A4.
fn a4_settings(printer: &Printer, name: &[u16]) -> Result<Vec<u64>, DeviceError> {
    let error = || failed("DocumentProperties");
    // SAFETY: without buffers the call only returns the size needed.
    let size =
        unsafe { DocumentPropertiesW(null_mut(), printer.0, name.as_ptr(), null_mut(), null(), 0) };
    let size = usize::try_from(size).map_err(|_| error())?;
    if size < size_of::<DEVMODEW>() {
        return Err(error());
    }
    // u64 elements keep the buffer aligned for DEVMODEW.
    let mut buffer = vec![0u64; size.div_ceil(8)];
    let mode = buffer.as_mut_ptr().cast::<DEVMODEW>();
    // SAFETY: the buffer is aligned and as large as the driver asked for, and
    // the driver fills it before its fields are changed.
    unsafe {
        if DocumentPropertiesW(
            null_mut(),
            printer.0,
            name.as_ptr(),
            mode,
            null(),
            DM_OUT_BUFFER,
        ) < 0
        {
            return Err(error());
        }
        (*mode).dmFields &= !(DM_PAPERLENGTH | DM_PAPERWIDTH | DM_FORMNAME);
        (*mode).dmFields |= DM_PAPERSIZE | DM_ORIENTATION;
        (*mode).Anonymous1.Anonymous1.dmPaperSize = DMPAPER_A4 as i16;
        (*mode).Anonymous1.Anonymous1.dmOrientation = DMORIENT_PORTRAIT as i16;
        if DocumentPropertiesW(
            null_mut(),
            printer.0,
            name.as_ptr(),
            mode,
            mode,
            DM_IN_BUFFER | DM_OUT_BUFFER,
        ) < 0
        {
            return Err(error());
        }
    }
    Ok(buffer)
}

/// How many lines fit on a page of this height.
fn lines_per_page(page_mm: f32, paper: Paper) -> usize {
    (((page_mm - 2.0 * TOP_MM) / paper.line_mm()) as usize).max(1)
}

/// Prints the receipt at its real size in the corner of an A4 page, and waits
/// to see whether Windows managed to print it.
pub fn send_page(printer: &str, lines: &[Line], paper: Paper) -> Result<(), DeviceError> {
    print(printer, lines, paper, None)
}

/// Like `send_page`, into a file, for drivers that write one.
pub fn send_page_to(
    printer: &str,
    lines: &[Line],
    paper: Paper,
    file: &Path,
) -> Result<(), DeviceError> {
    print(printer, lines, paper, Some(file))
}

fn print(
    printer_name: &str,
    lines: &[Line],
    paper: Paper,
    file: Option<&Path>,
) -> Result<(), DeviceError> {
    let started = Instant::now();
    // Declared before the device context, so they are dropped after it: a font
    // still in use there cannot be deleted.
    let _installed = [Installed::new(REGULAR)?, Installed::new(BOLD)?];
    let (regular, bold);
    let name = wide(printer_name);
    let printer = Printer::open(printer_name)?;
    let settings = a4_settings(&printer, &name)?;
    // SAFETY: the strings and settings outlive the call.
    let dc = unsafe { CreateDCW(null(), name.as_ptr(), null(), settings.as_ptr().cast()) };
    if dc.is_null() {
        return Err(failed("CreateDC"));
    }
    let dc = Dc(dc);
    // SAFETY: the device context is valid.
    let caps = |index: u32| unsafe { GetDeviceCaps(dc.0, index as i32) } as f32;
    let (dpi_x, dpi_y) = (caps(LOGPIXELSX), caps(LOGPIXELSY));
    let x = |mm: f32| (mm / MM_PER_INCH * dpi_x - caps(PHYSICALOFFSETX)).round() as i32;
    let y = |mm: f32| (mm / MM_PER_INCH * dpi_y - caps(PHYSICALOFFSETY)).round() as i32;
    let page_mm = caps(PHYSICALHEIGHT) / dpi_y * MM_PER_INCH;

    let face = wide("JetBrains Mono NL");
    let font = |weight: i32| {
        let height = -(paper.font_mm() / MM_PER_INCH * dpi_y).round() as i32;
        // SAFETY: the face name is NUL-terminated.
        let font = unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                u32::from(OUT_TT_ONLY_PRECIS),
                0,
                0,
                u32::from(FIXED_PITCH | FF_MODERN),
                face.as_ptr(),
            )
        };
        if font.is_null() {
            return Err(failed("CreateFont"));
        }
        Ok(Font(font))
    };
    regular = font(400)?;
    bold = font(700)?;

    let left = LEFT_MM + paper.margin_mm();
    let column = |i: usize| x(left + paper.column_mm() * i as f32);
    let doc_name = wide(DOCUMENT);
    let file = file.map(|f| wide(&f.display().to_string()));
    let info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: doc_name.as_ptr(),
        lpszOutput: file.as_ref().map_or(null(), |f| f.as_ptr()),
        lpszDatatype: null(),
        fwType: 0,
    };
    // SAFETY: `info` and its strings outlive the call.
    let job = unsafe { StartDocW(dc.0, &info) };
    let job = u32::try_from(job)
        .ok()
        .filter(|j| *j > 0)
        .ok_or_else(|| failed("StartDoc"))?;

    let draw = |page: &[Line]| -> Result<(), DeviceError> {
        // SAFETY: the device context is valid; StartPage resets its attributes.
        unsafe {
            if StartPage(dc.0) <= 0 {
                return Err(failed("StartPage"));
            }
            SetBkMode(dc.0, TRANSPARENT as i32);
            SetTextAlign(dc.0, TA_BASELINE);
        }
        for (row, line) in page.iter().enumerate() {
            let text: Vec<u16> = line.text.encode_utf16().collect();
            if text.is_empty() {
                continue;
            }
            // Explicit widths keep the amounts in one column at any resolution.
            let widths: Vec<i32> = (0..text.len()).map(|i| column(i + 1) - column(i)).collect();
            let baseline = y(TOP_MM + paper.line_mm() * row as f32 + paper.font_mm());
            let font = if line.bold { &bold } else { &regular };
            // SAFETY: `text` and `widths` both hold `text.len()` values.
            let ok = unsafe {
                SelectObject(dc.0, font.0);
                ExtTextOutW(
                    dc.0,
                    column(0),
                    baseline,
                    0,
                    null(),
                    text.as_ptr(),
                    text.len() as u32,
                    widths.as_ptr(),
                )
            };
            if ok == 0 {
                return Err(failed("ExtTextOut"));
            }
        }
        // SAFETY: the page was started above.
        if unsafe { EndPage(dc.0) } <= 0 {
            return Err(failed("EndPage"));
        }
        Ok(())
    };
    for page in lines.chunks(lines_per_page(page_mm, paper)) {
        if let Err(e) = draw(page) {
            // SAFETY: a document is open; this discards it.
            unsafe { AbortDoc(dc.0) };
            return Err(e);
        }
    }
    // SAFETY: the document was started above.
    if unsafe { EndDoc(dc.0) } <= 0 {
        return Err(failed("EndDoc"));
    }
    follow(&printer, printer_name, job, started)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_a4_page_holds_a_usual_receipt() {
        assert_eq!(lines_per_page(297.0, Paper::Mm58), 78);
        assert_eq!(lines_per_page(1.0, Paper::Mm58), 1);
    }
}
