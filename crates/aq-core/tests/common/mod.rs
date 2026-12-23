//! Shared builders for the M1 acceptance tests. All data is synthetic.
#![allow(dead_code)]

use aq_core::freshness::{AttemptStatus, BinaryId, PublishedUnitState, UnitValues};
use aq_core::model::{Epoch, UnitView, Window};

/// 2026-12-23T00:00:00Z.
pub const T0: Epoch = 1_797_984_000;
pub const H: i64 = 3600;
pub const MIN: i64 = 60;

pub fn codex(id: &str, five: f64, weekly: f64, weekly_reset_in_h: f64, now: Epoch) -> UnitView {
    UnitView::codex(
        id,
        Window::valid(five, Some(now + 2 * H)),
        Window::valid(weekly, Some(now + (weekly_reset_in_h * H as f64) as i64)),
    )
}

pub fn binary() -> BinaryId {
    BinaryId {
        path: r"C:\fake\codex.exe".into(),
        size: 1,
        mtime: 1,
    }
}

pub fn published_ok(
    observed_at: Epoch,
    generation: u32,
    revision: u64,
    ttl: i64,
) -> PublishedUnitState {
    PublishedUnitState {
        observed_at: Some(observed_at),
        attempt_at: Some(observed_at),
        attempt_status: Some(AttemptStatus::Ok),
        ttl_seconds: Some(ttl),
        generation: Some(generation),
        catalog_revision: Some(revision),
        cli_version: Some("0.179.0".into()),
        binary_id: Some(binary()),
        producer_epoch: Some(observed_at - 3600),
        values: Some(UnitValues {
            five_hour: Window::valid(50.0, Some(observed_at + 2 * H)),
            weekly: Window::valid(60.0, Some(observed_at + 72 * H)),
        }),
    }
}

pub fn values(five: f64, weekly: f64, now: Epoch) -> UnitValues {
    UnitValues {
        five_hour: Window::valid(five, Some(now + 2 * H)),
        weekly: Window::valid(weekly, Some(now + 72 * H)),
    }
}
