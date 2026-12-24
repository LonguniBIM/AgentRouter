# V9 · Performance on the v0.1 release build (2026-12-24): accepted by the Owner on the 120-cycle run (D30)

> **120-cycle run on build `7F75FEBB` (2026-12-24, commit `780ba63`): committed memory levels off.**
> `AQ_V9_CYCLES=120`, `AQ_GUI_EXE=dist\ai-quota-0.1.0\aq-gui.exe` (SHA-256 `7f75febb…41d3`), same lab and command as below. Run time: 7159 s. Log: `target\m8\v9-120.log` (not committed).
>
> | Cycles | Committed memory, min–max | Spread | Trend (least squares) |
> |---|---|---|---|
> | 5–30 | 54.9–56.9 MiB | 3.64% | +76 KiB per cycle |
> | 31–60 | 56.6–57.6 MiB | 1.77% | +23 KiB per cycle |
> | 61–90 | 56.8–58.5 MiB | 2.99% | +22 KiB per cycle |
> | 91–120 | 57.9–58.4 MiB | 0.86% | 0 KiB per cycle |
>
> - Every other criterion passed in all 120 cycles:
>   - first unit, worst 2.23 s (limit 4.3 s);
>   - Codex makespan, worst 10.78 s (limit 15.2 s);
>   - Antigravity makespan, worst 19.80 s (limit 20.8 s);
>   - every cycle applied 22 units, with 0 failed;
>   - GDI + USER handles vary by 2 (limit 4);
>   - 0 live children after any cycle;
>   - published state on screen after launch in 111–123 ms.
> - Measured over cycles 5–30, as V9 defines it, this run passes (3.64%). Any 26 consecutive cycles in the run spread by at most 4.01%.
> - The test itself reported FAIL, because with `AQ_V9_CYCLES=120` it measures the spread over cycles 5–120: 6.62% (54.9 → 58.5 MiB).
> - **Reading.** The rise slows and then stops. Committed memory peaks at 58.5 MiB at cycle 90 and stays between 57.9 and 58.5 MiB to cycle 120. That is the shape of the heap growing to a steady size, not of a leak, which would keep its slope. The B-build failures came from the same warm-up rise, sometimes with an extra step of 2–3 MiB, landing inside cycles 5–30.
> - **Status.** On the final build, V9 over cycles 5–30 has now passed 2 of 5 runs. **The Owner accepted V9 on this run (D30, 2026-12-24).** V9's definition and limits are not changed.


> **Superseded on the final build: FAIL, 2 of 2 runs (2026-12-24, after D23, D25 and D26).**
> The PASS below was measured on `aq-gui.exe` `8E5463EE…A18C`. The code then changed for D23 (profile ACLs), D25 (activate pre-check) and D26 (immutable reader during recovery). None of these runs in a refresh cycle. On the final `aq-gui.exe` `6AB252CE…027F`, `v9_thirty_cycles` was run twice and **failed both times**:
>
> | Run | Committed memory, cycles 5–30 (limit 5%) | Antigravity makespan over 20.8 s | First unit, worst | Handles | On screen after launch |
> |---|---|---|---|---|---|
> | 2 | 8.29% (55.5 → 60.1 MiB, rising to cycle 16, then level) | cycle 19: 20.85 s | 2.90 s | 2 | 0.52–0.69 s |
> | 3 | 8.12% (56.3 → 60.9 MiB, rising slowly to the end) | cycles 8, 9, 10: 21.0–22.4 s | 3.76 s | 2 | 0.16–0.20 s |
>
> - In run 3, cycle 15 also had one failed read.
> - The slower timings in run 2 (start-up three times slower) and in cycles 5–14 of run 3 suggest load on the machine. The tests did not measure that load.
> - Nothing in the changed code explains the rise in committed memory.
> - The run on `8E5463EE` also rose slightly, from 55.8 to 57.7 MiB.
>
> **A/B run (2026-12-24).**
>
> *Setup.*
> - Variant A is the final commit `265d4d4` with D23, D25 and D26 switched off: Add creates the folder as before, `activate` skips the pre-check, and readers never open immutable. It was built by `scripts/package.ps1` in a separate worktree. `aq-gui.exe` is 10,723,840 bytes, SHA-256 `50426366…7AB6`.
> - B is the final package, `6AB252CE…027F`.
> - Four runs, back to back, on an idle machine: A, B, then B, A.
>
> | Run | Build | Committed memory, cycles 5–30 | Antigravity makespan, worst | Result |
> |---|---|---|---|---|
> | AB-1 | A | 3.54% (56.0 → 58.0 MiB) | 18.66 s | PASS |
> | AB-2 | B | 8.45% (55.3 → 60.0 MiB; one step of +2.7 MiB at cycle 21) | 19.66 s | FAIL (memory only) |
> | AB-3 | B | 4.27% (55.4 → 57.8 MiB) | 18.60 s | PASS |
> | AB-4 | A | 3.41% (55.0 → 56.9 MiB) | 18.60 s | PASS |
>
> *What the eight runs show.* Earlier runs are included: the first M8 run, and runs 2 and 3 above.
> - A or its equal (`8E5463EE`): 3 of 3 PASS, at 3.4–3.5%.
> - B: 1 of 4 PASS. The spreads were 8.29%, 8.12%, 8.45% and 4.27%.
> - Within each A/B pair the timings are the same. The machine was idle for AB-1 to AB-4, so the makespan failures of runs 2 and 3 came from load on the machine.
> - Committed memory rises in **every** run of both builds, by about 2 MiB over 26 cycles. Three of the B runs added a step of 2–3 MiB, and none of the A runs did. A step like that is enough to cross 5%, which is about 2.8 MiB.
> - None of the code that differs between A and B runs while the window is the writer. It runs only in Add, in `activate`, and during a recovery. So the A/B runs do not show a code path that allocates. The difference may be chance in when the heap commits a new segment, and four runs cannot tell that apart from a real effect.
>
> **Conclusion: V9 is not reliably met on the final build** (1 of 4). The slow rise is common to both builds. It is the finding to explain before v0.1. Next step: one long run of 120 cycles (2 h) on B, which shows whether committed memory levels off (allocator) or keeps rising (leak). Logs: `target\m8\v9-ab-{A,B,B2,A2}.log` (not committed).

