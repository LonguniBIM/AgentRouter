//! `state.db` schema 1.1 (SPEC §6.6): `PRAGMA user_version = major × 100 + minor = 101`. It has
//! the tables, columns and constraints of 1.0; only the two numbers differ (§6.7 step 6), because
//! the live predicate and the wake guard are action invariants that a 1.0 build does not keep.
//!
//! Every action invariant is a database constraint or trigger, so an older build of the same
//! major cannot break it (§6.7 schema policy):
//! - the reset and wake state sets and the (state, `providerOutcome`, `operatorAssertion`)
//!   table as `CHECK`s;
//! - the partial unique index on open resets per identity;
//! - the allowed transitions of both kinds and of `wake_gate` (G1–G9) as triggers;
//! - the pairing of each wake row state with its gate transition (§5.6 W4) as triggers;
//! - claims are refused while recovery is pending, while reset is withheld, while an identity
//!   has a `quarantined` reset, and (wake) while automation is suspended.
//!
//! A *unit* is identified by (`unit`, `grp`): `unit` is the account id, `grp` the Antigravity
//! model group, or `''` for a Codex account.
//!
//! The recovery staging schema (§6.7 R7a) is generated from this one: same tables and columns,
//! no keys, foreign keys, `CHECK`s or triggers.

use rusqlite::Connection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SchemaVersion {
    pub major: u32,
    pub minor: u32,
}

impl SchemaVersion {
    pub fn user_version(&self) -> i64 {
        (self.major * 100 + self.minor) as i64
    }
    pub fn from_user_version(v: i64) -> SchemaVersion {
        SchemaVersion {
            major: (v / 100) as u32,
            minor: (v % 100) as u32,
        }
    }
}

/// The schema this build writes.
pub const BUILD_SCHEMA: SchemaVersion = SchemaVersion { major: 1, minor: 1 };
/// `meta.min_writer_minor` written by this build (§6.7): 1.1 adds the live predicate and the wake
/// guard.
pub const MIN_WRITER_MINOR: u32 = 1;

/// Tables in dependency order: the R7b load order of §6.7, with `shim_target` (not merged,
/// always empty after recovery) after `unit_state`. `logicalDigest` uses the same order.
pub const TABLES: [&str; 11] = [
    "meta",
    "catalog",
    "account",
    "generation",
    "optin",
    "unit_state",
    "shim_target",
    "wake_gate",
    "action",
    "sample",
    "log",
];

pub const WAKE_STATES: &str = "'claimed','dispatched','done','ineffective','unknown','aborted'";
pub const RESET_STATES: &str =
    "'claimed','dispatched','done','done_no_debit','quarantined','acknowledged','aborted'";
pub const SUSPEND_REASONS: &str = "'unresolved_outcome','ineffective','provider_contradiction',\
'recovery_incomplete','recovery_in_flight','recovery_reconfirm'";

/// The `action` CHECK table of §6.6 as boolean SQL expressions over one row. The DDL uses them
/// as `CHECK`s and pre-load check 4 (§6.7) selects the rows for which one is not true.
pub fn action_checks() -> Vec<String> {
    vec![
        format!(
            "kind <> 'wake' OR (IFNULL(state IN ({WAKE_STATES}), 0) \
             AND provider_outcome IS NULL AND operator_assertion IS NULL)"
        ),
        format!("kind <> 'reset' OR IFNULL(state IN ({RESET_STATES}), 0)"),
        "kind <> 'reset' OR IFNULL(CASE state \
            WHEN 'done' THEN provider_outcome IN ('reset','alreadyRedeemed') \
            WHEN 'done_no_debit' THEN provider_outcome IN ('noCredit','nothingToReset') \
            WHEN 'quarantined' THEN provider_outcome = 'unknown' \
            WHEN 'acknowledged' THEN provider_outcome = 'unknown' \
            ELSE provider_outcome IS NULL END, 0)"
            .to_string(),
        "IFNULL((state = 'acknowledged') = (operator_assertion IS NOT NULL), 0)".to_string(),
        "operator_assertion IS NULL OR \
         operator_assertion IN ('believe used','believe not used','don''t know')"
            .to_string(),
        "kind <> 'reset' OR (idempotency_key IS NOT NULL AND creator_epoch IS NOT NULL \
         AND confirmation_token IS NOT NULL)"
            .to_string(),
    ]
}

