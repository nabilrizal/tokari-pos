//! Where files live, one running copy at a time, and crash notes.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONHAND, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
};

fn data_dir_from(override_dir: Option<OsString>) -> PathBuf {
    match override_dir.filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("TokariPOS"),
    }
}

/// `%LOCALAPPDATA%\\TokariPOS`, or `TOKARI_DATA_DIR` when set.
pub fn data_dir() -> PathBuf {
    data_dir_from(std::env::var_os("TOKARI_DATA_DIR"))
}

pub fn log_dir() -> PathBuf {
    data_dir().join("log")
}

/// Where saved receipts go. Stays inside an overridden data folder.
pub fn documents_dir() -> PathBuf {
    if std::env::var_os("TOKARI_DATA_DIR").is_some_and(|d| !d.is_empty()) {
        return data_dir().join("struk");
    }
    dirs::document_dir()
        .unwrap_or_else(data_dir)
        .join("Tokari")
        .join("struk")
}

/// Holds the name until dropped.
pub struct Guard(HANDLE);

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// `None` when another holder of `name` exists in this Windows session.
pub fn single_instance(name: &str) -> Option<Guard> {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    // SAFETY: reads the error of the call just above.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if handle.is_null() {
        return None;
    }
    let guard = Guard(handle);
    (!existed).then_some(guard)
}

/// Appends panics to `panic.log` in `dir`, then runs the previous hook.
pub fn install_panic_logger(dir: &Path) {
    let path = dir.join("panic.log");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path);
        if let Ok(mut file) = file {
            let _ = writeln!(file, "{} {info}", chrono::Utc::now().to_rfc3339());
        }
        previous(info);
    }));
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A box the user must dismiss, for news that would otherwise be lost as the
/// program closes.
pub fn message_box(text: &str) {
    let (text, title) = (wide(text), wide("Tokari POS"));
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            // Above the closing window, which it has no owner to stay over.
            MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
}

fn drive_letter(path: &Path) -> Option<char> {
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    match prefix.kind() {
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => Some((l as char).to_ascii_uppercase()),
        _ => None,
    }
}

/// The physical disk that a path's drive letter is on.
fn disk_number(path: &Path) -> Option<u32> {
    let device = wide(&format!(r"\\.\{}:", drive_letter(path)?));
    // SAFETY: `device` is NUL-terminated; access 0 only queries the device.
    let handle = unsafe {
        CreateFileW(
            device.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut number = STORAGE_DEVICE_NUMBER::default();
    let mut returned = 0;
    // SAFETY: the output buffer is `number` and its size is passed with it.
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            std::ptr::null(),
            0,
            (&raw mut number).cast(),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    // SAFETY: the handle came from CreateFileW and is closed once.
    unsafe { CloseHandle(handle) };
    (ok != 0).then_some(number.DeviceNumber)
}

/// Whether losing one disk would lose both paths. Two partitions of a disk
/// count; `false` when it cannot be told.
pub fn same_disk(a: &Path, b: &Path) -> bool {
    match (drive_letter(a), drive_letter(b)) {
        (Some(x), Some(y)) if x == y => true,
        (Some(_), Some(_)) => {
            matches!((disk_number(a), disk_number(b)), (Some(x), Some(y)) if x == y)
        }
        _ => false,
    }
}

pub fn error_sound() {
    // SAFETY: plays a system sound; takes no pointers.
    unsafe { MessageBeep(MB_ICONHAND) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_respects_env_override() {
        assert_eq!(
            data_dir_from(Some("D:\\uji".into())),
            PathBuf::from("D:\\uji")
        );
        assert!(data_dir_from(None).ends_with("TokariPOS"));
        assert!(data_dir_from(Some("".into())).ends_with("TokariPOS"));
    }

    #[test]
    fn files_go_where_the_spec_says() {
        assert!(log_dir().ends_with("log"));
        if std::env::var_os("TOKARI_DATA_DIR").is_none() {
            let receipts = documents_dir();
            assert!(
                receipts.ends_with("Tokari\\struk"),
                "{}",
                receipts.display()
            );
        }
    }

    #[test]
    fn folders_on_one_drive_are_on_one_disk() {
        assert!(same_disk(Path::new("C:\\a"), Path::new("c:\\b\\c")));
        assert!(!same_disk(Path::new("Q:\\none"), Path::new("C:\\a")));
        assert!(!same_disk(
            Path::new("\\\\server\\share"),
            Path::new("C:\\a")
        ));
        assert!(disk_number(&std::env::temp_dir()).is_some());
    }

    #[test]
    fn second_single_instance_returns_none() {
        let first = single_instance("tokari-test-instance");
        assert!(first.is_some());
        assert!(single_instance("tokari-test-instance").is_none());
        drop(first);
        assert!(single_instance("tokari-test-instance").is_some());
    }

    #[test]
    fn panic_log_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let previous = std::panic::take_hook();
        install_panic_logger(dir.path());
        let _ = std::panic::catch_unwind(|| panic!("boom-7f3a"));
        std::panic::set_hook(previous);
        let log = std::fs::read_to_string(dir.path().join("panic.log")).unwrap();
        assert!(log.contains("boom-7f3a"), "{log}");
    }
}
