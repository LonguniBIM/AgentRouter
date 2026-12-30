//! V1 (PLAN 5.1 §3, M2 exit): the adapters parse the real shapes of the supported versions.
//!
//! - Every fixture under `tests/fixtures/protocol/` maps to its golden `unit.json` byte for byte.
//!   Set `AQ_BLESS_FIXTURES=1` to (re)write goldens after reviewing a mapping change.
//! - Every version the capability matrix lists as a verified read has real fixtures: Codex at
//!   least one; `agy` both shapes (`weekly-only` and `5h-weekly`) for **each** version.
//! - The full v2 schema bundle (SHA-256 `9d6e1292…3a67c`) is committed with the Codex fixtures.
//! - Every fixture file is sanitized: no email outside `example.invalid`, no long hex/base64 run,
//!   no user path or host name.

use aq_providers::capabilities::{Cli, Matrix};
use aq_providers::fixtures::{self, SCHEMA_BUNDLE, SCHEMA_BUNDLE_SHA256, golden_bytes};
use aq_providers::sanitize::check;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/protocol")
}

fn fixture_dirs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.join("meta.json").is_file() {
                out.push(p);
            } else {
                fixture_dirs(&p, out);
            }
        }
    }
}

fn meta(dir: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json")).unwrap()).unwrap()
}