/// A primary key or unique index: table, columns, optional partial `WHERE`.
pub struct UniqueKey {
    pub table: &'static str,
    pub name: &'static str,
    pub columns: &'static [&'static str],
    pub partial: Option<&'static str>,
}

/// Every primary key and unique index of the live schema (pre-load check 2). A unit test
/// compares this list with `PRAGMA index_list` / `table_info` of the live schema.
pub const UNIQUE_KEYS: &[UniqueKey] = &[
    UniqueKey {
        table: "meta",
        name: "pk",
        columns: &["id"],
        partial: None,
    },
    UniqueKey {
        table: "catalog",
        name: "pk",
        columns: &["id"],
        partial: None,
    },
    UniqueKey {
        table: "account",
        name: "pk",
        columns: &["id"],
        partial: None,
    },
    UniqueKey {
        table: "account",
        name: "account_identity",
        columns: &["provider", "stable_identity"],
        partial: None,
    },
    UniqueKey {
        table: "generation",
        name: "pk",
        columns: &["account_id", "n"],
        partial: None,
    },
    UniqueKey {
        table: "optin",
        name: "pk",
        columns: &["unit", "grp", "kind"],
        partial: None,
    },
    UniqueKey {
        table: "unit_state",
        name: "pk",
        columns: &["unit", "grp"],
        partial: None,
    },
    UniqueKey {
        table: "shim_target",
        name: "pk",
        columns: &["id"],
        partial: None,
    },
    UniqueKey {
        table: "wake_gate",
        name: "pk",
        columns: &["unit", "grp"],
        partial: None,
    },
    UniqueKey {
        table: "action",
        name: "pk",
        columns: &["id"],
        partial: None,
    },
    UniqueKey {
        table: "action",
        name: "action_reset_open",
        columns: &["identity"],
        partial: Some("kind = 'reset' AND state IN ('claimed','dispatched')"),
    },
    UniqueKey {
        table: "sample",
        name: "pk",
        columns: &["id"],
        partial: None,
    },
    UniqueKey {
        table: "log",
        name: "pk",
        columns: &["id"],
        partial: None,
    },
];

/// Every foreign key of the live schema (pre-load check 3): (table, column) → `account(id)`.
pub const FOREIGN_KEYS: &[(&str, &str)] = &[
    ("generation", "account_id"),
    ("optin", "unit"),
    ("shim_target", "account_ref"),
    ("wake_gate", "unit"),
    ("action", "unit"),
];

/// Primary-key columns per table, the sort order of `logicalDigest`.
pub fn primary_key(table: &str) -> &'static [&'static str] {
    UNIQUE_KEYS
        .iter()
        .find(|k| k.table == table && k.name == "pk")
        .map(|k| k.columns)
        .expect("every table has a primary key")
}

const ID_CHECK: &str = "length(id) BETWEEN 1 AND 40 AND id NOT GLOB '*[^a-z0-9-]*'";

