//! Pure domain rules for AI Quota (SPEC-AI-Quota-5.1 §3–§6). No I/O; callers pass the clock.
//!
//! Module map (PLAN 5.1 M1):
//! - [`validity`]: validity table §3.4, declared windows §3.1/§3.2, Antigravity cards
//! - [`freshness`]: the shared freshness rule §3.5
//! - [`eligibility`]: advisory, routing and reset eligibility §3.4/§4.1
//! - [`ranking`]: recommendation and ranking §4.2
//! - [`routing`]: routing target decision table §4.3
//! - [`shim`]: the shim read-snapshot contract §4.3
//! - [`learning`], [`runway`]: §4.5 and §4.4
//! - [`idle`]: idle 5h detection §3.1/§3.2
//! - [`wake`], [`reset`]: wake gate (§5.6) and reset ledger (§5.8) state machines
//! - [`coordinator`]: refresh-coordinator machine §6.2
//! - [`display`]: colours and grid columns §2
//! - [`contract`]: CLI JSON contract §6.5
//! - [`clock`]: fake clock for tests and simulations

pub mod clock;
pub mod contract;
pub mod coordinator;
pub mod display;
pub mod eligibility;
pub mod freshness;
pub mod idle;
pub mod learning;
pub mod model;
pub mod ranking;
pub mod reset;
pub mod routing;
pub mod runway;
pub mod shim;
pub mod validity;
pub mod wake;

pub use contract::SCHEMA_VERSION;
pub use model::{Epoch, FieldState, ProfileKind, Provider, Settings, UnitView, Window};
pub use ranking::urgency;