fn rel(p: &Path) -> String {
    p.strip_prefix(root())
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn v1_every_fixture_maps_to_its_golden_unit_json_byte_for_byte() {
    let bless = std::env::var_os("AQ_BLESS_FIXTURES").is_some();
    let mut dirs = Vec::new();
    fixture_dirs(&root(), &mut dirs);
    assert!(!dirs.is_empty(), "no fixtures under {}", root().display());
    let mut failures = Vec::new();
    for d in &dirs {
        let m = meta(d);
        let mapped = match m["cli"].as_str() {
            Some("codex") => fixtures::codex_doc(d),
            Some("agy") => fixtures::agy_doc(d),
            other => panic!("{}: unknown cli {other:?}", rel(d)),
        }
        .unwrap_or_else(|e| panic!("{}: {e}", rel(d)));
        let doc = mapped.unwrap_or_else(|e| fixtures::error_doc(&e));
        let want = golden_bytes(&doc);
        let golden = d.join("unit.json");
        if bless {
            std::fs::write(&golden, &want).unwrap();
            continue;
        }
        match std::fs::read(&golden) {
            Ok(have) if have == want => {}
            Ok(_) => failures.push(format!("{}: unit.json differs", rel(d))),
            Err(_) => failures.push(format!("{}: unit.json missing", rel(d))),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The V1 coverage gate: every verified version has a real fixture, and for `agy` both shapes do.
#[test]
fn v1_real_fixtures_cover_every_verified_version_and_both_agy_shapes_per_version() {
    let m = Matrix::builtin();
    let mut dirs = Vec::new();
    fixture_dirs(&root(), &mut dirs);
    let real: Vec<(Value, PathBuf)> = dirs
        .into_iter()
        .map(|d| (meta(&d), d))
        .filter(|(m, _)| m["source"] == "real")
        .collect();
    let mut missing = Vec::new();
    for e in m.entries.iter().filter(|e| e.read && e.read_verified) {
        match e.cli {
            Cli::Codex => {
                if !real
                    .iter()
                    .any(|(m, _)| m["cli"] == "codex" && m["cliVersion"] == e.version.as_str())
                {
                    missing.push(format!("codex {}: no real fixture", e.version));
                }
            }
            Cli::Agy => {
                for shape in ["weekly-only", "5h-weekly"] {
                    // The shape is taken from the response, never from the version.
                    let found = real.iter().any(|(m, d)| {
                        m["cli"] == "agy"
                            && m["cliVersion"] == e.version.as_str()
                            && fixtures::agy_shape(
                                &serde_json::from_str(
                                    &std::fs::read_to_string(d.join("usage.json")).unwrap(),
                                )
                                .unwrap(),
                            ) == shape
                            && m["shape"] == shape
                    });
                    if !found {
                        missing.push(format!("agy {} {shape}: no real fixture", e.version));
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "V1 coverage: {missing:#?}");
}

fn real_dirs(cli: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    fixture_dirs(&root(), &mut dirs);
    dirs.into_iter()
        .filter(|d| {
            let m = meta(d);
            m["source"] == "real" && m["cli"] == cli
        })
        .collect()
}

fn read_value(d: &Path, name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(d.join(name)).unwrap()).unwrap()
}

/// Independent of the golden files: the real Codex fixtures map field by field as SPEC §3.1 says.
#[test]
fn v1_real_codex_fixtures_match_their_raw_fields() {
    let dirs = real_dirs("codex");
    assert!(!dirs.is_empty(), "no real Codex fixture");
    for d in dirs {
        let rl = read_value(&d, "rate-limits-read.json");
        let acc = read_value(&d, "account-read.json");
        let snap = rl
            .pointer("/rateLimitsByLimitId/codex")
            .filter(|v| v.is_object())
            .unwrap_or(&rl["rateLimits"]);
        let doc = fixtures::codex_doc(&d).unwrap().unwrap();
        for slot in ["primary", "secondary"] {
            let w = &snap[slot];
            let key = match w["windowDurationMins"].as_i64() {
                Some(300) => "fiveHour",
                Some(10080) => "weekly",
                other => panic!("{}: unexpected duration {other:?}", rel(&d)),
            };
            let used = w["usedPercent"].as_f64().unwrap();
            assert_eq!(doc[key]["state"], "valid", "{}", rel(&d));
            assert_eq!(
                doc[key]["remaining"].as_f64(),
                Some(100.0 - used),
                "{}",
                rel(&d)
            );
            assert_eq!(
                doc[key]["resetsAt"].as_str().unwrap(),
                aq_core::contract::rfc3339(w["resetsAt"].as_i64().unwrap())
            );
        }
        assert_eq!(doc["identity"]["verified"], true);
        assert_eq!(doc["identity"]["userId"], acc["userId"]);
        assert_eq!(
            doc["identity"]["chatgptAccountId"],
            acc["workspaceRouting"]["chatgptAccountId"]
        );
        assert_eq!(
            doc["restrictions"]["ordinaryUsageAllowed"],
            rl["ordinaryUsageAllowed"]
        );
        assert_eq!(
            doc["restrictions"]["spendControlReached"],
            snap["spendControlReached"]
        );
    }
}

/// Independent of the golden files: every real `agy` bucket maps to `remaining_fraction × 100`,
/// and the declared windows are exactly the `window` values present.
#[test]
fn v1_real_agy_fixtures_match_their_raw_fields() {
    let dirs = real_dirs("agy");
    assert!(!dirs.is_empty(), "no real agy fixture");
    for d in dirs {
        let usage = read_value(&d, "usage.json");
        let doc = fixtures::agy_doc(&d).unwrap().unwrap();
        let groups = usage
            .pointer("/command/data/groups")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(doc["groups"].as_array().unwrap().len(), groups.len());
        for (g, dg) in groups.iter().zip(doc["groups"].as_array().unwrap()) {
            assert_eq!(dg["name"], g["name"]);
            for (window, key) in [("5h", "fiveHour"), ("weekly", "weekly")] {
                let b = g["buckets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|b| b["window"] == window);
                match b {
                    None => assert_eq!(dg[key]["state"], "absent", "{}", rel(&d)),
                    Some(b) => {
                        let f = b["remaining_fraction"].as_f64().unwrap();
                        assert_eq!(dg[key]["state"], "valid", "{}", rel(&d));
                        assert_eq!(dg[key]["remaining"].as_f64(), Some(f * 100.0));
                        assert_eq!(dg[key]["resetsAt"].as_str(), b["reset_time"].as_str());
                    }
                }
            }
        }
        let shape = meta(&d)["shape"].as_str().unwrap().to_string();
        assert_eq!(fixtures::agy_shape(&usage), shape, "{}", rel(&d));
    }
}

#[test]
fn v1_full_codex_v2_schema_bundle_is_committed_with_the_fixtures() {
    for (version, want) in [
        ("0.179.0", SCHEMA_BUNDLE_SHA256),
        (
            "0.180.0-alpha.5.1",
            "68b720a428fddd590266098214a1c7708ffdab8c9ca26e57c4af2e118e03ad57",
        ),
        (
            "0.180.0",
            "68b720a428fddd590266098214a1c7708ffdab8c9ca26e57c4af2e118e03ad57",
        ),
    ] {
        let p = root()
            .join("codex")
            .join(version)
            .join("schema")
            .join(SCHEMA_BUNDLE);
        let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let hex: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hex, want, "{version}");
    }
}

#[test]
fn v1_fixture_files_are_sanitized() {
    let mut dirs = Vec::new();
    fixture_dirs(&root(), &mut dirs);
    let mut findings = Vec::new();
    for d in dirs {
        // Antigravity keys are SHA-256 of placeholder emails: allowed only when they match one.
        let mut allowed = Vec::new();
        if let Ok(u) = std::fs::read_to_string(d.join("unit.json"))
            && let Ok(v) = serde_json::from_str::<Value>(&u)
            && let (Some(k), Some(e)) = (v["key"].as_str(), v["email"].as_str())
        {
            assert!(
                e.ends_with("@example.invalid"),
                "{}: email not a placeholder",
                rel(&d)
            );
            assert_eq!(k, aq_core::validity::agy_key(e), "{}", rel(&d));
            allowed.push(k.trim_start_matches("Antigravity:agy-").to_string());
        }
        for f in std::fs::read_dir(&d).unwrap().flatten() {
            let text = std::fs::read_to_string(f.path()).unwrap_or_default();
            for x in check(&text, &allowed) {
                findings.push(format!(
                    "{}/{}: {x}",
                    rel(&d),
                    f.file_name().to_string_lossy()
                ));
            }
        }
    }
    assert!(findings.is_empty(), "{findings:#?}");
}
