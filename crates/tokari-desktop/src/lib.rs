//! The Tokari desktop application.

pub mod app;
pub mod platform;
pub mod recovery;
pub mod ui_intent;
pub mod wire;
pub mod worker;

/// The screens compiled from `ui/`.
pub mod ui {
    slint::include_modules!();
}
