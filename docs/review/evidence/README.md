# Evidence for the AI Quota 5.1 candidate

Read-only observations on the Owner's machine, 22 Dec 2026. No quota was spent, no reset was called, no credential file was read
by these scripts (the CLIs read their own credentials). Identifiers and emails are redacted.

| ID | File | What it shows |
|---|---|---|
| C01–C03 | `C01-codex-schema-identity.txt`, `C01-codex-schema-excerpt.json` | Codex 0.179.0 app-server schema identity (SHA-256, regenerated twice, identical) and verbatim definitions: integer `usedPercent`, reset outcomes, `idempotencyKey`/`creditId` descriptions, `ordinaryUsageAllowed`/`spendControlReached` semantics, `WorkspaceRouting.chatgptAccountId`. Regenerate with `codex app-server generate-json-schema --out <dir>`. |
| C04 | `C04-codex-probe.txt` | `account/read` returns `userId` and `workspaceRouting.chatgptAccountId`; `spendControlReached: true` with `ordinaryUsageAllowed: true`. Script: `scripts/probe-codex.js`. |
| C05 | `C05-codex-window-probe.txt` | Active window: `resetsAt` fixed across reads. One earlier idle observation (sliding `resetsAt`) recorded from the session. Script: `scripts/probe-window.js`. |
| C06 | `C06-codex-resolution.txt` | Desktop `codex.exe` 0.179.0 only in User PATH; npm `codex` 0.170.0 also installed; resolution order for PowerShell, `where.exe`, Python. |
| C07 | `C07-agy-usage.txt` | `agy usage --json` latency (3.1–3.8 s) and peak working set (198–235 MB), sanitized response. |
| C08b | `C08-agy-version-drift.txt` | `agy` changed 1.6.1 → 1.6.2 during the review (cause unknown); a weekly-only response and a 5h+weekly response were seen, most likely from different accounts. |
| C09 | `C09-r6-merge-order-check.txt` | Design model (in-memory SQLite 3.50.4): the raw union of two `dispatched` resets for one identity fails the partial unique index; transform-then-load yields both `quarantined`. Script: `scripts/r6_merge_order_check.py`. |
| C10 | `C10-r7-gate-reconfirm-check.txt` | Design model (in-memory SQLite): under S6, a readable-complete merge with a re-enabled unit that has historical `unknown` wake fails check 5; with the R7 gate rule the gate becomes `suspended` (`recovery_reconfirm`) and all actions are unchanged. Script: `scripts/r7_gate_reconfirm_check.py`. |

Limits: one machine, one Codex account (team plan), one Antigravity account. These are observations, not vendor guarantees.
