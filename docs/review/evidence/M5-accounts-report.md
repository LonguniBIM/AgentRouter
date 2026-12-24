# M5 · Accounts (v0.2) — test report (2026-12-24)

**Scope.** PLAN 5.6 §2, row M5, against SPEC 5.6 §5.3 (Add, with the Antigravity isolation protocol), §5.4 (Re-login), §5.5 (Hide and restore), §5.9 (no deletion of promoted generations) and §6.4 (profiles). SPEC 5.6 (`3C15BED8…0803`) and PLAN 5.6 (`B34DABAE…632C`) were checked at the start and at the end and are unchanged.

**Result.** On fakes, in temporary data roots, T16, T17, T18, T40, T47 and T56 pass, and `scripts/check.ps1` exits 0 (211 tests passed, 0 failed, 18 ignored; the ignored ones are the real-CLI and real-window tests that need the Owner). The default logins are unchanged in every test that signs in. The Owner-run Antigravity Add on the real CLI **passed** on `agy` 1.6.4: see [M5-agy-add-owner-run.md](M5-agy-add-owner-run.md). The Owner answered SPEC questions Q42–Q47 below as D33–D38 ([M5-owner-decisions.md](M5-owner-decisions.md)); amendment A6 ([AMD-20261224-16](../AMD-20261224-16-A6-M5-Decisions.md)) carries them, and the Owner approved it on 2026-12-24 ([approval record](../AMD-20261224-16-A6-Approval.md)).

## What was built

- **Store** (`aq-store/src/store.rs`). A re-login records `g<N+1>` with `promotedAt = null` **before** its folder exists (`begin_generation`). Success promotes it, makes it active and increments `catalog.revision`, in one transaction (`promote_generation`). Deletion exists only for an unpromoted generation (`discard_generation`): it re-reads the row and refuses a promoted or active generation. At start-up, while holding the writer lock, the window deletes every unpromoted generation (`cleanup_unpromoted_generations`).
- **Provider** (`aq-providers/src/agy.rs`). `login_status` for one kind of run; `login` runs the official `agy login` as a profile run in the new folder. While it runs, each line goes to the window, so a verification link can be shown as text. Failures are classified from the CLI output (`classify_login`): rate limit, verification required, ineligible, workspace policy, setup required, expired code, denied, callback/port, timeout, browser, network, storage, code exchange, cancel, or unknown with the exit code.
- **Flows** (`aq-app/src/accounts.rs`, `engine.rs`).
  - Antigravity Add follows the isolation protocol of §5.3: (1) the default login's key K0; (2) the new `g1` must not be signed in, else `PROFILE`; (3) `agy login` in `g1`, bounded by the 300 s login timeout and Cancel; (4) a bracketed profile read gives K and the model groups; (5) the default login must still be K0, else `MAIN_CHANGED`, and the user is told; (6) K is bound in the catalog, or a duplicate points to the existing card.
  - Re-login, for managed accounts of both providers, creates `g<N+1>` with user-only access (D23) and logs in there. For Antigravity it runs the same protocol, with the bound key as the expected key. For Codex the stable identity (`userId`, `chatgptAccountId`) must match, so the same e-mail in another workspace is the wrong account. On success `g<N+1>` is promoted, the coordinator takes the new generation and revision, and the card is read again. On any other outcome `g<N+1>` is deleted.
  - On an `agy` version that is not isolation-verified, Add and Re-login are refused before any folder is made (`NotIsolated`), and the window does not offer them.
  - Every failure deletes the folder the flow created. Closing the window during a sign-in deletes it too; a crash leaves an unpromoted generation that the next start deletes.
- **Window** (`aq-gui`).
  - Card menu: **Re-login…** (managed accounts only) and **Hide…**.
  - Hide asks first and says it only hides.
  - Tab row: **Add…**, **Register existing…** and **Manage…** on Codex, and on Antigravity when `agy` is isolation-verified; otherwise only Refresh. When the row is too narrow for the three buttons (the Antigravity tab at the 650 px minimum, next to the model-group toggle), they are in one **Accounts…** menu, so T06b stays free of overlaps.
  - Full Manage window: every account with its state, search and "Hidden only", Hide or Restore, and Re-login for managed accounts. Old generations are shown as "N older login folders kept, size" for information only, with no delete action (§5.9).
  - While a sign-in runs, a link printed by the CLI is shown in a read-only field with **Copy link**. The app never opens it.

## Exit tests

