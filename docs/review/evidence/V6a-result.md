# V6a — shim placement on the real User PATH

**Date** 2026-12-25 00:13 · **Run by** the coordinator session, with the Owner's yes · **Result: PASS**

- Script: `scripts/m6a/v6a-placement.ps1`. Test data root: `D:\aq-test\m6a-v6a\AI-Quota`; the real binary is fake-codex
  (`D:\aq-test\m6a-v6a\real\codex.exe`, echo mode `args`). No real `codex` ran except, possibly, `--version`.
- Each host started with the PATH a new terminal gets (Machine + User from the registry).

## Enable

```
Shim enabled: D:\aq-test\m6a-v6a\AI-Quota\bin is first in the User PATH.
Real codex: C:\Users\<user>\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe (0.179.0)
Open a new terminal for the change to take effect.
entry:        D:\aq-test\m6a-v6a\AI-Quota\bin
first in PATH: yes
shim present: yes
real codex:   D:\aq-test\m6a-v6a\real\codex.exe
```

## Hosts

| Host | `codex` resolves to | What ran | Result |
|---|---|---|---|
| PowerShell 7 (-NoProfile) | `D:\aq-test\m6a-v6a\AI-Quota\bin\codex.exe` | shim → fake, argv ["--version"] | PASS |
| PowerShell 7 (profile) | `D:\aq-test\m6a-v6a\AI-Quota\bin\codex.exe` | shim → fake, argv ["--version"] | PASS |
| Windows PowerShell 5.1 (-NoProfile) | `D:\aq-test\m6a-v6a\AI-Quota\bin\codex.exe` | shim → fake, argv ["--version"] | PASS |
| Windows PowerShell 5.1 (profile) | `D:\aq-test\m6a-v6a\AI-Quota\bin\codex.exe` | shim → fake, argv ["--version"] | PASS |
| cmd | `D:\aq-test\m6a-v6a\AI-Quota\bin\codex.exe` | shim → fake, argv ["--version"] | PASS |
| Git Bash (login) | `D:\aq-test\m6a-v6a\AI-Quota\bin\codex.exe` | shim → fake, argv ["--version"] | PASS |
| Python shutil.which + subprocess | `D:\aq-test\m6a-v6a\AI-Quota\bin\codex.EXE` | shim → fake, argv ["--version"] | PASS |

## Disable and restore

```
Shim disabled: its entry was removed from the User PATH.
```

- User PATH after `aq shim disable` byte-identical to the backup (text and ExpandString): **True**
- Restored from the backup by the script: **False**

## Notes

- `aq shim enable` chose the installed desktop bundle (`codex` 0.179.0), as SPEC §5.7 prefers; that real `codex` ran `--version` only. The script then pinned the test root's `realCodexPath` to the fake, so no host ran the real `codex`.
- The User PATH was changed for about one minute, from enable to disable. It is now byte-identical to the backup, so the script did not need to restore it.
- The test root `D:\aq-test\m6a-v6a` remains. It holds the shim, the fake, `settings.json` and the PATH backup, and no login. The Owner may delete it.
- Not covered: a manual Ctrl+C in an interactive terminal (V6b covers Ctrl+Break on fakes), and Windows Terminal profiles other than the default shells above.
