"""A11 revision 6: the takeover rules of SPEC 5.12 section 6.7, run on files.

A prototype of the rules, not application code. It works only in new temporary folders or in
memory, with small texts in place of the databases. Every scenario runs once on real files. In
memory, each one is also stopped before every write (a copy also half-way) and resumed. Both use
the same rules: only the path class differs. A scenario is a point at which v0.2.0 can have
stopped, a choice, the backups that are left, the damage to the evidence, and the user's answer.
"""
import fnmatch
import hashlib
import itertools
import json
import multiprocessing
import os
import pathlib
import shutil
import sys
import tempfile

TRIO = ["state.db", "state.db-wal", "state.db-shm"]
CLEAR = ["state.db-shm", "state.db-wal", "state.db"]
STEPS = ["R1", "R2", "R3", "R4", "R5", "R6", "R7a", "R7b", "R8", "R9", "R10"]
at = STEPS.index


class Crash(Exception):
    pass


class Stuck(Exception):
    """A step fails and offers no way on."""


class Mem:
    """The part of pathlib.Path that this script uses, on a dictionary {path: bytes}."""

    def __init__(self, store, path=""):
        self.s, self.p, self.name = store, path, path.rsplit("/", 1)[-1]

    def __truediv__(self, x):
        return Mem(self.s, f"{self.p}/{x}")

    @property
    def parent(self):
        return Mem(self.s, self.p.rsplit("/", 1)[0])

    def with_name(self, x):
        return self.parent / x

    def under(self):
        return [k for k in self.s if k.startswith(self.p + "/")]

    def is_file(self):
        return self.p in self.s

    def is_dir(self):
        return bool(self.under())

    def exists(self):
        return self.is_file() or self.is_dir()

    def mkdir(self, **_):
        pass

    def read_bytes(self):
        return self.s[self.p]

    def read_text(self):
        return self.s[self.p].decode()

    def write_bytes(self, b):
        self.s[self.p] = b

    def write_text(self, x):
        self.s[self.p] = x.encode()

    def unlink(self):
        del self.s[self.p]

    def iterdir(self):
        return [Mem(self.s, k) for k in self.under()]

    def glob(self, pattern):
        return [Mem(self.s, k) for k in self.under() if fnmatch.fnmatch(k[len(self.p) + 1:], pattern)]


def move(a, b):
    if isinstance(a, Mem):
        b.s[b.p] = a.s.pop(a.p)
    else:
        os.replace(a, b)


def remove_tree(p):
    if isinstance(p, Mem):
        for k in p.under():
            del p.s[k]
    else:
        shutil.rmtree(p)


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest() if p.is_file() else None


def ids(text):
    return set(json.loads(text)["ids"])


