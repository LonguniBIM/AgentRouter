//! The content of a recovery (SPEC 5.12 §6.7, R7a): copies of the sources in `stage.db`, ids and
//! login folders, the merge rules, NORMALIZE, completeness, and the pre-load checks. Nothing here
//! reads the disk except the generation folders of the rows that are kept; whether a login folder
//! is proven and which names are taken comes from the list that R6 recorded, so a repeated R7a
//! gives the same result.

use crate::fsutil::sha256_hex;
use crate::guard::{self, Deleted, Gate, Holder, LIVE, holders, wake_keys};
use crate::journal::{Branch, ProfileRecord};
use crate::marks::is_hex;
use crate::paths::{DataRoot, provider_dir};
use crate::schema::{self, FOREIGN_KEYS, TABLES, UNIQUE_KEYS};
use crate::{Result, marks};
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, BTreeSet};

/// The folder list of R6: every entry directly under both provider folders.
pub fn profile_list(root: &DataRoot) -> Result<Vec<ProfileRecord>> {
    Ok(marks::profile_entries(root)?
        .into_iter()
        .map(|e| {
            let owner = e.real_dir.then(|| marks::owner(&e.path)).flatten();
            let kind = if e.real_dir {
                "folder"
            } else if crate::paths::is_reparse_point(&e.path) {
                "link"
            } else {
                "file"
            };
            ProfileRecord {
                dir: e.provider_dir.into(),
                name: e.name,
                kind: kind.into(),
                id: owner.as_ref().map(|o| o.id.clone()),
                h: owner.map(|o| o.h),
            }
        })
        .collect())
}

/// What the recorded list says about the login folder `<id>` of a managed row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// No folder, or one without a valid owner mark.
    None,
    Own,
    Another,
}

fn mark_of(list: &[ProfileRecord], who: &Holder, id: &str) -> Mark {
    let dir = provider_dir(&who.provider);
    let e = list.iter().find(|e| {
        Some(e.dir.as_str()) == dir && e.kind == "folder" && e.name.eq_ignore_ascii_case(id)
    });
    match e.map(|e| (e.id.as_deref(), e.h.as_deref())) {
        Some((Some(i), Some(h))) if i == id && h == who.h => Mark::Own,
        Some((Some(_), Some(_))) => Mark::Another,
        _ => Mark::None,
    }
}

fn name_starts_with(list: &[ProfileRecord], id: &str) -> bool {
    list.iter().any(|e| e.name.to_lowercase().starts_with(id))
}

/// Candidate number `counter` for a new id in a recovery: the old form plus 16 hex digits of
/// SHA-256 of the recovery id, the old id, `<h>` and the counter.
pub fn derived_id(recovery_id: &str, old: &str, h: &str, counter: u32) -> String {
    let base = match old.rsplit_once('-') {
        Some((b, tail)) if is_hex(tail, 16) => b,
        _ => old,
    };
    // An id has at most 40 characters.
    let base: String = base.chars().take(40 - 17).collect();
    let digest = sha256_hex(format!("{recovery_id}\n{old}\n{h}\n{counter}").as_bytes());
    format!("{base}-{}", &digest[..16])
}

/// After this many taken candidates R7a stops.
pub const CANDIDATES: u32 = 100;

/// Every column that holds an account id.
const ID_COLUMNS: [(&str, &str); 9] = [
    ("account", "id"),
    ("generation", "account_id"),
    ("optin", "unit"),
    ("unit_state", "unit"),
    ("shim_target", "account_ref"),
    ("wake_gate", "unit"),
    ("action", "unit"),
    ("sample", "unit"),
    ("log", "unit"),
];

/// One identity under one id, in K, L or both.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Entity {
    provider: String,
    id: String,
    h: String,
}

