//! Where files live, one running copy at a time, and crash notes.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::OnceLock;

use crate::app::BeepKind;
use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER};
use windows_sys::Win32::System::SystemInformation::{
    GlobalMemoryStatusEx, MEMORYSTATUSEX, OSVERSIONINFOW,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW, SM_CXSCREEN,
    SM_CYSCREEN,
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

/// Pixels of the main monitor.
pub fn screen_size() -> Option<(u32, u32)> {
    // SAFETY: takes no pointers.
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    match (u32::try_from(w), u32::try_from(h)) {
        (Ok(w), Ok(h)) if w > 0 && h > 0 => Some((w, h)),
        _ => None,
    }
}

/// What this PC is, as far as it matters to a fault.
pub fn facts() -> Vec<String> {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: the struct says how large it is.
    unsafe { RtlGetVersion(&mut version) };
    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the struct says how large it is.
    unsafe { GlobalMemoryStatusEx(&mut memory) };
    let folder = wide(&data_dir().display().to_string());
    let mut free = 0u64;
    // SAFETY: `folder` is NUL-terminated, and unused results may be null.
    unsafe {
        GetDiskFreeSpaceExW(
            folder.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let gb = |bytes: u64| format!("{:.1} GB", bytes as f64 / GB);
    let (width, height) = screen_size().unwrap_or_default();
    // SAFETY: takes no pointers.
    let scale = unsafe { GetDpiForSystem() } * 100 / 96;
    vec![
        format!(
            "Windows: {}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        ),
        format!(
            "Memori: {}, tersisa {}",
            gb(memory.ullTotalPhys),
            gb(memory.ullAvailPhys)
        ),
        format!("Ruang kosong di disk data: {}", gb(free)),
        format!("Layar: {width} x {height}, skala {scale}%"),
    ]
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

/// Tones as `(hertz, milliseconds)`; 0 hertz is silence.
fn tones(kind: BeepKind) -> &'static [(u32, u32)] {
    match kind {
        // One short high, two middling, one long low: told apart unseen.
        BeepKind::Ok => &[(1760, 70)],
        BeepKind::Unknown => &[(740, 110), (0, 60), (740, 110)],
        BeepKind::Refused => &[(260, 450)],
    }
}

/// The tones as a WAV file: 8 bits, one channel.
fn wav(tones: &[(u32, u32)]) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let mut samples: Vec<u8> = Vec::new();
    for (hertz, ms) in tones {
        let count = RATE * ms / 1000;
        for i in 0..count {
            // Quiet at both ends, or it would click.
            let edge = (i.min(count - i) as f32 / 110.0).min(1.0);
            let angle = std::f32::consts::TAU * (*hertz * i) as f32 / RATE as f32;
            samples.push((128.0 + 70.0 * edge * angle.sin()) as u8);
        }
    }
    let size = samples.len() as u32;
    let mut out = Vec::with_capacity(samples.len() + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(size + 36).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend(samples);
    out
}

/// Plays without waiting for the end. A newer sound cuts off an older one.
pub fn beep(kind: BeepKind) {
    static SOUNDS: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
    let sounds = SOUNDS.get_or_init(|| {
        [BeepKind::Ok, BeepKind::Unknown, BeepKind::Refused].map(|kind| wav(tones(kind)))
    });
    let sound = &sounds[match kind {
        BeepKind::Ok => 0,
        BeepKind::Unknown => 1,
        BeepKind::Refused => 2,
    }];
    // SAFETY: with SND_MEMORY the pointer is to a whole WAV file, which stays
    // in place for as long as the program runs.
    unsafe {
        PlaySoundW(
            sound.as_ptr().cast(),
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_sound_is_a_whole_wav_file_and_differs_from_the_others() {
        let sounds =
            [BeepKind::Ok, BeepKind::Unknown, BeepKind::Refused].map(|kind| wav(tones(kind)));
        for sound in &sounds {
            assert_eq!(&sound[8..12], b"WAVE");
            let size = u32::from_le_bytes(sound[40..44].try_into().unwrap());
            assert_eq!(size as usize, sound.len() - 44);
            assert!(sound[44..].iter().any(|b| *b > 180));
        }
        assert!(sounds[0] != sounds[1] && sounds[1] != sounds[2]);
    }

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
