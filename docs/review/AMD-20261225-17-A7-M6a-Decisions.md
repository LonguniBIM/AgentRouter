# AMD-20261225-17 — Amendment A7: decisions from M6a (SPEC/PLAN 5.8 candidate)

**Trigger:**
- M6a raised SPEC questions Q48–Q57 ([M6a-shim-report.md](evidence/M6a-shim-report.md)).
- V6b passed on fakes, and V6a passed on the real User PATH with the Owner's yes ([V6a-result.md](evidence/V6a-result.md)). PR #7 was merged as `1d3591d`.
- The Owner answered Q48–Q57 as D39–D48 ([M6a-owner-decisions.md](evidence/M6a-owner-decisions.md)).

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.7 (A6) stay authoritative and unchanged until then.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.8 | [SPEC-AI-Quota-5.8-candidate.md](SPEC-AI-Quota-5.8-candidate.md) | Approved 5.7 + A7 |
| P5.8 | [PLAN-AI-Quota-5.8-candidate.md](PLAN-AI-Quota-5.8-candidate.md) | Approved 5.7 + A7 |
| Base | [SPEC 5.7](SPEC-AI-Quota-5.7-candidate.md) `14B1CBF3…8389`, [PLAN 5.7](PLAN-AI-Quota-5.7-candidate.md) `400A2E36…AA42` | Approved (A6); byte-unchanged |
| Evidence | [M6a-owner-decisions.md](evidence/M6a-owner-decisions.md), [M6a-shim-report.md](evidence/M6a-shim-report.md), [V6a-result.md](evidence/V6a-result.md) | |

Every changed or added line carries **A7**. Every other line is byte-identical to 5.7.
- SPEC: 13 lines change, including the title, the header and §0. 2 lines are added.
- PLAN: 10 lines change, including the title and the header.

No ADR changes. ADR 0004 (read-only shim) is already listed as due an amendment in SPEC §0. D42 is the detail that amendment needs: the shim writes only into the target's generation folder.

## 1. What needs your attention

**D45 is the one decision that changes behaviour for the user.** With it, the capability matrix sets `shimWraps: true` for `codex-cli` 0.179.0. An enabled shim then really launches `codex` with a managed account's `CODEX_HOME` when every condition of §4.3 holds. Until now the shim only passed through.

Two safeguards stay in place:
- **Nothing happens without two opt-ins.** The user must turn the shim on, which puts it in PATH (install never does, D47). The user must also turn auto-switch on for at least one managed account.
- **Any doubt falls back to the plain `codex`.** On any failed condition the shim passes through. `CODEX_HOME` already set or `AQ_BYPASS=1` always passes through.

Three decisions are not in code yet, and approving A7 makes them work to do:
- D45: the matrix change.
- D42: the app creates `admission.lock` when it opens the writer.
- D40: the window switches.

D46 is planned in M6b and D47 in the v0.2 release. Every other decision is already in the merged M6a code.

## 2. Changes

**SPEC 5.8:**

| Clause | Decision | Change |
|---|---|---|
| §0 | — | Lists D39–D48 among the Owner decisions. Records V6a and V6b as PASS for `codex-cli` 0.179.0. |
| §4.3 | **D44** | A renewal also writes the current `catalog.revision`. |
| §5.7 item 7 | **D47**, **D39**, **D42**, **D48** | Shim enable, not install, places the PATH entry, and the real path is stored at enable. New bullet: how the shim finds its data root. A path inside the data root is never the real binary. What the shim writes, and that the app creates `admission.lock`. Exit 127 with one `aq: ` line when the real `codex` cannot run. |
| §6.1 | **D40** | `aq-cli` lists `aq shim enable \| disable \| status`. |
| §6.3 | **D45** | `Shim wraps` for 0.179.0 is `yes`. A new Codex version stays `no` until it has its own row, V1 fixtures and an `aq run codex` run. |
| §6.5, new bullet | **D40** | `aq shim enable \| disable \| status`: plain text, what each does, usage error exit 2. The window's Settings switch and the card menu's "Auto-switch" call the same code. |
| §6.7 activation step 8 | **D41** | Turning auto-switch on clears `automation_suspended` in the same transaction. |
| §6.7 Shim PATH entry | **D43**, **D47** | "Exact" ignores ASCII case. Lookalikes are not the app's, other entries stay byte-identical and the value type is kept. Install never adds the entry; uninstall runs `aq shim disable` first. |

