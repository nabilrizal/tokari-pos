//! What the error screen offers besides a restore.

use std::path::Path;

use slint::ComponentHandle;

use crate::ui::MainWindow;
use crate::{diagnosis, platform, renew};

/// Wires the buttons of the error screen. They only show there.
pub fn wire(ui: &MainWindow, data: &Path) {
    let weak = ui.as_weak();
    ui.on_save_diagnosis(move || {
        let Some(ui) = weak.upgrade() else { return };
        let shown = format!("Layar galat: {}", ui.get_failure().replace('\n', " "));
        let folder = platform::documents_dir();
        let folder = folder.parent().unwrap_or(&folder);
        let said = match diagnosis::write(folder, &[shown]) {
            Ok(path) => format!("Berkas diagnosa disimpan: {}", path.display()),
            Err(e) => format!("Berkas diagnosa tidak bisa ditulis: {e}"),
        };
        ui.set_diagnosis_note(said.into());
    });
    if let Some(place) = renew::place(data) {
        renew::offer_previous(ui, place);
    }
}
