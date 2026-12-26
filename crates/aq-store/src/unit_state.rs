//! Published unit state (SPEC §3.5, §6.2): every read attempt is committed in its own short
//! transaction. A failed attempt updates `attemptAt` and `attemptStatus` only and keeps the
//! previous values. Every process evaluates freshness with `aq_core::freshness` on these rows.

use crate::store::Store;
use crate::{Error, Result};
use aq_core::freshness::{
    AttemptStatus, BinaryId, FreshnessContext, PublishedUnitState, StaleReason, UnitValues,
};
use rusqlite::{OptionalExtension, params};

/// One read attempt, as the producer publishes it.
#[derive(Debug, Clone)]
pub struct Attempt {
    pub unit: String,
    pub grp: String,
    pub provider: String,
    pub attempt_at: i64,
    /// `ok`, `timeout`, `error`, `malformed`, `authFailure`, or a later status name.
    pub status: String,
    pub ttl_seconds: i64,
    pub generation: Option<u32>,
    pub catalog_revision: u64,
    pub cli_version: Option<String>,
    pub binary: Option<BinaryId>,
    /// Present only for `ok`.
    pub values: Option<UnitValues>,
}

/// One published row with what else its last successful read observed.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitRow {
    pub unit: String,
    pub grp: String,
    pub provider: String,
    pub state: PublishedUnitState,
    pub info: Option<serde_json::Value>,
}

impl Store {
    /// Publish one attempt (§3.5). Only the writer publishes.
    pub fn publish(&self, a: &Attempt) -> Result<()> {
        self.publish_with_info(a, None)
    }

    /// As [`Store::publish`], with what else the read observed (display fields, identity,
    /// restrictions, credits). It is stored beside the two windows in `observed_values`, in the
    /// same transaction, under the key `info`; readers that know only the windows ignore it.
    pub fn publish_with_info(&self, a: &Attempt, info: Option<&serde_json::Value>) -> Result<()> {
        self.require_writer()?;
        self.require_not_deleted(&a.unit)?;
        let epoch = self
            .producer_epoch()
            .ok_or_else(|| Error::ReadOnly("no producer epoch".into()))?;
        let tx = self.conn().unchecked_transaction()?;
        if a.status == "ok" {
            let values = a
                .values
                .as_ref()
                .ok_or_else(|| Error::Journal("ok attempt without values".into()))?;
            let mut values = serde_json::to_value(values)?;
            if let Some(info) = info {
                values["info"] = info.clone();
            }
            let b = a.binary.as_ref();
            tx.execute(
                "INSERT INTO unit_state (unit, grp, provider, observed_at, attempt_at,
                   attempt_status, ttl_seconds, generation, catalog_revision, cli_version,
                   binary_path, binary_size, binary_mtime, producer_epoch, observed_values)
                 VALUES (?1, ?2, ?3, ?4, ?4, 'ok', ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT (unit, grp) DO UPDATE SET
                   provider = ?3, observed_at = ?4, attempt_at = ?4, attempt_status = 'ok',
                   ttl_seconds = ?5, generation = ?6, catalog_revision = ?7, cli_version = ?8,
                   binary_path = ?9, binary_size = ?10, binary_mtime = ?11,
                   producer_epoch = ?12, observed_values = ?13",
                params![
                    a.unit,
                    a.grp,
                    a.provider,
                    a.attempt_at,
                    a.ttl_seconds,
                    a.generation,
                    a.catalog_revision as i64,
                    a.cli_version,
                    b.map(|b| b.path.clone()),
                    b.map(|b| b.size as i64),
                    b.map(|b| b.mtime),
                    epoch,
                    values.to_string(),
                ],
            )?;
        } else {
            // A failed attempt keeps observedAt, the values and the fields of the observation.
            let n = tx.execute(
                "UPDATE unit_state SET attempt_at = ?3, attempt_status = ?4
                 WHERE unit = ?1 AND grp = ?2",
                params![a.unit, a.grp, a.attempt_at, a.status],
            )?;
            if n == 0 {
                tx.execute(
                    "INSERT INTO unit_state (unit, grp, provider, observed_at, attempt_at,
                       attempt_status, ttl_seconds, generation, catalog_revision, cli_version,
                       producer_epoch)
                     VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        a.unit,
                        a.grp,
                        a.provider,
                        a.attempt_at,
                        a.status,
                        a.ttl_seconds,
                        a.generation,
                        a.catalog_revision as i64,
                        a.cli_version,
                        epoch
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The published row as `aq_core` reads it. A field that is missing or does not parse is
    /// `None`, so the shared rule calls the unit stale.
    pub fn published(&self, unit: &str, grp: &str) -> Result<Option<PublishedUnitState>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT observed_at, attempt_at, attempt_status, ttl_seconds, generation,
                        catalog_revision, cli_version, binary_path, binary_size, binary_mtime,
                        producer_epoch, observed_values
                 FROM unit_state WHERE unit = ?1 AND grp = ?2",
                params![unit, grp],
                |r| {
                    let status: Option<String> = r.get(2)?;
                    let path: Option<String> = r.get(7)?;
                    let size: Option<i64> = r.get(8)?;
                    let mtime: Option<i64> = r.get(9)?;
                    let values: Option<String> = r.get(11)?;
                    Ok(PublishedUnitState {
                        observed_at: r.get(0)?,
                        attempt_at: r.get(1)?,
                        attempt_status: status.and_then(|s| parse_status(&s)),
                        ttl_seconds: r.get(3)?,
                        generation: r.get(4)?,
                        catalog_revision: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                        cli_version: r.get(6)?,
                        binary_id: match (path, size, mtime) {
                            (Some(path), Some(size), Some(mtime)) if size >= 0 => Some(BinaryId {
                                path,
                                size: size as u64,
                                mtime,
                            }),
                            _ => None,
                        },
                        producer_epoch: r.get(10)?,
                        values: values.and_then(|v| serde_json::from_str(&v).ok()),
                    })
                },
            )
            .optional()?)
    }