**PLAN 5.8:**

| Item | Decision | Change |
|---|---|---|
| M6a | D39–D45, D48 | Exit met on 25 Dec 2026 (PR #7). D45 and D42 remain to do after approval, and D40 comes with the v0.2 window work. |
| M6b | **D46** | Adds the §6.2 opt-in cadence and a fake-clock test of it. |
| M8 | **D47** | For v0.2: ship `bin\codex.exe`; uninstall runs `aq shim disable` first; install never adds the entry. T36 runs on the release package. |
| T31 | **D39**, **D48** | Data root found without `AQ_DATA_ROOT`; exit 127 with one `aq: ` line. |
| T33 | **D44**, **D41** | The renewal carries the new revision; opt-in lifts a suspension. |
| T36 | **D43**, **D47** | Case-insensitive match, lookalikes untouched, type kept, byte-identical after uninstall, install never adds. |
| T39 | **D42** | The shim never writes `state.db` or anything outside the generation folder. |
| T41 | **D45** | The shim itself is never the real binary; a version without `shimWraps` passes through. |

## 3. Effect on code

| Decision | Code | Tests | State |
|---|---|---|---|
| D39 | `aq_shim::resolve::data_root` | `shim_in_root_bin_finds_its_data_root_without_the_variable`; V6a | Merged (PR #7) |
| D40 | `aq shim …` in `aq-cli`, `aq_shim::setup`; `Cmd::SetAutoSwitch` | `t41_enable_*`; V6a | CLI merged; window switches to build |
| D41 | `Store::set_auto_switch` | `t33_writer_clears_the_target_while_automation_is_suspended` | Merged |
| D42 | `aq_shim::config_copy`; `aq_store::Admission` | `t32_*`, `t39_*` | Shim side merged; app creates `admission.lock` at writer open: to build |
| D43 | `aq_shim::path_entry` | `t36_*`; V6a (byte-identical User PATH) | Merged |
| D44 | `aq_core::routing::decide_with` | `t33_writer_sets_renews_switches_after_dwell_and_revokes` | Merged |
| D45 | `capability-matrix.json` (built-in matrix) | `t46_*` unsupported versions; a test that 0.179.0 wraps with the built-in matrix | To build after approval |
| D46 | Scheduler (`aq-app` runtime) | fake-clock cadence test | M6b |
| D47 | `scripts/package.ps1`, installer | T36 on the release package | v0.2 release (M8) |
| D48 | `aq_shim::launch::run` | `missing_real_codex_exits_127_with_one_line`, `run_codex_missing_real_binary_exits_127` | Merged |

## 4. Residual risks

- **D45:**
  - V6a ran with `fake-codex` as the real binary, so the real 0.179.0 was never launched through the shim with a target. The first real use happens only when the Owner turns on both opt-ins.
  - V6b covers byte-level transparency on the fake. Codex itself reads only `CODEX_HOME`, and `config.toml` / `AGENTS.md` are copied there.
  - A Codex behaviour that depends on other files in `~/.codex` (for example new ones a future version adds) would differ under the target. Mitigation: a new version stays `no` until it is checked (D45).
- **D41:** turning auto-switch on for one account resumes all automation, wake included once M6b exists. Every other opt-in is still off after a suspension, so only that account is affected.
- **D43:** a PATH entry that differs from `<root>\bin` only in non-ASCII case would be treated as not the app's. The app only ever writes ASCII paths it built itself.
- **D46:** until M6b, a target whose 5h runs low is noticed only at the user's interval (1/5/10 min). A target whose TTL lapses is replaced or cleared by row 2 of §4.3.

## 5. Approval

Approving A7 means approving the exact S5.8 and P5.8 below by SHA-256. It also accepts the merged M6a code (PR #7, `1d3591d`) for D39, D41, D43, D44 and D48 as the approved behaviour.

| File | SHA-256 |
|---|---|
| S5.8 SPEC-AI-Quota-5.8-candidate.md | `326392CE5FC08B3590968575D100248016B7D96CF5CD4C1ADA287F8577A56435` |
| P5.8 PLAN-AI-Quota-5.8-candidate.md | `F7F236B541E131C9E74899315648CFC1320AAD5421D963400563F79E1540EF97` |