PLAN 5.5 §3, V9, measured again in M8 on the packaged `dist\ai-quota-0.1.0\aq-gui.exe` (SHA-256 `8E5463EE…A18C`, release profile, `--locked`), selected with `AQ_GUI_EXE`. Fakes with seed 20261222, the same lab as `V9-result.md`: N = 14 Codex and 8 Antigravity, auto-refresh 1 min, 30 cycles, window visible at 100%. Memory is committed private memory of the `aq-gui.exe` process only (D22). Nothing heavy ran on the machine during the measurement.

Commands: `v9_start_up` and `v9_thirty_cycles` in `crates/aq-gui/tests/real_window.rs`, `cargo test -p aq-gui --test real_window -- --ignored --test-threads=1 --nocapture <name>`.

| Criterion | Limit | Measured (worst) | Result |
|---|---|---|---|
| First unit applied | 4.3 s | 2.47 s (cycle 12) | PASS |
| Makespan, Codex | 15.2 s | 10.26 s | PASS |
| Makespan, Antigravity | 20.8 s | 19.56 s | PASS |
| Committed private memory, cycles 5–30, max − min (D22) | 5% | 3.47% (55.8–57.7 MiB) | PASS |
| Working set, cycles 5–30 | none (D22) | 102.8 → 82.2 MiB, one fall between cycles 7 and 8, then 82.2–83.1 MiB | recorded |
| GDI + USER handles, cycles 5–30, max − min | 4 | 1 (GDI 27, USER 27–28) | PASS |
| Live child processes at each sample | 0 | 0 | PASS |
| Published state on screen after launch | 1 s | 0.16 s in `v9_start_up` (5 launches, 155–164 ms); 0.24–0.43 s in the launches inside `v9_thirty_cycles` | PASS |

Peak while reading: 6 children, 25.0 MiB together (fakes). The test printed `result: PASS` and `test result: ok. 1 passed` after 1761.9 s.

Compared with M4 (`V9-result.md`): the working set again falls once, early, and is then level; committed memory spread is 3.47% against 2.3% then, both under the 5% limit. The Antigravity makespan worst case (19.56 s against 18.85 s) is closest to its limit; it is set by the fakes' latency draws, not by the window.

## Output of the full run

