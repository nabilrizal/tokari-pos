//! Restoring from the error screen, when the data is too damaged to open.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::ComponentHandle;
use tokari_core::StoreProfile;
use tokari_data::{DataError, backup};

use crate::ui::MainWindow;

/// Offers a restore on the window already showing why the data would not open.
/// `pick` asks the user for a backup file.
pub fn offer(
    ui: &MainWindow,
    live: PathBuf,
    aside: PathBuf,
    pick: impl Fn() -> Option<PathBuf> + 'static,
) {
    let chosen: Rc<RefCell<Option<PathBuf>>> = Rc::default();
    let original = ui.get_failure();
    ui.set_can_restore(true);

    let (weak, file, why) = (ui.as_weak(), chosen.clone(), original.clone());
    ui.on_pick_restore_file(move || {
        let (Some(ui), Some(path)) = (weak.upgrade(), pick()) else {
            return;
        };
        match backup::inspect(&path) {
            Ok(info) => {
                ui.set_restore_summary(summary(&info).into());
                *file.borrow_mut() = Some(path);
                ui.set_dialog("restore".into());
            }
            Err(_) => ui.set_failure(
                format!("Berkas itu bukan backup Tokari yang utuh. Pilih berkas lain.\n\n{why}")
                    .into(),
            ),
        }
    });

    let weak = ui.as_weak();
    ui.on_act(move |name, _| {
        let Some(ui) = weak.upgrade() else { return };
        let file = chosen.borrow_mut().take();
        ui.set_dialog("".into());
        if name != "confirm-restore" {
            return;
        }
        let Some(file) = file else { return };
        match restore(&live, &file, &aside) {
            Ok(()) => {
                ui.set_can_restore(false);
                ui.set_failure(
                    "Data dipulihkan. Tutup lalu buka lagi Tokari. Berkas yang rusak \
                     disimpan di folder backup."
                        .into(),
                );
            }
            Err(cause) => ui.set_failure(format!("Pemulihan gagal: {cause}\n\n{original}").into()),
        }
    });
}

fn local_time(stored: &str) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(stored).ok()?;
    Some(
        at.with_timezone(&chrono::Local)
            .format("%d/%m/%Y %H:%M")
            .to_string(),
    )
}

/// The same facts the Settings screen gives, as far as the file alone has them.
fn summary(info: &backup::Info) -> String {
    let store = info
        .store
        .as_deref()
        .and_then(|s| serde_json::from_str::<StoreProfile>(s).ok())
        .map(|s| s.name)
        .unwrap_or_default();
    let made = info
        .made_at
        .as_deref()
        .and_then(local_time)
        .map(|t| format!(", dibuat {t}"))
        .unwrap_or_default();
    let last = info
        .last_sale
        .as_deref()
        .and_then(local_time)
        .map(|t| format!(", terakhir {t}"))
        .unwrap_or_default();
    format!("Backup {store}{made}: {} nota{last}.", info.sales)
}

pub(crate) fn restore(live: &Path, file: &Path, aside: &Path) -> Result<(), String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    backup::replace_damaged(live, file, aside, &stamp).map_err(|e| match e {
        DataError::DiskFull => "penyimpanan penuh".into(),
        DataError::File(cause) => cause,
        _ => "berkas tidak bisa disalin. Pastikan tidak ada program lain yang membukanya.".into(),
    })
}
