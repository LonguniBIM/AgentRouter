"""A11 revision 4: small exhaustive models of the four rules changed after final round 2.

Pure in-memory models of SPEC 5.12 sections 5.10 and 6.7: no file, account or CLI is touched.
Each one also runs the rule of revision 3, to show that the model can see the defect.
"""
import hashlib
import itertools

A = ("codex", "acc1", "hA", "n1")          # what a correct mark of this deletion says
B = ("codex", "acc1", "hB", "n1")          # another owner, the same id and number


# --- 1. DR-001: purge with a restart after every step ----------------------------------------
# disk = (deleting, purging). deleting: None or an owner. purging: None or
# (mark, login, other); mark: None, "tmp" or a tuple; login: None or (owner, intact).
def purge_r3(disk):
    d, p = disk
    if p is not None:
        return (d, None), [p]              # the exact suffix is enough
    if d == "hA":
        return (None, (None, ("hA", True), False)), []
    return disk, []


def purge_r4(disk):
    """One step. Returns the new disk and what was destroyed."""
    d, p = disk
    if p is None:
        return ((d, (None, None, False)), []) if d == "hA" else (disk, [])
    mark, login, other = p
    if other or (d is not None and login is not None):
        return disk, []
    if mark in (None, "tmp"):
        if login is not None:
            return disk, []
        if d == "hA":
            return (d, ("tmp" if mark is None else A, None, False)), []
        return ((d, None), []) if d is None and mark is None else (disk, [])
    if mark != A:
        return disk, []
    if login is None:
        if d == "hA":
            return (None, (A, (d, True), False)), []
        return ((None, (None, None, False)), []) if d is None else (disk, [])
    if login[1]:                           # the recursive delete can stop half-way
        return (d, (A, (login[0], False), False)), [("login", login[0])]
    return (d, (A, None, False)), [("login", login[0])]


def purges():
    marks = [None, "tmp", A, B, ("codex", "acc1", "hA", "n2"), ("agy", "acc1", "hA", "n1"), "malformed"]
    logins = [None, ("hA", True), ("hA", False), ("hB", True), ("?", True)]
    pre = [None] + list(itertools.product(marks, logins, (False, True)))
    out = {}
    for name, rule in (("revision 3", purge_r3), ("revision 4", purge_r4)):
        cases, bad, stuck = 0, 0, 0
        for d, p in itertools.product((None, "hA", "hB"), pre):
            # Reachable by this app alone, or put there by something else?
            own = p is None or (not p[2] and (
                (p[0] in (None, "tmp") and p[1] is None) or
                (p[0] == A and (p[1] is None or (p[1][0] == "hA" and d is None)))))
            if p is not None and p[0] == A and p[1] is not None and p[1][0] != "hA":
                continue                   # a forged proof is out of scope (SPEC 5.4)
            cases += 1
            disk, seen = (d, p), 0
            while seen < 20:               # each round is also a restart: the rule has no memory
                new, gone = rule(disk)
                if gone and not own:
                    bad += 1
                    break
                if new == disk:
                    break
                disk, seen = new, seen + 1
            if own and d in (None, "hA") and disk != (None, None) and p != ("tmp", None, False):
                stuck += 1
        out[name] = (cases, bad, stuck)
    return out


# --- 2. DR-004: derived ids -------------------------------------------------------------------
def derive(rec, old, h, k):
    base = f"{rec}|{old}|{h}" + ("" if k is None else f"|{k}")
    return "codex-acc1-" + hashlib.sha256(base.encode()).hexdigest()[:16]


def allocate(rows, taken, names, rev):
    given = {}
    for old, h in (sorted(rows) if rev == 4 else rows):
        if rev == 3:
            given[(old, h)] = derive("r", old, h, None)
            continue
        for k in range(100):
            c = derive("r", old, h, k)
            if c not in taken and c not in given.values() and not any(
                    n.lower().startswith(c.lower()) for n in names):
                given[(old, h)] = c
                break
        else:
            return "blocked"
    return given


def ids():
    out = {}
    rows = [("codex-acc1", "hA"), ("codex-acc1", "hB"), ("codex-acc2", "hC")]
    for rev in (3, 4):
        first = [derive("r", o, h, None if rev == 3 else 0) for o, h in rows]
        places = ["free", "row", "folder", "stage", "purge", "file upper case"]
        cases = bad = 0
        for combo in itertools.product(places, repeat=3):
            taken = {c for c, p in zip(first, combo) if p == "row"}
            suffix = {"folder": "", "stage": ".deleting-n", "purge": ".purging-n"}
            names = [c + suffix[p] for c, p in zip(first, combo) if p in suffix]
            names += [c.upper() for c, p in zip(first, combo) if p == "file upper case"]
            res = [allocate(list(o), taken, names, rev) for o in itertools.permutations(rows)]
            cases += 1
            g = res[0]
            bad += any(r != g for r in res) or len(set(g.values())) != 3 or any(
                c in taken or any(n.lower().startswith(c) for n in names) for c in g.values())
        out[f"revision {rev}"] = (cases, bad)
    full = [derive("r", *rows[0], k) for k in range(100)]
    out["100 taken"] = allocate(rows, set(full), [], 4)
    return out


# --- 3. DR-005: combining gates and the one-row guard -----------------------------------------
REASONS = ["unresolved_outcome", "provider_contradiction", "ineffective",
           "recovery_in_flight", "recovery_reconfirm", "recovery_incomplete"]
# gate = (state, reason, end, boot, tick), minutes
GATES = [("open", None, None, None, None), ("suspended", "ineffective", None, None, None),
         ("suspended", "recovery_reconfirm", 300, "B1", 0)]
