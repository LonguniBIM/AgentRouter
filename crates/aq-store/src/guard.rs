//! Deleted rows and the wake guard (SPEC 5.12 §5.10, D70).
//!
//! A deleted account keeps its `account` row, with `stable_identity = deleted:<id>:<h>` or
//! `deleted:<id>:<h>:<n>`. The wake guard belongs to a **key**: provider, identity hash `<h>` and
//! group. One key has at most one `wake_gate` row at every commit. Only a recovery can find more
//! than one, and combines them all together ([`combine`]).

use crate::Result;
use crate::marks::{identity_hash, is_hex};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// A row is deleted exactly when its stable identity starts with this (the live predicate).
pub const DELETED: &str = "deleted:";

/// The live predicate as SQL, for a query on `account`.
pub const LIVE: &str = "substr(stable_identity, 1, 8) <> 'deleted:'";

pub fn is_deleted(stable_identity: &str) -> bool {
    stable_identity.starts_with(DELETED)
}

/// What the stable identity of a deleted row says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deleted {
    /// The id under which the account was deleted: its login folder has this name.
    pub id: String,
    pub h: String,
    /// The stage number, if a login folder was staged.
    pub n: Option<String>,
}

impl Deleted {
    pub fn parse(stable_identity: &str) -> Option<Deleted> {
        let v: Vec<&str> = stable_identity.strip_prefix(DELETED)?.split(':').collect();
        let (id, h, n) = match v[..] {
            [id, h] => (id, h, None),
            [id, h, n] if is_hex(n, 16) => (id, h, Some(n.to_string())),
            _ => return None,
        };
        (crate::paths::validate_id(id).is_ok() && is_hex(h, 64)).then(|| Deleted {
            id: id.to_string(),
            h: h.to_string(),
            n,
        })
    }

    pub fn text(&self) -> String {
        let n = self.n.as_ref().map(|n| format!(":{n}")).unwrap_or_default();
        format!("{DELETED}{}:{}{n}", self.id, self.h)
    }
}

/// `<h>` of a row, live or deleted.
pub fn row_hash(provider: &str, stable_identity: &str) -> String {
    match Deleted::parse(stable_identity) {
        Some(d) => d.h,
        None => identity_hash(provider, stable_identity),
    }
}

/// What a wake guard belongs to, besides the group.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Holder {
    pub provider: String,
    pub h: String,
}

impl Holder {
    pub fn of(provider: &str, stable_identity: &str) -> Holder {
        Holder {
            provider: provider.to_string(),
            h: row_hash(provider, stable_identity),
        }
    }
}

/// One `wake_gate` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gate {
    pub unit: String,
    pub grp: String,
    pub state: String,
    pub attempt_id: Option<String>,
    pub window_end: Option<i64>,
    pub boot_id: Option<String>,
    pub tick: Option<i64>,
    pub reason: Option<String>,
    pub updated_at: i64,
}

const GATE_COLUMNS: &str = "unit, grp, state, attempt_id, window_end, dispatch_boot_id,
    dispatch_tick, suspend_reason, updated_at";

