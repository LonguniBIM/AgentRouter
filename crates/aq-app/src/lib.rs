//! What `aq-gui` and `aq-cli` share, without any UI (SPEC §6.1, §6.2).
//!
//! - [`config`] — the data root, the CLIs and the default logins of this user.
//! - [`model`] — the catalog and published unit states as the pure rules of `aq-core` take them.
//! - [`docs`] — the JSON documents of `aq read`, `aq pick`, `aq plan` (§6.5).
//! - [`board`] — the dashboard as data: cards, search, sort, badge, footer (§2).
//! - [`runtime`] — the refresh runtime: drives the `aq-core` coordinator with the real adapters
//!   and publishes every attempt (§3.5, §6.2). Used by the GUI and by `aq read --refresh`.
//! - [`engine`] — the GUI's background thread: start-up modes, commands, snapshots (§6.7).
//! - [`inventory`] — Register existing profile and Add account (§5.2, §5.3).
//! - [`accounts`] — Antigravity Add with the isolation protocol, and Re-login with generations
//!   (§5.3, §5.4, §5.9).
//! - [`wake`] — the wake flow, from the start of the application to the outcome (§5.6).
//! - [`shim`] — the shim on and off, for the window and `aq shim` (§5.7; D40).
//! - [`clock`] — wall, boot and tick, local hour; replaced as one in tests.
//! - [`routing`] — the routing writer: the `shim_target` row the shim reads (§4.3).

pub mod accounts;
pub mod board;
pub mod clock;
pub mod config;
pub mod docs;
pub mod engine;
pub mod inventory;
pub mod model;
pub mod routing;
pub mod runtime;
pub mod shim;
#[cfg(feature = "testkit")]
pub mod testkit;
pub mod wake;

pub use config::Config;
