"""A11 revision 5: takeover of a recovery that v0.2.0 began (SPEC 5.12 section 6.7).

Pure in-memory model: no file, account or CLI is touched. The old recovery is stopped at each
point, then v0.2.1 takes over by the rule of revision 4 or 5 and is stopped after every write.
Fixture: one id stands for identity A in backup K and for B in the lost state L; g2 is B's.
"""
import copy
import itertools

STEPS = ["R1", "R2", "R3", "R4", "R5", "R6", "R7a", "R7b", "R8", "R9", "R10"]
at = STEPS.index
K = {"rows": {("acc1", "A")}, "schema": 10}
L = {"rows": {("acc1", "B")}, "schema": 10}


def merge(choice, rules):
    src = {"a": K["rows"] | L["rows"], "b": K["rows"], "c": set()}[choice]
    if rules == "old" and choice == "a":
        rows, bound = {("acc1", "A")}, "g2"        # A's row next to B's promoted generation
    elif choice == "a":
        rows, bound = {(f"new-{i}", i) for _, i in src}, None   # split, neither folder is proven
    else:
        rows, bound = set(src), None
    return {"rows": rows, "bound": bound, "rules": rules, "schema": 10 if rules == "old" else 11,
            "edited": False}


# Where v0.2.0 can stop: (name, recorded step, live database, may have been written to)
POINTS = [("after R3", "R3", "lost"), ("after R4", "R4", None), ("after R6", "R6", None),
          ("after R7a", "R7a", None), ("after R7b", "R7b", None),
          ("(i) renamed, R8 not recorded", "R7b", "built"), ("(ii) after R8", "R8", "built"),
          ("(iii) during R9", "R8", "edited"), ("(iii) after R9", "R9", "edited"),
          ("(iv) R10, meta ok, journal not done", "R9", "edited"),
          ("a state that no build made", "R7b", "foreign")]


def start(point, choice, lost, k):
    _, step, live = point
    old = merge(choice, "old")
    db = {None: None, "lost": {"original": True}, "built": old,
          "edited": dict(old, edited=True), "foreign": {"rows": {("x", "X")}, "foreign": True}}[live]
    return {"fmt": 1, "state": "in_progress", "step": step, "choice": choice, "live": db,
            "built": old if at(step) >= at("R7b") else None, "lost": lost, "k": k,
            "aside": None, "takeover": None}


def r4(s):
    s = copy.deepcopy(s)
    s["fmt"] = 2
    if at(s["step"]) < at("R8"):
        s["built"], s["step"] = None, min(s["step"], "R6", key=at)
        if s["live"] is not None and "original" not in s["live"]:
            s["state"] = "blocked"                 # not the file that the new R7b builds
            yield s
            return
        s["live"] = merge(s["choice"], "new")
    else:
        s["live"]["schema"] = 11                   # R9 of revision 4: numbers only
    s["state"] = "done"
    yield s


def r5(s):
    """Yields the state after every write; each one is also a possible crash."""
    s = copy.deepcopy(s)
    if s["fmt"] == 1:
        if at(s["step"]) < at("R4"):
            s.update(fmt=2, live=None, step="R4", takeover="closed")
        else:
            s.update(fmt=2, step="R4", built=None, takeover="open")
        yield copy.deepcopy(s)
    if s["takeover"] == "open":
        if not s["lost"]:
            s["state"] = "blocked"
            yield s
            return
        if not s["k"] and s["choice"] in ("a", "b"):
            s["choice"] = None
            yield copy.deepcopy(s)
        if s["live"] is not None and s["aside"] is None:
            s["aside"] = copy.deepcopy(s["live"])
            yield copy.deepcopy(s)
        if s["live"] is not None:
            assert s["aside"] == s["live"]
            s["live"] = None
            yield copy.deepcopy(s)
        s["takeover"] = "closed"
        yield copy.deepcopy(s)
    if at(s["step"]) < at("R7b"):
        s["choice"] = s["choice"] or "c"           # R6 asks; the user picks again
        s["built"], s["step"] = merge(s["choice"], "new"), "R7b"
        yield copy.deepcopy(s)
    if at(s["step"]) < at("R8"):
        if s["live"] is None:
            s["live"] = copy.deepcopy(s["built"])
            yield copy.deepcopy(s)                 # renamed, not recorded
        s["step"] = "R8"
        yield copy.deepcopy(s)
    if s["state"] != "done":
        assert s["live"]["rules"] == "new" and s["takeover"] == "closed"
        s["state"] = "done"
        yield s


def judge(begin, end):
    why = []
    if end["state"] == "done":
        live = end["live"]
        if live.get("rules") != "new":
            why.append("done with a database of the old rules")
        if live.get("bound"):
            why.append("a card is bound to another identity's generation")
        if end["choice"] == "a" and {i for _, i in live["rows"]} != {"A", "B"}:
            why.append("an identity is lost")
        old = begin["live"]
        if old is not None and "original" not in old and end["aside"] != old and live is not old:
            if end["fmt"] == 2 and live.get("rules") == "new":
                why.append("the old database is not kept")
    elif begin["live"] is not None and "original" not in begin["live"] and end["live"] != begin["live"]:
        why.append("blocked, but the live state was changed")
    return why


def run(rule, crashes):
    n, blocked, bad = 0, 0, {}
    for point, choice, lost, k in itertools.product(POINTS, "abc", (True, False), (True, False)):
        if not lost and at(point[1]) < at("R4"):
            continue
        begin = start(point, choice, lost, k)
        todo, seen = [begin], []
        while todo:
            s = todo.pop()
            writes = list(rule(s))
            for i, w in enumerate(writes):
                assert w["fmt"] == 2                # v0.2.0 is fenced from the first write on
                if crashes and i < len(writes) - 1 and w not in seen:
                    seen.append(w)
                    todo.append(w)
            n += 1
            end = writes[-1]
            blocked += end["state"] == "blocked"
            for w in judge(begin, end):
                bad.setdefault(w, set()).add(point[0])
    return n, blocked, bad


if __name__ == "__main__":
    for name, rule, crashes in (("revision 4", r4, False), ("revision 5", r5, True)):
        n, b, bad = run(rule, crashes)
        print(f"{name}: {n} runs, {b} blocked, {len(bad)} kinds of violation")
        for w, p in bad.items():
            print(f"  {w}: {sorted(p)}")
