//! The Tokari desktop application.

pub mod app;
mod diagnosis;
pub mod fatal;
pub mod guide;
pub mod platform;
pub mod recovery;
pub mod renew;
pub mod ui_intent;
pub mod wire;
pub mod worker;
pub mod zoom;

/// The screens compiled from `ui/`.
pub mod ui {
    slint::include_modules!();
}
