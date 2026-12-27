//! The `shim_target` row (SPEC §4.3) and the shim's read snapshot.
//!
//! - Only the writer (the GUI coordinator) writes the row: [`Store::set_shim_target`].
//! - The shim and `aq run codex` read [`Store::shim_snapshot`] inside an admission: `catalog`,
//!   `meta`, `shim_target`, the account, its active generation, its opt-in and its `unit_state`,
//!   all in **one** read-only SQLite transaction, so a writer commit in between cannot mix two
//!   states (T39).

use crate::store::Store;
use crate::{Error, Result};
use aq_core::routing::ShimTarget;
use aq_core::shim::{ShimAccount, ShimSnapshot};
use rusqlite::{OptionalExtension, params};

fn target_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ShimTarget> {
    Ok(ShimTarget {
        account_ref: r.get(0)?,
        stable_identity: r.get(1)?,
        generation: r.get(2)?,
        catalog_revision: r.get::<_, i64>(3)? as u64,
        last_switched_at: r.get(4)?,
        renewed_at: r.get(5)?,
        valid_until: r.get(6)?,
        reason: r.get(7)?,
    })
}

const TARGET_SELECT: &str = "SELECT account_ref, stable_identity, generation, catalog_revision,
        last_switched_at, renewed_at, valid_until, reason FROM shim_target WHERE id = 1";

impl Store {
    /// The current routing target, if any.
    pub fn shim_target(&self) -> Result<Option<ShimTarget>> {
        Ok(self
            .conn()
            .query_row(TARGET_SELECT, [], target_from_row)
            .optional()?)
    }

    /// Writes (or with `None` clears) the routing target. Writer only (§4.3 single writer).
    pub fn set_shim_target(&self, t: Option<&ShimTarget>) -> Result<()> {
        if !self.is_writable() {
            return Err(Error::ReadOnly(
                "shim_target is written by the writer only".into(),
            ));
        }
        match t {
            None => {
                self.conn().execute("DELETE FROM shim_target", [])?;
            }
            Some(t) => {
                self.conn().execute(
                    "INSERT INTO shim_target (id, account_ref, stable_identity, generation,
                       catalog_revision, last_switched_at, renewed_at, valid_until, reason)
                     VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT (id) DO UPDATE SET account_ref = ?1, stable_identity = ?2,
                       generation = ?3, catalog_revision = ?4, last_switched_at = ?5,
                       renewed_at = ?6, valid_until = ?7, reason = ?8",
                    params![
                        t.account_ref,
                        t.stable_identity,
                        t.generation,
                        t.catalog_revision as i64,
                        t.last_switched_at,
                        t.renewed_at,
                        t.valid_until,
                        t.reason
                    ],
                )?;
            }
        }
        Ok(())
    }

    /// §4.3: the shim's read snapshot, in one read-only transaction. `between` runs inside the
    /// transaction after the first statement (a test seam for T39 and T46 (iii)); pass `|| {}`.
    pub fn shim_snapshot(&self, between: impl FnOnce()) -> Result<ShimSnapshot> {
        let tx = self.conn().unchecked_transaction()?;
        let (recovery_ok, automation_suspended, revision): (bool, bool, u64) = tx.query_row(
            "SELECT m.recovery_state = 'ok', c.automation_suspended <> 0, c.revision
             FROM meta m, catalog c WHERE m.id = 1 AND c.id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as u64)),
        )?;
        between();
        let mut snap = ShimSnapshot {
            recovery_ok,
            automation_suspended,
            catalog_revision: revision,
            ..ShimSnapshot::default()
        };
        let Some(target) = tx
            .query_row(TARGET_SELECT, [], target_from_row)
            .optional()?
        else {
            tx.finish()?;
            return Ok(snap);
        };
        let account = tx
            .query_row(
                "SELECT id, provider, kind = 'managed', hidden <> 0, stable_identity,
                        active_generation
                 FROM account
                 WHERE id = ?1 AND substr(stable_identity, 1, 8) <> 'deleted:'",
                [&target.account_ref],
                |r| {
                    Ok(ShimAccount {
                        id: r.get(0)?,
                        provider: r.get(1)?,
                        managed: r.get(2)?,
                        hidden: r.get(3)?,
                        stable_identity: r.get(4)?,
                        active_generation: r.get(5)?,
                    })
                },
            )
            .optional()?;
        if let Some(a) = &account
            && let Some(n) = a.active_generation
        {
            let promoted: bool = tx
                .query_row(
                    "SELECT promoted_at IS NOT NULL FROM generation
                     WHERE account_id = ?1 AND n = ?2",
                    params![a.id, n],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(false);
            snap.generation_dir_exists = promoted
                && self
                    .root()
                    .managed_generation_dir(&a.provider, &a.id, n)
                    .is_ok_and(|d| d.is_dir());
        }
        snap.opted_in = tx
            .query_row(
                "SELECT enabled <> 0 FROM optin WHERE unit = ?1 AND grp = '' AND kind = 'auto_switch'",
                [&target.account_ref],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        // `published` reads through the same connection, so inside this transaction.
        snap.unit = self.published(&target.account_ref, "")?;
        snap.observed_identity = tx
            .query_row(
                "SELECT observed_values FROM unit_state WHERE unit = ?1 AND grp = ''",
                [&target.account_ref],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
            .and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok())
            .and_then(|v| v.pointer("/info/identity")?.as_str().map(str::to_string));
        snap.account = account;
        snap.target = Some(target);
        tx.finish()?;
        Ok(snap)
    }
}
