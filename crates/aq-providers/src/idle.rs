//! Two-read idle confirmation through the adapters (SPEC 5.1 §3.1, §3.2, §5.6 W6 step 2).
//!
//! Two reads of the same profile generation, at least `gap` apart (≥ 10 s for Codex). The verdict
//! comes from the pure `aq-core` rules. A change of binary id or identity between the reads gives
//! no decision, like a generation change.

use crate::agy::{AgyRead, AgyReader, AgyTarget};
use crate::codex::{CodexRead, CodexReader, CodexTarget};
use crate::time::now_epoch;
use crate::{Cancel, ReadError};
use aq_core::idle::{IdleVerdict, agy_idle, codex_idle};
use std::time::Duration;

/// Minimum spacing of the two Codex reads (§3.1).
pub const CODEX_MIN_GAP: Duration = Duration::from_secs(aq_core::idle::MIN_GAP_SECS as u64);

pub struct CodexIdleProbe {
    pub verdict: IdleVerdict,
    pub first: CodexRead,
    pub second: CodexRead,
    pub first_at: i64,
    pub second_at: i64,
}

pub async fn codex_two_read(
    reader: &CodexReader,
    target: &CodexTarget,
    generation: u32,
    gap: Duration,
    cancel: &Cancel,
) -> Result<CodexIdleProbe, ReadError> {
    let first = reader
        .read(&target.binary, &target.codex_home, cancel)
        .await?;
    let first_at = now_epoch();
    tokio::select! {
        () = tokio::time::sleep(gap) => {}
        () = cancel.cancelled() => return Err(ReadError::Cancelled),
    }
    let second = reader
        .read(&target.binary, &target.codex_home, cancel)
        .await?;
    let second_at = now_epoch();
    let comparable = first.binary_id == second.binary_id
        && first.observation.account.identity == second.observation.account.identity;
    let verdict = match (
        first.observation.idle_read(first_at, generation),
        second.observation.idle_read(second_at, generation),
    ) {
        _ if !comparable => IdleVerdict::NoDecision,
        (p, Some(c)) => codex_idle(p.as_ref(), &c),
        (_, None) => IdleVerdict::Active,
    };
    Ok(CodexIdleProbe {
        verdict,
        first,
        second,
        first_at,
        second_at,
    })
}

pub struct AgyIdleProbe {
    pub verdict: IdleVerdict,
    pub first: AgyRead,
    pub second: AgyRead,
    pub first_at: i64,
    pub second_at: i64,
}

pub async fn agy_two_read(
    reader: &AgyReader,
    target: &AgyTarget,
    group: &str,
    generation: u32,
    gap: Duration,
    cancel: &Cancel,
) -> Result<AgyIdleProbe, ReadError> {
    let first = reader.read(target, cancel).await?;
    let first_at = now_epoch();
    tokio::select! {
        () = tokio::time::sleep(gap) => {}
        () = cancel.cancelled() => return Err(ReadError::Cancelled),
    }
    let second = reader.read(target, cancel).await?;
    let second_at = now_epoch();
    let comparable =
        first.binary_id == second.binary_id && first.observation.key() == second.observation.key();
    let read = |r: &AgyRead, at| {
        r.observation
            .group(group)
            .and_then(|g| g.idle_read(at, generation))
    };
    let verdict = match (read(&first, first_at), read(&second, second_at)) {
        _ if !comparable => IdleVerdict::NoDecision,
        (p, Some(c)) => agy_idle(p.as_ref(), &c),
        (_, None) => IdleVerdict::Active,
    };
    Ok(AgyIdleProbe {
        verdict,
        first,
        second,
        first_at,
        second_at,
    })
}