    /// Every published row, in the order the units were first published.
    pub fn unit_rows(&self) -> Result<Vec<UnitRow>> {
        let mut stmt = self.conn().prepare(
            "SELECT unit, grp, provider, observed_values FROM unit_state ORDER BY rowid",
        )?;
        let keys: Vec<(String, String, String, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        keys.into_iter()
            .map(|(unit, grp, provider, values)| {
                let state = self.published(&unit, &grp)?.unwrap_or_default();
                let info = values
                    .and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok())
                    .and_then(|v| v.get("info").cloned());
                Ok(UnitRow {
                    unit,
                    grp,
                    provider,
                    state,
                    info,
                })
            })
            .collect()
    }

    /// What a reader knows about the unit's account, the catalog and recovery (§3.5 rules
    /// 4 and 6). An account that is not in the catalog has no generation to match.
    pub fn freshness_context(&self, unit: &str) -> Result<FreshnessContext> {
        let g = self.gates()?;
        let active: Option<u32> = self
            .conn()
            .query_row(
                "SELECT active_generation FROM account
                 WHERE id = ?1 AND substr(stable_identity, 1, 8) <> 'deleted:'",
                [unit],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(FreshnessContext {
            active_generation: active.unwrap_or(0),
            catalog_revision: g.catalog_revision,
            recovery_ok: g.recovery_ok,
        })
    }

    /// §3.5 at the reader's own `now`.
    pub fn freshness(
        &self,
        unit: &str,
        grp: &str,
        now: i64,
    ) -> Result<std::result::Result<(), StaleReason>> {
        let row = self.published(unit, grp)?;
        let ctx = self.freshness_context(unit)?;
        Ok(aq_core::freshness::evaluate(row.as_ref(), &ctx, now))
    }
}

fn parse_status(s: &str) -> Option<AttemptStatus> {
    serde_json::from_value(serde_json::Value::String(s.to_string())).ok()
}
