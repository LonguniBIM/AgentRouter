# V9 · Performance (2026-12-23): PASS, with memory measured as decided in D22

PLAN 5.4 §3, V9. Fakes with seed 20261222: Codex lognormal p50 1.6 s / p95 3.3 s, Antigravity p50 3.6 s / p95 4.7 s. N = 14 Codex and 8 Antigravity, default logins included. Auto-refresh 1 min, 30 cycles. The shipped release build of `aq-gui.exe`, window visible at 100%. Windows 11, Intel UHD and RTX 4060 Laptop. Nothing heavy was run by the test session during the measurement.

| Criterion | Limit | Measured (worst) | Result |
|---|---|---|---|
| First unit applied | 4.3 s (the stricter of the two: Codex p95 + 1 s) | 2.32 s | PASS |
| Makespan, Codex | 15.2 s | 9.91 s | PASS |
| Makespan, Antigravity | 20.8 s | 18.85 s | PASS |
| Committed private memory, cycles 5–30, max − min (D22) | 5% | 2.3% (55.9–57.2 MiB) | PASS |
| Working set, cycles 5–30, max − min | none (D22); 5% in PLAN 5.4 | 17.2% (97.0 → 82.8 MiB) | recorded |
| GDI + USER handles, cycles 5–30, max − min | 4 | 2 | PASS |
| Live child processes at each sample | 0 | 0 | PASS |
| Published state on screen after launch | 1 s | 0.20 s (5 launches) | PASS |
| Search redraw on 30 cards, 95th percentile; no CLI call while typing | 50 ms | 4.7 ms; none (headless debug build) | PASS |

Peak while reading: 6 children, 25 MiB together (fakes; a real CLI uses more).

After the measurement, test code changed (the window tests, and how the fakes write their log), and so did two parts of the product: leaving a blocked recovery (D20), and how a Codex session is closed. Neither adds work to a refresh, and V9 was not repeated for them. V9 is measured again on the release build in M8.

## Why committed memory (D22)

As PLAN 5.4 words it, the gate limits the *working set* to 5%, and this run **fails** that: 97.0 to 82.8 MiB, 17.2%. The Owner decided on 2026-12-23 to measure committed private memory instead, with the same limit ([M4-owner-decisions.md](M4-owner-decisions.md)). The decision was taken after this run was seen.

- The working set fell once, between cycles 4 and 6, and was then level: 82.8–84.5 MiB over cycles 6–30, a spread of 2.1%.
- Committed memory did not follow it, so the program did not free this memory. The likely explanation is that Windows took back pages used only at start-up; which pages they were was not examined.
- There is no sign of a leak over 30 minutes.

The run was not repeated: it recorded both values at every cycle. The result line in the output below still applies the old criterion. The test now applies the new one.

An earlier run showed the same single fall, between cycles 8 and 9 (102.1 to 81.9 MiB). It was stopped after cycle 20, because the session was running tests on the same machine.

## Output of the full run

