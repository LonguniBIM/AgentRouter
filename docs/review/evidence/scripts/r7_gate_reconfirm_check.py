"""In-memory design check for SPEC 5.1 §6.7 NORMALIZE gate rule and pre-load check 5 (bounded round 7).

Models `action` (wake rows) and `wake_gate` only. Not application code; touches no real database.
Run: python -I r7_gate_reconfirm_check.py
"""
import sqlite3

STAGE = """
CREATE TABLE action (id TEXT, kind TEXT, unit TEXT, state TEXT);
CREATE TABLE wake_gate (unit TEXT, state TEXT, suspendReason TEXT);
"""
CHECK5 = """SELECT g.unit FROM wake_gate g WHERE g.state <> 'suspended'
            AND EXISTS (SELECT 1 FROM action a WHERE a.kind='wake' AND a.unit=g.unit AND a.state='unknown')"""

# Readable-complete merge result for the reviewer's sequence:
# wake unknown -> W8 re-enable (gate open) -> backup K -> later L, no further wake.
ACTIONS = [("w1", "wake", "U", "unknown"), ("w2", "wake", "V", "done"), ("w3", "wake", "V", "aborted")]
GATES = [("U", "open", None), ("V", "open", None)]


def run(apply_r7_rule):
    db = sqlite3.connect(":memory:"); db.executescript(STAGE)
    db.executemany("INSERT INTO action VALUES (?,?,?,?)", ACTIONS)
    db.executemany("INSERT INTO wake_gate VALUES (?,?,?)", GATES)
    # NORMALIZE, action rows first (no claimed/dispatched rows in this fixture)
    db.execute("UPDATE action SET state='aborted' WHERE state='claimed'")
    db.execute("UPDATE action SET state='unknown' WHERE kind='wake' AND state='dispatched'")
    if apply_r7_rule:  # gate rows last
        db.execute("""UPDATE wake_gate SET state='suspended', suspendReason='recovery_reconfirm'
                      WHERE state <> 'suspended' AND unit IN
                      (SELECT unit FROM action WHERE kind='wake' AND state='unknown')""")
    failing = [r[0] for r in db.execute(CHECK5)]
    return failing, db.execute("SELECT * FROM wake_gate ORDER BY unit").fetchall(), \
        db.execute("SELECT * FROM action ORDER BY id").fetchall()


print("sqlite", sqlite3.sqlite_version)
f, g, a = run(False)
print("S6 rules (no gate rule): check 5 failing units =", f, "-> R7a blocked")
f, g, a = run(True)
print("S7 rules: check 5 failing units =", f)
print("  gates  :", g)
print("  actions:", a, "(unchanged)")
