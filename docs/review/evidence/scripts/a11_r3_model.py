"""A11 revision 3: exhaustive models of the folder rules and of the wake guard.

Pure in-memory models: no file, no account and no CLI is touched. They compare the
rules of revision 2 with those of revision 3 (SPEC 5.12 sections 5.6, 5.10 and 6.7).
"""
import itertools

# --- 1. Reconciliation of login folders ---------------------------------------------------
# A folder is (lineage, marked, intact). `lineage` is the truth; a rule may only use the mark.
ROWS = {
    "none": None,
    "live A": ("live", "managed", "A", None),
    "live B": ("live", "managed", "B", None),
    "live registered A": ("live", "external", "A", None),
    "deleted A n1": ("deleted", "managed", "A", "n1"),
    "deleted A n2": ("deleted", "managed", "A", "n2"),
    "deleted registered A": ("deleted", "external", "A", None),
}
HOME = {"missing": None, "A": ("A", True, True), "B": ("B", True, True), "B unmarked": ("B", False, True)}
STAGE = {"missing": None}
for lin in "AB":
    for marked in (True, False):
        STAGE[f"deleting {lin} {'marked' if marked else 'unmarked'}"] = ("deleting", "n1", (lin, marked, True))
STAGE["purging A partial"] = ("purging", "n1", ("A", False, False))


def r2(row, home, stage):
    """Revision 2: one stage name, no ownership proof; a half purge keeps the same name."""
    if stage is None or row is None:
        return home, stage, []
    state = row[0]
    if state == "live":
        return (stage[2], None, []) if home is None else (home, stage, [])
    return home, None, [stage[2]]


def r3(row, home, stage):
    if stage is None or row is None or row[1] != "managed":
        return home, stage, []
    phase, nonce, folder = stage
    owned = folder[1] and folder[0] == row[2]
    if row[0] == "live":
        if phase == "deleting" and owned and home is None:
            return folder, None, []
        return home, stage, []
    if nonce == row[3] and (phase == "purging" or owned):
        return home, None, [folder]
    return home, stage, []


def folders(rule):
    n, bad = 0, []
    for (rn, row), (hn, home), (sn, stage) in itertools.product(ROWS.items(), HOME.items(), STAGE.items()):
        n += 1
        h, s, gone = rule(row, home, stage)
        why = []
        for f in gone:
            if not (row and row[0] == "deleted" and row[1] == "managed" and f[0] == row[2]
                    and stage[1] == row[3]):
                why.append("deletes a folder that this deletion did not stage")
        if h is not None and h != home:
            if not h[2]:
                why.append("puts a partly deleted folder back into service")
            if h[0] != row[2] or row[1] != "managed":
                why.append("gives a card another login's folder")
        if rule(row, h, s)[:2] != (h, s):
            why.append("not idempotent")
        if row and row[0] == "deleted" and row[3] == "n1" and s is not None and (
                stage[0] == "purging" or stage[2] == ("A", True, True)):
            why.append("leaves its own staged folder behind")
        bad += [(rn, hn, sn, w) for w in why]
    return n, bad


# --- 2. The wake guard of one key (provider, identity, group) -------------------------------
# Database: rows = ((live?, state, horizon), ...), oldest first; unknown wake row; withheld.
# Truth: `pause` = a request with an unknown effect not yet accepted by W8;
#        `horizon` = a provider window still running.
OPS = ["add", "delete", "unknown", "done", "tick", "w8", "backup", "merge", "k_only", "ack"]
RANK = {"open": 0, "blocked": 1, "suspended": 2}


def strict(gs):
    return max(gs, key=lambda g: (RANK[g[0]], g[1]))


def create(db, rev):
    rows, unknown, withheld = db
    gates = [(s, h) for _, s, h in rows]
    if rev == 2:
        if gates:
            return gates[-1]
        return ("suspended", 0) if withheld or unknown else ("open", 0)
    g = strict(gates) if gates else (("suspended", 0) if unknown else ("open", 0))
    return ("suspended", g[1]) if withheld else g