/// The live DDL (1.0 and 1.1).
pub fn live_ddl() -> String {
    let checks = action_checks()
        .into_iter()
        .map(|c| format!("  CHECK ({c})"))
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        r#"
CREATE TABLE meta (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  min_writer_minor INTEGER NOT NULL CHECK (min_writer_minor >= 0),
  recovery_state TEXT NOT NULL CHECK (recovery_state IN ('ok','recovering')),
  reset_withheld INTEGER NOT NULL DEFAULT 0 CHECK (reset_withheld IN (0,1)),
  created_at INTEGER NOT NULL
);
CREATE TABLE catalog (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  revision INTEGER NOT NULL CHECK (revision >= 0),
  automation_suspended INTEGER NOT NULL DEFAULT 0 CHECK (automation_suspended IN (0,1))
);
CREATE TABLE account (
  id TEXT NOT NULL PRIMARY KEY CHECK ({ID_CHECK}),
  provider TEXT NOT NULL CHECK (provider IN ('codex','antigravity')),
  kind TEXT NOT NULL CHECK (kind IN ('managed','external')),
  stable_identity TEXT NOT NULL CHECK (length(stable_identity) > 0),
  label TEXT NOT NULL,
  external_path TEXT,
  active_generation INTEGER,
  hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0,1)),
  nickname TEXT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  CHECK ((kind = 'external') = (external_path IS NOT NULL)),
  CHECK (kind <> 'managed' OR IFNULL(active_generation >= 1, 0)),
  CHECK (kind <> 'external' OR active_generation IS NULL)
);
CREATE UNIQUE INDEX account_identity ON account(provider, stable_identity);
CREATE TABLE generation (
  account_id TEXT NOT NULL REFERENCES account(id),
  n INTEGER NOT NULL CHECK (n >= 1),
  promoted_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (account_id, n)
);
CREATE TABLE optin (
  unit TEXT NOT NULL REFERENCES account(id),
  grp TEXT NOT NULL DEFAULT '',
  kind TEXT NOT NULL CHECK (kind IN ('auto_switch','wake')),
  enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0,1)),
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (unit, grp, kind)
);
CREATE TABLE unit_state (
  unit TEXT NOT NULL,
  grp TEXT NOT NULL DEFAULT '',
  provider TEXT NOT NULL CHECK (provider IN ('codex','antigravity')),
  observed_at INTEGER,
  attempt_at INTEGER NOT NULL,
  attempt_status TEXT NOT NULL CHECK (length(attempt_status) > 0),
  ttl_seconds INTEGER NOT NULL CHECK (ttl_seconds > 0),
  generation INTEGER,
  catalog_revision INTEGER NOT NULL,
  cli_version TEXT,
  binary_path TEXT,
  binary_size INTEGER,
  binary_mtime INTEGER,
  producer_epoch INTEGER NOT NULL,
  observed_values TEXT,
  PRIMARY KEY (unit, grp)
);
CREATE TABLE shim_target (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  account_ref TEXT NOT NULL REFERENCES account(id),
  stable_identity TEXT NOT NULL,
  generation INTEGER NOT NULL,
  catalog_revision INTEGER NOT NULL,
  last_switched_at INTEGER NOT NULL,
  renewed_at INTEGER NOT NULL,
  valid_until INTEGER NOT NULL,
  reason TEXT NOT NULL,
  CHECK (valid_until = renewed_at + 1800)
);
CREATE TABLE wake_gate (
  unit TEXT NOT NULL REFERENCES account(id),
  grp TEXT NOT NULL DEFAULT '',
  state TEXT NOT NULL CHECK (state IN ('open','in_flight','blocked','suspended')),
  attempt_id TEXT,
  window_end INTEGER,
  dispatch_boot_id TEXT,
  dispatch_tick INTEGER,
  suspend_reason TEXT CHECK (suspend_reason IS NULL OR suspend_reason IN ({SUSPEND_REASONS})),
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (unit, grp),
  CHECK ((state = 'suspended') = (suspend_reason IS NOT NULL)),
  CHECK (state <> 'in_flight' OR attempt_id IS NOT NULL),
  CHECK (state <> 'blocked' OR window_end IS NOT NULL)
);
CREATE TABLE action (
  id TEXT NOT NULL PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('wake','reset')),
  unit TEXT NOT NULL REFERENCES account(id),
  grp TEXT NOT NULL DEFAULT '',
  identity TEXT NOT NULL,
  generation INTEGER NOT NULL,
  binary_id TEXT,
  cli_version TEXT,
  idempotency_key TEXT,
  credit_id TEXT,
  observed TEXT,
  creator_epoch INTEGER,
  confirmation_token TEXT,
  state TEXT NOT NULL,
  provider_outcome TEXT,
  operator_assertion TEXT,
  created_at INTEGER NOT NULL,
  dispatched_at INTEGER,
  updated_at INTEGER NOT NULL,
  last_error TEXT,
  correlation_id TEXT,
{checks}
);
CREATE UNIQUE INDEX action_reset_open ON action(identity)
  WHERE kind = 'reset' AND state IN ('claimed','dispatched');
