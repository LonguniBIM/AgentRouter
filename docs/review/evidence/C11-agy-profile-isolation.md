# C11 · agy 1.6.2: `USERPROFILE` does not isolate the login (2026-12-23, M2)

Observed on the Owner's machine while trying to capture a second Antigravity account for V1. All
emails are omitted.

| Step | Window | Command | Result |
|---|---|---|---|
| 1 | default profile | `agy login --status` | Signed in as account A |
| 2 | `USERPROFILE=D:\aq-test\agy-weekly` (new, empty) | `agy --no-server login --status` | `Error: not signed in` |
| 3 | same | `agy --no-server login`: the Owner signs in to account B in the browser | `Signed in as <B> (Antigravity Starter Quota).` |
| 4 | same | `agy --no-server login --status` | Signed in as B |
| 5 | **default profile**, new window | `agy login --status` | **Signed in as B**. Account A is no longer the default login. |

## Where the login is stored (file names and times only; no contents were read)

- `D:\aq-test\agy-weekly\.gemini\`: the login wrote `antigravity-unified-session` and
  `antigravity-cli\cache\onboarding.json`.
- `%USERPROFILE%\.gemini\`: the login wrote nothing. The last change was more than an hour before it.
- Windows Credential Manager has a generic credential `gemini:antigravity-unified`. It is per Windows
  user, **not** per `USERPROFILE`.

## Conclusion

In agy 1.6.2 the OAuth token lives in Windows Credential Manager (`gemini:antigravity-unified`),
shared by every `USERPROFILE`. A login under any `USERPROFILE` replaces the machine's default
Antigravity login.

This contradicts SPEC 5.1, which assumes `USERPROFILE` isolates the login. The affected parts are:
- §3.2 Source;
- §5 Register and Add, for Antigravity;
- §6 managed `profiles\agy\<id>\g<N>\`.

Under this behaviour, several Antigravity accounts cannot coexist on one Windows user. A read with
`USERPROFILE=<managed>` reads whatever account last signed in. This is a design question for the
Owner. M2 does not change the design.