| T-id | Test(s) | Result |
|---|---|---|
| T16 | `t16_failed_relogin_keeps_the_active_generation` (Codex: another account, same user in another workspace, timeout, cancel; Antigravity: another account, timeout, cancel; then a successful retry for both) | PASS |
| T17 | `t17_successful_relogin_promotes_and_keeps_the_old_generation` (both providers, while a process has its working folder in `g1`; revision + 1 per promotion; nicknames in Vietnamese kept; `g1` byte-identical and its process still running; the cards read `g2`; Manage shows one old generation) | PASS |
| T18 | `t18_hide_restart_restore` (engine: hide a Codex and an Antigravity card, restart, both still hidden and listed, revision unchanged (D8), restore, the right cards return and are read, credentials byte-identical); `t18_card_menu_hide_asks_and_only_hides`, `t18_manage_window_from_the_tab_row` (window) | PASS |
| T40 | `t40_startup_deletes_the_unpromoted_generation` (an interrupted re-login with files in `g2`, for both providers, and one interrupted before its folder existed; D33: an interrupted Add's folder in each provider is deleted, while a file, a name that is not an id, and a junction with its target outside are kept) | PASS |
| T47 | `t47_promoted_generations_are_never_deleted`: a process on `g1` across promotions to `g2` and `g3` and a restart; the `codexHome` returned by `pick_doc` (`g1`), read successfully after two more promotions; a staged `g4` deleted at start; a reset claimed against `g2` (aborted by the restart rules, `g2` kept); a backup taken while `g1` was active. The store refuses to delete `g1`–`g3`. `t47_no_other_code_path_deletes_folders` locks the list of folder deletions in the product crates. | PASS |
| T56 | `t56_agy_add_protocol` (success binds the key, every run in `g1` is a profile run and no default-login run sets the variable, a link is shown while the login waits; `PROFILE`; `MAIN_CHANGED` with its message; duplicate → pointer to the existing card; each deletes `g1`); `t56_agy_failure_reasons` (wrong account on Re-login deletes `g2`; 14 failure fixtures, unknown text, no session saved); `t56_unverified_agy_offers_no_add_or_relogin` (`agy` 1.6.2 and an unknown 9.9.9); `t56_relogin_dialog_and_link_as_text` (with the D36 browser warning), `t56_narrow_tab_row_keeps_add_in_a_menu` and the updated `t54_*` window tests | PASS |

Earlier tests that changed with M5:
- `t54_antigravity_tab_actions_follow_the_version`: on an isolation-verified `agy`, **Add…** and **Manage…** are now offered (they were Codex-only before M5).
- `t19_menu_cycles_never_act_on_the_previous_card`: the menu is now two items taller. When it covers the next card's menu button, the test closes it first with Esc, as a user would. Its checks are unchanged.
- T15 (Codex Add) is unchanged and passes. `Pending::discard` now also refuses to delete the folder of an id that is in the catalog.

## Gates and checks

| Check | Result |
|---|---|
| `pwsh -NoProfile -File scripts/check.ps1` | exit 0: fmt, clippy `-D warnings`, 211 passed, 0 failed, 18 ignored |
| Owner-run Antigravity Add on the real CLI | **PASS** on `agy` 1.6.4, 2026-12-24 ([record](M5-agy-add-owner-run.md), [check script](../../../scripts/m5/agy_add_check.py)) |
| Real CLIs used by this session | Read-only only: `agy login --help`, to see the login flags. No sign-in, no `-p`, no wake or reset. |

## Findings

1. **`agy login` opens the browser itself.** `agy login --help` (1.6.4) lists `--no-browser`, which prints the URL but then expects the authorization code pasted on stdin. The app runs `agy login` (SPEC §5.3) with stdin closed, so `agy` opens the default browser. That tab can sign in a Google account that is already open there (the V10 trap). The app shows any link `agy` prints as text and never opens one. See Q45.
2. **The Owner run** showed that `agy login` 1.6.4 runs without a console and with stdin closed, and opens the browser itself. No failure was seen, so the real failure texts are still unverified (D37).
3. **The check script printed a full key.** Its first "after" run printed the default unit's full key (a SHA-256 of the e-mail) in the published lines. The script now masks keys as `<acct:sha8>`; nothing was committed with the full key.

## SPEC questions for the Owner (Q42–Q47)

Each states the interpretation implemented. Nothing in the SPEC or PLAN was changed. **Answered:** the Owner took every proposal; Q42–Q47 are D33–D38 ([M5-owner-decisions.md](M5-owner-decisions.md)). For Q42 the start-up deletion of an interrupted Add's folder (D33) was added after the answer, with its test in T40.

- **Q42. An interrupted Add leaves an unrecorded `g1`.** The catalog row of a new account can only be written once its identity is known, and a `generation` row needs that account row (foreign key). So an Add that is killed mid-login leaves `profiles\<provider>\<id>\g1` with no record. §5.4 deletes only generations "recorded in `generation` with `promotedAt = null`". Implemented: such a folder is **not** deleted at start-up; Add never reuses that id. Should start-up also delete folders under `profiles\` whose id is not in the catalog?
- **Q43. "The default login did not change" on Codex Re-login (§5.4).** Implemented for Antigravity (protocol step 5). For Codex it is not checked at run time: a Codex login writes only to its `CODEX_HOME`, and there is no shared credential store. The tests check that `~/.codex` is byte-identical. Confirm, or ask for a run-time read of `~/.codex` before and after.
- **Q44. Numbers of failed re-logins are reused.** `g<N+1>` is the highest recorded number + 1. A failed attempt deletes its row and folder, so the next attempt gets the same number. An unpromoted generation is never handed out (pick, shim, actions and backups only use promoted ones). Confirm, or require numbers never to be reused.
- **Q45. The browser `agy login` opens by itself.** See Finding 1. Options:
  - (a) keep `agy login` as the SPEC says, and tell the user in the Add dialog to close that tab and use the shown link in a private window;
  - (b) run `agy login --no-browser` and add a field where the user pastes the authorization code, which the app passes to `agy` on stdin. The app would handle that code, which the SPEC does not provide for.

  Implemented: (a). The Add dialog says that `agy` may open the browser itself, that another Google account may already be signed in there, and to choose the account to add or use the shown link in a private window.
- **Q46. Failure reasons are matched by keywords not yet seen in real `agy` output.** Unknown text is shown as "unknown" with the exit code; it is never guessed as another reason. Accept, with real failure texts added as fixtures when they are seen (as V1 does for reads)?
- **Q47. What Manage lists.** §5.5 says Manage "lists broken and hidden accounts". Implemented: every catalog account, with its state (hidden, not read, or the last attempt's status), search, and "Hidden only". The default logins are not listed: they are not in the catalog. Confirm.

## Data and safety

Every test has its own temporary data root, CLI homes and fake CLIs. No test touched `%LOCALAPPDATA%\AI-Quota`, `~/.codex`, the real `USERPROFILE`, or the registered real folders. No token file or Credential Manager entry was read, and no e-mail is in this report.