GATES += [("blocked", None, e, b, t) for e in (300, 301, 590, 700)
          for b, t in (("B1", 0), ("B1", 180), ("B2", 0), ("B2", 180), (None, None))]


def strict_r3(gs):
    rank = {"open": 0, "blocked": 1, "suspended": 2}
    return max(gs, key=lambda g: (rank[g[0]], -REASONS.index(g[1]) if g[1] else 0, g[2] or 0))


def covers(x, y):
    if x[2:] == y[2:]:
        return True
    return x[2] >= y[2] + 290 and not (x[3] == y[3] and x[4] < y[4])


def combine_r4(gs):
    why = [g[1] for g in gs if g[0] == "suspended"]
    why += ["recovery_reconfirm" for g in gs if g[0] == "blocked" and g[3] is None]
    if why:
        return ("suspended", min(why, key=REASONS.index))
    blocked = [g for g in gs if g[0] == "blocked"]
    if not blocked:
        return ("open", None)
    top = [x for x in blocked if all(covers(x, y) for y in blocked)]
    return top[0] if top else ("suspended", "recovery_reconfirm")


def g6(g, now, boot, tick):
    """Would an idle report open this gate? (SPEC 5.6 G6 and W7)"""
    if g[0] != "blocked":
        return g[0] == "open"
    return now >= g[2] and not (g[3] == boot and tick - g[4] < 290)


def gates():
    out = {}
    for name, rule in (("revision 3", strict_r3), ("revision 4", combine_r4)):
        cases = order = early = 0
        for n in (2, 3):
            for gs in itertools.combinations_with_replacement(GATES, n):
                cases += 1
                res = {rule(list(p)) for p in itertools.permutations(gs)}
                order += len(res) > 1
                hit = False
                for r, now, boot, tick in itertools.product(
                        res, (300, 301, 590, 700), ("B1", "B2", "B3"), (120, 300, 400, 480)):
                    r = tuple(r) + (None,) * (5 - len(r))
                    if not g6(r, now, boot, tick):
                        continue
                    for g in gs:
                        older = g[0] == "blocked" and r[0] == "blocked" and g[3] is not None and r[2] >= g[2] + 290
                        if g[0] == "blocked" and g[3] is None:
                            hit = True     # nothing proves when it was sent
                        elif not older and not g6(g, now, boot, tick):
                            hit = True
                early += hit
        out[name] = (cases, order, early)
    return out


def one_row(rev, depth):
    """Live gate and the gates left under deleted ids, through the runtime transitions."""
    bad, todo, seen, n = set(), [((None, ()), ())], set(), 0
    for _ in range(depth):
        nxt = []
        for (live, dead), path in todo:
            moves = []
            if live is None:
                if rev == 4:
                    moves.append(("add", (dead[0] if dead else "open", ())))
                else:
                    moves.append(("add", (max(dead, key=["open", "blocked", "suspended"].index) if dead else "open", dead)))
            else:
                moves.append(("delete", (None, dead + (live,))))
                if live == "open":
                    moves += [("done", ("blocked", dead)), ("unknown", ("suspended", dead))]
                if live == "blocked":
                    moves += [("G7", ("suspended", dead)),
                              ("G6", ("open", tuple("open" if g == "blocked" else g for g in dead) if rev == 3 else dead))]
                if live == "suspended":
                    moves.append(("W8", ("open", tuple("open" if g == "suspended" else g for g in dead) if rev == 3 else dead)))
            for op, s in moves:
                n += 1
                if len(s[1]) + (s[0] is not None) > 1 and rev == 4:
                    bad.add("two rows of one key")
                if s[0] == "open" and any(g != "open" for g in s[1]):
                    bad.add("live gate open while a stricter one of the key remains: " + " > ".join(path + (op,))
                            if not any(b.startswith("live gate open") for b in bad) else "")
                if s not in seen and len(s[1]) < 4:
                    seen.add(s)
                    nxt.append((s, path + (op,)))
        todo = nxt
    return n, sorted(b for b in bad if b)


# --- 4. DR-006: an old build started at any point of the upgrade ----------------------------
def upgrade(rev):
    """v0.2.1 stops after each step; then v0.2.0 runs activate; what does `done` stand for?"""
    out = []
    for stop in range(1, 9):
        schema, bin_, fmt = (11 if stop >= 6 else 10), ("new" if stop >= 7 else "old"), (1 if rev == 3 else 2)
        done = stop == 8
        old_can_read = fmt == 1            # C15: an unknown kind is an error everywhere
        old_can_write = schema == 10       # min_writer_minor
        if old_can_read and old_can_write and not done:
            done, bin_ = True, "new"       # it resumes and finishes without a migration
        if done and (schema != 11 or bin_ != "new"):
            out.append(stop)
    return out


if __name__ == "__main__":
    for k, (n, b, s) in purges().items():
        print(f"purge, {k}: {n} start states, {b} destroy something unproven, {s} leave an undisturbed purge unfinished")
    for k, v in ids().items():
        print(f"derived ids, {k}: " + (v if isinstance(v, str) else f"{v[0]} cases, {v[1]} with a taken, repeated or order-dependent id"))
    for k, (n, o, e) in gates().items():
        print(f"combining gates, {k}: {n} sets, {o} depend on the order, {e} can open too early")
    for rev in (3, 4):
        n, b = one_row(rev, 9)
        print(f"one key at run time, revision {rev}: {n} steps, {len(b)} kinds of violation", *b, sep="\n  ")
    for rev in (3, 4):
        print(f"upgrade, revision {rev}: false completion after a stop at step", upgrade(rev) or "none")
