//! The dashboard (SPEC §2). [`app`] draws and handles input; it talks to the engine of `aq-app`
//! through [`app::Backend`] and to Windows through [`app::Shell`], so tests drive it headless.

pub mod app;
mod card;
mod dialogs;
pub use dialogs::mask_email;
pub mod local;
pub mod shell;
pub mod theme;
mod widgets;