/// *Ids and login folders*: gives a new id to every row that cannot keep its own, in both
/// sources, with everything that belongs to it. Returns the new ids, or why none was found.
pub fn split_ids(
    tx: &Connection,
    recovery_id: &str,
    list: &[ProfileRecord],
    branch: Branch,
) -> Result<std::result::Result<Vec<String>, String>> {
    struct Row {
        src: String,
        entity: Entity,
        managed: bool,
        live: bool,
    }
    let rows: Vec<Row> = {
        let mut s = tx.prepare(
            "SELECT src, id, provider, stable_identity, kind FROM src_account ORDER BY src, id",
        )?;
        s.query_map([], |r| {
            let provider: String = r.get(2)?;
            let identity: String = r.get(3)?;
            Ok(Row {
                src: r.get(0)?,
                entity: Entity {
                    id: r.get(1)?,
                    h: guard::row_hash(&provider, &identity),
                    provider,
                },
                managed: r.get::<_, String>(4)? == "managed",
                live: !guard::is_deleted(&identity),
            })
        })?
        .collect::<rusqlite::Result<_>>()?
    };
    let mut used: BTreeSet<String> = BTreeSet::new();
    for (t, c) in ID_COLUMNS {
        let mut s = tx.prepare(&format!(
            "SELECT DISTINCT {c} FROM src_{t} WHERE {c} IS NOT NULL"
        ))?;
        for id in s.query_map([], |r| r.get::<_, String>(0))? {
            used.insert(id?);
        }
    }
    {
        let mut s = tx.prepare("SELECT stable_identity FROM src_account")?;
        for i in s.query_map([], |r| r.get::<_, String>(0))? {
            used.extend(Deleted::parse(&i?).map(|d| d.id));
        }
    }

    // Which identities stand under each id, and which of them need a new one.
    let mut by_id: BTreeMap<&str, BTreeSet<&Entity>> = BTreeMap::new();
    for r in &rows {
        by_id.entry(&r.entity.id).or_default().insert(&r.entity);
    }
    let mark = |e: &Entity| {
        let who = Holder {
            provider: e.provider.clone(),
            h: e.h.clone(),
        };
        mark_of(list, &who, &e.id)
    };
    let mut moving: BTreeSet<&Entity> = BTreeSet::new();
    for set in by_id.values().filter(|s| s.len() > 1) {
        let keeper = set
            .iter()
            .find(|e| mark(e) == Mark::Own && rows.iter().any(|r| r.managed && r.entity == ***e));
        moving.extend(set.iter().filter(|e| Some(*e) != keeper));
    }
    if branch != Branch::Empty {
        moving.extend(
            rows.iter()
                .filter(|r| r.managed && r.live && mark(&r.entity) == Mark::Another)
                .map(|r| &r.entity),
        );
    }

    let mut given: BTreeMap<&Entity, String> = BTreeMap::new();
    for e in &moving {
        let id = (0..CANDIDATES)
            .map(|n| derived_id(recovery_id, &e.id, &e.h, n))
            .find(|c| {
                !used.contains(c) && !given.values().any(|g| g == c) && !name_starts_with(list, c)
            });
        match id {
            Some(id) => given.insert(e, id),
            None => return Ok(Err(format!("no free id for {}", e.id))),
        };
    }
    let now_id = |e: &Entity| given.get(e).cloned().unwrap_or_else(|| e.id.clone());

    let affected: BTreeSet<&str> = moving.iter().map(|e| e.id.as_str()).collect();
    // The row of a source, or (a table of a damaged L was not readable) the only one there is.
    let of_source = |src: &str, id: &str| {
        rows.iter()
            .find(|r| r.src == src && r.entity.id == id)
            .or_else(|| rows.iter().find(|r| r.entity.id == id))
            .map(|r| now_id(&r.entity))
    };
    // Actions first, while their units still have the old ids: each goes to its own identity.
    let actions: Vec<(i64, String, String, String)> = {
        let mut s = tx.prepare("SELECT rowid, src, unit, identity FROM src_action")?;
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    for (rowid, src, unit, identity) in actions {
        if !affected.contains(unit.as_str()) {
            continue;
        }
        let own = |e: &&Row| guard::row_hash(&e.entity.provider, &identity) == e.entity.h;
        let to = rows
            .iter()
            .filter(|r| r.entity.id == unit)
            .find(own)
            .or_else(|| rows.iter().find(own))
            .map(|r| now_id(&r.entity))
            .or_else(|| of_source(&src, &unit));
        if let Some(to) = to {
            tx.execute(
                "UPDATE src_action SET unit = ?2 WHERE rowid = ?1",
                params![rowid, to],
            )?;
        }
    }
    for id in affected {
        for src in ["K", "L"] {
            let Some(to) = of_source(src, id) else {
                continue;
            };
            for (t, c) in ID_COLUMNS.iter().filter(|(t, _)| *t != "action") {
                tx.execute(
                    &format!("UPDATE src_{t} SET {c} = ?3 WHERE src = ?1 AND {c} = ?2"),
                    params![src, id, to],
                )?;
            }
        }
    }
    Ok(Ok(given.into_values().collect()))
}

fn cols(table: &str) -> String {
    schema::live_columns()
        .into_iter()
        .find(|(t, _)| *t == table)
        .map(|(_, c)| c.into_iter().map(|(n, _)| n).collect::<Vec<_>>().join(", "))
        .expect("live table")
}

/// Copy one source into the `src_<table>` tables, tagged. Tables of a readable-partial L that
/// cannot be read are skipped.
pub fn copy_source(tx: &Connection, schema_name: &str, tag: &str) -> Result<()> {
    for table in TABLES {
        let c = cols(table);
        let order = schema::primary_key(table).join(", ");
        tx.execute_batch("SAVEPOINT src_copy")?;
        let r = tx.execute(
            &format!(
                "INSERT INTO src_{table} ({c}, src) SELECT {c}, ?1 FROM {schema_name}.{table} ORDER BY {order}"
            ),
            [tag],
        );
        match r {
            Ok(_) => tx.execute_batch("RELEASE src_copy")?,
            // A table of a readable-partial L that cannot be read is skipped; any other
            // failure (disk full, I/O) fails the step, which is retried on resume.
            Err(e) if tag == "L" && crate::recovery::is_corruption(&e) => {
                tx.execute_batch("ROLLBACK TO src_copy; RELEASE src_copy")?
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO src_copy; RELEASE src_copy")?;
                return Err(e.into());
            }
        }
    }
    Ok(())
}

/// One row per key from `src_<table>`: the first by `rank`.
fn pick(tx: &Connection, table: &str, key: &[&str], rank: &str) -> Result<()> {
    let c = cols(table);
    let eq = key
        .iter()
        .map(|k| format!("b.{k} IS a.{k}"))
        .collect::<Vec<_>>()
        .join(" AND ");
    tx.execute(
        &format!(
            "INSERT INTO {table} ({c}) SELECT {c} FROM src_{table} a WHERE a.rowid = (
               SELECT b.rowid FROM src_{table} b WHERE {eq} ORDER BY {rank} LIMIT 1)"
        ),
        [],
    )?;
    Ok(())
}

