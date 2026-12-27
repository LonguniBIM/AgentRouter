//! Wake gate and action-row transitions (SPEC §5.6 W4, §5.8, §6.6), each one conditional SQL
//! statement in the writer's transaction that must change exactly one row, or the step stops.
//! The triggers of [`crate::schema`] refuse every other change, so these functions are the
//! only paths and an older build cannot add another.
//!
//! M3 provides the storage side only. Wake (M6b) and reset (M7) stay disabled; nothing here
//! sends a request.

use crate::store::Store;
use crate::{Error, Result};
use rusqlite::{Transaction, params};

fn one(n: usize, what: &str) -> Result<()> {
    if n == 1 {
        Ok(())
    } else {
        Err(Error::NoRowChanged(what.to_string()))
    }
}

/// What a claim records (§5.6 W6 step 2, §5.8 step 3).
#[derive(Debug, Clone)]
pub struct Claim {
    pub id: String,
    pub unit: String,
    pub grp: String,
    pub identity: String,
    pub generation: u32,
    pub binary_id: Option<String>,
    pub cli_version: Option<String>,
    /// JSON snapshot S (reset) or the two observation times (wake).
    pub observed: Option<String>,
    pub correlation_id: Option<String>,
}

/// The final outcome of a dispatched wake (§5.6 W5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeOutcome {
    /// G3, with `windowEnd`.
    Done { window_end: i64 },
    /// G4.
    Unknown,
    /// G5.
    Ineffective,
}

/// Reset terminal outcomes from the provider's response (§5.8 step 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetOutcome {
    Reset,
    AlreadyRedeemed,
    NoCredit,
    NothingToReset,
}

impl ResetOutcome {
    fn sql(self) -> (&'static str, &'static str) {
        match self {
            ResetOutcome::Reset => ("done", "reset"),
            ResetOutcome::AlreadyRedeemed => ("done", "alreadyRedeemed"),
            ResetOutcome::NoCredit => ("done_no_debit", "noCredit"),
            ResetOutcome::NothingToReset => ("done_no_debit", "nothingToReset"),
        }
    }
}

/// Counts of rows changed by the restart rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestartReport {
    pub wake_aborted: usize,
    pub wake_unknown: usize,
    pub reset_aborted: usize,
    pub reset_quarantined: usize,
}

impl Store {
    // --- wake (§5.6) ------------------------------------------------------------------