CREATE TABLE sample (
  id TEXT NOT NULL PRIMARY KEY,
  unit TEXT NOT NULL,
  grp TEXT NOT NULL DEFAULT '',
  generation INTEGER NOT NULL,
  observed_at INTEGER NOT NULL,
  five_hour_remaining REAL,
  weekly_remaining REAL,
  five_hour_resets_at INTEGER,
  weekly_resets_at INTEGER,
  idle INTEGER NOT NULL DEFAULT 0 CHECK (idle IN (0,1))
);
CREATE INDEX sample_unit ON sample(unit, grp, observed_at);
CREATE TABLE log (
  id TEXT NOT NULL PRIMARY KEY,
  ts INTEGER NOT NULL,
  correlation_id TEXT,
  app_version TEXT NOT NULL,
  component TEXT NOT NULL,
  event TEXT NOT NULL,
  unit TEXT,
  stage TEXT,
  reason TEXT,
  outcome TEXT,
  freshness TEXT,
  attempt TEXT
);
CREATE INDEX log_ts ON log(ts);

-- §5.6 W4: wake_gate transitions G1–G9; any other change of state is refused. G9 (a
-- recovery_* reason) only while meta.recovery_state = 'recovering' (Q20, Owner decision).
CREATE TRIGGER wake_gate_transition BEFORE UPDATE OF state, suspend_reason ON wake_gate
WHEN NOT (
     (NEW.state = OLD.state AND NEW.suspend_reason IS OLD.suspend_reason)
  OR (OLD.state = 'open' AND NEW.state = 'in_flight')
  OR (OLD.state = 'in_flight' AND NEW.state IN ('open','blocked'))
  OR (OLD.state = 'in_flight' AND NEW.state = 'suspended'
      AND NEW.suspend_reason IN ('unresolved_outcome','ineffective'))
  OR (OLD.state = 'blocked' AND NEW.state = 'open')
  OR (OLD.state = 'blocked' AND NEW.state = 'suspended'
      AND NEW.suspend_reason = 'provider_contradiction')
  OR (OLD.state = 'suspended' AND NEW.state = 'open')
  OR (NEW.state = 'suspended' AND NEW.suspend_reason LIKE 'recovery\_%' ESCAPE '\'
      AND (SELECT recovery_state FROM meta WHERE id = 1) IS 'recovering')
)
BEGIN SELECT RAISE(ABORT, 'wake_gate: transition not allowed'); END;

-- G1 needs an open gate, a recovered database and unsuspended automation.
CREATE TRIGGER wake_gate_g1 BEFORE UPDATE OF state ON wake_gate
WHEN OLD.state = 'open' AND NEW.state = 'in_flight' AND (
     (SELECT recovery_state FROM meta WHERE id = 1) IS NOT 'ok'
  OR (SELECT automation_suspended FROM catalog WHERE id = 1) IS NOT 0)
BEGIN SELECT RAISE(ABORT, 'wake_gate: automation closed'); END;

-- §5.6 / §5.8: a row enters as `claimed`; other states only through transitions. Recovery
-- (§6.7 R7b) loads normalized rows while meta.recovery_state = 'recovering'.
CREATE TRIGGER action_insert_state BEFORE INSERT ON action
WHEN NEW.state <> 'claimed' AND (SELECT recovery_state FROM meta WHERE id = 1) IS NOT 'recovering'
BEGIN SELECT RAISE(ABORT, 'action: rows are inserted as claimed'); END;

CREATE TRIGGER action_insert_claim_gates BEFORE INSERT ON action
WHEN NEW.state = 'claimed' AND (SELECT recovery_state FROM meta WHERE id = 1) IS NOT 'ok'
BEGIN SELECT RAISE(ABORT, 'action: recovery pending'); END;

-- §4.1 claimable: no reset while reset is withheld or the identity has a quarantined row.
CREATE TRIGGER action_insert_reset_claimable BEFORE INSERT ON action
WHEN NEW.kind = 'reset' AND NEW.state = 'claimed' AND (
     (SELECT reset_withheld FROM meta WHERE id = 1) IS NOT 0
  OR EXISTS (SELECT 1 FROM action a WHERE a.kind = 'reset' AND a.identity = NEW.identity
             AND a.state = 'quarantined'))
BEGIN SELECT RAISE(ABORT, 'action: identity not claimable'); END;

-- §5.6 W4 pairing: a wake claim follows G1 on its own gate.
CREATE TRIGGER action_insert_wake_pairing BEFORE INSERT ON action
WHEN NEW.kind = 'wake' AND NEW.state = 'claimed' AND NOT EXISTS (
  SELECT 1 FROM wake_gate g WHERE g.unit = NEW.unit AND g.grp = NEW.grp
  AND g.state = 'in_flight' AND g.attempt_id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'action: wake claim without G1'); END;