const ACTION_RANK: &str = "CASE b.state WHEN 'claimed' THEN 0 WHEN 'dispatched' THEN 1 \
  WHEN 'quarantined' THEN 2 WHEN 'unknown' THEN 2 WHEN 'ineffective' THEN 2 ELSE 3 END DESC, \
  b.updated_at DESC, b.src DESC, b.rowid DESC";

/// The merge rules of §6.7 (branch (b) has only K's rows and branch (c) none), after
/// [`split_ids`]. The gate rows stay in `src_wake_gate`: NORMALIZE combines them.
pub fn merge(tx: &Connection, root: &DataRoot, started_at: i64) -> Result<()> {
    // meta and catalog: one row each. The writer minor is this build's, whatever K and L had.
    tx.execute(
        "INSERT INTO meta (id, min_writer_minor, recovery_state, reset_withheld, created_at)
         SELECT 1, ?1, 'recovering', IFNULL((SELECT max(reset_withheld) FROM src_meta), 0),
                IFNULL((SELECT min(created_at) FROM src_meta), ?2)",
        params![schema::MIN_WRITER_MINOR, started_at],
    )?;
    tx.execute(
        "INSERT INTO catalog (id, revision, automation_suspended)
         SELECT 1, IFNULL((SELECT max(revision) FROM src_catalog), 0) + 1,
                IFNULL((SELECT max(automation_suspended) FROM src_catalog), 0)",
        [],
    )?;
    // Accounts: union by id, a deleted row before a live one, then the later updatedAt.
    pick(
        tx,
        "account",
        &["id"],
        "(substr(b.stable_identity, 1, 8) = 'deleted:') DESC, b.updated_at DESC, b.src DESC, \
         b.rowid DESC",
    )?;
    for (t, c) in [
        ("generation", "account_id"),
        ("optin", "unit"),
        ("sample", "unit"),
    ] {
        tx.execute(
            &format!(
                "DELETE FROM src_{t} WHERE {c} IN (SELECT id FROM account WHERE NOT ({LIVE}))"
            ),
            [],
        )?;
    }
    // Two ids with one stable identity: keep the later updatedAt, remap the other's rows.
    tx.execute_batch(
        "CREATE TEMP TABLE remap (old TEXT PRIMARY KEY, new TEXT NOT NULL);
         INSERT INTO remap (old, new)
           SELECT a.id, (SELECT b.id FROM account b WHERE b.provider = a.provider
                           AND b.stable_identity = a.stable_identity
                         ORDER BY b.updated_at DESC, b.id ASC LIMIT 1)
           FROM account a;
         DELETE FROM remap WHERE old = new;
         DELETE FROM account WHERE id IN (SELECT old FROM remap);
         -- Q14 (Owner decision): the dropped id's generations are not re-keyed; their rows
         -- go and their directories stay on disk, unreferenced, as evidence.
         DELETE FROM src_generation WHERE account_id IN (SELECT old FROM remap);
         UPDATE src_optin SET unit = (SELECT new FROM remap WHERE old = unit)
           WHERE unit IN (SELECT old FROM remap);
         UPDATE src_unit_state SET unit = (SELECT new FROM remap WHERE old = unit)
           WHERE unit IN (SELECT old FROM remap);
         UPDATE src_wake_gate SET unit = (SELECT new FROM remap WHERE old = unit)
           WHERE unit IN (SELECT old FROM remap);
         UPDATE src_action SET unit = (SELECT new FROM remap WHERE old = unit)
           WHERE unit IN (SELECT old FROM remap);
         UPDATE src_shim_target SET account_ref = (SELECT new FROM remap WHERE old = account_ref)
           WHERE account_ref IN (SELECT old FROM remap);
         DROP TABLE temp.remap;",
    )?;
    // Generations: the promoted one wins, else the later updatedAt. One that is still
    // unpromoted goes: its number can have been promoted after the backup was made, so the
    // start-up cleanup must not see it. Its directory stays.
    pick(
        tx,
        "generation",
        &["account_id", "n"],
        "(b.promoted_at IS NOT NULL) DESC, b.updated_at DESC, b.src DESC, b.rowid DESC",
    )?;
    tx.execute("DELETE FROM generation WHERE promoted_at IS NULL", [])?;
    set_active_generations(tx, root)?;
    // Opt-ins: kept, every value off.
    pick(
        tx,
        "optin",
        &["unit", "grp", "kind"],
        "b.src DESC, b.rowid DESC",
    )?;
    tx.execute("UPDATE optin SET enabled = 0", [])?;
    // unit_state and shim_target are not merged.
    pick(tx, "action", &["id"], ACTION_RANK)?;
    pick(tx, "sample", &["id"], "b.src DESC, b.rowid DESC")?;
    pick(tx, "log", &["id"], "b.src DESC, b.rowid DESC")?;
    Ok(())
}

