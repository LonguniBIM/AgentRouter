# V2 · Unicode and DPI (2026-12-23, by hand 2026-12-24): PASS

PLAN 5.4 §3, V2. The gate asks for Windows scaling at 100/125/150%, a Telex keyboard typing `Tên có dấu` in Rename, a restart, and a stored nickname equal to the typed string byte for byte.

| Part | How | Result |
|---|---|---|
| T06b layout at 100/125/150% | `t06b_*`: 650, 958 and 1250 px, both tabs, the real layout code at those pixel ratios; nothing overlaps or leaves the window, and every card can be reached | PASS |
| Input-method text, precomposed and decomposed | `t08_*`: committed as an IME commit event, saved by the real engine, read back after a restart and from `state.db` | PASS |
| Unicode keyboard on the shipped program | `v2_real_window_rename_and_restart`: `aq-gui.exe`, F2, characters through the Windows message queue as Unicode keyboards deliver them (`VK_PACKET`), Enter, close, start again; bytes compared in `state.db`. Precomposed 14 bytes and decomposed 18 bytes, both identical. 6 of 6 runs in the final form | PASS, at the screen's own 100% |
| **A person typing with a real Telex keyboard** | `v2_by_hand` | PASS |
| **Windows itself set to 125% and 150%** | `v2_by_hand` at each setting | PASS |

**One earlier failure, in the test.** One run lost a space (`Tên códấu`). The test had posted "key down" and "character" as two separate messages, and the window handled the first before the second arrived; winit ignores a character without its key. For a real key, Windows queues the character before it delivers the key press, so the gap does not exist. The test now delivers both together.

**By hand (Owner, 2026-12-24).** Three runs of `v2_by_hand`, one per Windows setting. In each run the Owner renamed cards with Telex and closed the window; the program started again on the same data and was closed again; then the stored bytes were printed.

| Windows scaling | Window in the Owner's screenshot | Stored nickname, read after the restart |
|---|---|---|
| 100% | 960 px, `M4-screens/v2-by-hand-100.png` | `Tên có dấu`; also `Đi học` = `c4 90 69 20 68 e1 bb 8d 63` |
| 125% | 1200 px, `M4-screens/v2-by-hand-125.png` | `Tên có dấu` |
| 150% | 1441 px, `M4-screens/v2-by-hand-150.png` | `Tên có dấu` |

`Tên có dấu` was `54 c3 aa 6e 20 63 c3 b3 20 64 e1 ba a5 75` in all three runs: the 14 bytes of the precomposed string. In the screenshots no text or card is cut off or overlaps, apart from the last row, which scrolls. They show the Codex tab at the default window size; the Antigravity tab and the other widths are covered by `t06b_*`. Telex produced precomposed text, so the decomposed form is covered by the automated tests only.

The 100% run used the build from before D20; the other two used the current code.

The runs used this command, which opens the dashboard with invented accounts on the fakes:

```powershell
cargo test -p aq-gui --test real_window -- --ignored --nocapture v2_by_hand
```
