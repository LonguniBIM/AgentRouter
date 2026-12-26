//! Reads kept for learning (SPEC §4.5, §6.6 `sample`): one row per fresh read with a valid 5h
//! window. The pair rules live in `aq_core::learning`; this module only stores and returns reads.

use crate::Result;
use crate::store::Store;
use aq_core::learning::LearnRead;
use rusqlite::params;

impl Store {
    pub fn add_sample(
        &self,
        unit: &str,
        grp: &str,
        r: &LearnRead,
        weekly_resets_at: Option<i64>,
    ) -> Result<()> {
        self.require_writer()?;
        self.require_not_deleted(unit)?;
        self.conn().execute(
            "INSERT INTO sample (id, unit, grp, generation, observed_at, five_hour_remaining,
                                 weekly_remaining, five_hour_resets_at, weekly_resets_at, idle)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                uuid::Uuid::new_v4().to_string(),
                unit,
                grp,
                r.generation,
                r.at,
                r.five_hour_remaining,
                r.weekly_remaining,
                r.five_hour_resets_at,
                weekly_resets_at,
                r.idle as i64
            ],
        )?;
        Ok(())
    }

    /// The reads of one unit since `since`, oldest first.
    pub fn samples(&self, unit: &str, grp: &str, since: i64) -> Result<Vec<LearnRead>> {
        let mut s = self.conn().prepare_cached(
            "SELECT observed_at, generation, idle, five_hour_remaining, five_hour_resets_at,
                    weekly_remaining
             FROM sample
             WHERE unit = ?1 AND grp = ?2 AND observed_at >= ?3
               AND five_hour_remaining IS NOT NULL
             ORDER BY observed_at, rowid",
        )?;
        let v = s
            .query_map(params![unit, grp, since], |r| {
                Ok(LearnRead {
                    at: r.get(0)?,
                    generation: r.get(1)?,
                    // Only fresh reads are stored.
                    fresh: true,
                    idle: r.get::<_, i64>(2)? != 0,
                    five_hour_remaining: r.get(3)?,
                    five_hour_resets_at: r.get(4)?,
                    weekly_remaining: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }
}