/// `activeGeneration` = the highest promoted generation of the account's own id whose
/// directory exists under that id (Q14, Owner decision). When none exists, the highest
/// promoted generation of its own id, whose missing directory makes the next read fail as
/// "not logged in": the user logs in again. A generation never comes from another id.
fn set_active_generations(tx: &Connection, root: &DataRoot) -> Result<()> {
    let accounts: Vec<(String, String)> = {
        let mut s = tx.prepare(&format!(
            "SELECT id, provider FROM account WHERE kind = 'managed' AND {LIVE} ORDER BY id"
        ))?;
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    for (id, provider) in accounts {
        let gens: Vec<i64> = {
            let mut s = tx.prepare(
                "SELECT n FROM generation WHERE account_id = ?1 AND promoted_at IS NOT NULL
                 ORDER BY n DESC",
            )?;
            s.query_map([&id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let existing = gens.iter().copied().find(|n| {
            root.managed_generation_dir(&provider, &id, *n as u32)
                .map(|p| p.is_dir())
                .unwrap_or(false)
        });
        if let Some(n) = existing.or(gens.first().copied()) {
            tx.execute(
                "UPDATE account SET active_generation = ?2 WHERE id = ?1",
                params![id, n],
            )?;
        }
    }
    Ok(())
}

/// NORMALIZE (§6.7): action rows first, gate rows last. A wake row acts on the gates of its own
/// key, never on another identity's gate under the same id. The last rule combines every gate of
/// a key into one row, under the live account, or with no live one the first deleted id.
pub fn normalize(tx: &Connection) -> Result<()> {
    let owners = holders(tx, "account")?;
    let open = wake_keys(tx, "action", "'claimed','dispatched'", &owners)?;
    tx.execute_batch(
        "UPDATE action SET state = 'aborted' WHERE kind = 'wake' AND state = 'claimed';
         UPDATE action SET state = 'unknown' WHERE kind = 'wake' AND state = 'dispatched';
         UPDATE action SET state = 'aborted' WHERE kind = 'reset' AND state = 'claimed';
         UPDATE action SET state = 'quarantined', provider_outcome = 'unknown'
           WHERE kind = 'reset' AND state = 'dispatched';",
    )?;
    let unknown = wake_keys(tx, "action", "'unknown'", &owners)?;
    let mut keys: BTreeMap<(Holder, String), Vec<Gate>> = BTreeMap::new();
    for mut g in Gate::all(tx, "src_wake_gate")? {
        // A gate whose account is in no source keeps its unit: check 3 finds it.
        let who = owners.get(&g.unit).cloned().unwrap_or_else(|| Holder {
            provider: String::new(),
            h: g.unit.clone(),
        });
        let key = (who, g.grp.clone());
        if g.state == "in_flight" || open.contains(&key) {
            g.suspend("recovery_in_flight");
        } else if g.state != "suspended" && unknown.contains(&key) {
            g.suspend("recovery_reconfirm");
        }
        keys.entry(key).or_default().push(g);
    }
    let live: BTreeSet<String> = {
        let mut s = tx.prepare(&format!("SELECT id FROM account WHERE {LIVE}"))?;
        s.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    for ((who, _), gates) in keys {
        let mut one = guard::combine(gates);
        let mut ids: Vec<&String> = owners
            .iter()
            .filter(|(_, h)| **h == who)
            .map(|(id, _)| id)
            .collect();
        ids.sort_by_key(|id| !live.contains(*id)); // stable: then by id
        if let Some(id) = ids.first() {
            one.unit = id.to_string();
        }
        one.insert(tx)?;
    }
    Ok(())
}

/// Completeness (§6.7): incomplete history suspends every gate and withholds reset. A gate
/// already suspended keeps its more specific reason (Q15, Owner decision).
pub fn apply_incomplete(tx: &Connection) -> Result<()> {
    tx.execute_batch(
        "UPDATE wake_gate SET state = 'suspended', suspend_reason = 'recovery_incomplete'
           WHERE state <> 'suspended';
         UPDATE meta SET reset_withheld = 1;",
    )?;
    Ok(())
}

/// What check 7 compares with: the recorded folder list and the ids this recovery gave.
#[derive(Debug, Clone, Default)]
pub struct Folders {
    pub list: Vec<ProfileRecord>,
    pub given: Vec<String>,
}

/// The pre-load checks 1 to 8 (§6.7), also the post-load assertions: (check number, rows).
pub fn preload_checks(conn: &Connection, s: &str, folders: &Folders) -> Result<Vec<(u8, usize)>> {
    let count = |sql: &str| -> Result<usize> {
        Ok(
            conn.query_row(&format!("SELECT count(*) FROM ({sql})"), [], |r| {
                r.get::<_, i64>(0)
            })? as usize,
        )
    };
    let mut out = vec![];
    // 1. claimed or dispatched rows.
    out.push((
        1,
        count(&format!(
            "SELECT id FROM {s}.action WHERE state IN ('claimed','dispatched')"
        ))?,
    ));
    // 2. duplicate keys.
    let mut dups = 0;
    for k in UNIQUE_KEYS {
        let c = k.columns.join(", ");
        let not_null = k
            .columns
            .iter()
            .map(|c| format!("{c} IS NOT NULL"))
            .collect::<Vec<_>>()
            .join(" AND ");
        let filter = match k.partial {
            Some(p) => format!("{not_null} AND ({p})"),
            None => not_null,
        };
        dups += count(&format!(
            "SELECT {c} FROM {s}.{} WHERE {filter} GROUP BY {c} HAVING count(*) > 1",
            k.table
        ))?;
    }
    out.push((2, dups));
    // 3. references to an absent account.
    let mut refs = 0;
    for (t, col) in FOREIGN_KEYS {
        refs += count(&format!(
            "SELECT {col} FROM {s}.{t} WHERE {col} IS NOT NULL AND {col} NOT IN (SELECT id FROM {s}.account)"
        ))?;
    }
    out.push((3, refs));
    // 4. the CHECK table of §6.6.
    let bad = schema::action_checks()
        .into_iter()
        .map(|c| format!("IFNULL(({c}), 0) = 0"))
        .collect::<Vec<_>>()
        .join(" OR ");
    out.push((4, count(&format!("SELECT id FROM {s}.action WHERE {bad}"))?));
    // 5. a gate not suspended while its key has a wake row in unknown.
    let owners = holders(conn, &format!("{s}.account"))?;
    let unknown = wake_keys(conn, &format!("{s}.action"), "'unknown'", &owners)?;
    let gates = Gate::all(conn, &format!("{s}.wake_gate"))?;
    let key = |g: &Gate| owners.get(&g.unit).map(|h| (h.clone(), g.grp.clone()));
    out.push((
        5,
        gates
            .iter()
            .filter(|g| g.state != "suspended" && key(g).is_some_and(|k| unknown.contains(&k)))
            .count(),
    ));
    // 6. a second gate of one key, or a blocked one that cannot be told from another attempt.
    let mut seen = BTreeSet::new();
    let second = gates
        .iter()
        .filter_map(key)
        .filter(|k| !seen.insert(k.clone()))
        .count();
    let blind = gates
        .iter()
        .filter(|g| g.state == "blocked" && (g.boot_id.is_none() || g.tick.is_none()))
        .count();
    out.push((6, second + blind));
    // 7. a card bound to another account's folder, or a new id that something has already used.
    let live_managed: Vec<String> = {
        let mut st = conn.prepare(&format!(
            "SELECT id FROM {s}.account WHERE kind = 'managed' AND {LIVE}"
        ))?;
        st.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    let foreign = live_managed
        .iter()
        .filter(|id| mark_of(&folders.list, &owners[*id], id) == Mark::Another)
        .count();
    let reused = folders
        .given
        .iter()
        .filter(|id| owners.contains_key(*id) && name_starts_with(&folders.list, id))
        .count();
    out.push((7, foreign + reused));
    // 8. the writer minor.
    out.push((
        8,
        count(&format!(
            "SELECT id FROM {s}.meta WHERE min_writer_minor < {}",
            schema::MIN_WRITER_MINOR
        ))?,
    ));
    Ok(out)
}