-- §6.6 transitions of both kinds; identity columns never change.
CREATE TRIGGER action_transition BEFORE UPDATE ON action
WHEN NEW.id IS NOT OLD.id OR NEW.kind IS NOT OLD.kind OR NEW.unit IS NOT OLD.unit
  OR NEW.grp IS NOT OLD.grp OR NEW.identity IS NOT OLD.identity
  OR NEW.idempotency_key IS NOT OLD.idempotency_key
  OR NEW.creator_epoch IS NOT OLD.creator_epoch
  OR NEW.confirmation_token IS NOT OLD.confirmation_token
  OR (NEW.state <> OLD.state AND NOT (
       (OLD.state = 'claimed' AND NEW.state IN ('aborted','dispatched'))
    OR (OLD.kind = 'wake' AND OLD.state = 'dispatched'
        AND NEW.state IN ('done','ineffective','unknown'))
    OR (OLD.kind = 'reset' AND OLD.state = 'dispatched'
        AND NEW.state IN ('done','done_no_debit','quarantined'))
    OR (OLD.kind = 'reset' AND OLD.state = 'quarantined' AND NEW.state = 'acknowledged')))
BEGIN SELECT RAISE(ABORT, 'action: transition not allowed'); END;

-- §5.6 W4 pairing: each wake state change follows its gate transition in the same transaction.
CREATE TRIGGER action_wake_pairing BEFORE UPDATE OF state ON action
WHEN NEW.kind = 'wake' AND NEW.state <> OLD.state AND NOT EXISTS (
  SELECT 1 FROM wake_gate g WHERE g.unit = NEW.unit AND g.grp = NEW.grp
  AND g.attempt_id = NEW.id AND (
       (NEW.state = 'dispatched' AND g.state = 'in_flight')
    OR (NEW.state = 'aborted' AND g.state = 'open')
    OR (NEW.state = 'done' AND g.state = 'blocked')
    OR (NEW.state = 'unknown' AND g.state = 'suspended'
        AND g.suspend_reason = 'unresolved_outcome')
    OR (NEW.state = 'ineffective' AND g.state = 'suspended'
        AND g.suspend_reason = 'ineffective')))
BEGIN SELECT RAISE(ABORT, 'action: wake state without its gate transition'); END;

-- §6.7: the send boundary is admitted only while the gates are open.
CREATE TRIGGER action_dispatch_gates BEFORE UPDATE OF state ON action
WHEN NEW.state = 'dispatched' AND (
     (SELECT recovery_state FROM meta WHERE id = 1) IS NOT 'ok'
  OR (NEW.kind = 'wake' AND (SELECT automation_suspended FROM catalog WHERE id = 1) IS NOT 0)
  OR (NEW.kind = 'reset' AND (SELECT reset_withheld FROM meta WHERE id = 1) IS NOT 0))
BEGIN SELECT RAISE(ABORT, 'action: gate closed'); END;
"#
    )
}

/// Create the live schema in an empty database and its `meta` and `catalog` rows.
pub fn create(conn: &Connection, now: i64, recovery_state: &str) -> rusqlite::Result<()> {
    conn.execute_batch(&live_ddl())?;
    conn.execute(
        "INSERT INTO meta (id, min_writer_minor, recovery_state, reset_withheld, created_at)
         VALUES (1, ?1, ?2, 0, ?3)",
        rusqlite::params![MIN_WRITER_MINOR, recovery_state, now],
    )?;
    conn.execute(
        "INSERT INTO catalog (id, revision, automation_suspended) VALUES (1, 0, 0)",
        [],
    )?;
    conn.pragma_update(None, "user_version", BUILD_SCHEMA.user_version())?;
    Ok(())
}

/// (column name, declared type) per table, in schema order, read from a live-schema database.
pub fn columns(
    conn: &Connection,
    schema: &str,
    table: &str,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(&format!("PRAGMA {schema}.table_info({table})"))?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
    rows.collect()
}