```text
cycle 1: applied 22 failed 0 firstMs 2066 makespanMs 16725 codexMs 7341 agyMs 16722 | ws 100.5 MiB commit 55.2 MiB gdi 27 user 27 children 0
cycle 2: applied 22 failed 0 firstMs 1434 makespanMs 16135 codexMs 7781 agyMs 16133 | ws 101.0 MiB commit 55.9 MiB gdi 27 user 27 children 0
cycle 3: applied 22 failed 0 firstMs 1383 makespanMs 15643 codexMs 7667 agyMs 15641 | ws 101.1 MiB commit 56.4 MiB gdi 27 user 27 children 0
cycle 4: applied 22 failed 0 firstMs 1523 makespanMs 16593 codexMs 6520 agyMs 16591 | ws 101.4 MiB commit 56.3 MiB gdi 27 user 28 children 0
cycle 5: applied 22 failed 0 firstMs 1119 makespanMs 15752 codexMs 6517 agyMs 15749 | ws 97.0 MiB commit 56.1 MiB gdi 27 user 28 children 0
cycle 6: applied 22 failed 0 firstMs 1605 makespanMs 15506 codexMs 9171 agyMs 15499 | ws 84.1 MiB commit 56.1 MiB gdi 27 user 28 children 0
cycle 7: applied 22 failed 0 firstMs 1580 makespanMs 15283 codexMs 6286 agyMs 15281 | ws 84.3 MiB commit 56.2 MiB gdi 27 user 29 children 0
cycle 8: applied 22 failed 0 firstMs 1084 makespanMs 16818 codexMs 8202 agyMs 16816 | ws 84.5 MiB commit 56.1 MiB gdi 27 user 28 children 0
cycle 9: applied 22 failed 0 firstMs 1454 makespanMs 17247 codexMs 7188 agyMs 17245 | ws 84.1 MiB commit 56.0 MiB gdi 27 user 27 children 0
cycle 10: applied 22 failed 0 firstMs 1161 makespanMs 18044 codexMs 7043 agyMs 18041 | ws 84.4 MiB commit 56.3 MiB gdi 27 user 27 children 0
cycle 11: applied 22 failed 0 firstMs 1375 makespanMs 16469 codexMs 6651 agyMs 16467 | ws 82.9 MiB commit 56.2 MiB gdi 27 user 27 children 0
cycle 12: applied 22 failed 0 firstMs 2319 makespanMs 15593 codexMs 9912 agyMs 15591 | ws 83.2 MiB commit 56.0 MiB gdi 27 user 27 children 0
cycle 13: applied 22 failed 0 firstMs 1057 makespanMs 16034 codexMs 7251 agyMs 16031 | ws 83.4 MiB commit 56.4 MiB gdi 27 user 28 children 0
cycle 14: applied 22 failed 0 firstMs 1478 makespanMs 16028 codexMs 8027 agyMs 16025 | ws 83.1 MiB commit 55.9 MiB gdi 27 user 28 children 0
cycle 15: applied 22 failed 0 firstMs 1901 makespanMs 14919 codexMs 6452 agyMs 14915 | ws 83.4 MiB commit 56.5 MiB gdi 27 user 28 children 0
cycle 16: applied 22 failed 0 firstMs 1544 makespanMs 15341 codexMs 9029 agyMs 15339 | ws 84.0 MiB commit 57.1 MiB gdi 27 user 27 children 0
cycle 17: applied 22 failed 0 firstMs 1221 makespanMs 15611 codexMs 6052 agyMs 15609 | ws 83.5 MiB commit 56.3 MiB gdi 27 user 27 children 0
cycle 18: applied 22 failed 0 firstMs 1421 makespanMs 16420 codexMs 9473 agyMs 16417 | ws 83.6 MiB commit 56.6 MiB gdi 27 user 27 children 0
cycle 19: applied 22 failed 0 firstMs 1544 makespanMs 18850 codexMs 8387 agyMs 18847 | ws 83.4 MiB commit 56.5 MiB gdi 27 user 27 children 0
cycle 20: applied 22 failed 0 firstMs 1516 makespanMs 18200 codexMs 6948 agyMs 18197 | ws 83.5 MiB commit 56.7 MiB gdi 27 user 28 children 0
cycle 21: applied 22 failed 0 firstMs 1168 makespanMs 15836 codexMs 7202 agyMs 15834 | ws 84.0 MiB commit 57.2 MiB gdi 27 user 28 children 0
cycle 22: applied 22 failed 0 firstMs 1442 makespanMs 14326 codexMs 9096 agyMs 14323 | ws 83.5 MiB commit 56.3 MiB gdi 27 user 28 children 0
cycle 23: applied 22 failed 0 firstMs 1218 makespanMs 15484 codexMs 7333 agyMs 15478 | ws 83.8 MiB commit 56.6 MiB gdi 27 user 28 children 0
cycle 24: applied 22 failed 0 firstMs 1319 makespanMs 15576 codexMs 8549 agyMs 15574 | ws 84.0 MiB commit 56.8 MiB gdi 27 user 28 children 0
cycle 25: applied 22 failed 0 firstMs 1438 makespanMs 17266 codexMs 7839 agyMs 17263 | ws 83.8 MiB commit 56.4 MiB gdi 27 user 27 children 0
cycle 26: applied 22 failed 0 firstMs 1937 makespanMs 17840 codexMs 9039 agyMs 17837 | ws 83.3 MiB commit 57.1 MiB gdi 27 user 27 children 0
cycle 27: applied 22 failed 0 firstMs 1336 makespanMs 16910 codexMs 6848 agyMs 16908 | ws 83.3 MiB commit 57.1 MiB gdi 27 user 27 children 0
cycle 28: applied 22 failed 0 firstMs 1336 makespanMs 15056 codexMs 7099 agyMs 15054 | ws 83.1 MiB commit 56.8 MiB gdi 27 user 27 children 0
cycle 29: applied 22 failed 0 firstMs 1207 makespanMs 15525 codexMs 6816 agyMs 15523 | ws 82.9 MiB commit 56.6 MiB gdi 27 user 27 children 0
cycle 30: applied 22 failed 0 firstMs 1065 makespanMs 16322 codexMs 5563 agyMs 16319 | ws 82.8 MiB commit 56.7 MiB gdi 27 user 27 children 0
cycles 5-30: working set spread 17.17% (82.8 to 97.0 MiB), handles vary by 2; peak children 6 using 25.0 MiB
published state on screen after (ms): [199, 164, 190, 192, 192]
result: FAIL [
    "working set spread 17.17% > 5%",
]
```

