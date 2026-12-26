//! Shared helpers for the M3 tests. Every test uses its own temporary data root; nothing here
//! touches `%LOCALAPPDATA%\AI-Quota`, `~/.codex` or the real `USERPROFILE`.
#![allow(dead_code, clippy::too_many_arguments)]

pub mod e2e;

use aq_store::hooks::Hooks;
use aq_store::journal::{Branch, Choice, Classification};
use aq_store::lock::WriterLock;
use aq_store::recovery::Chooser;
use aq_store::store::NewAccount;
use aq_store::{DataRoot, Error, OpenOutcome, Store};
use rusqlite::{Connection, params};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

/// 2026-12-23 12:00:00 UTC.
pub const NOW: i64 = 1_798_027_200;
pub const EPOCH: i64 = 1_798_000_000;

pub struct Root {
    pub _dir: tempfile::TempDir,
    pub root: DataRoot,
}

pub fn root() -> Root {
    let dir = tempfile::Builder::new().prefix("aq-m3-").tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("AI-Quota")).unwrap();
    Root { _dir: dir, root }
}

/// The writer: lock and a read-write store (clean install on an empty root).
pub fn writer(root: &DataRoot) -> (WriterLock, Store) {
    let w = WriterLock::try_acquire(root, EPOCH).unwrap();
    let s = match Store::open_writer(root, &w, aq_store::BUILD_SCHEMA, NOW).unwrap() {
        OpenOutcome::Opened(s) => s,
        other => panic!("unexpected {other:?}"),
    };
    assert!(s.is_writable());
    (w, s)
}

pub fn codex(id: &str, identity: &str) -> NewAccount {
    NewAccount {
        id: id.into(),
        provider: "codex".into(),
        stable_identity: identity.into(),
        label: id.into(),
        external_path: None,
        groups: vec!["".into()],
    }
}

// --- hooks ------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    Crash,
    DiskFull,
}

/// Fails once at `point`, then lets every later call pass. Records every point it saw.
pub struct FailAt {
    pub point: String,
    pub fault: Fault,
    pub fired: Cell<bool>,
    pub seen: RefCell<Vec<String>>,
    pub skip_check: Option<u8>,
    pub tamper: Option<fn(&Connection)>,
}

impl FailAt {
    pub fn new(point: &str, fault: Fault) -> FailAt {
        FailAt {
            point: point.into(),
            fault,
            fired: Cell::new(false),
            seen: RefCell::new(vec![]),
            skip_check: None,
            tamper: None,
        }
    }
    pub fn none() -> FailAt {
        FailAt::new("<none>", Fault::Crash)
    }
}

impl Hooks for FailAt {
    fn at(&self, point: &str) -> aq_store::Result<()> {
        self.seen.borrow_mut().push(point.to_string());
        if point == self.point && !self.fired.get() {
            self.fired.set(true);
            return Err(match self.fault {
                Fault::Crash => Error::Injected(point.into()),
                Fault::DiskFull => Error::Io(std::io::Error::new(
                    std::io::ErrorKind::StorageFull,
                    "injected: disk full",
                )),
            });
        }
        Ok(())
    }
    fn skip_preload_check(&self) -> Option<u8> {
        self.skip_check
    }
    fn tamper_stage(&self, stage: &Connection) -> aq_store::Result<()> {
        if let Some(f) = self.tamper {
            f(stage);
        }
        Ok(())
    }
}

/// Runs `f` at every point.
pub struct Probe<F: Fn(&str)>(pub F);

impl<F: Fn(&str)> Hooks for Probe<F> {
    fn at(&self, point: &str) -> aq_store::Result<()> {
        (self.0)(point);
        Ok(())
    }
}

/// R6: a fixed branch, with the newest offered backup as K.
pub struct Choose(pub Branch);

impl Chooser for Choose {
    fn choose(&self, _c: Classification, backups: &[String]) -> Choice {
        Choice {
            branch: self.0,
            backup: if self.0 == Branch::Empty {
                None
            } else {
                backups.last().cloned()
            },
            backup_sha256: None,
        }
    }
}

