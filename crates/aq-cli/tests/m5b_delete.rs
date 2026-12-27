//! T58 and T61 through the real `aq.exe` (SPEC 5.12 §5.10, D74): a headless read puts an
//! interrupted deletion back and never deletes a folder; a deleted account is in no answer.

use aq_app::testkit::*;
use aq_store::delete::{Confirmation, Deletion};
use aq_store::hooks::{Hooks, NoHooks};
use aq_store::store::AccountRow;
use aq_store::{Error, Store, marks};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

const A: &str = "codex-acc1";
const B: &str = "codex-acc2";

struct At(&'static [&'static str]);

impl Hooks for At {
    fn at(&self, point: &str) -> aq_store::Result<()> {
        if self.0.contains(&point) {
            return Err(Error::Injected(point.into()));
        }
        Ok(())
    }
}

fn aq(lab: &Lab, args: &[&str]) -> (i32, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_aq"))
        .args(args)
        .envs(lab.env())
        .output()
        .unwrap();
    let text = String::from_utf8(o.stdout).unwrap() + &String::from_utf8(o.stderr).unwrap();
    (o.status.code().unwrap(), text)
}

fn dir(lab: &Lab, id: &str) -> PathBuf {
    lab.cfg.root.managed_account_dir("codex", id).unwrap()
}

/// Two managed accounts with proven folders.
fn seed(lab: &Lab, s: &Store) {
    for (n, id) in [(1, A), (2, B)] {
        let c = Cx::new(n, (20.0, 3), (40.0, 90));
        lab.managed_codex(s, id, &c.label, &c.identity(), &c.scenario());
        marks::write_owner(&dir(lab, id), &Store::owner_of(&s.account(id).unwrap())).unwrap();
        s.set_auto_switch(id, true, aq_store::now_epoch()).unwrap();
    }
}

fn confirm(a: AccountRow) -> Confirmation {
    Confirmation {
        account: a,
        delete_folder: true,
    }
}

/// Every path below `d`, without what the fakes write.
fn paths(d: &Path) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    let mut stack = vec![d.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p.clone());
            }
            if !p
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("fake-codex.")
            {
                out.insert(p);
            }
        }
    }
    out
}

fn refs(json: &str) -> Vec<(String, Value)> {
    let v: Value = serde_json::from_str(json.trim()).unwrap();
    v["units"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|u| Some((u["accountRef"].as_str()?.to_string(), u["fresh"].clone())))
        .collect()
}

#[test]
fn t58_a_headless_read_puts_back_and_never_deletes() {
    let lab = Lab::new();
    {
        let (_w, s) = lab.writer();
        seed(&lab, &s);
        // A: stopped before its commit. B: committed, its purge half done.
        let d = s.delete_account(
            &confirm(s.account(A).unwrap()),
            1,
            &At(&["delete:tx", "delete:back"]),
        );
        assert!(matches!(d, Deletion::NotPutBack(_)), "{d:?}");
        let d = s.delete_account(&confirm(s.account(B).unwrap()), 1, &NoHooks);
        assert_eq!(d, Deletion::Done);
        assert!(s.purge_deleted(B, &At(&["purge:c"])).is_some());
    }
    assert!(!dir(&lab, A).exists());
    let purging: Vec<_> = paths(&lab.cfg.root.profiles_dir())
        .into_iter()
        .filter(|p| p.to_string_lossy().contains(B))
        .collect();
    // A read without --refresh changes nothing on disk.
    let before = paths(&lab.cfg.root.profiles_dir());
    let (code, out) = aq(&lab, &["read"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(paths(&lab.cfg.root.profiles_dir()), before);

    let (code, out) = aq(&lab, &["read", "--refresh"]);
    assert_eq!(code, 0, "{out}");
    let line = out.lines().next().unwrap();
    assert!(refs(line).contains(&(A.to_string(), Value::Bool(true))));
    assert!(!out.contains(B));
    assert!(dir(&lab, A).join("g1").join("auth.json").is_file());
    let after = paths(&lab.cfg.root.profiles_dir());
    assert!(purging.iter().all(|p| after.contains(p)), "never deletes");
    assert!(purging.len() > 3);
}

#[test]
fn t61_a_deleted_id_is_in_no_answer() {
    let lab = Lab::new();
    {
        let (_w, s) = lab.writer();
        seed(&lab, &s);
    }
    assert_eq!(aq(&lab, &["read", "--refresh"]).0, 0);
    {
        let (_w, s) = lab.writer();
        for id in [A, B] {
            let a = s.account(id).unwrap();
            assert_eq!(s.delete_account(&confirm(a), 1, &NoHooks), Deletion::Done);
            assert_eq!(s.purge_deleted(id, &NoHooks), None);
        }
        // Whatever `hidden` says.
        s.conn()
            .execute("UPDATE account SET hidden = 0", [])
            .unwrap();
    }
    for args in [
        &["read"][..],
        &["read", "--refresh"],
        &["read", "--all"],
        &["pick", "codex"],
        &["pick", "--provider", "codex"],
        &["plan"],
        &["shim", "status"],
        &["run", "codex", "--", "--version"],
    ] {
        let (code, out) = aq(&lab, args);
        assert!(
            !out.contains(A) && !out.contains(B),
            "{args:?} {code} {out}"
        );
        assert!(!out.contains("deleted:"), "{args:?}: {out}");
    }
    // There is no command that deletes an account (D74).
    for args in [["delete", A], ["remove", A], ["accounts", "delete"]] {
        assert_ne!(aq(&lab, &args).0, 0);
    }
}