/// Column names of the live schema, from an in-memory copy of it.
pub fn live_columns() -> Vec<(&'static str, Vec<(String, String)>)> {
    let conn = Connection::open_in_memory().expect("in-memory database");
    conn.execute_batch(&live_ddl()).expect("live DDL");
    TABLES
        .iter()
        .map(|t| (*t, columns(&conn, "main", t).expect("table_info")))
        .collect()
}

/// The R7a scratch schema: the live tables with the same columns and declared types, but no
/// unique index, foreign key, `CHECK`, `NOT NULL`, default or trigger, plus one source-tagged
/// copy `src_<table>` per table with a `src` column (`'K'` or `'L'`).
pub fn stage_ddl() -> String {
    let mut ddl = String::new();
    for (table, cols) in live_columns() {
        let list = cols
            .iter()
            .map(|(c, t)| format!("{c} {t}"))
            .collect::<Vec<_>>()
            .join(", ");
        ddl.push_str(&format!("CREATE TABLE {table} ({list});\n"));
        ddl.push_str(&format!("CREATE TABLE src_{table} ({list}, src TEXT);\n"));
    }
    ddl
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn live() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        create(&c, 0, "ok").unwrap();
        c
    }

    /// Pre-load check 2 must cover exactly the live keys.
    #[test]
    fn unique_keys_match_live_schema() {
        let c = live();
        let mut from_schema = BTreeSet::new();
        for t in TABLES {
            let pk: Vec<String> = {
                let mut s = c.prepare(&format!("PRAGMA table_info({t})")).unwrap();
                let mut v: Vec<(i64, String)> = s
                    .query_map([], |r| Ok((r.get::<_, i64>(5)?, r.get::<_, String>(1)?)))
                    .unwrap()
                    .map(|r| r.unwrap())
                    .filter(|(k, _)| *k > 0)
                    .collect();
                v.sort();
                v.into_iter().map(|(_, n)| n).collect()
            };
            from_schema.insert((t.to_string(), "pk".to_string(), pk));
            let mut s = c.prepare(&format!("PRAGMA index_list({t})")).unwrap();
            let idx: Vec<(String, i64, String)> = s
                .query_map([], |r| Ok((r.get(1)?, r.get(2)?, r.get(3)?)))
                .unwrap()
                .map(|r| r.unwrap())
                .collect();
            for (name, unique, origin) in idx {
                if unique == 1 && origin == "c" {
                    let mut s2 = c.prepare(&format!("PRAGMA index_info({name})")).unwrap();
                    let cols: Vec<String> = s2
                        .query_map([], |r| r.get(2))
                        .unwrap()
                        .map(|r| r.unwrap())
                        .collect();
                    from_schema.insert((t.to_string(), name, cols));
                }
            }
        }
        let listed: BTreeSet<_> = UNIQUE_KEYS
            .iter()
            .map(|k| {
                (
                    k.table.to_string(),
                    k.name.to_string(),
                    k.columns.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(listed, from_schema);
    }

    /// Pre-load check 3 must cover exactly the live foreign keys.
    #[test]
    fn foreign_keys_match_live_schema() {
        let c = live();
        let mut found = BTreeSet::new();
        for t in TABLES {
            let mut s = c.prepare(&format!("PRAGMA foreign_key_list({t})")).unwrap();
            for r in s
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                })
                .unwrap()
            {
                let (to, from, to_col) = r.unwrap();
                assert_eq!((to.as_str(), to_col.as_str()), ("account", "id"));
                found.insert((t.to_string(), from));
            }
        }
        let listed: BTreeSet<_> = FOREIGN_KEYS
            .iter()
            .map(|(t, c)| (t.to_string(), c.to_string()))
            .collect();
        assert_eq!(listed, found);
    }

    #[test]
    fn stage_schema_has_no_constraints() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(&stage_ddl()).unwrap();
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type IN ('index','trigger')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
        // Duplicates, NULL keys and bad states all load.
        c.execute_batch(
            "INSERT INTO action (id, kind, state) VALUES ('a','reset','dispatched');
             INSERT INTO action (id, kind, state) VALUES ('a','bogus','claimed');",
        )
        .unwrap();
    }

    #[test]
    fn user_version_is_major_times_100_plus_minor() {
        assert_eq!(BUILD_SCHEMA.user_version(), 101);
        let c = live();
        let v: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(SchemaVersion::from_user_version(v), BUILD_SCHEMA);
    }
}