impl Gate {
    /// Every row of `table` (`wake_gate`, or a recovery's tagged copy of it).
    pub fn all(conn: &Connection, table: &str) -> Result<Vec<Gate>> {
        let mut s = conn.prepare(&format!("SELECT {GATE_COLUMNS} FROM {table}"))?;
        let v = s
            .query_map([], |r| {
                Ok(Gate {
                    unit: r.get(0)?,
                    grp: r.get(1)?,
                    state: r.get(2)?,
                    attempt_id: r.get(3)?,
                    window_end: r.get(4)?,
                    boot_id: r.get(5)?,
                    tick: r.get(6)?,
                    reason: r.get(7)?,
                    updated_at: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    pub fn insert(&self, conn: &Connection) -> Result<()> {
        conn.execute(
            &format!(
                "INSERT INTO wake_gate ({GATE_COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
            ),
            params![
                self.unit,
                self.grp,
                self.state,
                self.attempt_id,
                self.window_end,
                self.boot_id,
                self.tick,
                self.reason,
                self.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn suspend(&mut self, reason: &str) {
        self.state = "suspended".into();
        self.reason = Some(reason.into());
    }

    fn dispatch(&self) -> (Option<i64>, &Option<String>, Option<i64>) {
        (self.window_end, &self.boot_id, self.tick)
    }

    /// The reason for which this gate alone suspends its key, if it does.
    fn suspends(&self) -> Option<&str> {
        match self.state.as_str() {
            "suspended" => Some(self.reason.as_deref().unwrap_or("recovery_reconfirm")),
            "in_flight" => Some("recovery_in_flight"),
            "blocked"
                if self.window_end.is_none() || self.boot_id.is_none() || self.tick.is_none() =>
            {
                Some("recovery_reconfirm")
            }
            _ => None,
        }
    }
}

/// Two windows of one identity cannot end closer together than this.
const APART: i64 = 290 * 60;

const REASONS: [&str; 6] = [
    "unresolved_outcome",
    "provider_contradiction",
    "ineffective",
    "recovery_in_flight",
    "recovery_reconfirm",
    "recovery_incomplete",
];

/// X covers Y: the same attempt, or clearly a later one (§5.10).
fn covers(x: &Gate, y: &Gate) -> bool {
    if x.dispatch() == y.dispatch() {
        return true;
    }
    let (Some(a), Some(b)) = (x.window_end, y.window_end) else {
        return false;
    };
    a.saturating_sub(b) >= APART && (x.boot_id != y.boot_id || x.tick >= y.tick)
}

/// Combines every gate of one key, all together, so their order does not matter. The unit of the
/// result is that of one of them: the caller sets it. `gates` is not empty.
pub fn combine(mut gates: Vec<Gate>) -> Gate {
    // Columns that no rule reads come from the row that is last in this order, absent first.
    gates.sort_by(|a, b| {
        let k = |g: &Gate| {
            (
                (g.window_end, g.boot_id.clone(), g.tick),
                (g.attempt_id.clone(), g.unit.clone()),
                (g.updated_at, g.state.clone(), g.reason.clone()),
            )
        };
        k(a).cmp(&k(b))
    });
    let mut last = gates.last().expect("at least one gate").clone();
    let reason = gates
        .iter()
        .filter_map(Gate::suspends)
        .min_by_key(|r| REASONS.iter().position(|x| x == r).unwrap_or(REASONS.len()));
    if let Some(r) = reason {
        last.suspend(r);
        return last;
    }
    let blocked: Vec<&Gate> = gates.iter().filter(|g| g.state == "blocked").collect();
    if blocked.is_empty() {
        return last; // every one is open
    }
    // The last one that covers the others: equal ones differ only in columns no rule reads.
    match blocked
        .iter()
        .rev()
        .find(|x| blocked.iter().all(|y| covers(x, y)))
    {
        Some(x) => (*x).clone(),
        None => {
            last.suspend("recovery_reconfirm");
            last
        }
    }
}

/// The holder of every account row of `table`, live and deleted, by id.
pub fn holders(conn: &Connection, table: &str) -> Result<BTreeMap<String, Holder>> {
    let mut s = conn.prepare(&format!(
        "SELECT id, provider, stable_identity FROM {table}"
    ))?;
    let v = s
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Holder::of(&r.get::<_, String>(1)?, &r.get::<_, String>(2)?),
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

/// The keys (holder, group) of the wake actions of `table` in one of `states`. The key of an
/// action is that of its own identity, whatever row its unit names.
pub fn wake_keys(
    conn: &Connection,
    table: &str,
    states: &str,
    holders: &BTreeMap<String, Holder>,
) -> Result<std::collections::BTreeSet<(Holder, String)>> {
    let mut s = conn.prepare(&format!(
        "SELECT unit, identity, grp FROM {table} WHERE kind = 'wake' AND state IN ({states})"
    ))?;
    let rows: Vec<(String, String, String)> = s
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(unit, identity, grp)| {
            let provider = &holders.get(&unit)?.provider;
            Some((Holder::of(provider, &identity), grp))
        })
        .collect())
}

/// Creates the wake gate of the live account `id` for `grp`, in the caller's transaction
/// (§5.10): the key's own row moves here; else an unresolved wake of the key pauses it; else it
/// is open. While reset is withheld, a new gate is paused. An existing gate is not changed.
pub fn create_gate(tx: &Connection, id: &str, grp: &str, now: i64) -> Result<()> {
    let holders = holders(tx, "account")?;
    let Some(me) = holders.get(id).cloned() else {
        return Err(crate::Error::UnknownId(id.to_string()));
    };
    let mine: Vec<Gate> = Gate::all(tx, "wake_gate")?
        .into_iter()
        .filter(|g| g.grp == grp && holders.get(&g.unit) == Some(&me))
        .collect();
    if mine.iter().any(|g| g.unit == id) {
        return Ok(());
    }
    let mut gate = if mine.is_empty() {
        let mut g = Gate {
            unit: id.into(),
            grp: grp.into(),
            state: "open".into(),
            attempt_id: None,
            window_end: None,
            boot_id: None,
            tick: None,
            reason: None,
            updated_at: now,
        };
        if wake_keys(tx, "action", "'unknown'", &holders)?.contains(&(me, grp.to_string())) {
            g.suspend("recovery_reconfirm");
        }
        g
    } else {
        for g in &mine {
            tx.execute(
                "DELETE FROM wake_gate WHERE unit = ?1 AND grp = ?2",
                params![g.unit, g.grp],
            )?;
        }
        // One row at every commit; its values are kept as they are.
        if mine.len() == 1 {
            mine[0].clone()
        } else {
            combine(mine)
        }
    };
    gate.unit = id.to_string();
    let withheld: bool = tx.query_row(
        "SELECT reset_withheld <> 0 FROM meta WHERE id = 1",
        [],
        |r| r.get(0),
    )?;
    if withheld && gate.state != "suspended" {
        gate.suspend("recovery_incomplete");
        gate.updated_at = now;
    }
    gate.insert(tx)
}

/// Whether another row has the key of (`unit`, `grp`): then no wake may be claimed (G1).
pub fn has_second_gate(tx: &Connection, unit: &str, grp: &str) -> Result<bool> {
    let holders = holders(tx, "account")?;
    let me = holders.get(unit);
    Ok(Gate::all(tx, "wake_gate")?
        .iter()
        .any(|g| g.unit != unit && g.grp == grp && holders.get(&g.unit) == me))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(state: &str, end: Option<i64>, boot: Option<&str>, tick: Option<i64>) -> Gate {
        Gate {
            unit: "u".into(),
            grp: String::new(),
            state: state.into(),
            attempt_id: Some("a".into()),
            window_end: end,
            boot_id: boot.map(str::to_string),
            tick,
            reason: (state == "suspended").then(|| "ineffective".to_string()),
            updated_at: 1,
        }
    }

    fn permutations(v: &[Gate]) -> Vec<Vec<Gate>> {
        if v.len() < 2 {
            return vec![v.to_vec()];
        }
        let mut out = vec![];
        for i in 0..v.len() {
            let mut rest = v.to_vec();
            let x = rest.remove(i);
            for mut p in permutations(&rest) {
                p.insert(0, x.clone());
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn deleted_identity_round_trips() {
        let h = identity_hash("codex", "x");
        for n in [None, Some("0123456789abcdef".to_string())] {
            let d = Deleted {
                id: "codex-acc1".into(),
                h: h.clone(),
                n,
            };
            assert_eq!(Deleted::parse(&d.text()), Some(d.clone()));
            assert_eq!(row_hash("codex", &d.text()), h);
        }
        for bad in ["deleted:", "deleted:a:b", "deleted:a:b:c:d", "x"] {
            assert_eq!(Deleted::parse(bad), None, "{bad}");
        }
        assert!(is_deleted("deleted:odd") && !is_deleted("codex:u:a"));
    }

    /// T61: every order of two and three gates, with equal, close and distant ends, the same,
    /// another and an absent boot id, and earlier, equal and later ticks.
    #[test]
    fn t61_combining_does_not_depend_on_the_order_and_is_never_laxer() {
        let mut pool = vec![
            g("open", None, None, None),
            g("suspended", None, None, None),
            g("in_flight", None, Some("b1"), Some(5)),
        ];
        for end in [1_000, 1_000 + APART - 1, 1_000 + APART] {
            for boot in [Some("b1"), Some("b2"), None] {
                for tick in [Some(1), Some(5), Some(9)] {
                    pool.push(g("blocked", Some(end), boot, tick));
                }
            }
        }
        let check = |set: &[Gate]| {
            let want = combine(set.to_vec());
            for p in permutations(set) {
                assert_eq!(combine(p), want, "{set:?}");
            }
            let blocked: Vec<_> = set.iter().filter(|x| x.state == "blocked").collect();
            let pauses = set.iter().any(|x| x.suspends().is_some());
            match want.state.as_str() {
                "open" => assert!(!pauses && blocked.is_empty(), "{set:?}"),
                "blocked" => {
                    assert!(!pauses);
                    // It stays closed at least as long as every other, except one 290 min older.
                    for b in blocked {
                        assert!(
                            b.dispatch() == want.dispatch()
                                || want.window_end.unwrap() - b.window_end.unwrap() >= APART
                        );
                    }
                }
                s => {
                    assert_eq!(s, "suspended");
                    assert!(want.reason.is_some());
                }
            }
        };
        for a in &pool {
            for b in &pool {
                check(&[a.clone(), b.clone()]);
                for c in &pool {
                    check(&[a.clone(), b.clone(), c.clone()]);
                }
            }
        }
    }

    #[test]
    fn combining_rules() {
        let b = |end, boot, tick| g("blocked", Some(end), Some(boot), Some(tick));
        // A clearly later attempt covers the earlier one, also after a restart of Windows.
        let c = combine(vec![b(0, "b1", 9), b(APART, "b2", 1)]);
        assert_eq!((c.state.as_str(), c.window_end), ("blocked", Some(APART)));
        // The same boot with an earlier tick, or ends too close: a contradiction.
        for v in [
            vec![b(0, "b1", 9), b(APART, "b1", 1)],
            vec![b(0, "b1", 1), b(APART - 1, "b1", 9)],
            vec![b(0, "b1", 1), b(0, "b2", 1)],
        ] {
            let c = combine(v);
            assert_eq!(c.state, "suspended");
            assert_eq!(c.reason.as_deref(), Some("recovery_reconfirm"));
        }
        // The first reason in the fixed order.
        let mut p = g("suspended", None, None, None);
        p.reason = Some("recovery_incomplete".into());
        let c = combine(vec![p, g("in_flight", None, None, None)]);
        assert_eq!(c.reason.as_deref(), Some("recovery_in_flight"));
        // One gate alone.
        assert_eq!(combine(vec![b(7, "b1", 1)]), b(7, "b1", 1));
        let c = combine(vec![g("blocked", Some(7), None, Some(1))]);
        assert_eq!(c.reason.as_deref(), Some("recovery_reconfirm"));
    }
}