// --- fixture databases ------------------------------------------------------------------

/// A live-schema database at `path` (WAL), filled by `f`. Rows are inserted directly in any
/// state the constraints allow, as a valid database of this schema can hold them.
pub fn fixture_db(path: &Path, f: impl FnOnce(&Fx)) {
    let conn = open_fixture(path);
    f(&Fx { c: &conn });
    conn.execute("UPDATE meta SET recovery_state = 'ok'", [])
        .unwrap();
}

pub fn open_fixture(path: &Path) -> Connection {
    let conn = Connection::open(path).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    aq_store::schema::create(&conn, EPOCH, "recovering").unwrap();
    conn
}

pub struct Fx<'a> {
    pub c: &'a Connection,
}

impl Fx<'_> {
    pub fn account(&self, id: &str, identity: &str, updated_at: i64) {
        self.c
            .execute(
                "INSERT INTO account (id, provider, kind, stable_identity, label, active_generation,
                   hidden, created_at, updated_at)
                 VALUES (?1, 'codex', 'managed', ?2, ?1, 1, 0, ?3, ?3)",
                params![id, identity, updated_at],
            )
            .unwrap();
        self.generation(id, 1, true, updated_at);
    }
    pub fn generation(&self, id: &str, n: i64, promoted: bool, updated_at: i64) {
        self.c
            .execute(
                "INSERT INTO generation (account_id, n, promoted_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![id, n, promoted.then_some(updated_at), updated_at],
            )
            .unwrap();
    }
    pub fn optin(&self, unit: &str, kind: &str) {
        self.c
            .execute(
                "INSERT INTO optin (unit, grp, kind, enabled, updated_at) VALUES (?1, '', ?2, 1, ?3)",
                params![unit, kind, EPOCH],
            )
            .unwrap();
    }
    pub fn gate(
        &self,
        unit: &str,
        state: &str,
        reason: Option<&str>,
        attempt: Option<&str>,
        window_end: Option<i64>,
    ) {
        self.c
            .execute(
                "INSERT INTO wake_gate (unit, grp, state, attempt_id, window_end, suspend_reason,
                   updated_at, dispatch_boot_id, dispatch_tick)
                 VALUES (?1, '', ?2, ?3, ?4, ?5, ?6, iif(?2 = 'blocked', 'boot-1', NULL),
                   iif(?2 = 'blocked', ?4, NULL))",
                params![unit, state, attempt, window_end, reason, EPOCH],
            )
            .unwrap();
    }
    /// An action row in any state; `claimed` rows need `recovery_state = ok`.
    pub fn action(
        &self,
        id: &str,
        kind: &str,
        unit: &str,
        identity: &str,
        state: &str,
        outcome: Option<&str>,
        updated_at: i64,
    ) {
        let rs = if state == "claimed" {
            "ok"
        } else {
            "recovering"
        };
        self.c
            .execute("UPDATE meta SET recovery_state = ?1", [rs])
            .unwrap();
        let reset = kind == "reset";
        let assertion = (state == "acknowledged").then_some("don't know");
        self.c
            .execute(
                "INSERT INTO action (id, kind, unit, grp, identity, generation, idempotency_key,
                   creator_epoch, confirmation_token, state, provider_outcome, operator_assertion,
                   created_at, dispatched_at, updated_at)
                 VALUES (?1, ?2, ?3, '', ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?11)",
                params![
                    id,
                    kind,
                    unit,
                    identity,
                    reset.then(|| format!("key-{id}")),
                    reset.then_some(EPOCH),
                    reset.then(|| format!("tok-{id}")),
                    state,
                    outcome,
                    assertion,
                    updated_at,
                    (!matches!(state, "claimed" | "aborted")).then_some(updated_at),
                ],
            )
            .unwrap();
        self.c
            .execute("UPDATE meta SET recovery_state = 'recovering'", [])
            .unwrap();
    }
    pub fn log(&self, id: &str, ts: i64) {
        self.c
            .execute(
                "INSERT INTO log (id, ts, app_version, component, event) VALUES (?1, ?2, '0.1.0', 'test', 'e')",
                params![id, ts],
            )
            .unwrap();
    }
}

