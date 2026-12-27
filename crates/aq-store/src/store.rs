//! Opening `state.db` (SPEC §5.1, §6.6, §6.7 schema policy) and the catalog.
//!
//! - No `state.db` and no trace of earlier use: clean install, an empty database is created.
//! - Any other missing, unreadable or corrupt `state.db`, or a failed integrity check: state
//!   loss. Nothing is recreated; the caller runs §6.7 Recovery.
//! - A different major, or `min_writer_minor` above this build's minor: read-only.

use crate::guard::{self, Deleted, LIVE};
use crate::journal::Journal;
use crate::lock::WriterLock;
use crate::marks::{self, Owner};
use crate::paths::DataRoot;
use crate::schema::{self, SchemaVersion};
use crate::{Error, Result};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOnlyReason {
    /// Schema major differs from this build's (§6.7).
    OtherMajor { found: SchemaVersion },
    /// `meta.min_writer_minor` is above this build's minor (§6.7).
    WriterMinor { min_writer_minor: u32 },
    /// The state is still at an older schema of this major: the update was not activated (§6.7
    /// *A 1.0 state is never used by v0.2.1*). Only activation steps 1–8 may write to it.
    NotActivated { found: SchemaVersion },
    /// Opened by a reader (CLI, shim) or without the writer lock.
    NotWriter,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    ReadWrite,
    ReadOnly(ReadOnlyReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryTrigger {
    /// `state.db` missing although the data root shows earlier use.
    Missing,
    /// `state.db` cannot be opened or is not a database.
    Unreadable(String),
    /// `PRAGMA integrity_check` did not return `ok`.
    IntegrityFailed(String),
}

#[derive(Debug)]
pub enum OpenOutcome {
    Opened(Store),
    /// §6.7 Recovery is required; nothing was created or changed.
    RecoveryRequired(RecoveryTrigger),
    /// `activation.json` is present and not `done` (§6.7 restart safety): the caller either
    /// owns and resumes it, or stays read-only.
    JournalPending(Box<Journal>),
}

pub struct Store {
    conn: Connection,
    access: Access,
    found: SchemaVersion,
    root: DataRoot,
    producer_epoch: Option<i64>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("access", &self.access)
            .field("found", &self.found)
            .finish()
    }
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(Duration::from_secs(2))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(())
}

pub fn integrity_check(conn: &Connection) -> rusqlite::Result<String> {
    let mut stmt = conn.prepare("PRAGMA integrity_check")?;
    let rows: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows.join("; "))
}

impl Store {
    /// Open as the writer. `build` is this build's schema (tests pass older or newer builds).
    pub fn open_writer(
        root: &DataRoot,
        writer: &WriterLock,
        build: SchemaVersion,
        now: i64,
    ) -> Result<OpenOutcome> {
        if let Some(j) = Journal::read(root)?
            && !j.is_done()
        {
            return Ok(OpenOutcome::JournalPending(Box::new(j)));
        }
        Self::open_checked(root, writer, build, now, false)
    }

    /// Open as the writer without the journal check. Used by the owner of a journal
    /// (activation steps 3–6, recovery R9–R10) and by blocked mode.
    pub fn open_writer_ignoring_journal(
        root: &DataRoot,
        writer: &WriterLock,
        build: SchemaVersion,
        now: i64,
    ) -> Result<OpenOutcome> {
        Self::open_checked(root, writer, build, now, true)
    }