    /// W6 step 2: G1 and the `claimed` row, in one transaction.
    pub fn claim_wake(&self, c: &Claim, now: i64) -> Result<()> {
        self.require_writer()?;
        self.account(&c.unit)?;
        let tx = self.conn().unchecked_transaction()?;
        // §5.10: one key has one gate. A second one could allow what this one forbids.
        if crate::guard::has_second_gate(&tx, &c.unit, &c.grp)? {
            return Err(Error::NoRowChanged("G1: a second gate of the key".into()));
        }
        one(
            tx.execute(
                "UPDATE wake_gate SET state = 'in_flight', attempt_id = ?3, updated_at = ?4
                 WHERE unit = ?1 AND grp = ?2 AND state = 'open'",
                params![c.unit, c.grp, c.id, now],
            )?,
            "G1",
        )?;
        tx.execute(
            "INSERT INTO action (id, kind, unit, grp, identity, generation, binary_id,
                                 cli_version, observed, state, created_at, updated_at,
                                 correlation_id)
             VALUES (?1, 'wake', ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'claimed', ?9, ?9, ?10)",
            params![
                c.id,
                c.unit,
                c.grp,
                c.identity,
                c.generation,
                c.binary_id,
                c.cli_version,
                c.observed,
                now,
                c.correlation_id
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// `claimed` → `aborted` with G2 (W6 steps 3, 4 and 6).
    pub fn abort_wake(&self, id: &str, reason: &str, now: i64) -> Result<()> {
        self.require_writer()?;
        let tx = self.conn().unchecked_transaction()?;
        abort_wake_tx(&tx, id, reason, now)?;
        tx.commit()?;
        Ok(())
    }

    /// The send boundary (W6 step 4): commit `dispatched` with `dispatchBootId` and
    /// `dispatchTick`. Call only inside an admission ([`crate::admission`]).
    pub(crate) fn commit_wake_dispatched(
        &self,
        id: &str,
        boot_id: &str,
        tick: u64,
        now: i64,
    ) -> Result<()> {
        let tx = self.conn().unchecked_transaction()?;
        one(
            tx.execute(
                "UPDATE wake_gate SET dispatch_boot_id = ?2, dispatch_tick = ?3, updated_at = ?4
                 WHERE attempt_id = ?1 AND state = 'in_flight'",
                params![id, boot_id, tick as i64, now],
            )?,
            "wake gate in_flight",
        )?;
        one(
            tx.execute(
                "UPDATE action SET state = 'dispatched', dispatched_at = ?2, updated_at = ?2
                 WHERE id = ?1 AND kind = 'wake' AND state = 'claimed'",
                params![id, now],
            )?,
            "wake claimed",
        )?;
        tx.commit()?;
        Ok(())
    }

    /// W6 step 5: the classified outcome with G3, G4 or G5.
    pub fn finish_wake(&self, id: &str, outcome: WakeOutcome, now: i64) -> Result<()> {
        self.require_writer()?;
        let tx = self.conn().unchecked_transaction()?;
        let state = match outcome {
            WakeOutcome::Done { window_end } => {
                one(
                    tx.execute(
                        "UPDATE wake_gate SET state = 'blocked', window_end = ?2, updated_at = ?3
                         WHERE attempt_id = ?1 AND state = 'in_flight'",
                        params![id, window_end, now],
                    )?,
                    "G3",
                )?;
                "done"
            }
            WakeOutcome::Unknown => {
                gate_suspend(&tx, id, "unresolved_outcome", now)?;
                "unknown"
            }
            WakeOutcome::Ineffective => {
                gate_suspend(&tx, id, "ineffective", now)?;
                "ineffective"
            }
        };
        one(
            tx.execute(
                "UPDATE action SET state = ?2, updated_at = ?3
                 WHERE id = ?1 AND kind = 'wake' AND state = 'dispatched'",
                params![id, state, now],
            )?,
            "wake dispatched",
        )?;
        tx.commit()?;
        Ok(())
    }

    /// G6: `blocked` → `open` (the two-read idle and W7 conditions are decided by `aq-core`).
    pub fn reopen_wake(&self, unit: &str, grp: &str, now: i64) -> Result<()> {
        self.require_writer()?;
        self.account(unit)?;
        one(
            self.conn().execute(
                "UPDATE wake_gate SET state = 'open', updated_at = ?3
                 WHERE unit = ?1 AND grp = ?2 AND state = 'blocked'",
                params![unit, grp, now],
            )?,
            "G6",
        )
    }

    /// G7: `blocked` → `suspended` (`provider_contradiction`).
    pub fn contradict_wake(&self, unit: &str, grp: &str, now: i64) -> Result<()> {
        self.require_writer()?;
        self.account(unit)?;
        one(
            self.conn().execute(
                "UPDATE wake_gate SET state = 'suspended', suspend_reason = 'provider_contradiction',
                   updated_at = ?3
                 WHERE unit = ?1 AND grp = ?2 AND state = 'blocked'",
                params![unit, grp, now],
            )?,
            "G7",
        )
    }

    /// G8 (W8): only the user turning Wake on again for the unit.
    pub fn reenable_wake(&self, unit: &str, grp: &str, now: i64) -> Result<()> {
        self.require_writer()?;
        self.account(unit)?;
        one(
            self.conn().execute(
                "UPDATE wake_gate SET state = 'open', suspend_reason = NULL, updated_at = ?3
                 WHERE unit = ?1 AND grp = ?2 AND state = 'suspended'",
                params![unit, grp, now],
            )?,
            "G8",
        )
    }

    /// The gate row, with the dispatch time of its attempt.
    pub fn wake_gate(&self, unit: &str, grp: &str) -> Result<GateRow> {
        Ok(self.conn().query_row(
            "SELECT g.state, g.suspend_reason, g.attempt_id, g.window_end, g.dispatch_boot_id,
                    g.dispatch_tick, a.dispatched_at
             FROM wake_gate g LEFT JOIN action a ON a.id = g.attempt_id
             WHERE g.unit = ?1 AND g.grp = ?2",
            params![unit, grp],
            |r| {
                Ok(GateRow {
                    state: r.get(0)?,
                    suspend_reason: r.get(1)?,
                    attempt_id: r.get(2)?,
                    window_end: r.get(3)?,
                    dispatch_boot_id: r.get(4)?,
                    dispatch_tick: r.get::<_, Option<i64>>(5)?.map(|t| t as u64),
                    dispatched_at: r.get(6)?,
                })
            },
        )?)
    }

    // --- reset (§5.8) -----------------------------------------------------------------

    /// Step 3: insert the `claimed` row. The claimable predicate is enforced by the partial
    /// unique index and by the triggers (quarantined identity, `reset_withheld`, recovery).
    pub fn claim_reset(
        &self,
        c: &Claim,
        idempotency_key: &str,
        credit_id: Option<&str>,
        creator_epoch: i64,
        confirmation_token: &str,
        now: i64,
    ) -> Result<()> {
        self.require_writer()?;
        self.account(&c.unit)?;
        self.conn().execute(
            "INSERT INTO action (id, kind, unit, grp, identity, generation, binary_id, cli_version,
                                 idempotency_key, credit_id, observed, creator_epoch,
                                 confirmation_token, state, created_at, updated_at, correlation_id)
             VALUES (?1, 'reset', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'claimed',
                     ?13, ?13, ?14)",
            params![
                c.id,
                c.unit,
                c.grp,
                c.identity,
                c.generation,
                c.binary_id,
                c.cli_version,
                idempotency_key,
                credit_id,
                c.observed,
                creator_epoch,
                confirmation_token,
                now,
                c.correlation_id
            ],
        )?;
        Ok(())
    }

    /// `claimed` → `aborted` (steps 4, 5 and 7).
    pub fn abort_reset(&self, id: &str, reason: &str, now: i64) -> Result<()> {
        self.require_writer()?;
        one(
            self.conn().execute(
                "UPDATE action SET state = 'aborted', last_error = ?2, updated_at = ?3
                 WHERE id = ?1 AND kind = 'reset' AND state = 'claimed'",
                params![id, reason, now],
            )?,
            "reset claimed",
        )
    }

    /// Step 5, the conditional statement. Call only inside an admission.
    pub(crate) fn commit_reset_dispatched(
        &self,
        id: &str,
        epoch: i64,
        token: &str,
        now: i64,
    ) -> Result<()> {
        one(
            self.conn().execute(
                "UPDATE action SET state = 'dispatched', dispatched_at = ?4, updated_at = ?4
                 WHERE id = ?1 AND kind = 'reset' AND state = 'claimed' AND creator_epoch = ?2
                   AND confirmation_token = ?3",
                params![id, epoch, token, now],
            )?,
            "reset dispatchable",
        )
    }

    /// Step 6: terminal outcome from the provider's response.
    pub fn finish_reset(&self, id: &str, outcome: ResetOutcome, now: i64) -> Result<()> {
        self.require_writer()?;
        let (state, po) = outcome.sql();
        one(
            self.conn().execute(
                "UPDATE action SET state = ?2, provider_outcome = ?3, updated_at = ?4
                 WHERE id = ?1 AND kind = 'reset' AND state = 'dispatched'",
                params![id, state, po, now],
            )?,
            "reset dispatched",
        )
    }

    /// Step 8: ambiguity → `quarantined`, `providerOutcome = unknown`.
    pub fn quarantine_reset(&self, id: &str, error: &str, now: i64) -> Result<()> {
        self.require_writer()?;
        one(
            self.conn().execute(
                "UPDATE action SET state = 'quarantined', provider_outcome = 'unknown',
                   last_error = ?2, updated_at = ?3
                 WHERE id = ?1 AND kind = 'reset' AND state = 'dispatched'",
                params![id, error, now],
            )?,
            "reset dispatched",
        )
    }

    /// Step 9: Acknowledge records the operator's belief; `providerOutcome` stays `unknown`.
    pub fn acknowledge_reset(&self, id: &str, assertion: &str, now: i64) -> Result<()> {
        self.require_writer()?;
        one(
            self.conn().execute(
                "UPDATE action SET state = 'acknowledged', operator_assertion = ?2, updated_at = ?3
                 WHERE id = ?1 AND kind = 'reset' AND state = 'quarantined'",
                params![id, assertion, now],
            )?,
            "reset quarantined",
        )
    }

    /// The restart rules of §5.6 W6 step 6 and §5.8 step 7, also the only writes allowed in
    /// activation blocked mode (§6.7 step 4): `claimed` → `aborted` (+ G2 for wake); wake
    /// `dispatched` → `unknown` + G4; reset `dispatched` → `quarantined`.
    pub fn apply_restart_rules(&self, now: i64) -> Result<RestartReport> {
        self.require_writer()?;
        let tx = self.conn().unchecked_transaction()?;
        let mut rep = RestartReport::default();
        let ids = |sql: &str| -> Result<Vec<String>> {
            let mut s = tx.prepare(sql)?;
            let v = s
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<_>>()?;
            Ok(v)
        };
        for id in
            ids("SELECT id FROM action WHERE kind = 'wake' AND state = 'claimed' ORDER BY id")?
        {
            abort_wake_tx(&tx, &id, "restart", now)?;
            rep.wake_aborted += 1;
        }
        for id in
            ids("SELECT id FROM action WHERE kind = 'wake' AND state = 'dispatched' ORDER BY id")?
        {
            gate_suspend(&tx, &id, "unresolved_outcome", now)?;
            one(
                tx.execute(
                    "UPDATE action SET state = 'unknown', last_error = 'restart', updated_at = ?2
                     WHERE id = ?1 AND state = 'dispatched'",
                    params![id, now],
                )?,
                "wake dispatched",
            )?;
            rep.wake_unknown += 1;
        }
        rep.reset_aborted = tx.execute(
            "UPDATE action SET state = 'aborted', last_error = 'restart', updated_at = ?1
             WHERE kind = 'reset' AND state = 'claimed'",
            [now],
        )?;
        rep.reset_quarantined = tx.execute(
            "UPDATE action SET state = 'quarantined', provider_outcome = 'unknown',
               last_error = 'restart', updated_at = ?1
             WHERE kind = 'reset' AND state = 'dispatched'",
            [now],
        )?;
        tx.commit()?;
        Ok(rep)
    }

    pub fn action_state(&self, id: &str) -> Result<(String, Option<String>)> {
        Ok(self.conn().query_row(
            "SELECT state, provider_outcome FROM action WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    /// Quarantined resets waiting for Acknowledge: (action id, unit).
    pub fn quarantined_resets(&self) -> Result<Vec<(String, String)>> {
        let mut s = self.conn().prepare(
            "SELECT id, unit FROM action WHERE kind = 'reset' AND state = 'quarantined' ORDER BY id",
        )?;
        let v = s
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Rows that hold activation step 4: `claimed` or `dispatched`, or a reset `quarantined`.
    pub fn non_terminal_actions(&self) -> Result<Vec<String>> {
        let mut s = self.conn().prepare(
            "SELECT id FROM action WHERE state IN ('claimed','dispatched')
               OR (kind = 'reset' AND state = 'quarantined') ORDER BY id",
        )?;
        let v = s
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateRow {
    pub state: String,
    pub suspend_reason: Option<String>,
    pub attempt_id: Option<String>,
    pub window_end: Option<i64>,
    pub dispatch_boot_id: Option<String>,
    /// `GetTickCount64` at the send boundary, in milliseconds.
    pub dispatch_tick: Option<u64>,
    pub dispatched_at: Option<i64>,
}

fn gate_suspend(tx: &Transaction<'_>, id: &str, reason: &str, now: i64) -> Result<()> {
    one(
        tx.execute(
            "UPDATE wake_gate SET state = 'suspended', suspend_reason = ?2, updated_at = ?3
             WHERE attempt_id = ?1 AND state = 'in_flight'",
            params![id, reason, now],
        )?,
        "wake gate in_flight",
    )
}

fn abort_wake_tx(tx: &Transaction<'_>, id: &str, reason: &str, now: i64) -> Result<()> {
    one(
        tx.execute(
            "UPDATE wake_gate SET state = 'open', updated_at = ?2
             WHERE attempt_id = ?1 AND state = 'in_flight'",
            params![id, now],
        )?,
        "G2",
    )?;
    one(
        tx.execute(
            "UPDATE action SET state = 'aborted', last_error = ?2, updated_at = ?3
             WHERE id = ?1 AND kind = 'wake' AND state = 'claimed'",
            params![id, reason, now],
        )?,
        "wake claimed",
    )
}
