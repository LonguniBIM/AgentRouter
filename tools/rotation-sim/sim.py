"""V8 rotation simulation (PLAN 5.1 §3, gate V8; fixes CR C08 in spike/rotation-sim/sim.py).

Compares, paired over seeds, two selection rules that share the same switching mechanics:

- candidate: SPEC 5.1 §4.2 band ranking (tier, urgency in tier 2 only, 5h desc, id asc)
- baseline:  "5h first, weekly second" (round(5h) desc, weekly desc, id asc; the spike's rule)

Shared mechanics (SPEC 5.1 §4.1 and §4.3 decision table, rows 3-6 and "set"):
- eligible: 5h remaining > switch_floor (10) and weekly remaining > weekly_floor (3)
- hard-blocked target (5h == 0 or weekly <= weekly_floor): switch at once, ignoring dwell, else clear
- 0 < 5h <= switch_floor and dwell (15 min, from lastSwitchedAt) elapsed: best other eligible,
  else keep
- 0 < 5h <= switch_floor and dwell not elapsed: keep (the target still has quota)
- otherwise keep; with no target, set the best eligible (sets lastSwitchedAt)

Fixes relative to the spike (CR C08): the warm-up week is excluded from **every** counter
(blocked, waste, switches); dwell is modelled; floors are 10% / 3% (the spike admitted weekly
> 0.5%); band 0.95 is the candidate ranking.

Model (unchanged from the spike): N accounts; weekly bucket 100% with a per-account random reset
offset every 7 days; 5h bucket 100% whose window starts at first use and refills 300 min later.
One hour of work at the demand rate drains `demand` points of 5h and `demand * k / 100` points of
weekly. Demand exists only in working hours (08-23). One active account at a time. No wake.
"""

import argparse
import json
import random
import statistics

STEP_MIN = 5
WEEK_MIN = 7 * 24 * 60
WIN_MIN = 300


class Acc:
    def __init__(self, i, week_offset_min):
        self.i = i
        self.f = 100.0  # 5h remaining %
        self.f_start = None  # minute the 5h window started (None = idle)
        self.w = 100.0  # weekly remaining %
        self.w_next = week_offset_min  # minute of the next weekly reset

    def tick(self, t):
        """Advance resets; return weekly % wasted at a weekly reset (0 otherwise)."""
        wasted = 0.0
        if self.f_start is not None and t >= self.f_start + WIN_MIN:
            self.f, self.f_start = 100.0, None
        if t >= self.w_next:
            wasted = self.w
            self.w, self.w_next = 100.0, self.w_next + WEEK_MIN
        return wasted

    def hours_to_weekly(self, t):
        return max((self.w_next - t) / 60.0, 0.25)

    def urgency(self, t):
        return self.w / self.hours_to_weekly(t)


def eligible(a, cfg):
    return a.f > cfg["switch_floor"] and a.w > cfg["weekly_floor"]


def rank_band(cands, t, cfg):
    """SPEC 5.1 §4.2: tier (band=1, other=2), urgency desc in tier 2 only, 5h desc, id asc."""
    if not cands:
        return []
    umax = max(a.urgency(t) for a in cands)

    def key(a):
        u = a.urgency(t)
        tier = 1 if u >= cfg["band"] * umax else 2
        return (tier, -u if tier == 2 else 0.0, -a.f, a.i)

    return sorted(cands, key=key)


def rank_5h_first(cands, t, cfg):
    """Baseline, as defined in the spike: round(5h) desc, weekly desc, id asc (Python round is
    half-to-even)."""
    return sorted(cands, key=lambda a: (-round(a.f), -a.w, a.i))


RANKERS = {"candidate": rank_band, "baseline": rank_5h_first}


def decide(accs, t, active, last_switched, rank, cfg):
    """SPEC 5.1 §4.3 decision table (rows 3-6 and 'set'); returns (target, last_switched)."""
    if active is None:
        best = rank([a for a in accs if eligible(a, cfg)], t, cfg)
        return (best[0].i, t) if best else (None, last_switched)
    cur = accs[active]
    others = [a for a in accs if a.i != active and eligible(a, cfg)]
    if cur.f <= 0.0 or cur.w <= cfg["weekly_floor"]:  # row 3: hard-blocked, ignore dwell
        best = rank(others, t, cfg)
        return (best[0].i, t) if best else (None, last_switched)
    if cur.f <= cfg["switch_floor"]:
        if t - last_switched >= cfg["dwell_min"]:  # row 4
            best = rank(others, t, cfg)
            if best:
                return best[0].i, t
        return active, last_switched  # row 4 fallback / row 5
    return active, last_switched  # row 6


