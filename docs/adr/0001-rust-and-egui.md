# ADR 0001 — Rewrite in Rust with egui

Date: 2026-12-22 · Status: accepted

## Context
4.1 is C# WinForms on .NET Framework plus Windows PowerShell scripts. The scripts are not on this machine, the EXE looks for them at its build path, and the user wants a single self-contained tool that other programs (the review harness, AgentRouter) can also call.

## Decision
Rewrite in Rust as a Cargo workspace (`aq-core`, `aq-providers`, `aq-store`, `aq-gui`, `aq-cli`, `aq-shim`). Use eframe/egui for the UI, with Segoe UI loaded from Windows at start-up. UI text is English.

## Evidence
egui spike (30 cards, 958 px window): 5.4 MB release exe, ~95 MB working set, ~0 idle CPU, 3 columns as specified. egui's default font renders Vietnamese as boxes; Segoe UI renders it correctly.

## Consequences
- No .NET runtime; one folder per version; easy rollback.
- Card drawing is custom painting, which suits the design but costs more than WinForms controls.
- Open risks: 125%/150% DPI and IME input must be verified in M4.
- egui ≥ 0.37 needs Rust ≥ 1.95; the toolchain was updated to 1.100.1.
