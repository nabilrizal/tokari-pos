use std::io;
use std::ptr::{null, null_mut};
use std::time::Instant;

use windows_sys::Win32::Graphics::Printing::{
    ClosePrinter, DOC_INFO_1W, EndDocPrinter, EndPagePrinter, EnumPrintersW, GetJobW, JOB_INFO_1W,
    OpenPrinterW, PRINTER_ATTRIBUTE_WORK_OFFLINE, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL,
    PRINTER_HANDLE, PRINTER_INFO_2W, PRINTER_INFO_4W, PRINTER_STATUS_OFFLINE, StartDocPrinterW,
    StartPagePrinter, WritePrinter,
};

use crate::DeviceError;
use crate::failure::recorded;
use crate::twin::{Known, twin};
use crate::watch::{PATIENCE, watch};

/// Name of the job in the Windows queue.
pub(crate) const DOCUMENT: &str = "Tokari struk";

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

pub(crate) fn failed(call: &'static str) -> DeviceError {
    DeviceError::Spooler(call, io::Error::last_os_error())
}

/// Closes the printer however the function returns.
pub(crate) struct Printer(pub PRINTER_HANDLE);

impl Printer {
    pub(crate) fn open(name: &str) -> Result<Printer, DeviceError> {
        let name = wide(name);
        let mut handle = PRINTER_HANDLE::default();
        // SAFETY: `name` is NUL-terminated and `handle` is a valid out pointer.
        if unsafe { OpenPrinterW(name.as_ptr(), &mut handle, null()) } == 0 {
            return Err(failed("OpenPrinter"));
        }
        Ok(Printer(handle))
    }

    /// Flags of a job, or `None` once it is no longer in the queue.
    fn job_status(&self, job: u32) -> Option<u32> {
        let mut needed = 0;
        // SAFETY: a null buffer of size 0 only asks for the size needed.
        unsafe { GetJobW(self.0, job, 1, null_mut(), 0, &mut needed) };
        if (needed as usize) < size_of::<JOB_INFO_1W>() {
            return None;
        }
        // The strings can grow between the two calls.
        let size = needed + 1024;
        // u64 elements keep the buffer aligned for the struct written into it.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: the buffer holds at least `size` bytes, and on success starts
        // with a JOB_INFO_1W.
        unsafe {
            let ok = GetJobW(
                self.0,
                job,
                1,
                buffer.as_mut_ptr().cast(),
                size,
                &mut needed,
            );
            (ok != 0).then(|| (*buffer.as_ptr().cast::<JOB_INFO_1W>()).Status)
        }
    }
}

impl Drop for Printer {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful OpenPrinterW and is closed once.
        unsafe { ClosePrinter(self.0) };
    }
}

/// Waits until the job is printed, or for as long as is reasonable.
pub(crate) fn follow(
    printer: &Printer,
    name: &str,
    job: u32,
    started: Instant,
) -> Result<(), DeviceError> {
    watch(
        &PATIENCE,
        || printer.job_status(job),
        || recorded(name, started.elapsed()),
    )
    .map_err(DeviceError::NotPrinted)
}

/// Sends `bytes` unchanged (datatype RAW) to a printer installed in Windows,
/// and waits to see whether Windows managed to print them.
pub fn send_windows(name: &str, bytes: &[u8]) -> Result<(), DeviceError> {
    let started = Instant::now();
    let mut doc_name = wide(DOCUMENT);
    let mut datatype = wide("RAW");
    let length = u32::try_from(bytes.len()).map_err(|_| failed("WritePrinter"))?;

    let printer = Printer::open(name)?;
    let info = DOC_INFO_1W {
        pDocName: doc_name.as_mut_ptr(),
        pOutputFile: null_mut(),
        pDatatype: datatype.as_mut_ptr(),
    };
    // SAFETY: `info` and the strings it points to outlive these calls, and
    // WritePrinter reads exactly `length` bytes from `bytes`.
    let job = unsafe {
        let job = StartDocPrinterW(printer.0, 1, &info);
        if job == 0 {
            return Err(failed("StartDocPrinter"));
        }
        let mut written = 0;
        let ok = StartPagePrinter(printer.0) != 0
            && WritePrinter(printer.0, bytes.as_ptr().cast(), length, &mut written) != 0
            && written == length;
        let error = (!ok).then(|| failed("WritePrinter"));
        EndPagePrinter(printer.0);
        EndDocPrinter(printer.0);
        if let Some(error) = error {
            return Err(error);
        }
        job
    };
    follow(&printer, name, job, started)
}

/// Asks Windows for its printers as an array of the struct that `level` stands
/// for. Returns the buffer, which starts with that many of them.
fn enumerate(flags: u32, level: u32) -> Result<(Vec<u64>, usize), DeviceError> {
    let (mut needed, mut count) = (0u32, 0u32);
    // SAFETY: a null buffer of size 0 only asks for the size needed.
    unsafe { EnumPrintersW(flags, null(), level, null_mut(), 0, &mut needed, &mut count) };
    if needed == 0 {
        return Ok((Vec::new(), 0));
    }
    // u64 elements keep the buffer aligned for the structs written into it.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY: the buffer holds at least `needed` bytes.
    let ok = unsafe {
        EnumPrintersW(
            flags,
            null(),
            level,
            buffer.as_mut_ptr().cast(),
            needed,
            &mut needed,
            &mut count,
        )
    };
    match ok {
        0 => Err(failed("EnumPrinters")),
        _ => Ok((buffer, count as usize)),
    }
}

/// # Safety
/// `text` is null or points to a NUL-terminated string.
unsafe fn text_at(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    let mut len = 0;
    // SAFETY: the caller vouches for every unit up to the NUL.
    unsafe {
        while *text.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
    }
}

/// Names of the printers installed for this user.
pub fn windows_printers() -> Result<Vec<String>, DeviceError> {
    let (buffer, count) = enumerate(PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS, 4)?;
    // SAFETY: the buffer starts with `count` PRINTER_INFO_4W values whose names
    // point to NUL-terminated strings inside the same buffer.
    Ok(unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<PRINTER_INFO_4W>(), count)
            .iter()
            .map(|info| text_at(info.pPrinterName))
            .collect()
    })
}

/// The printers of this PC itself, without asking any other.
fn local_printers() -> Result<Vec<Known>, DeviceError> {
    let (buffer, count) = enumerate(PRINTER_ENUM_LOCAL, 2)?;
    // SAFETY: as above, with PRINTER_INFO_2W.
    Ok(unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<PRINTER_INFO_2W>(), count)
            .iter()
            .map(|info| Known {
                name: text_at(info.pPrinterName),
                driver: text_at(info.pDriverName),
                port: text_at(info.pPortName),
                offline: info.Attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0
                    || info.Status & PRINTER_STATUS_OFFLINE != 0,
            })
            .collect()
    })
}

/// The printer to use instead of `name`, if that is one plugged into another
/// USB port since. Windows then keeps the old one, switched off, and adds a new
/// one named like it.
pub fn stand_in(name: &str) -> Option<String> {
    let known = local_printers().ok()?;
    // One reached through another PC is not listed there.
    if name.starts_with(r"\\") {
        return None;
    }
    twin(name, &known).map(str::to_string)
}
