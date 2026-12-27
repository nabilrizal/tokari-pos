use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Graphics::Printing::{
    ClosePrinter, DOC_INFO_1W, EndDocPrinter, EndPagePrinter, EnumPrintersW, OpenPrinterW,
    PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_4W,
    StartDocPrinterW, StartPagePrinter, WritePrinter,
};

use crate::DeviceError;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn failed(call: &'static str) -> DeviceError {
    DeviceError::Spooler(call, io::Error::last_os_error())
}

/// Closes the printer however the function returns.
struct Printer(PRINTER_HANDLE);

impl Drop for Printer {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful OpenPrinterW and is closed once.
        unsafe { ClosePrinter(self.0) };
    }
}

/// Sends `bytes` unchanged (datatype RAW) to a printer installed in Windows.
pub fn send_windows(printer: &str, bytes: &[u8]) -> Result<(), DeviceError> {
    let name = wide(printer);
    let mut doc_name = wide("Tokari struk");
    let mut datatype = wide("RAW");
    let length = u32::try_from(bytes.len()).map_err(|_| failed("WritePrinter"))?;

    let mut handle = PRINTER_HANDLE::default();
    // SAFETY: `name` is NUL-terminated and `handle` is a valid out pointer.
    if unsafe { OpenPrinterW(name.as_ptr(), &mut handle, null()) } == 0 {
        return Err(failed("OpenPrinter"));
    }
    let printer = Printer(handle);
    let info = DOC_INFO_1W {
        pDocName: doc_name.as_mut_ptr(),
        pOutputFile: null_mut(),
        pDatatype: datatype.as_mut_ptr(),
    };
    // SAFETY: `info` and the strings it points to outlive these calls, and
    // WritePrinter reads exactly `length` bytes from `bytes`.
    unsafe {
        if StartDocPrinterW(printer.0, 1, &info) == 0 {
            return Err(failed("StartDocPrinter"));
        }
        let mut written = 0;
        let ok = StartPagePrinter(printer.0) != 0
            && WritePrinter(printer.0, bytes.as_ptr().cast(), length, &mut written) != 0
            && written == length;
        let error = (!ok).then(|| failed("WritePrinter"));
        EndPagePrinter(printer.0);
        EndDocPrinter(printer.0);
        error.map_or(Ok(()), Err)
    }
}

/// Names of the printers installed for this user.
pub fn windows_printers() -> Result<Vec<String>, DeviceError> {
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let (mut needed, mut count) = (0u32, 0u32);
    // SAFETY: a null buffer of size 0 only asks for the size needed.
    unsafe { EnumPrintersW(flags, null(), 4, null_mut(), 0, &mut needed, &mut count) };
    if needed == 0 {
        return Ok(Vec::new());
    }
    // u64 elements keep the buffer aligned for the structs written into it.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY: the buffer holds at least `needed` bytes.
    let ok = unsafe {
        EnumPrintersW(
            flags,
            null(),
            4,
            buffer.as_mut_ptr().cast(),
            needed,
            &mut needed,
            &mut count,
        )
    };
    if ok == 0 {
        return Err(failed("EnumPrinters"));
    }
    // SAFETY: on success the buffer starts with `count` PRINTER_INFO_4W values
    // whose names point to NUL-terminated strings inside the same buffer.
    let names = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<PRINTER_INFO_4W>(), count as usize)
            .iter()
            .map(|info| {
                let mut len = 0;
                while *info.pPrinterName.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(info.pPrinterName, len))
            })
            .collect()
    };
    Ok(names)
}
