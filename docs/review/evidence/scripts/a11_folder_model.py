"""A11 folder protocol: exhaustive in-memory design model. Not application code; touches no files.

State: the catalog row of one id (None / "live" / "deleted") and the folders on disk, each a set of facts.
For every crash point of Add and Delete, and every database that a recovery can load afterwards, run the
start-up rules twice and check:
  I1  a login whose row was ever committed is erased only if its deletion was committed
  I2  running the start-up rules twice equals running them once
  I3  without a state loss, the account ends complete or fully deleted
Usage: python a11_folder_model.py
"""
import copy


def add_r1():      # mark removed after the commit
    return [("disk", "id", {"mark"}), ("login",), ("row", "live"), ("unmark",)]


def add_r2():      # mark renamed away before the commit
    return [("disk", "id", {"mark"}), ("login",), ("unmark",), ("row", "live")]


DELETE = [("stage",), ("row", "deleted"), ("purge",)]


def step(s, op):
    k = op[0]
    if k == "disk":
        s["disk"][op[1]] = set(op[2])
    elif k == "login":
        s["disk"]["id"].add("login")
    elif k == "unmark":
        s["disk"]["id"].discard("mark")
    elif k == "row":
        s["row"] = op[1]
        s["ever"].add(op[1])
        s["backups"].append(op[1])
    elif k == "stage":
        s["disk"]["staged"] = s["disk"].pop("id")
    elif k == "purge":
        s["disk"].pop("staged", None)


def start_r1(s):
    d = s["disk"]
    if "id" in d and "mark" in d["id"]:
        if s["row"]:
            d["id"].discard("mark")
        else:
            d.pop("id")
    if "staged" in d:
        if s["row"] == "live" and "id" not in d:
            d["id"] = d.pop("staged")
        elif s["row"] != "live":
            d.pop("staged")


def start_r2(s):
    d = s["disk"]
    if "id" in d and "mark" in d["id"] and s["row"] is None:
        d.pop("id")
    if "staged" in d:
        if s["row"] == "live" and "id" not in d:
            d["id"] = d.pop("staged")
        elif s["row"] == "deleted":
            d.pop("staged")


def run(name, add, start):
    cases, bad = 0, []
    ops = add() + DELETE
    for crash in range(len(ops) + 1):
        s = {"row": None, "disk": {}, "ever": set(), "backups": [None]}
        for op in ops[:crash]:
            step(s, op)
        # The loaded database: intact, or any earlier committed state (older backup), or empty (None).
        for loss, row in [(False, s["row"])] + [(True, b) for b in set(s["backups"])]:
            t = copy.deepcopy(s)
            t["row"] = row
            had = any("login" in f for f in t["disk"].values())
            start(t)
            once = copy.deepcopy(t)
            start(t)
            cases += 1
            left = any("login" in f for f in t["disk"].values())
            where = f"crash after step {crash} {ops[crash - 1] if crash else ''}, loaded row {row}"
            if had and not left and "live" in s["ever"] and "deleted" not in s["ever"]:
                bad.append(f"I1 committed login erased: {where}")
            if t["disk"] != once["disk"]:
                bad.append(f"I2 not idempotent: {where}")
            if not loss and "live" in s["ever"]:
                ok = (row == "live" and "id" in t["disk"] and "staged" not in t["disk"]) or \
                     (row == "deleted" and not t["disk"])
                if not ok:
                    bad.append(f"I3 neither complete nor deleted: {where}")
    print(f"{name}: {cases} cases, {len(bad)} violations")
    for b in bad:
        print("   ", b)


run("revision 1", add_r1, start_r1)
run("revision 2", add_r2, start_r2)
