"""In-memory design check for SPEC 5.1 §6.7 R7a/R7b (bounded round 6).

Models only the `action` table with the §6.6 reset partial unique index and a
state CHECK. It is not application code and touches no real database.
Run: python -I r6_merge_order_check.py
"""
import hashlib, json, sqlite3

LIVE_SCHEMA = """
CREATE TABLE action (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL, identity TEXT, state TEXT NOT NULL,
  providerOutcome TEXT, updatedAt INTEGER NOT NULL,
  CHECK (kind <> 'reset' OR state IN ('claimed','dispatched','done','done_no_debit',
                                      'quarantined','acknowledged','aborted')),
  CHECK (state <> 'quarantined' OR providerOutcome = 'unknown'));
CREATE UNIQUE INDEX reset_open ON action(identity)
  WHERE kind = 'reset' AND state IN ('claimed','dispatched');
"""
STAGE_SCHEMA = """
CREATE TABLE action (id TEXT, kind TEXT, identity TEXT, state TEXT,
                     providerOutcome TEXT, updatedAt INTEGER, src TEXT);
"""
K = [("r-K", "reset", "acct-1", "dispatched", None, 100)]   # in flight in the backup
L = [("r-L", "reset", "acct-1", "dispatched", None, 200),   # a later, different intent
     ("w-L", "wake", "unit-1", "claimed", None, 210)]
RANK = {"claimed": 0, "dispatched": 1, "quarantined": 2, "unknown": 2, "ineffective": 2}


def raw_union():
    db = sqlite3.connect(":memory:"); db.executescript(LIVE_SCHEMA)
    try:
        with db:
            db.executemany("INSERT INTO action VALUES (?,?,?,?,?,?)", K + L)
        return "committed"
    except sqlite3.IntegrityError as e:
        return f"rolled back: {e}"


def digest(db):
    rows = db.execute("SELECT id,kind,identity,state,providerOutcome,updatedAt FROM action ORDER BY id").fetchall()
    return hashlib.sha256(json.dumps(rows, separators=(",", ":")).encode()).hexdigest()


def transform_then_load():
    st = sqlite3.connect(":memory:"); st.executescript(STAGE_SCHEMA)
    with st:
        st.executemany("INSERT INTO action VALUES (?,?,?,?,?,?,'K')", K)
        st.executemany("INSERT INTO action VALUES (?,?,?,?,?,?,'L')", L)
        # merge rule: same id -> more advanced state, then later updatedAt (none share an id here)
        rows = st.execute("SELECT id,kind,identity,state,providerOutcome,updatedAt FROM action").fetchall()
        best = {}
        for r in rows:
            cur = best.get(r[0])
            if cur is None or (RANK.get(r[3], 9), r[5]) > (RANK.get(cur[3], 9), cur[5]):
                best[r[0]] = r
        st.execute("DELETE FROM action")
        st.executemany("INSERT INTO action VALUES (?,?,?,?,?,?,NULL)", best.values())
        # NORMALIZE
        st.execute("UPDATE action SET state='aborted' WHERE state='claimed'")
        st.execute("UPDATE action SET state='quarantined', providerOutcome='unknown' WHERE kind='reset' AND state='dispatched'")
        st.execute("UPDATE action SET state='unknown' WHERE kind='wake' AND state='dispatched'")
    # pre-load check 1 and 2 (the parts this model has)
    assert st.execute("SELECT count(*) FROM action WHERE state IN ('claimed','dispatched')").fetchone()[0] == 0
    assert st.execute("SELECT count(*) FROM (SELECT id FROM action GROUP BY id HAVING count(*)>1)").fetchone()[0] == 0
    d_stage = digest(st)
    new = sqlite3.connect(":memory:"); new.executescript(LIVE_SCHEMA)
    with new:
        new.executemany("INSERT INTO action VALUES (?,?,?,?,?,?)",
                        st.execute("SELECT id,kind,identity,state,providerOutcome,updatedAt FROM action ORDER BY id"))
    assert digest(new) == d_stage
    return new.execute("SELECT id,state,providerOutcome FROM action ORDER BY id").fetchall()


print("sqlite", sqlite3.sqlite_version)
print("raw union of K and L into the constrained schema:", raw_union())
print("transform-then-load result:", transform_then_load())