/// Write K as a backup under `backups\` from a fixture.
pub fn make_backup(root: &DataRoot, f: impl FnOnce(&Fx)) -> String {
    let scratch = root
        .path()
        .parent()
        .unwrap()
        .join(format!("k-src-{}.db", uuid::Uuid::new_v4()));
    let conn = open_fixture(&scratch);
    f(&Fx { c: &conn });
    conn.execute("UPDATE meta SET recovery_state = 'ok'", [])
        .unwrap();
    let p = aq_store::backup::backup_connection(
        &conn,
        &root.backups_dir(),
        aq_store::BUILD_SCHEMA.user_version(),
        NOW - 3600,
    )
    .unwrap();
    p.file_name().unwrap().to_string_lossy().into_owned()
}

/// Write L as the live `state.db` from a fixture, then close it (its WAL is checkpointed).
pub fn make_live(root: &DataRoot, f: impl FnOnce(&Fx)) {
    fixture_db(&root.state_db(), f);
}

pub fn sha(p: &Path) -> String {
    aq_store::fsutil::hash_file(p).unwrap().1
}

/// SHA-256 of every file under `dir`, by relative path.
pub fn tree_hashes(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = vec![];
    fn walk(base: &Path, d: &Path, out: &mut Vec<(PathBuf, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.push((p.strip_prefix(base).unwrap().to_path_buf(), sha(&p)));
            }
        }
    }
    if dir.exists() {
        walk(dir, dir, &mut out);
    }
    out
}

/// Query helpers on the live database after recovery.
pub fn live(root: &DataRoot) -> Connection {
    Connection::open(root.state_db()).unwrap()
}

pub fn q1<T: rusqlite::types::FromSql>(c: &Connection, sql: &str) -> T {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

pub fn action_state(c: &Connection, id: &str) -> (String, Option<String>) {
    c.query_row(
        "SELECT state, provider_outcome FROM action WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

pub fn gate_state(c: &Connection, unit: &str) -> (String, Option<String>, Option<i64>) {
    c.query_row(
        "SELECT state, suspend_reason, window_end FROM wake_gate WHERE unit = ?1 AND grp = ''",
        [unit],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .unwrap()
}

/// K as a backup and L as a live trio (`state.db`, `-wal`, `-shm`) with a WAL-only action.
pub fn scenario(r: &Root) {
    make_backup(&r.root, |f| {
        f.account("acc1", "id-1", 100);
        f.account("acc2", "id-2", 100);
        f.gate("acc1", "open", None, None, None);
        f.action("rk", "reset", "acc1", "id-1", "dispatched", None, 100);
    });
    let scratch = r._dir.path().join("l-scratch.db");
    let conn = open_fixture(&scratch);
    {
        let f = Fx { c: &conn };
        f.account("acc1", "id-1", 100);
        f.account("acc2", "id-2", 150);
        f.gate("acc1", "in_flight", None, Some("wl"), None);
        f.action("wl", "wake", "acc1", "id-1", "dispatched", None, 200);
        f.optin("acc1", "wake");
        conn.execute("UPDATE meta SET recovery_state = 'ok'", [])
            .unwrap();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        f.action("rl-wal", "reset", "acc2", "id-2", "dispatched", None, 210);
        f.log("log-1", 300);
        conn.execute("UPDATE meta SET recovery_state = 'ok'", [])
            .unwrap();
    }
    for (src, dst) in [
        (scratch.clone(), r.root.state_db()),
        (scratch.with_extension("db-wal"), r.root.state_wal()),
        (scratch.with_extension("db-shm"), r.root.state_shm()),
    ] {
        std::fs::copy(src, dst).unwrap();
    }
    drop(conn);
}