def step(db, k, truth, op, rev):
    rows, unknown, withheld = db
    pause, horizon = truth
    live = [i for i, r in enumerate(rows) if r[0]]
    cur = rows[live[0]] if live else None
    put = lambda s, h: rows[:-1] + ((True, s, h),)
    if op == "add" and not live:
        s, h = create(db, rev)
        return (rows + ((True, s, h),), unknown, withheld), k, truth
    if op == "delete" and live:
        return (rows[:-1] + ((False,) + cur[1:],), unknown, withheld), k, truth
    if op == "unknown" and live and cur[1] == "open":
        return (put("suspended", 0), True, withheld), k, (True, horizon)
    if op == "done" and live and cur[1] == "open":
        return (put("blocked", 1), unknown, withheld), k, (pause, 1)
    if op == "tick" and horizon:  # the provider's window ends and G6 runs on a live gate
        new = rows
        if live and cur[1] == "blocked":
            new = put("open", 0)
            if rev == 3:
                new = tuple((l, "open", 0) if s == "blocked" else (l, s, h) for l, s, h in new)
        return (new, unknown, withheld), k, (pause, 0)
    if op == "w8" and live and cur[1] == "suspended":
        new = put("open", 0)
        if rev == 3:
            new = tuple((l, "open", 0) if s == "suspended" else (l, s, h) for l, s, h in new)
        # W8 accepts every earlier risk of this key, a running window included.
        return (new, unknown, withheld), k, (False, 0)
    if op == "backup" and k is None:
        return db, db, truth
    if op in ("merge", "k_only") and k is not None:
        src = [k] + ([db] if op == "merge" else [])
        # Same ids in both sources: the longer list is the newer; a deleted row wins.
        n = max(len(s[0]) for s in src)
        merged = []
        for i in range(n):
            have = [s[0][i] for s in src if len(s[0]) > i]
            merged.append((all(r[0] for r in have),) + strict([(r[1], r[2]) for r in have]))
        unk = any(s[1] for s in src)
        if op == "k_only":
            merged = [(l, "suspended", h) for l, _, h in merged]
        elif rev == 3 and merged:
            g = ("suspended", 0) if unk else strict([(s, h) for _, s, h in merged])
            merged = [(l,) + g for l, _, _ in merged]
        elif unk:
            merged = [(l, "suspended", h) for l, _, h in merged]
        return (tuple(merged), unk, any(s[2] for s in src) or op == "k_only"), None, truth
    if op == "ack" and withheld:
        # The user accepts that earlier outcomes are unknown; paused gates stay paused.
        return (rows, unknown, False), k, truth if rows else (False, 0)
    return None


def guard(rev, depth):
    seen, bad, n = set(), {}, 0
    todo = [((((), False, False), None, (False, 0)), ())]
    while todo:
        nxt = []
        for (db, k, truth), path in todo:
            for op in OPS:
                r = step(db, k, truth, op, rev)
                if r is None:
                    continue
                n += 1
                rows, _, withheld = r[0]
                if rows and rows[-1][0] and rows[-1][1] == "open":
                    if r[2][0] or r[2][1]:
                        bad.setdefault("an open gate although a guard is due", path + (op,))
                    if op == "add" and withheld:
                        bad.setdefault("a new open gate while history is incomplete", path + (op,))
                if r not in seen:
                    seen.add(r)
                    nxt.append((r, path + (op,)))
        depth -= 1
        if depth == 0:
            break
        todo = nxt
    return n, len(seen), bad


if __name__ == "__main__":
    for name, rule in (("revision 2", r2), ("revision 3", r3)):
        n, bad = folders(rule)
        print(f"folders, {name}: {n} cases, {len(bad)} violations")
        for w in sorted({b[3] for b in bad}):
            ex = next(b for b in bad if b[3] == w)
            print(f"  {sum(b[3] == w for b in bad)} x {w}; e.g. row={ex[0]}, <id>={ex[1]}, stage={ex[2]}")
    for rev in (2, 3):
        n, states, bad = guard(rev, 9)
        print(f"wake guard, revision {rev}: {n} steps, {states} states, {len(bad)} kinds of violation")
        for w, p in bad.items():
            print(f"  {w}: {' > '.join(p)}")