class App:
    def __init__(self, root, rev, crash_at, user):
        self.r, self.rev, self.left, self.user = root, rev, crash_at, user
        self.f = root / "recovery" / "x"
        self.offers = []

    # every write goes through here
    def tick(self):
        if self.left is not None:
            if self.left == 0:
                raise Crash
            self.left -= 1

    def journal(self):
        return json.loads((self.r / "activation.json").read_text())

    def save(self, j):
        self.tick()
        tmp = self.r / "activation.tmp"
        tmp.write_text(json.dumps(j))
        move(tmp, self.r / "activation.json")

    def copy(self, a, b):
        b.parent.mkdir(parents=True, exist_ok=True)
        part = b.with_name(b.name + ".part")
        data = a.read_bytes()
        self.tick()
        part.write_bytes(data[: len(data) // 2])
        self.tick()
        part.write_bytes(data)
        self.tick()
        move(part, b)

    def drop(self, p):
        if p.is_dir():
            self.tick()
            remove_tree(p)
        elif p.exists():
            self.tick()
            p.unlink()

    def live(self):
        return {n: sha(self.r / n) for n in TRIO if (self.r / n).exists()}

    def missing(self, j):
        if j.get("excludeL"):
            return []
        return [{"name": n, "reason": "changed" if (self.f / "lost" / n).exists() else "missing"}
                for n, h in j["manifest"].items() if sha(self.f / "lost" / n) != h]

    def block_evidence(self, j, files):
        if j.get("takeover", {}).get("state") != "open":
            j["takeover"] = {"fromStep": j["step"], "live": self.live(), "to": None, "cleared": [], "state": "open"}
        j.update(state="blocked", step="R4", files=files)
        self.save(j)

    def run(self):
        j = self.journal()
        if j["fmt"] == 1:                                     # point 1, after the click
            late = at(j["step"]) >= at("R3")
            j["fmt"] = 2
            old = j.pop("built", None)
            j.pop("transformed", None)
            if late:
                j["takeover"] = {"fromStep": j["step"], "oldBuilt": old, "live": self.live(),
                                 "to": None, "cleared": [], "state": "open"}
                j["step"] = "R4"
            self.save(j)
        while j["state"] != "done":
            if j["state"] == "blocked":
                what = self.user(self, j)
                if what == "stay":
                    return j
                if what == "without":
                    j["classification"] = "unreadable"
                    if self.rev == 6:
                        j["excludeL"] = j["files"]
                        if j.get("choice") == "a":
                            j["choice"] = None
                    else:
                        j["choice"] = None
                        j["said_without"] = True
                j["state"] = "in_progress"
                self.save(j)
            if j.get("takeover", {}).get("state") == "open":
                self.takeover(j)
            elif at(j["step"]) < at("R3"):
                raise AssertionError("not in this prototype")
            else:
                self.recover(j)
        return j

    def takeover(self, j):
        t = j["takeover"]
        bad = [] if j.get("said_without") else self.missing(j)       # point 2
        if bad:
            return self.block_evidence(j, bad)
        if j.get("choice") in ("a", "b") and sha(self.f / "k.db") != j["kSha"]:
            if sha(self.r / "backups" / "K") == j["kSha"]:
                self.copy(self.r / "backups" / "K", self.f / "k.db")
            else:
                j["choice"] = None
                self.save(j)
        if t["live"] and t["to"] is None:                             # point 3
            k = next(i for i in itertools.count(1) if not (self.f / f"promoted-{i}").exists())
            t["to"] = f"promoted-{k}"
            self.save(j)
        for n, h in t["live"].items():
            if sha(self.f / t["to"] / n) != h:
                assert sha(self.r / n) == h
                self.copy(self.r / n, self.f / t["to"] / n)
        for n in CLEAR:
            if n in t["live"] and n not in t["cleared"]:
                if (self.r / n).exists():
                    assert sha(self.r / n) == t["live"][n] == sha(self.f / t["to"] / n)
                    self.drop(self.r / n)
                t["cleared"].append(n)
                self.save(j)
        for n in ("work", "stage.db", "new.db"):                      # point 4
            self.drop(self.f / n)
        t["state"], j["step"] = "closed", "R4"
        self.save(j)

    def recover(self, j):
        step = at(j["step"])
        if step < at("R5"):
            self.user(self, None)                                      # evidence can vanish here
            self.drop(self.f / "work")
            if j.get("excludeL"):
                j["classification"] = "unreadable"
            else:
                bad = self.missing(j)
                if self.rev == 6 and bad:
                    return self.block_evidence(j, bad)
                for n in j["manifest"]:
                    if not (self.f / "lost" / n).exists():
                        raise Stuck("R5 cannot copy " + n)
                    self.copy(self.f / "lost" / n, self.f / "work" / n)
                j["classification"] = "complete"
            j["step"] = "R5"
            self.save(j)
        elif step < at("R6"):
            k = self.r / "backups" / "K"
            offer = (["a", "b"] if k.exists() else []) + ["c"]
            if j.get("excludeL"):
                offer = [c for c in offer if c != "a"]
            if not j.get("choice"):
                self.offers.append(offer)
                j["choice"] = offer[0]
                if offer[0] != "c":
                    self.copy(k, self.f / "k.db")
                    j["kSha"] = sha(self.f / "k.db")
            assert not (j["choice"] == "a" and j.get("excludeL"))
            j["step"] = "R6"
            self.save(j)
        elif step < at("R7b"):
            src = []
            if j["choice"] in ("a", "b"):
                assert sha(self.f / "k.db") == j["kSha"]
                src.append(self.f / "k.db")
            if j["choice"] == "a":
                src.append(self.f / "work" / "state.db")
            out = sorted(set().union(*[ids(p.read_text()) for p in src])) if src else []
            self.tick()
            (self.f / "new.db").write_text(json.dumps({"ids": out, "rules": "new", "schema": 101}))
            j["built"] = sha(self.f / "new.db")
            j["step"] = "R7b"
            self.save(j)
        elif step < at("R8"):
            if (self.r / "state.db").exists():
                assert sha(self.r / "state.db") == j["built"], "R8 meets another file"
            else:
                assert sha(self.f / "new.db") == j["built"]
                self.tick()
                move(self.f / "new.db", self.r / "state.db")
            j["step"] = "R8"
            self.save(j)
        else:
            d = json.loads((self.r / "state.db").read_text())
            assert d["rules"] == "new" and j["takeover"]["state"] == "closed"
            j["state"], j["step"] = "done", "R10"
            self.save(j)


POINTS = {  # recorded step of v0.2.0 -> live files that it left
    "R3, nothing deleted": ("R3", "lost"), "R3, one file deleted": ("R3", "part"),
    "R4": ("R4", None), "R6": ("R6", None), "R7b": ("R7b", None),
    "(i) renamed, R8 not recorded": ("R7b", "built"), "(ii) R8": ("R8", "built"),
    "(iii) R9": ("R9", "edited"), "a file that no build made": ("R7b", "foreign")}
DAMAGE = [None] + list(itertools.product(["state.db", "state.db-wal"], ["missing", "changed"], ["before", "late"]))


def setup(root, point, choice, kstate):
    f = root / "recovery" / "x"
    (f / "lost").mkdir(parents=True)
    (root / "backups").mkdir()
    (root / "profiles" / "g2").mkdir(parents=True)
    (root / "profiles" / "g2" / "login").write_text("B's login")
    L = {"state.db": json.dumps({"ids": ["B"], "schema": 100}), "state.db-wal": "wal of L"}
    for n, t in L.items():
        (f / "lost" / n).write_text(t)
    K = json.dumps({"ids": ["A"], "schema": 100})
    if kstate != "gone":
        (root / "backups" / "K").write_text(K)
    if choice in ("a", "b") and kstate == "both":
        (f / "k.db").write_text(K)
    old = json.dumps({"ids": ["A"], "rules": "old", "schema": 100})
    step, live = POINTS[point]
    j = {"fmt": 1, "state": "in_progress", "step": step,
         "manifest": {n: sha(f / "lost" / n) for n in L}}
    if at(step) >= at("R6"):
        j["choice"] = choice
        j["kSha"] = hashlib.sha256(K.encode()).hexdigest()
    if at(step) >= at("R7b"):
        j["built"] = hashlib.sha256(old.encode()).hexdigest()
    if live == "lost":
        for n, t in L.items():
            (root / n).write_text(t)
    elif live == "part":
        (root / "state.db").write_text(L["state.db"])
    elif live:
        (root / "state.db").write_text({"built": old, "edited": old + " ", "foreign": "?"}[live])
        if live == "edited":
            (root / "state.db-wal").write_text("wal of R9")
    (root / "activation.json").write_text(json.dumps(j))


def case(base, rev, point, choice, kstate, damage, answer, crash_at, n):
    root = Mem({}, "/r") if base is None else base / str(n)
    root.mkdir()
    setup(root, point, choice, kstate)
    f = root / "recovery" / "x"
    lost0 = {p.name: p.read_bytes() for p in (f / "lost").iterdir()}
    live0 = {n: (root / n).read_bytes() for n in TRIO if (root / n).exists()}
    done = {"hit": False, "back": False}

    def harm():
        if damage and not done["hit"]:
            done["hit"] = True
            p = f / "lost" / damage[0]
            p.unlink() if damage[1] == "missing" else p.write_text("changed")

    def user(app, j):
        if j is None:
            if damage and damage[2] == "late":
                harm()
            return None
        if answer == "restore":
            (f / "lost" / damage[0]).write_bytes(lost0[damage[0]])
            done["back"] = True
            return "again"
        return answer

    if damage and damage[2] == "before":
        harm()
    problems, crashed, offers, j = [], False, [], None

    def kept():
        """Every old live file is still live or complete in a promoted folder."""
        for name, data in live0.items():
            places = [root / name] + list(f.glob(f"promoted-*/{name}"))
            if not any(p.exists() and p.read_bytes() == data for p in places):
                problems.append("an old live file is lost")

    limit = crash_at
    for _ in range(6):                                                  # the window is opened again
        app = App(root, rev, limit, user)
        try:
            j = app.run()
            offers += app.offers
            break
        except Crash:
            crashed, limit = True, None
            offers += app.offers
            kept()
        except Stuck as e:
            problems.append(f"stuck: {str(e)[:15]}")
            break
        except ValueError:
            problems.append("a changed lost file is read")
            break
        except AssertionError as e:
            problems.append(f"assertion: {e}")
            break
    kept()
    now = {p.name: p.read_bytes() for p in (f / "lost").iterdir()}
    want = dict(lost0)
    if damage and done["hit"] and not done["back"]:
        want.pop(damage[0]) if damage[1] == "missing" else want.update({damage[0]: b"changed"})
    if now != want or (root / "profiles" / "g2" / "login").read_text() != "B's login":
        problems.append("lost\\ or a login folder was changed")
    result = None
    if j and not problems:
        if j["fmt"] != 2 or j["manifest"] != {n: hashlib.sha256(d).hexdigest() for n, d in lost0.items()}:
            problems.append("format or manifest")
        if j["state"] == "done":
            got = ids((root / "state.db").read_text())
            if got != {"a": {"A", "B"}, "b": {"A"}, "c": set()}[j["choice"]]:
                problems.append(f"wrong identities for {j['choice']}")
            if j.get("excludeL") and (j["choice"] == "a" or any("a" in o for o in offers)):
                problems.append("a merge without L")
            result = ("done", j["choice"], tuple(sorted(got)))
        else:
            result = ("blocked",)
            if answer != "stay":
                problems.append("not finished although the user decided")
            if damage[2] == "before" and {n: (root / n).read_bytes() for n in TRIO if (root / n).exists()} != live0:
                problems.append("blocked, but a live file was touched")
    remove_tree(root)
    return problems, crashed, result


def scenarios():
    for point, choice, kstate, damage in itertools.product(
            POINTS, "abc", ("both", "backup only", "gone"), DAMAGE):
        if at(POINTS[point][0]) < at("R6") and choice != "a":
            continue
        for answer in (("stay", "without", "restore") if damage else ("stay",)):
            yield point, choice, kstate, damage, answer


def work(job):
    """All runs of some scenarios. `base` is None for the runs in memory."""
    rev, full, part = job
    base = None if full else pathlib.Path(tempfile.mkdtemp(prefix="aq-r6-"))
    n, bad, ends = 0, [], {}
    try:
        for sc in part:
            n += 1
            p, _, first = case(base, rev, *sc, None, n)
            bad += [(x, sc + (None,)) for x in p]
            ends[first and first[:2]] = ends.get(first and first[:2], 0) + 1
            for crash_at in range(500) if full else ():
                n += 1
                p, crashed, res = case(base, rev, *sc, crash_at, n)
                bad += [(x, sc + (crash_at,)) for x in p]
                if res != first and not p:
                    bad.append(("another result after a stop", sc + (crash_at,)))
                if not crashed:
                    break
            else:
                assert not full, "no end"
    finally:
        if base:
            shutil.rmtree(base, ignore_errors=True)
    return n, bad, ends


def main(pool, name, rev, full):
    todo = list(scenarios())
    parts = 32
    runs, bad, ends = 0, {}, {}
    for n, b, e in pool.imap_unordered(work, [(rev, full, todo[i::parts]) for i in range(parts)]):
        runs += n
        for x, sc in b:
            bad.setdefault(x, []).append(sc)
        for k, v in e.items():
            ends[k] = ends.get(k, 0) + v
    print(f"{name}: {len(todo)} scenarios, {runs} runs, {len(bad)} kinds of violation; "
          f"ends without a stop: {ends}", flush=True)
    for k, v in bad.items():
        print(f"  {len(v)} x {k}; e.g. {min(v, key=str)}")
    return bad


if __name__ == "__main__":
    with multiprocessing.Pool(max(1, (os.cpu_count() or 2) // 2)) as pool:
        main(pool, "revision 5, real files", 5, False)
        failed = main(pool, "revision 6, real files", 6, False)
        failed.update(main(pool, "revision 6, in memory, with stops", 6, True))
    sys.exit(bool(failed))
