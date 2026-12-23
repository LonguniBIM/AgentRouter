# V1 · Result (M2, 2026-12-23): PASS

V1 (PLAN 5.1 §3) requires the adapters to parse real fixtures for every supported version. For
`agy`, that means both Antigravity shapes, `weekly-only` and `5h-weekly`. The shape comes from the
response, never from the version.

| CLI | Version | Shape | Fixture | Sanitized | Status |
|---|---|---|---|---|---|
| codex (desktop) | 0.179.0 | — | `codex/0.179.0/default-login` and the full v2 schema bundle | yes | PASS |
| codex (npm) | 0.170.0 | — | none: the matrix marks it unverified and read-only | — | n/a |
| agy | 1.6.2 | 5h-weekly | `agy/1.6.2/5h-weekly/default-login` (account A) | yes | PASS |
| agy | 1.6.2 | weekly-only | `agy/1.6.2/weekly-only/second-login` (account B, captured 2026-12-23T04:18:26Z) | yes | PASS |
| agy | 1.6.1 | both | — | — | **dropped from the capability matrix** (Owner decision D3). The binary is no longer installed. 1.6.1 is now an unknown version: read-only, with the banner. |

## Tests

All six tests in `crates/aq-providers/tests/m2_v1_fixtures.rs` pass:
- `v1_every_fixture_maps_to_its_golden_unit_json_byte_for_byte`
- `v1_real_codex_fixtures_match_their_raw_fields`
- `v1_real_agy_fixtures_match_their_raw_fields`
- `v1_full_codex_v2_schema_bundle_is_committed_with_the_fixtures`
- `v1_fixture_files_are_sanitized`
- `v1_real_fixtures_cover_every_verified_version_and_both_agy_shapes_per_version` (the coverage gate)

## A finding made while capturing account B

The capture of account B showed that `USERPROFILE` does not isolate the agy login. See
`C11-agy-profile-isolation.md`. This does not affect V1, but it is an open design question for
Antigravity accounts (M5).
