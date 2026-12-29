//! Draws everything larger, for those who cannot read small letters.

use std::cell::Cell;
use std::time::Duration;

use slint::platform::WindowEvent;
use slint::{ComponentHandle, Timer, Window};
use tokari_core::{Display, ZOOMS};

use crate::ui::{MainWindow, Theme};

/// The smallest window everything fits in, at 100%.
pub const LEAST: (f32, f32) = (960.0, 540.0);
/// What the title bar and the taskbar take, at 100%.
const EDGES: f32 = 80.0;

thread_local! {
    /// The scale of the monitor, and the one that was set last.
    static SCALE: Cell<(f32, f32)> = const { Cell::new((1.0, 0.0)) };
}

/// The largest zoom up to `wanted` that fits a monitor, and whether it needs
/// all of it.
fn fitting(wanted: u16, monitor: f32, (width, height): (f32, f32)) -> (u16, bool) {
    let fits = |zoom: u16, height: f32| {
        let scale = monitor * f32::from(zoom) / 100.0;
        width >= LEAST.0 * scale && height >= LEAST.1 * scale
    };
    let zoom = ZOOMS
        .into_iter()
        .rev()
        .find(|z| *z <= wanted && fits(*z, height))
        .unwrap_or(ZOOMS[0]);
    (
        zoom,
        zoom > ZOOMS[0] && !fits(zoom, height - EDGES * monitor),
    )
}

/// Shows `ui` the way the shop chose. `screen` is the size of the monitor in
/// pixels, if known. Returns whether the window had to take all of it.
pub fn apply(ui: &MainWindow, display: Display, screen: Option<(u32, u32)>) -> bool {
    ui.global::<Theme>().set_strong(display.contrast);
    ui.set_strong(display.contrast);
    let chosen = ZOOMS.iter().position(|z| *z >= display.zoom).unwrap_or(0);
    ui.set_zoom_index(chosen as i32);

    let window = ui.window();
    let now = window.scale_factor();
    let (mut monitor, set) = SCALE.get();
    // Windows sets it anew when the window goes to another monitor.
    if (now - set).abs() > 0.001 {
        monitor = now;
    }
    let size = screen.map_or((f32::MAX, f32::MAX), |(w, h)| (w as f32, h as f32));
    let (zoom, all) = fitting(display.zoom, monitor, size);
    let next = monitor * f32::from(zoom) / 100.0;
    SCALE.set((monitor, next));
    let changed = (next - now).abs() > 0.001;
    if changed {
        rescale(window, next);
    }
    ui.set_zoom_note(match zoom < display.zoom {
        true => format!("Di layar ini paling besar {zoom}%.").into(),
        false => Default::default(),
    });
    if changed && !all {
        // The window settles into the new scale first; Slint would undo this.
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(150), move || {
            if let Some(ui) = weak.upgrade() {
                make_room(ui.window());
            }
        });
    }
    let taken = all && (changed || set == 0.0) && !window.is_fullscreen();
    if taken {
        window.set_fullscreen(true);
    }
    taken
}

/// Takes the whole screen if something would be cut off.
fn make_room(window: &Window) {
    let size = window.size().to_logical(window.scale_factor());
    if size.width + 0.5 < LEAST.0 || size.height + 0.5 < LEAST.1 {
        // Said again even if Slint believes it is so already.
        window.set_maximized(false);
        window.set_maximized(true);
    }
}

fn rescale(window: &Window, scale_factor: f32) {
    let size = window.size();
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
    window.dispatch_event(WindowEvent::Resized {
        size: size.to_logical(scale_factor),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_does_not_fit_is_made_as_large_as_it_can_be() {
        let full_hd = (1920.0, 1080.0);
        assert_eq!(fitting(100, 1.0, full_hd), (100, false));
        assert_eq!(fitting(175, 1.0, full_hd), (175, false));
        assert_eq!(fitting(200, 1.0, full_hd), (200, true));
        assert_eq!(fitting(200, 1.25, full_hd), (150, true));
        // A common cheap laptop.
        let laptop = (1366.0, 768.0);
        assert_eq!(fitting(200, 1.0, laptop), (125, false));
        // Too small for anything: as it is, and never larger than the monitor.
        assert_eq!(fitting(200, 1.0, (800.0, 600.0)), (100, false));
        assert_eq!(fitting(200, 1.0, (f32::MAX, f32::MAX)), (200, false));
    }
}