def run(policy, n, k, demand, weeks, work, cfg, seed):
    rnd = random.Random(seed)
    accs = [Acc(i, rnd.randint(0, WEEK_MIN)) for i in range(n)]
    rank = RANKERS[policy]
    active, last_switched = None, -(10**9)
    blocked = wasted = 0.0
    switches = 0
    for t in range(0, weeks * WEEK_MIN, STEP_MIN):
        measured = t >= WEEK_MIN  # warm-up week excluded from every counter
        w = sum(a.tick(t) for a in accs)
        if measured:
            wasted += w
        hour = (t // 60) % 24
        if not (work[0] <= hour < work[1]):
            continue
        nxt, last_switched = decide(accs, t, active, last_switched, rank, cfg)
        if measured and nxt is not None and active is not None and nxt != active:
            switches += 1
        active = nxt
        if active is None:
            if measured:
                blocked += STEP_MIN / 60
            continue
        a = accs[active]
        if a.f_start is None:
            a.f_start = t
        use = min(demand * STEP_MIN / 60, a.f)
        a.f -= use
        a.w = max(a.w - use * k / 100, 0.0)
    mw = weeks - 1
    return {
        "blocked_h_per_week": blocked / mw,
        "waste_pct_per_acc_week": wasted / mw / n,
        "switches_per_day": switches / mw / 7,
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, nargs="+", default=[2, 4, 8])
    ap.add_argument("--seeds", type=int, default=20, help="seeds 0..seeds-1")
    ap.add_argument("--measured-weeks", type=int, default=8)
    ap.add_argument("--work", type=int, nargs=2, default=[8, 23])
    ap.add_argument("--json", action="store_true", help="print JSON instead of a table")
    ap.add_argument("--offsets", action="store_true",
                    help="print the per-seed weekly reset offsets as JSON (fixture for T26)")
    a = ap.parse_args()
    if a.offsets:
        out = {}
        for n in a.n:
            out[str(n)] = []
            for s in range(a.seeds):
                rnd = random.Random(s)
                out[str(n)].append([rnd.randint(0, WEEK_MIN) for _ in range(n)])
        print(json.dumps(out))
        return
    cfg = {"switch_floor": 10.0, "weekly_floor": 3.0, "dwell_min": 15, "band": 0.95}
    demands = [("fixed", 45.0, 15.0), ("skewed", 60.0, 6.0)]
    weeks = a.measured_weeks + 1
    rows = []
    verdict = True
    for dname, demand, k in demands:
        for n in a.n:
            res = {}
            for p in ("baseline", "candidate"):
                rs = [run(p, n, k, demand, weeks, a.work, cfg, s) for s in range(a.seeds)]
                res[p] = {m: statistics.mean(r[m] for r in rs) for m in rs[0]}
            c, b = res["candidate"], res["baseline"]
            ok_w = c["waste_pct_per_acc_week"] <= b["waste_pct_per_acc_week"]
            ok_b = c["blocked_h_per_week"] <= b["blocked_h_per_week"]
            ok_s = n != 8 or c["switches_per_day"] <= 12.0
            ok = ok_w and ok_b and ok_s
            verdict &= ok
            rows.append(
                {"demand": dname, "rate": demand, "k": k, "n": n, **{p: res[p] for p in res},
                 "waste_ok": ok_w, "blocked_ok": ok_b, "switches_ok": ok_s, "pass": ok}
            )
    if a.json:
        print(json.dumps({"config": cfg, "seeds": a.seeds, "measured_weeks": a.measured_weeks,
                          "rows": rows, "verdict": "PASS" if verdict else "FAIL"}, indent=2))
        return
    print(f"V8: seeds 0-{a.seeds - 1}, {a.measured_weeks} measured weeks (+1 warm-up), work "
          f"{a.work[0]}-{a.work[1]}h, floors {cfg['switch_floor']}/{cfg['weekly_floor']}%, "
          f"dwell {cfg['dwell_min']} min, band {cfg['band']}\n")
    hdr = (f"{'demand':<7}{'N':>3} | {'waste b':>8} {'waste c':>8} | {'blk b':>7} {'blk c':>7}"
           f" | {'sw/d b':>7} {'sw/d c':>7} | result")
    print(hdr)
    print("-" * len(hdr))
    for r in rows:
        b, c = r["baseline"], r["candidate"]
        print(f"{r['demand']:<7}{r['n']:>3} | {b['waste_pct_per_acc_week']:>8.3f} "
              f"{c['waste_pct_per_acc_week']:>8.3f} | {b['blocked_h_per_week']:>7.3f} "
              f"{c['blocked_h_per_week']:>7.3f} | {b['switches_per_day']:>7.2f} "
              f"{c['switches_per_day']:>7.2f} | {'PASS' if r['pass'] else 'FAIL'}")
    print(f"\nV8 verdict: {'PASS' if verdict else 'FAIL'}")


if __name__ == "__main__":
    main()