```text
cycle 2: applied 22 failed 0 firstMs 1364 makespanMs 16008 codexMs 7759 agyMs 16006 | ws 101.2 MiB commit 55.9 MiB gdi 27 user 27 children 0
cycle 3: applied 22 failed 0 firstMs 1268 makespanMs 15300 codexMs 7565 agyMs 15297 | ws 101.2 MiB commit 55.9 MiB gdi 27 user 28 children 0
cycle 4: applied 22 failed 0 firstMs 1435 makespanMs 16450 codexMs 6403 agyMs 16447 | ws 100.7 MiB commit 55.1 MiB gdi 27 user 28 children 0
cycle 5: applied 22 failed 0 firstMs 1284 makespanMs 16623 codexMs 6897 agyMs 16617 | ws 100.9 MiB commit 55.8 MiB gdi 27 user 27 children 0
cycle 6: applied 22 failed 0 firstMs 1736 makespanMs 16268 codexMs 9511 agyMs 16264 | ws 102.2 MiB commit 56.5 MiB gdi 27 user 27 children 0
cycle 7: applied 22 failed 0 firstMs 1735 makespanMs 15943 codexMs 6556 agyMs 15938 | ws 102.8 MiB commit 57.2 MiB gdi 27 user 28 children 0
cycle 8: applied 22 failed 0 firstMs 1220 makespanMs 17400 codexMs 8538 agyMs 17394 | ws 82.9 MiB commit 56.9 MiB gdi 27 user 28 children 0
cycle 9: applied 22 failed 0 firstMs 1601 makespanMs 17950 codexMs 7480 agyMs 17945 | ws 83.0 MiB commit 56.9 MiB gdi 27 user 27 children 0
cycle 10: applied 22 failed 0 firstMs 1283 makespanMs 18849 codexMs 7430 agyMs 18845 | ws 82.7 MiB commit 57.0 MiB gdi 27 user 27 children 0
cycle 11: applied 22 failed 0 firstMs 1536 makespanMs 17349 codexMs 6929 agyMs 17343 | ws 82.7 MiB commit 57.1 MiB gdi 27 user 27 children 0
cycle 12: applied 22 failed 0 firstMs 2470 makespanMs 16227 codexMs 10255 agyMs 16223 | ws 82.8 MiB commit 56.8 MiB gdi 27 user 28 children 0
cycle 13: applied 22 failed 0 firstMs 1172 makespanMs 16707 codexMs 7471 agyMs 16703 | ws 82.5 MiB commit 57.1 MiB gdi 27 user 28 children 0
cycle 14: applied 22 failed 0 firstMs 1618 makespanMs 16760 codexMs 8310 agyMs 16756 | ws 82.3 MiB commit 56.8 MiB gdi 27 user 28 children 0
cycle 15: applied 22 failed 0 firstMs 2048 makespanMs 15604 codexMs 6690 agyMs 15600 | ws 82.3 MiB commit 56.9 MiB gdi 27 user 28 children 0
cycle 16: applied 22 failed 0 firstMs 1713 makespanMs 16302 codexMs 9379 agyMs 16299 | ws 83.1 MiB commit 57.6 MiB gdi 27 user 28 children 0
cycle 17: applied 22 failed 0 firstMs 1368 makespanMs 16555 codexMs 6559 agyMs 16552 | ws 82.6 MiB commit 57.1 MiB gdi 27 user 28 children 0
cycle 18: applied 22 failed 0 firstMs 1581 makespanMs 17176 codexMs 9711 agyMs 17172 | ws 82.2 MiB commit 56.9 MiB gdi 27 user 28 children 0
cycle 19: applied 22 failed 0 firstMs 1605 makespanMs 19566 codexMs 8608 agyMs 19561 | ws 82.3 MiB commit 57.0 MiB gdi 27 user 28 children 0
cycle 20: applied 22 failed 0 firstMs 1689 makespanMs 19197 codexMs 7483 agyMs 19188 | ws 82.4 MiB commit 57.1 MiB gdi 27 user 28 children 0
cycle 21: applied 22 failed 0 firstMs 1331 makespanMs 16816 codexMs 7497 agyMs 16810 | ws 82.3 MiB commit 57.0 MiB gdi 27 user 28 children 0
cycle 22: applied 22 failed 0 firstMs 1622 makespanMs 15237 codexMs 9637 agyMs 15234 | ws 82.6 MiB commit 57.1 MiB gdi 27 user 28 children 0
cycle 23: applied 22 failed 0 firstMs 1375 makespanMs 16216 codexMs 7708 agyMs 16212 | ws 82.6 MiB commit 57.3 MiB gdi 27 user 28 children 0
cycle 24: applied 22 failed 0 firstMs 1579 makespanMs 16575 codexMs 9006 agyMs 16569 | ws 82.7 MiB commit 57.3 MiB gdi 27 user 28 children 0
cycle 25: applied 22 failed 0 firstMs 1682 makespanMs 18301 codexMs 8296 agyMs 18296 | ws 82.8 MiB commit 57.5 MiB gdi 27 user 28 children 0
cycle 26: applied 22 failed 0 firstMs 2151 makespanMs 18561 codexMs 9436 agyMs 18556 | ws 82.9 MiB commit 57.5 MiB gdi 27 user 27 children 0
cycle 27: applied 22 failed 0 firstMs 1441 makespanMs 17500 codexMs 7164 agyMs 17494 | ws 82.7 MiB commit 57.3 MiB gdi 27 user 27 children 0
cycle 28: applied 22 failed 0 firstMs 1625 makespanMs 16275 codexMs 7688 agyMs 16272 | ws 82.4 MiB commit 57.0 MiB gdi 27 user 27 children 0
cycle 29: applied 22 failed 0 firstMs 1377 makespanMs 16625 codexMs 7184 agyMs 16621 | ws 83.0 MiB commit 57.7 MiB gdi 27 user 27 children 0
cycle 30: applied 22 failed 0 firstMs 1184 makespanMs 17221 codexMs 6034 agyMs 17201 | ws 82.7 MiB commit 57.4 MiB gdi 27 user 27 children 0
cycle 1: applied 22 failed 0 firstMs 1977 makespanMs 16474 codexMs 7210 agyMs 16471 | ws 101.0 MiB commit 55.6 MiB gdi 27 user 27 children 0
cycles 5-30: committed memory spread 3.47% (55.8 to 57.7 MiB), handles vary by 1; peak children 6 using 25.0 MiB
cycles 5-30: committed memory spread 3.47% (55.8 to 57.7 MiB), handles vary by 1; peak children 6 using 25.0 MiB
result: PASS
```