    /// `migrating`: the caller owns the journal, so it may write to a state below `build`.
    fn open_checked(
        root: &DataRoot,
        writer: &WriterLock,
        build: SchemaVersion,
        now: i64,
        migrating: bool,
    ) -> Result<OpenOutcome> {
        // D42: the app, not the shim, creates the admission lock file.
        crate::lock::AdmissionLock::ensure_file(root)?;
        let path = root.state_db();
        if !path.exists() {
            if root.shows_earlier_use() {
                return Ok(OpenOutcome::RecoveryRequired(RecoveryTrigger::Missing));
            }
            let conn = Connection::open(&path)?;
            configure(&conn)?;
            conn.pragma_update(None, "journal_mode", "WAL")?;
            let tx = conn.unchecked_transaction()?;
            schema::create(&tx, now, "ok")?;
            tx.commit()?;
            return Ok(OpenOutcome::Opened(Store {
                conn,
                access: Access::ReadWrite,
                found: schema::BUILD_SCHEMA,
                root: root.clone(),
                producer_epoch: Some(writer.producer_epoch),
            }));
        }
        let conn = match Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            Ok(c) => c,
            Err(e) => {
                return Ok(OpenOutcome::RecoveryRequired(RecoveryTrigger::Unreadable(
                    e.to_string(),
                )));
            }
        };
        let found = match conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)) {
            Ok(v) => SchemaVersion::from_user_version(v),
            Err(e) => {
                return Ok(OpenOutcome::RecoveryRequired(RecoveryTrigger::Unreadable(
                    e.to_string(),
                )));
            }
        };
        if found.major != build.major {
            drop(conn);
            return Self::reopen_read_only(root, found, ReadOnlyReason::OtherMajor { found });
        }
        match integrity_check(&conn) {
            Ok(s) if s == "ok" => {}
            Ok(s) => {
                return Ok(OpenOutcome::RecoveryRequired(
                    RecoveryTrigger::IntegrityFailed(s),
                ));
            }
            Err(e) => {
                return Ok(OpenOutcome::RecoveryRequired(
                    RecoveryTrigger::IntegrityFailed(e.to_string()),
                ));
            }
        }
        configure(&conn)?;
        let min_writer_minor: u32 =
            conn.query_row("SELECT min_writer_minor FROM meta WHERE id = 1", [], |r| {
                r.get(0)
            })?;
        if build.minor < min_writer_minor {
            drop(conn);
            return Self::reopen_read_only(
                root,
                found,
                ReadOnlyReason::WriterMinor { min_writer_minor },
            );
        }
        if found < build && !migrating {
            drop(conn);
            return Self::reopen_read_only(root, found, ReadOnlyReason::NotActivated { found });
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Ok(OpenOutcome::Opened(Store {
            conn,
            access: Access::ReadWrite,
            found,
            root: root.clone(),
            producer_epoch: Some(writer.producer_epoch),
        }))
    }

    fn reopen_read_only(
        root: &DataRoot,
        found: SchemaVersion,
        reason: ReadOnlyReason,
    ) -> Result<OpenOutcome> {
        let conn = Connection::open_with_flags(
            root.state_db(),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(Duration::from_secs(2))?;
        Ok(OpenOutcome::Opened(Store {
            conn,
            access: Access::ReadOnly(reason),
            found,
            root: root.clone(),
            producer_epoch: None,
        }))
    }

    /// Open read-only, as the CLI and the shim do. Never creates anything.
    pub fn open_reader(root: &DataRoot, build: SchemaVersion) -> Result<Store> {
        Self::open_reader_within(root, build, Duration::from_secs(2))
    }

    /// As [`Store::open_reader`], waiting at most `busy` for a locked database (the shim uses
    /// 200 ms, §5.7). A missing `state.db` is an error: nothing is ever created.
    pub fn open_reader_within(
        root: &DataRoot,
        build: SchemaVersion,
        busy: Duration,
    ) -> Result<Store> {
        if !root.state_db().is_file() {
            return Err(Error::Invalid("state.db is missing".into()));
        }
        // D26: while a recovery journal is not done, the live files belong to the recovery,
        // whose R2 manifest records them. A reader then opens `state.db` immutable: SQLite reads
        // the main file only and never creates or changes `-wal` or `-shm` (R4 would block on
        // them). The values are stale either way (T30a).
        let recovering = matches!(
            crate::journal::Journal::read(root),
            Ok(Some(j)) if j.is_recovery() && !j.is_done()
        );
        let conn = if recovering {
            Connection::open_with_flags(
                immutable_uri(&root.state_db()),
                OpenFlags::SQLITE_OPEN_READ_ONLY
                    | OpenFlags::SQLITE_OPEN_NO_MUTEX
                    | OpenFlags::SQLITE_OPEN_URI,
            )?
        } else {
            Connection::open_with_flags(
                root.state_db(),
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?
        };
        conn.busy_timeout(busy)?;
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let found = SchemaVersion::from_user_version(v);
        let reason = if found.major != build.major {
            ReadOnlyReason::OtherMajor { found }
        } else {
            ReadOnlyReason::NotWriter
        };
        Ok(Store {
            conn,
            access: Access::ReadOnly(reason),
            found,
            root: root.clone(),
            producer_epoch: None,
        })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
    pub fn access(&self) -> &Access {
        &self.access
    }
    pub fn found_schema(&self) -> SchemaVersion {
        self.found
    }
    pub fn root(&self) -> &DataRoot {
        &self.root
    }
    pub fn producer_epoch(&self) -> Option<i64> {
        self.producer_epoch
    }
    pub fn is_writable(&self) -> bool {
        self.access == Access::ReadWrite
    }

    pub(crate) fn require_writer(&self) -> Result<()> {
        match &self.access {
            Access::ReadWrite => Ok(()),
            Access::ReadOnly(r) => Err(Error::ReadOnly(format!("{r:?}"))),
        }
    }

    pub fn integrity_check(&self) -> Result<String> {
        Ok(integrity_check(&self.conn)?)
    }

    pub fn into_conn(self) -> Connection {
        self.conn
    }

    // --- meta and catalog -------------------------------------------------------------

    pub fn gates(&self) -> Result<Gates> {
        Ok(self.conn.query_row(
            "SELECT m.recovery_state, m.reset_withheld, c.automation_suspended, c.revision,
                    m.min_writer_minor
             FROM meta m, catalog c WHERE m.id = 1 AND c.id = 1",
            [],
            |r| {
                Ok(Gates {
                    recovery_ok: r.get::<_, String>(0)? == "ok",
                    reset_withheld: r.get::<_, i64>(1)? != 0,
                    automation_suspended: r.get::<_, i64>(2)? != 0,
                    catalog_revision: r.get::<_, i64>(3)? as u64,
                    min_writer_minor: r.get::<_, i64>(4)? as u32,
                })
            },
        )?)
    }

    /// §5.8 step 13: the user acknowledges that earlier reset and wake outcomes are unknown.
    /// Clears only `reset_withheld`; paused wake units still need their own re-enable (W8).
    pub fn acknowledge_state_loss(&self) -> Result<()> {
        self.require_writer()?;
        self.conn
            .execute("UPDATE meta SET reset_withheld = 0 WHERE id = 1", [])?;
        Ok(())
    }

    /// Activation step 3 and recovery R9 (§6.7, OD-3): in one transaction, suspend automation,
    /// clear the shim target, and turn every auto-switch and wake opt-in off. Idempotent.
    pub fn suspend_automation(&self, now: i64) -> Result<()> {
        self.require_writer()?;
        suspend_automation(&self.conn, now)
    }

    // --- catalog ---------------------------------------------------------------------

    /// Add a catalog account. A managed account gets generation `g1`, promoted. Every unit
    /// gets its `wake_gate` row: the one its key already has, else a new one (§5.10 *Creating a
    /// wake gate*). Increments `catalog.revision`.
    pub fn add_account(&self, a: &NewAccount, now: i64) -> Result<()> {
        self.require_writer()?;
        crate::paths::validate_id(&a.id)?;
        if guard::is_deleted(&a.stable_identity) {
            return Err(Error::Invalid(
                "an identity cannot start with `deleted:`".into(),
            ));
        }
        if let Some(p) = &a.external_path {
            self.root.validate_external_dir(std::path::Path::new(p))?;
        }
        let tx = self.conn.unchecked_transaction()?;
        let managed = a.external_path.is_none();
        tx.execute(
            "INSERT INTO account (id, provider, kind, stable_identity, label, external_path,
                                  active_generation, hidden, nickname, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, NULL, ?8, ?8)",
            params![
                a.id,
                a.provider,
                if managed { "managed" } else { "external" },
                a.stable_identity,
                a.label,
                a.external_path,
                if managed { Some(1) } else { None },
                now
            ],
        )?;
        if managed {
            tx.execute(
                "INSERT INTO generation (account_id, n, promoted_at, created_at, updated_at)
                 VALUES (?1, 1, ?2, ?2, ?2)",
                params![a.id, now],
            )?;
        }
        for g in &a.groups {
            guard::create_gate(&tx, &a.id, g, now)?;
        }
        tx.execute(
            "UPDATE catalog SET revision = revision + 1 WHERE id = 1",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Step 4 of a deletion (§5.10): the row becomes a deleted one, with the stage number `n` if a
    /// login folder was staged, and everything about the account goes except its action rows and
    /// its wake gates, which guard later requests. One transaction, in which `shown` is compared
    /// with the live row and the actions of the account are checked once more.
    pub fn mark_deleted(&self, shown: &AccountRow, n: Option<&str>, now: i64) -> Result<()> {
        self.mark_deleted_with(shown, n, now, &crate::hooks::NoHooks)
    }

    pub(crate) fn mark_deleted_with(
        &self,
        shown: &AccountRow,
        n: Option<&str>,
        now: i64,
        hooks: &dyn crate::hooks::Hooks,
    ) -> Result<()> {
        self.require_writer()?;
        hooks.at("delete:begin")?;
        let tx = self.conn.unchecked_transaction()?;
        let a = self.account(&shown.id)?;
        if !a.same_login(shown) {
            return Err(Error::Invalid(format!("{} has changed", shown.id)));
        }
        if self.has_open_action(&a.id)? {
            return Err(Error::GateClosed(format!("{}: a request is open", a.id)));
        }
        let gone = Deleted {
            id: a.id.clone(),
            h: guard::row_hash(&a.provider, &a.stable_identity),
            n: n.map(str::to_string),
        };
        tx.execute(
            "UPDATE account SET stable_identity = ?2, hidden = 1, nickname = NULL,
               external_path = iif(kind = 'external', '', NULL), updated_at = ?3 WHERE id = ?1",
            params![a.id, gone.text(), now],
        )?;
        hooks.at("delete:tx")?;
        for (table, column) in [
            ("generation", "account_id"),
            ("optin", "unit"),
            ("unit_state", "unit"),
            ("sample", "unit"),
            ("shim_target", "account_ref"),
        ] {
            tx.execute(&format!("DELETE FROM {table} WHERE {column} = ?1"), [&a.id])?;
        }
        tx.execute(
            "UPDATE catalog SET revision = revision + 1 WHERE id = 1",
            [],
        )?;
        tx.commit()?;
        hooks.at("delete:committed")
    }

    /// Whether an action of this account is `claimed`, `dispatched` or `quarantined` (D72).
    pub fn has_open_action(&self, id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM action WHERE unit = ?1
               AND state IN ('claimed','dispatched','quarantined'))",
            [id],
            |r| r.get(0),
        )?)
    }

    /// Point a registered (external) account at another folder: Register of a login whose
    /// card's folder no longer holds it (Q41). The identity is unchanged. Structural, like a
    /// re-login: `catalog.revision` is incremented, so every published unit goes stale and reads
    /// in flight are discarded. A managed account or an unknown id changes nothing.
    pub fn set_external_path(&self, id: &str, path: &str, now: i64) -> Result<()> {
        self.require_writer()?;
        crate::paths::validate_id(id)?;
        self.root
            .validate_external_dir(std::path::Path::new(path))?;
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute(
            &format!(
                "UPDATE account SET external_path = ?2, updated_at = ?3
                 WHERE id = ?1 AND kind = 'external' AND {LIVE}"
            ),
            params![id, path, now],
        )?;
        if n != 1 {
            return Err(Error::UnknownId(id.to_string()));
        }
        tx.execute(
            "UPDATE catalog SET revision = revision + 1 WHERE id = 1",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// A live account. A deleted id is unknown here and in every change by id (§5.10).
    pub fn account(&self, id: &str) -> Result<AccountRow> {
        crate::paths::validate_id(id)?;
        self.conn
            .query_row(
                &format!("SELECT {ACCOUNT_COLUMNS} FROM account WHERE id = ?1 AND {LIVE}"),
                [id],
                AccountRow::from_row,
            )
            .optional()?
            .ok_or_else(|| Error::UnknownId(id.to_string()))
    }

    /// The row of `id`, live or deleted, for a deletion and its reconciliation.
    pub(crate) fn any_account(&self, id: &str) -> Result<Option<AccountRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {ACCOUNT_COLUMNS} FROM account WHERE id = ?1"),
                [id],
                AccountRow::from_row,
            )
            .optional()?)
    }

    /// The live accounts.
    pub fn accounts(&self) -> Result<Vec<AccountRow>> {
        self.account_rows(LIVE)
    }

    /// The deleted rows, for the start-up reconciliation (§5.10).
    pub fn deleted_accounts(&self) -> Result<Vec<AccountRow>> {
        self.account_rows(&format!("NOT ({LIVE})"))
    }

    fn account_rows(&self, which: &str) -> Result<Vec<AccountRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ACCOUNT_COLUMNS} FROM account WHERE {which} ORDER BY id"
        ))?;
        let rows = stmt.query_map([], AccountRow::from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A late result for a deleted account is not stored. A unit without any row (the default
    /// logins) is fine.
    pub(crate) fn require_not_deleted(&self, id: &str) -> Result<()> {
        let deleted: bool = self.conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM account WHERE id = ?1 AND NOT ({LIVE}))"),
            [id],
            |r| r.get(0),
        )?;
        if deleted {
            return Err(Error::UnknownId(id.to_string()));
        }
        Ok(())
    }

    /// Rename (§2 card menu). The text is stored exactly as given: no normalization (V2).
    /// `None` restores the default name. An unknown id changes nothing. A display change:
    /// `catalog.revision` is not incremented (Q7, Owner decision).
    pub fn set_nickname(&self, id: &str, nickname: Option<&str>, now: i64) -> Result<()> {
        self.require_writer()?;
        crate::paths::validate_id(id)?;
        let n = self.conn.execute(
            &format!("UPDATE account SET nickname = ?2, updated_at = ?3 WHERE id = ?1 AND {LIVE}"),
            params![id, nickname, now],
        )?;
        if n != 1 {
            return Err(Error::UnknownId(id.to_string()));
        }
        Ok(())
    }

    /// Hide or restore (§5.5). A display change: `catalog.revision` is not incremented, so
    /// no published unit goes stale (Q7, Owner decision). Only structural changes (add or
    /// remove an account, re-login, recovery) increment it.
    pub fn set_hidden(&self, id: &str, hidden: bool, now: i64) -> Result<()> {
        self.require_writer()?;
        crate::paths::validate_id(id)?;
        let n = self.conn.execute(
            &format!("UPDATE account SET hidden = ?2, updated_at = ?3 WHERE id = ?1 AND {LIVE}"),
            params![id, hidden as i64, now],
        )?;
        if n != 1 {
            return Err(Error::UnknownId(id.to_string()));
        }
        Ok(())
    }

    /// Set an opt-in (auto-switch or wake) for a unit.
    pub fn set_optin(
        &self,
        unit: &str,
        grp: &str,
        kind: &str,
        enabled: bool,
        now: i64,
    ) -> Result<()> {
        self.require_writer()?;
        self.account(unit)?;
        self.conn.execute(
            "INSERT INTO optin (unit, grp, kind, enabled, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (unit, grp, kind) DO UPDATE SET enabled = ?4, updated_at = ?5",
            params![unit, grp, kind, enabled as i64, now],
        )?;
        Ok(())
    }

    /// The auto-switch opt-in of a Codex account (§4.1). Turning it on also ends the automation
    /// suspension an activation or recovery left (§6.7 step 8: "Automation stays suspended until
    /// the user turns an opt-in back on"), in the same transaction.
    pub fn set_auto_switch(&self, id: &str, on: bool, now: i64) -> Result<()> {
        self.require_writer()?;
        let a = self.account(id)?;
        if a.provider != "codex" || a.kind != "managed" {
            return Err(Error::Invalid(format!(
                "{id}: auto-switch needs a managed Codex account"
            )));
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO optin (unit, grp, kind, enabled, updated_at)
             VALUES (?1, '', 'auto_switch', ?2, ?3)
             ON CONFLICT (unit, grp, kind) DO UPDATE SET enabled = ?2, updated_at = ?3",
            params![id, on as i64, now],
        )?;
        if on {
            tx.execute(
                "UPDATE catalog SET automation_suspended = 0 WHERE id = 1",
                [],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The wake opt-in of a unit (§5.6): a managed Codex account, or one model group of a managed
    /// Antigravity account. Turning it on creates the unit's gate if the group was not known when
    /// the account was added, and ends the automation suspension like [`Store::set_auto_switch`]
    /// (§6.7 step 8; D49). It never changes a gate: a suspended one needs
    /// [`Store::reenable_wake`].
    pub fn set_wake(&self, id: &str, grp: &str, on: bool, now: i64) -> Result<()> {
        self.require_writer()?;
        let a = self.account(id)?;
        if a.kind != "managed" || (a.provider == "codex") != grp.is_empty() {
            return Err(Error::Invalid(format!(
                "{id}: wake needs a managed account and its unit"
            )));
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO optin (unit, grp, kind, enabled, updated_at)
             VALUES (?1, ?2, 'wake', ?3, ?4)
             ON CONFLICT (unit, grp, kind) DO UPDATE SET enabled = ?3, updated_at = ?4",
            params![id, grp, on as i64, now],
        )?;
        if on {
            guard::create_gate(&tx, id, grp, now)?;
            tx.execute(
                "UPDATE catalog SET automation_suspended = 0 WHERE id = 1",
                [],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn optin(&self, unit: &str, grp: &str, kind: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT enabled FROM optin WHERE unit = ?1 AND grp = ?2 AND kind = ?3",
                params![unit, grp, kind],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0)
            != 0)
    }

    /// The managed generation directory of an account (§6.4), validated.
    pub fn generation_dir(&self, id: &str, n: u32) -> Result<std::path::PathBuf> {
        let a = self.account(id)?;
        Ok(self.root.managed_generation_dir(&a.provider, id, n)?)
    }

    // --- generations (§5.4, §5.9) ------------------------------------------------------

    /// Every generation row of an account, oldest first.
    pub fn generations(&self, id: &str) -> Result<Vec<GenerationRow>> {
        crate::paths::validate_id(id)?;
        let mut stmt = self.conn.prepare(
            "SELECT account_id, n, promoted_at, created_at FROM generation
             WHERE account_id = ?1 ORDER BY n",
        )?;
        let rows = stmt.query_map([id], GenerationRow::from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Re-login step 1 (§5.4): records `g<N+1>` of a managed account, **unpromoted**, before its
    /// folder exists, so an interrupted re-login is always found at the next start. N is the
    /// highest generation recorded for the account or existing in its folder (D75): after an
    /// older backup was restored, a folder can hold a login that was promoted later. No catalog
    /// change: the revision stays.
    pub fn begin_generation(&self, id: &str, now: i64) -> Result<u32> {
        self.require_writer()?;
        let a = self.account(id)?;
        if a.kind != "managed" {
            return Err(Error::Invalid(format!("{id} is not a managed account")));
        }
        let dir = self.root.managed_account_dir(&a.provider, id)?;
        let on_disk = marks::generations_on_disk(&dir)?;
        let tx = self.conn.unchecked_transaction()?;
        let recorded: u32 = tx.query_row(
            "SELECT IFNULL(MAX(n), 0) FROM generation WHERE account_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        let n = on_disk
            .into_iter()
            .fold(recorded, u32::max)
            .checked_add(1)
            .ok_or_else(|| Error::Invalid(format!("{id}: no free generation number")))?;
        tx.execute(
            "INSERT INTO generation (account_id, n, promoted_at, created_at, updated_at)
             VALUES (?1, ?2, NULL, ?3, ?3)",
            params![id, n, now],
        )?;
        tx.commit()?;
        Ok(n)
    }

    /// Re-login success (§5.4): in one transaction, mark `g<n>` promoted, make it the active
    /// generation and increment `catalog.revision`. Nickname, settings, opt-ins, gates and the
    /// bound identity are untouched. Only an unpromoted generation can be promoted.
    pub fn promote_generation(&self, id: &str, n: u32, now: i64) -> Result<()> {
        self.require_writer()?;
        crate::paths::validate_id(id)?;
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE generation SET promoted_at = ?3, updated_at = ?3
             WHERE account_id = ?1 AND n = ?2 AND promoted_at IS NULL",
            params![id, n, now],
        )?;
        if changed != 1 {
            return Err(Error::NoRowChanged(format!("unpromoted g{n} of {id}")));
        }
        let changed = tx.execute(
            &format!(
                "UPDATE account SET active_generation = ?2, updated_at = ?3
                 WHERE id = ?1 AND kind = 'managed' AND {LIVE}"
            ),
            params![id, n, now],
        )?;
        if changed != 1 {
            return Err(Error::UnknownId(id.to_string()));
        }
        tx.execute(
            "UPDATE catalog SET revision = revision + 1 WHERE id = 1",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes an **unpromoted** generation: its folder, then its row (§5.4 on mismatch, cancel
    /// or error; §5.4 start-up cleanup). A promoted generation is never deleted (§5.9, R3
    /// DR-006): the row is re-checked first, and a promoted or active one is refused. The folder
    /// must validate as a managed path under the data root (no reparse point on the way).
    pub fn discard_generation(&self, id: &str, n: u32) -> Result<()> {
        self.require_writer()?;
        let a = self.account(id)?;
        let promoted: Option<Option<i64>> = self
            .conn
            .query_row(
                "SELECT promoted_at FROM generation WHERE account_id = ?1 AND n = ?2",
                params![id, n],
                |r| r.get(0),
            )
            .optional()?;
        match promoted {
            None => return Err(Error::UnknownId(format!("{id}/g{n}"))),
            Some(Some(_)) => {
                return Err(Error::Invalid(format!(
                    "g{n} of {id} is promoted and is never deleted"
                )));
            }
            Some(None) => {}
        }
        if a.active_generation == Some(n) {
            return Err(Error::Invalid(format!("g{n} of {id} is active")));
        }
        let dir = self.root.managed_generation_dir(&a.provider, id, n)?;
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        self.conn.execute(
            "DELETE FROM generation WHERE account_id = ?1 AND n = ?2 AND promoted_at IS NULL",
            params![id, n],
        )?;
        Ok(())
    }

    /// Forgets an **unpromoted** generation whose folder this process did not create: only the
    /// row goes, no folder is touched (D75).
    pub fn forget_generation(&self, id: &str, n: u32) -> Result<()> {
        self.require_writer()?;
        self.conn.execute(
            "DELETE FROM generation WHERE account_id = ?1 AND n = ?2 AND promoted_at IS NULL",
            params![id, n],
        )?;
        Ok(())
    }

    /// Start-up cleanup (§5.4): while holding the writer lock, delete every generation recorded
    /// with `promotedAt = null`. Login children run in the writer's kill-on-close Job Object and
    /// only the writer runs them, so none of them can still be running. Returns what was deleted;
    /// a generation that could not be deleted stays recorded and is tried again next time.
    pub fn cleanup_unpromoted_generations(&self) -> Result<Vec<(String, u32)>> {
        self.require_writer()?;
        let pending: Vec<(String, u32)> = {
            let mut stmt = self.conn.prepare(
                "SELECT account_id, n FROM generation WHERE promoted_at IS NULL
                 ORDER BY account_id, n",
            )?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut done = Vec::new();
        for (id, n) in pending {
            if self.discard_generation(&id, n).is_ok() {
                done.push((id, n));
            }
        }
        Ok(done)
    }

    /// Start-up cleanup of an interrupted Add (D33, D75): the catalog row of a new account is
    /// written only once its identity is known, so an Add killed during its login leaves
    /// `profiles\<provider>\<id>\` with no row. While holding the writer lock (no Add can run),
    /// delete such a folder **only** if it has a valid `.aq-adding` that names this provider and
    /// id, and nothing named `.aq-owner`. Every other folder is kept, since after a recovery it
    /// can hold a login that is still wanted ([`Store::kept_folders`]). Links are never followed.
    /// Returns the deleted paths, relative to `profiles\`; one that could not be deleted keeps
    /// its mark and is tried again next time.
    pub fn cleanup_interrupted_adds(&self) -> Result<Vec<String>> {
        self.require_writer()?;
        let known = self.all_ids()?;
        let mut done = Vec::new();
        for e in marks::profile_entries(&self.root)? {
            let provider = match e.provider_dir {
                "codex" => "codex",
                _ => "antigravity",
            };
            if !e.real_dir
                || crate::paths::validate_id(&e.name).is_err()
                || known.contains(&e.name)
                || marks::adding(&e.path) != Some((provider.into(), e.name.clone()))
                || !marks::is_absent(&e.path.join(marks::OWNER))
                || self.root.check_under_root(&e.path).is_err()
            {
                continue;
            }
            if remove_added(&e.path).is_ok() {
                done.push(format!("{}\\{}", e.provider_dir, e.name));
            }
        }
        Ok(done)
    }

    /// Every folder directly under `profiles\codex\` and `profiles\agy\` that no managed
    /// account uses (§5.4), and every other entry with the name of a stage of a deletion
    /// (§5.10): listed in Manage, never deleted by the app.
    pub fn kept_folders(&self) -> Result<Vec<PathBuf>> {
        let used: std::collections::HashSet<(Option<&str>, String)> = self
            .accounts()?
            .into_iter()
            .filter(|a| a.kind == "managed")
            .map(|a| (crate::paths::provider_dir(&a.provider), a.id))
            .collect();
        Ok(marks::profile_entries(&self.root)?
            .into_iter()
            .filter(|e| {
                crate::delete::is_stage_name(&e.name)
                    || (e.real_dir
                        && !used.contains(&(Some(e.provider_dir), e.name.to_ascii_lowercase())))
            })
            .map(|e| e.path)
            .collect())
    }

    /// Every id the catalog uses, whatever the state of its row, with the ids inside the
    /// `stable_identity` of deleted rows.
    fn all_ids(&self) -> Result<std::collections::HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, stable_identity FROM account")?;
        let v: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v.into_iter()
            .flat_map(|(id, s)| [Some(id), Deleted::parse(&s).map(|d| d.id)])
            .flatten()
            .collect())
    }

    /// A new id and label (§5.10 *New ids*): the old form `<id_prefix><n>` plus 16 hex digits
    /// from `draw`. `n` is the smallest number no row of the provider uses, in its label or its
    /// id. A candidate is taken if a row uses it, or if any name under either provider folder
    /// starts with it, compared without case; it is then drawn again.
    pub fn new_id(
        &self,
        provider: &str,
        id_prefix: &str,
        label_prefix: &str,
        draw: &dyn Fn() -> u64,
    ) -> Result<(String, String)> {
        let rows: Vec<(String, String, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, provider, label FROM account")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let n = (1u32..)
            .find(|n| {
                let (base, label) = (format!("{id_prefix}{n}"), format!("{label_prefix}{n}"));
                !rows.iter().any(|(id, p, l)| {
                    (p == provider && *l == label)
                        || id
                            .strip_prefix(&base)
                            .is_some_and(|r| r.is_empty() || r.starts_with('-'))
                })
            })
            .expect("the number of accounts is finite");
        let ids = self.all_ids()?;
        let names: Vec<String> = marks::profile_entries(&self.root)?
            .into_iter()
            .map(|e| e.name.to_lowercase())
            .collect();
        for _ in 0..NEW_ID_DRAWS {
            let id = format!("{id_prefix}{n}-{:016x}", draw());
            if !ids.contains(&id) && !names.iter().any(|x| x.starts_with(&id)) {
                crate::paths::validate_id(&id)?;
                return Ok((id, format!("{label_prefix}{n}")));
            }
        }
        Err(Error::Invalid("no free account id was found".into()))
    }

    /// The owner mark a row's login folder must carry (§5.4).
    pub fn owner_of(a: &AccountRow) -> Owner {
        Owner {
            provider: a.provider.clone(),
            id: a.id.clone(),
            h: guard::row_hash(&a.provider, &a.stable_identity),
        }
    }

    /// Whether the login folder of a managed account is proven for it (§5.4).
    pub fn folder_proven(&self, a: &AccountRow) -> bool {
        a.kind == "managed"
            && self
                .root
                .managed_account_dir(&a.provider, &a.id)
                .is_ok_and(|d| marks::proven(&self.root, &d, &Self::owner_of(a)))
    }

    /// Whether a valid owner mark says that the folder of `a` holds another account's login.
    pub fn folder_of_another(&self, a: &AccountRow) -> bool {
        a.kind == "managed"
            && self
                .root
                .managed_account_dir(&a.provider, &a.id)
                .ok()
                .and_then(|d| marks::owner(&d))
                .is_some_and(|o| o != Self::owner_of(a))
    }

    /// After a read of the active generation `n` returned the account's own verified identity
    /// (§5.4): mark a folder of an older build, but only if it cannot also hold another login.
    /// That is so when the data root has no `recovery\` folder, or `<id>\` has no other
    /// generation. Returns whether the folder has a mark now; a failure is tried at the next read.
    pub fn mark_after_read(&self, id: &str, n: u32) -> Result<bool> {
        self.require_writer()?;
        let a = self.account(id)?;
        if a.kind != "managed" || a.active_generation != Some(n) {
            return Ok(false);
        }
        let dir = self.root.managed_account_dir(&a.provider, id)?;
        if !marks::is_absent(&dir.join(marks::OWNER)) {
            return Ok(true); // never changed
        }
        let alone = || Ok::<_, Error>(marks::generations_on_disk(&dir)? == [n]);
        if !marks::is_absent(&self.root.recovery_root()) && !alone()? {
            return Ok(false);
        }
        marks::write_owner(&dir, &Self::owner_of(&a))?;
        Ok(true)
    }
}

const ACCOUNT_COLUMNS: &str = "id, provider, kind, stable_identity, label, external_path,
    active_generation, hidden, nickname, updated_at";

/// More draws than any real run needs; a generator that only repeats itself ends in an error.
const NEW_ID_DRAWS: u32 = 1000;

/// 8 bytes from the operating system's random generator. (The first 6 bytes of a version 4 UUID
/// are random without fixed bits.)
pub fn os_random() -> u64 {
    let (a, b) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let mut x = [0u8; 8];
    x[..4].copy_from_slice(&a.as_bytes()[..4]);
    x[4..].copy_from_slice(&b.as_bytes()[..4]);
    u64::from_be_bytes(x)
}

/// Deletes a folder that an unfinished Add made. The `.aq-adding` mark goes last, so an
/// interrupted deletion is finished at the next start.
pub fn remove_added(dir: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        if e.file_name() == marks::ADDING {
            continue;
        }
        if e.file_type()?.is_dir() {
            std::fs::remove_dir_all(e.path())?;
        } else {
            // Files, and links whatever they point to.
            std::fs::remove_file(e.path()).or_else(|_| std::fs::remove_dir(e.path()))?;
        }
    }
    crate::fsutil::remove_file_if_exists(&dir.join(marks::ADDING))?;
    std::fs::remove_dir(dir)
}

/// One row of `generation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationRow {
    pub account_id: String,
    pub n: u32,
    pub promoted_at: Option<i64>,
    pub created_at: i64,
}

impl GenerationRow {
    fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<GenerationRow> {
        Ok(GenerationRow {
            account_id: r.get(0)?,
            n: r.get(1)?,
            promoted_at: r.get(2)?,
            created_at: r.get(3)?,
        })
    }
}

pub(crate) fn suspend_automation(conn: &Connection, now: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE catalog SET automation_suspended = 1 WHERE id = 1",
        [],
    )?;
    tx.execute("DELETE FROM shim_target", [])?;
    tx.execute(
        "UPDATE optin SET enabled = 0, updated_at = ?1 WHERE enabled <> 0",
        [now],
    )?;
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gates {
    pub recovery_ok: bool,
    pub reset_withheld: bool,
    pub automation_suspended: bool,
    pub catalog_revision: u64,
    pub min_writer_minor: u32,
}

#[derive(Debug, Clone)]
pub struct NewAccount {
    pub id: String,
    pub provider: String,
    pub stable_identity: String,
    pub label: String,
    /// `Some` for a registered (external) profile.
    pub external_path: Option<String>,
    /// Units: `[""]` for Codex; the model groups for Antigravity.
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub id: String,
    pub provider: String,
    pub kind: String,
    pub stable_identity: String,
    pub label: String,
    pub external_path: Option<String>,
    pub active_generation: Option<u32>,
    pub hidden: bool,
    pub nickname: Option<String>,
    pub updated_at: i64,
}

impl AccountRow {
    /// Whether `other` is the same account with the same login. A new name or hiding does not
    /// change that.
    pub fn same_login(&self, other: &AccountRow) -> bool {
        self.id == other.id
            && self.provider == other.provider
            && self.kind == other.kind
            && self.stable_identity == other.stable_identity
            && self.active_generation == other.active_generation
            && self.external_path == other.external_path
    }

    fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AccountRow> {
        Ok(AccountRow {
            id: r.get(0)?,
            provider: r.get(1)?,
            kind: r.get(2)?,
            stable_identity: r.get(3)?,
            label: r.get(4)?,
            external_path: r.get(5)?,
            active_generation: r.get(6)?,
            hidden: r.get::<_, i64>(7)? != 0,
            nickname: r.get(8)?,
            updated_at: r.get(9)?,
        })
    }
}

/// A SQLite URI for `path`, opened read-only and immutable (D26).
fn immutable_uri(path: &std::path::Path) -> String {
    let mut uri = String::from("file:///");
    for c in path.to_string_lossy().chars() {
        match c {
            '\\' => uri.push('/'),
            '%' | '?' | '#' | ' ' => uri.push_str(&format!("%{:02X}", c as u32)),
            c => uri.push(c),
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    uri
}