## Output of the stopped run

```text
cycle 1: applied 22 failed 0 firstMs 2082 makespanMs 16722 codexMs 7362 agyMs 16719 | ws 100.4 MiB gdi 27 user 27 children 0
cycle 2: applied 22 failed 0 firstMs 1488 makespanMs 16183 codexMs 7825 agyMs 16180 | ws 100.7 MiB gdi 27 user 27 children 0
cycle 3: applied 22 failed 0 firstMs 1602 makespanMs 16599 codexMs 8285 agyMs 16595 | ws 101.1 MiB gdi 27 user 27 children 0
cycle 4: applied 22 failed 0 firstMs 1801 makespanMs 17543 codexMs 7182 agyMs 17540 | ws 100.9 MiB gdi 27 user 28 children 0
cycle 5: applied 22 failed 0 firstMs 1148 makespanMs 15956 codexMs 6547 agyMs 15953 | ws 101.1 MiB gdi 27 user 28 children 0
cycle 6: applied 22 failed 0 firstMs 1566 makespanMs 15455 codexMs 9112 agyMs 15452 | ws 101.4 MiB gdi 27 user 28 children 0
cycle 7: applied 22 failed 0 firstMs 1521 makespanMs 15294 codexMs 6272 agyMs 15291 | ws 101.2 MiB gdi 27 user 29 children 0
cycle 8: applied 22 failed 0 firstMs 1088 makespanMs 16808 codexMs 8183 agyMs 16806 | ws 102.1 MiB gdi 27 user 29 children 0
cycle 9: applied 22 failed 0 firstMs 1445 makespanMs 17221 codexMs 7218 agyMs 17219 | ws 81.9 MiB gdi 27 user 28 children 0
cycle 10: applied 22 failed 0 firstMs 1145 makespanMs 18198 codexMs 7064 agyMs 18195 | ws 81.7 MiB gdi 27 user 28 children 0
cycle 11: applied 22 failed 0 firstMs 1334 makespanMs 16465 codexMs 6539 agyMs 16459 | ws 82.0 MiB gdi 27 user 28 children 0
cycle 12: applied 22 failed 0 firstMs 2310 makespanMs 15610 codexMs 9876 agyMs 15607 | ws 81.8 MiB gdi 27 user 27 children 0
cycle 13: applied 22 failed 0 firstMs 1073 makespanMs 15974 codexMs 7309 agyMs 15971 | ws 81.5 MiB gdi 27 user 28 children 0
cycle 14: applied 22 failed 0 firstMs 1502 makespanMs 16193 codexMs 8074 agyMs 16190 | ws 81.7 MiB gdi 27 user 28 children 0
cycle 15: applied 22 failed 0 firstMs 1910 makespanMs 14961 codexMs 6512 agyMs 14958 | ws 81.7 MiB gdi 27 user 28 children 0
cycle 16: applied 22 failed 0 firstMs 1920 makespanMs 17243 codexMs 9858 agyMs 17234 | ws 82.0 MiB gdi 27 user 28 children 0
cycle 17: applied 22 failed 0 firstMs 1250 makespanMs 16145 codexMs 6149 agyMs 16140 | ws 81.8 MiB gdi 27 user 28 children 0
cycle 18: applied 22 failed 0 firstMs 1431 makespanMs 16991 codexMs 9559 agyMs 16986 | ws 81.8 MiB gdi 27 user 28 children 0
cycle 19: applied 22 failed 0 firstMs 1894 makespanMs 19502 codexMs 8872 agyMs 19499 | ws 79.7 MiB gdi 27 user 27 children 0
cycle 20: applied 22 failed 0 firstMs 1812 makespanMs 19335 codexMs 7661 agyMs 19331 | ws 77.7 MiB gdi 27 user 27 children 0
```
