# ADR 0006 — Opt-in automation, wake-up rules, and release phases

Date: 2026-12-22 · Status: accepted

## Context
Auto-switching and wake-up requests change provider usage and may conflict with provider terms. The user accepted that risk with conditions. The Antigravity Cockpit extension on this machine also has an Auto Wake-up feature.

## Decision
- Auto-switch and wake-up are off by default and enabled per account; every action is written to the local action log.
- Wake-up runs on app start (autostart at Windows sign-in) inside working hours, only for idle 5h windows, with the smallest request the CLI allows. Antigravity's `Claude & GPT` group has its own toggle. Optional keep-awake re-wakes after each 5h reset. The user turns off Cockpit's Auto Wake-up.
- Phases: v0.1 read-only (dashboard, badge, runway, tray, `aq read/pick/plan`); v0.2 accounts, shim, auto-switch, wake-up; v0.3 Codex reset with an idempotency key.

## Consequences
v0.1 has no side effects on accounts and can be used daily, including by the review harness through `aq pick`. Every later write path is behind an explicit per-account switch.
