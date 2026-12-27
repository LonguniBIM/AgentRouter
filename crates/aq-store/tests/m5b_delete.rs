//! T58 (store part) — deleting an account (SPEC 5.12 §5.10): the steps, the refusals, faults and
//! process death around every step, the reconciliation table, and when a purge may act.

mod common;

use aq_store::delete::{Confirmation, Deletion, LoginFolder, Refusal};
use aq_store::guard::Deleted;
use aq_store::hooks::{Hooks, NoHooks};
use aq_store::journal::{Branch, Journal};
use aq_store::lock::{AdmissionLock, WriterLock};
use aq_store::marks::{self, Owner, Purge};
use aq_store::recovery::{Env, Outcome};
use aq_store::store::{AccountRow, NewAccount};
use aq_store::{Error, Store, junction};
use common::*;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::time::Duration;

const X: &str = "codex-acc1-00000000000000aa";
const N: &str = "0123456789abcdef";
const OTHER_N: &str = "fedcba9876543210";

/// Everything below `dir`, links not followed: files by hash, folders and links by kind.
fn tree(dir: &Path) -> BTreeMap<PathBuf, String> {
    fn walk(base: &Path, d: &Path, out: &mut BTreeMap<PathBuf, String>) {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(base).unwrap().to_path_buf();
            if aq_store::paths::is_reparse_point(&p) {
                out.insert(rel, "link".into());
            } else if p.is_dir() {
                out.insert(rel, "dir".into());
                walk(base, &p, out);
            } else {
                out.insert(rel, sha(&p));
            }
        }
    }
    let mut out = BTreeMap::new();
    if dir.exists() {
        walk(dir, dir, &mut out);
    }
    out
}

struct Lab {
    r: Root,
    /// A folder outside the data root that a junction in the login folder points to.
    outside: PathBuf,
    w: Option<WriterLock>,
    s: Option<Store>,
}

impl Lab {
    /// One managed account `X` with two generations, a junction and a read-only file, proven.
    fn new() -> Lab {
        Lab::of("codex")
    }
    fn of(provider: &str) -> Lab {
        let r = root();
        let outside = r._dir.path().join("outside");
        std::fs::create_dir_all(outside.join("sub")).unwrap();
        std::fs::write(outside.join("sub").join("keep.txt"), "keep").unwrap();
        let (w, s) = writer(&r.root);
        let lab = Lab {
            r,
            outside,
            w: Some(w),
            s: Some(s),
        };
        lab.managed(provider, X, "me");
        let dir = lab.dir(provider, X);
        std::fs::create_dir_all(dir.join("g2").join("deep").join("er")).unwrap();
        let locked = dir.join("g2").join("deep").join("er").join("readonly.txt");
        std::fs::write(&locked, "x").unwrap();
        let mut p = std::fs::metadata(&locked).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&locked, p).unwrap();
        junction::create(&dir.join("g1").join("skills"), &lab.outside).unwrap();
        lab
    }
    fn managed(&self, provider: &str, id: &str, identity: &str) {
        self.s()
            .add_account(
                &NewAccount {
                    provider: provider.into(),
                    ..codex(id, identity)
                },
                NOW,
            )
            .unwrap();
        let dir = self.dir(provider, id);
        std::fs::create_dir_all(dir.join("g1")).unwrap();
        std::fs::write(dir.join("g1").join("login.txt"), identity).unwrap();
        marks::write_owner(&dir, &owner(provider, id, identity)).unwrap();
    }
    fn s(&self) -> &Store {
        self.s.as_ref().unwrap()
    }
    fn dir(&self, provider: &str, id: &str) -> PathBuf {
        self.r.root.managed_account_dir(provider, id).unwrap()
    }
    fn stage(&self, phase: &str, n: &str) -> PathBuf {
        self.dir("codex", X)
            .with_file_name(format!("{X}.{phase}-{n}"))
    }
    fn profiles(&self) -> BTreeMap<PathBuf, String> {
        tree(&self.r.root.profiles_dir())
    }
    fn digest(&self) -> String {
        aq_store::digest::logical_digest(self.s().conn(), "main").unwrap()
    }
    /// What the dialog shows now.
    fn confirm(&self, id: &str) -> Confirmation {
        let account = self.s().account(id).unwrap();
        Confirmation {
            delete_folder: self.s().login_folder(&account).deletable(),
            account,
        }
    }
    /// The process ends and starts again.
    fn restart(&mut self) {
        self.s = None;
        self.w = None;
        let (w, s) = writer(&self.r.root);
        (self.w, self.s) = (Some(w), Some(s));
    }
    fn deleted(&self) -> Vec<AccountRow> {
        self.s().deleted_accounts().unwrap()
    }
    fn nothing_left(&self, what: &str) {
        let left: Vec<_> = self
            .profiles()
            .into_keys()
            .filter(|p| p.to_string_lossy().contains(X))
            .collect();
        assert!(left.is_empty(), "{what}: {left:?}");
        assert_eq!(
            std::fs::read(self.outside.join("sub").join("keep.txt")).unwrap(),
            b"keep"
        );
    }
    /// Deletes `X` up to the commit; the folder stays staged. Returns its number.
    fn staged(&self) -> String {
        let d = self.s().delete_account(&self.confirm(X), NOW, &NoHooks);
        assert_eq!(d, Deletion::Done);
        Deleted::parse(&self.deleted()[0].stable_identity)
            .unwrap()
            .n
            .unwrap()
    }
}

fn owner(provider: &str, id: &str, identity: &str) -> Owner {
    Owner {
        provider: provider.into(),
        id: id.into(),
        h: marks::identity_hash(provider, identity),
    }
}

/// Fails or dies at the named points, every time.
struct At<'a> {
    points: &'a [&'a str],
    dies: bool,
}

struct Death;

impl Hooks for At<'_> {
    fn at(&self, point: &str) -> aq_store::Result<()> {
        if !self.points.contains(&point) {
            return Ok(());
        }
        if self.dies {
            resume_unwind(Box::new(Death));
        }
        Err(Error::Injected(point.into()))
    }
}

/// Runs `f`; `None` if the process died in it.
fn alive<T>(f: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(t) => Some(t),
        Err(p) if p.is::<Death>() => None,
        Err(p) => resume_unwind(p),
    }
}

#[test]
fn t58_a_managed_account_goes_with_everything_in_its_folder() {
    for provider in ["codex", "antigravity"] {
        let lab = Lab::of(provider);
        let other = "codex-acc2-00000000000000bb";
        lab.managed(provider, other, "you");
        let s = lab.s();
        s.set_hidden(X, true, NOW).unwrap();
        s.set_nickname(X, Some("mine"), NOW).unwrap();
        if provider == "codex" {
            s.set_wake(X, "", true, NOW).unwrap();
            s.set_auto_switch(X, true, NOW).unwrap();
            s.set_auto_switch(other, true, NOW).unwrap();
        }
        let revision = s.gates().unwrap().catalog_revision;
        let before = tree(&lab.dir(provider, other));
        let c = lab.confirm(X);
        assert!(c.delete_folder);
        assert_eq!(s.delete_account(&c, NOW + 5, &NoHooks), Deletion::Done);
        assert_eq!(s.gates().unwrap().catalog_revision, revision + 1);
        assert_eq!(s.purge_deleted(X, &NoHooks), None);
        lab.nothing_left(provider);
        let gone = &lab.deleted()[0];
        let d = Deleted::parse(&gone.stable_identity).unwrap();
        assert_eq!((d.id.as_str(), d.h), (X, owner(provider, X, "me").h));
        assert!(d.n.is_some_and(|n| marks::is_hex(&n, 16)));
        // The other account is untouched, in the catalog and on disk.
        assert_eq!(s.accounts().unwrap().len(), 1);
        assert_eq!(tree(&lab.dir(provider, other)), before);
        assert!(s.optin(other, "", "auto_switch").unwrap() == (provider == "codex"));
        // Sent twice: the second one finds nothing to delete.
        assert_eq!(
            s.delete_account(&c, NOW + 6, &NoHooks),
            Deletion::Refused(Refusal::Changed)
        );
        assert_eq!(s.reconcile(&NoHooks).unwrap(), []);
    }
}

/// A registered folder is not opened or changed, and a program that uses it changes nothing; a
/// managed account whose folder is gone loses its card.
#[test]
fn t58_registered_and_missing_folders() {
    for provider in ["codex", "antigravity"] {
        let lab = Lab::of(provider);
        let ext = lab.r._dir.path().join("mine");
        std::fs::create_dir_all(ext.join("in")).unwrap();
        std::fs::write(ext.join("in").join("auth.json"), "{}").unwrap();
        lab.s()
            .add_account(
                &NewAccount {
                    provider: provider.into(),
                    external_path: Some(ext.to_string_lossy().into_owned()),
                    ..codex("ext1", "ext")
                },
                NOW,
            )
            .unwrap();
        let _open = std::fs::File::open(ext.join("in").join("auth.json")).unwrap();
        let (before, profiles) = (tree(&ext), lab.profiles());
        let c = lab.confirm("ext1");
        assert!(!c.delete_folder);
        assert_eq!(lab.s().delete_account(&c, NOW, &NoHooks), Deletion::Done);
        assert_eq!(lab.s().purge_deleted("ext1", &NoHooks), None);
        assert_eq!((tree(&ext), lab.profiles()), (before, profiles));
        assert_eq!(lab.deleted()[0].external_path.as_deref(), Some(""));

        std::fs::rename(lab.dir(provider, X), lab.r._dir.path().join("moved")).unwrap();
        let c = lab.confirm(X);
        assert!(!c.delete_folder);
        assert_eq!(lab.s().delete_account(&c, NOW, &NoHooks), Deletion::Done);
        assert_eq!(lab.s().purge_deleted(X, &NoHooks), None);
        assert!(lab.s().accounts().unwrap().is_empty());
    }
}

/// D72: each refusal leaves the state and every folder as they were.
#[test]
fn t58_refusals_change_nothing() {
    let refused = |lab: &Lab, c: &Confirmation, want: Refusal| {
        let before = (lab.digest(), lab.profiles());
        let d = lab.s().delete_account(c, NOW, &NoHooks);
        assert_eq!(d, Deletion::Refused(want.clone()));
        assert!(!want.text().is_empty());
        assert_eq!((lab.digest(), lab.profiles()), before, "{want:?}");
    };
    // An open action of this account, in each state and of each kind; of another one: none.
    for (kind, state, outcome) in [
        ("reset", "claimed", None),
        ("reset", "dispatched", None),
        ("reset", "quarantined", Some("unknown")),
        ("wake", "dispatched", None),
    ] {
        for mine in [true, false] {
            let lab = Lab::new();
            let other = "codex-acc2-00000000000000bb";
            lab.managed("codex", other, "you");
            let (unit, identity) = if mine { (X, "me") } else { (other, "you") };
            if kind == "wake" {
                lab.s()
                    .conn()
                    .execute(
                        "UPDATE wake_gate SET state = 'in_flight', attempt_id = 'a' WHERE unit = ?1",
                        [unit],
                    )
                    .unwrap();
            }
            Fx { c: lab.s().conn() }.action("a", kind, unit, identity, state, outcome, NOW);
            lab.s()
                .conn()
                .execute("UPDATE meta SET recovery_state = 'ok'", [])
                .unwrap();
            let c = lab.confirm(X);
            if mine {
                refused(&lab, &c, Refusal::OpenAction);
            } else {
                assert_eq!(lab.s().delete_account(&c, NOW, &NoHooks), Deletion::Done);
            }
        }
    }
    let lab = Lab::new();
    let c = lab.confirm(X);
    let dir = lab.dir("codex", X);
    // A launch is between its check and its spawn.
    let l = AdmissionLock::shared(&lab.r.root, Duration::from_secs(1)).unwrap();
    refused(&lab, &c, Refusal::LockTimeout);
    drop(l);
    // A file, and a folder, open inside.
    let f = std::fs::File::open(dir.join("g1").join("login.txt")).unwrap();
    refused(&lab, &c, Refusal::InUse);
    drop(f);
    let f = aq_store::fsutil::hold_dir(&dir.join("g2").join("deep")).unwrap();
    refused(&lab, &c, Refusal::InUse);
    drop(f);
    // Another process publishes an activation or a recovery.
    Journal::new_recovery(EPOCH, "11111111-2222-3333-4444-555555555555", NOW)
        .publish(&lab.r.root, Duration::from_secs(1))
        .unwrap();
    refused(&lab, &c, Refusal::Journal);
    std::fs::remove_file(lab.r.root.activation_json()).unwrap();
    // `<id>` is a link, whatever it points to.
    let away = lab.r._dir.path().join("away");
    std::fs::rename(&dir, &away).unwrap();
    junction::create(&dir, &away).unwrap();
    assert_eq!(lab.s().login_folder(&c.account), LoginFolder::Link);
    refused(&lab, &c, Refusal::Link);
    junction::remove_link_or_dir(&dir).unwrap();
    // The folder that the dialog promised to delete is gone, or is not proven any more.
    refused(&lab, &c, Refusal::Changed);
    std::fs::rename(&away, &dir).unwrap();
    std::fs::remove_file(dir.join(marks::OWNER)).unwrap();
    refused(&lab, &c, Refusal::Changed);
    marks::write_owner(&dir, &owner("codex", X, "me")).unwrap();
    // Every field of the login that the dialog showed.
    let change = |f: &dyn Fn(&mut AccountRow)| {
        let mut c = c.clone();
        f(&mut c.account);
        refused(&lab, &c, Refusal::Changed);
    };
    change(&|a| a.active_generation = Some(2));
    change(&|a| a.stable_identity = "you".into());
    change(&|a| a.kind = "external".into());
    change(&|a| a.provider = "antigravity".into());
    change(&|a| a.external_path = Some("C:\\x".into()));
    change(&|a| a.id = "codex-acc9".into());
    // A new name, or hiding, does not invalidate it.
    lab.s().set_nickname(X, Some("other"), NOW).unwrap();
    lab.s().set_hidden(X, true, NOW).unwrap();
    assert_eq!(lab.s().delete_account(&c, NOW, &NoHooks), Deletion::Done);
}

/// An error, or the end of the process, before and after each step up to the commit, also when
/// the folder cannot be renamed back: the account ends complete, or deleted with nothing left.
#[test]
fn t58_faults_before_and_after_each_step() {
    let mut seen = [0, 0];
    for points in [
        vec!["delete:rename"],
        vec!["delete:renamed"],
        vec!["delete:renamed", "delete:back"],
        vec!["delete:begin"],
        vec!["delete:begin", "delete:back"],
        vec!["delete:tx"],
        vec!["delete:tx", "delete:back"],
        vec!["delete:tx", "delete:reread"],
        vec!["delete:committed"],
        vec!["delete:committed", "delete:reread"],
    ] {
        for dies in [false, true] {
            // A headless read may come first at the restart.
            for headless in [false, true] {
                let what = format!("{points:?} dies {dies} headless {headless}");
                let mut lab = Lab::new();
                let c = lab.confirm(X);
                let before = tree(&lab.dir("codex", X));
                let at = At {
                    points: &points,
                    dies,
                };
                let d = alive(|| lab.s().delete_account(&c, NOW, &at));
                assert_eq!(d.is_none(), dies, "{what}");
                if let Some(d) = d {
                    let reread = points.contains(&"delete:reread");
                    let back = points.contains(&"delete:back");
                    match d {
                        Deletion::Unknown(_) => assert!(reread, "{what}"),
                        Deletion::NotPutBack(_) => assert!(back, "{what}"),
                        Deletion::Refused(_) => assert!(!reread && !back, "{what}"),
                        Deletion::Done => assert_eq!(points, ["delete:committed"], "{what}"),
                    }
                    if back {
                        let a = lab.s().account(X).unwrap();
                        assert!(matches!(lab.s().login_folder(&a), LoginFolder::Staged(_)));
                    } else if !reread && points != ["delete:committed"] {
                        assert_eq!(tree(&lab.dir("codex", X)), before, "{what}");
                    }
                }
                lab.restart();
                if headless {
                    let disk = lab.profiles();
                    let back = lab.s().put_back_interrupted(&NoHooks).unwrap();
                    if back.is_empty() {
                        assert_eq!(lab.profiles(), disk, "{what}");
                    }
                }
                assert_eq!(lab.s().reconcile(&NoHooks).unwrap(), [], "{what}");
                let once = (lab.digest(), lab.profiles());
                assert_eq!(lab.s().reconcile(&NoHooks).unwrap(), []);
                assert_eq!((lab.digest(), lab.profiles()), once, "{what}");
                let live = lab.s().accounts().unwrap().len();
                seen[live] += 1;
                if live == 1 {
                    assert_eq!(tree(&lab.dir("codex", X)), before, "{what}");
                    assert_eq!(lab.s().account(X).unwrap(), c.account);
                    assert!(lab.s().kept_folders().unwrap().is_empty());
                } else {
                    assert!(points[0] == "delete:committed", "{what}");
                    lab.nothing_left(&what);
                }
            }
        }
    }
    assert!(seen[0] > 0 && seen[1] > 0);
}

/// An earlier attempt left the folder staged: the next confirmed deletion uses it.
#[test]
fn t58_a_deletion_goes_on_with_a_staged_folder() {
    let lab = Lab::new();
    let at = At {
        points: &["delete:tx", "delete:back"],
        dies: false,
    };
    let d = lab.s().delete_account(&lab.confirm(X), NOW, &at);
    assert!(matches!(d, Deletion::NotPutBack(_)));
    let c = lab.confirm(X);
    assert!(c.delete_folder);
    assert_eq!(lab.s().delete_account(&c, NOW, &NoHooks), Deletion::Done);
    assert_eq!(lab.s().purge_deleted(X, &NoHooks), None);
    lab.nothing_left("staged");
}

/// An error, or the end of the process, at each of (a) to (e): the next start finishes, and what
/// is in `login` is never put back.
#[test]
fn t58_an_interrupted_purge_is_finished_at_the_next_start() {
    for point in [
        "purge:a",
        "purge:folder",
        "purge:a-done",
        "purge:b",
        "purge:b-done",
        "purge:c",
        "half",
        "purge:c-done",
        "purge:d",
        "purge:d-done",
        "purge:e",
        "purge:e-done",
    ] {
        for dies in [false, true] {
            let what = format!("{point} dies {dies}");
            let mut lab = Lab::new();
            let n = lab.staged();
            let points = [if point == "half" { "purge:c" } else { point }];
            let at = At {
                points: &points,
                dies,
            };
            let left = alive(|| lab.s().purge_deleted(X, &at));
            if point == "half" {
                // Part of the login is already gone.
                let login = lab.stage("purging", &n).join("login");
                std::fs::remove_file(login.join(marks::OWNER)).unwrap();
                std::fs::remove_dir_all(login.join("g1")).unwrap();
            }
            if let Some(left) = left {
                assert!(left.is_some(), "{what}: cleanup pending");
            }
            // The step that cannot be done stays pending, however often it is tried.
            if !dies && point.len() == "purge:a".len() {
                for _ in 0..2 {
                    assert_eq!(lab.s().reconcile(&at).unwrap().len(), 1, "{what}");
                }
            }
            lab.restart();
            let disk = lab.profiles();
            assert!(lab.s().put_back_interrupted(&NoHooks).unwrap().is_empty());
            assert_eq!(lab.profiles(), disk, "a headless read deletes nothing");
            assert_eq!(lab.s().reconcile(&NoHooks).unwrap(), [], "{what}");
            lab.nothing_left(&what);
        }
    }
}

/// `<id>.purging-<n>` of the exact number was already there, with the staged folder beside it:
/// only an empty one, or one with nothing but the mark's temporary file, is used. Any other stops
/// the purge, now and at the next start, and every byte of both stays.
#[test]
fn t58_a_purge_folder_that_was_already_there() {
    let mark = |o: Owner, n: &str| Purge {
        owner: o,
        n: n.into(),
    };
    let mine = || owner("codex", X, "me");
    type Make<'a> = Box<dyn Fn(&Path, &str) + 'a>;
    let folder = |f: Make<'static>| -> Make<'static> {
        Box::new(move |p, n| {
            std::fs::create_dir(p).unwrap();
            f(p, n);
        })
    };
    let marked = move |o: Owner, n: Option<&'static str>| -> Make<'static> {
        Box::new(move |p, right| {
            marks::write_purge(p, &mark(o.clone(), n.unwrap_or(right))).unwrap();
        })
    };
    let cases: Vec<(&str, bool, Make)> = vec![
        ("empty", true, folder(Box::new(|_, _| {}))),
        (
            "temporary file",
            true,
            folder(Box::new(|p, _| {
                std::fs::write(p.join(".aq-purge.tmp"), "1 co").unwrap();
            })),
        ),
        ("right mark", true, folder(marked(mine(), None))),
        (
            "unmarked content",
            false,
            folder(Box::new(|p, _| {
                std::fs::create_dir(p.join("login")).unwrap();
                std::fs::write(p.join("login").join("a"), "a").unwrap();
            })),
        ),
        (
            "other provider",
            false,
            folder(marked(owner("antigravity", X, "me"), None)),
        ),
        (
            "other id",
            false,
            folder(marked(owner("codex", "codex-acc7", "me"), None)),
        ),
        (
            "other owner",
            false,
            folder(marked(owner("codex", X, "you"), None)),
        ),
        ("other number", false, folder(marked(mine(), Some(OTHER_N)))),
        (
            "malformed",
            false,
            folder(Box::new(|p, _| {
                std::fs::write(p.join(marks::PURGE), "1 codex\n").unwrap();
            })),
        ),
        (
            "further entry",
            false,
            folder(Box::new(move |p, n| {
                marks::write_purge(p, &mark(mine(), n)).unwrap();
                std::fs::write(p.join("mine.txt"), "x").unwrap();
            })),
        ),
        (
            "both",
            false,
            folder(Box::new(move |p, n| {
                marks::write_purge(p, &mark(mine(), n)).unwrap();
                std::fs::create_dir(p.join("login")).unwrap();
                std::fs::write(p.join("login").join("a"), "a").unwrap();
            })),
        ),
        (
            "login is a file",
            false,
            folder(Box::new(move |p, n| {
                marks::write_purge(p, &mark(mine(), n)).unwrap();
                std::fs::write(p.join("login"), "a").unwrap();
            })),
        ),
        (
            "a file",
            false,
            Box::new(|p, _| std::fs::write(p, "x").unwrap()),
        ),
        (
            "a link",
            false,
            Box::new(|p, _| {
                let t = p.ancestors().nth(4).unwrap().join("outside");
                junction::create(p, &t).unwrap();
            }),
        ),
    ];
    for (name, used, make) in cases {
        let mut lab = Lab::new();
        let n = lab.staged();
        let p = lab.stage("purging", &n);
        make(&p, &n);
        let before = lab.profiles();
        let left = lab.s().purge_deleted(X, &NoHooks);
        if used {
            assert_eq!(left, None, "{name}");
            lab.nothing_left(name);
            continue;
        }
        let left = left.unwrap_or_else(|| panic!("{name}: not pending"));
        assert!(left.path.starts_with(p.parent().unwrap()), "{name}");
        for _ in 0..2 {
            lab.restart();
            assert_eq!(
                lab.s().reconcile(&NoHooks).unwrap(),
                std::slice::from_ref(&left),
                "{name}"
            );
            assert_eq!(lab.profiles(), before, "{name}: every byte");
            let kept = lab.s().kept_folders().unwrap();
            assert!(kept.contains(&p) && kept.contains(&lab.stage("deleting", &n)));
        }
        // Moved away by the user, the purge ends.
        std::fs::rename(&p, lab.r._dir.path().join("moved")).unwrap();
        assert_eq!(lab.s().reconcile(&NoHooks).unwrap(), [], "{name}");
        lab.nothing_left(name);
    }
}

/// The table row by row: only a proven stage of a live managed account goes back, only the stage
/// of the deleted row's own number is purged; everything else is kept, byte for byte, and listed.
#[test]
fn t58_reconciliation_table() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Row {
        Live,
        Registered,
        Deleted(Option<&'static str>),
        None,
    }
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum End {
        PutBack,
        Purged,
        Kept,
    }
    use End::*;
    use Row::*;
    let del = "deleting";
    let pur = "purging";
    type Stage = (&'static str, &'static str, &'static str);
    let cases: Vec<(Row, Vec<Stage>, End)> = vec![
        // (row, [(phase, number, owner)], end); owner "" = no mark, "link" = a junction.
        (Live, vec![(del, N, "me")], PutBack),
        (Live, vec![(del, N, "me"), (del, OTHER_N, "me")], Kept),
        (Live, vec![(del, N, "you")], Kept),
        (Live, vec![(del, N, "")], Kept),
        (Live, vec![(del, N, "link")], Kept),
        (Live, vec![(pur, N, "me")], Kept),
        (Registered, vec![(del, N, "me")], Kept),
        (Registered, vec![(pur, N, "me")], Kept),
        (Deleted(Some(N)), vec![(del, N, "me")], Purged),
        (Deleted(Some(N)), vec![(pur, N, "me")], Purged),
        (Deleted(Some(N)), vec![(del, N, "you")], Kept),
        (Deleted(Some(N)), vec![(del, N, "")], Kept),
        (Deleted(Some(N)), vec![(del, N, "link")], Kept),
        (Deleted(Some(N)), vec![(pur, N, "you")], Kept),
        (Deleted(Some(N)), vec![(del, N, "me"), (pur, N, "me")], Kept),
        (Deleted(Some(N)), vec![(del, OTHER_N, "me")], Kept),
        (Deleted(Some(N)), vec![(pur, OTHER_N, "me")], Kept),
        (Deleted(Option::None), vec![(del, N, "me")], Kept),
        (Deleted(Option::None), vec![(pur, N, "me")], Kept),
        (None, vec![(del, N, "me")], Kept),
        (None, vec![(pur, N, "me")], Kept),
    ];
    for (row, stages, end) in cases {
        let what = format!("{row:?} {stages:?}");
        let mut lab = Lab::new();
        let dir = lab.dir("codex", X);
        let away = lab.r._dir.path().join("away");
        std::fs::rename(&dir, &away).unwrap();
        let c = lab.s().conn();
        match row {
            Live => {}
            Registered => {
                c.execute_batch(
                    "DELETE FROM generation; UPDATE account SET kind = 'external',
                     external_path = 'C:\\x', active_generation = NULL",
                )
                .unwrap();
            }
            Deleted(n) => {
                let a = lab.s().account(X).unwrap();
                lab.s().mark_deleted(&a, n, NOW).unwrap();
            }
            None => c
                .execute_batch("DELETE FROM wake_gate; DELETE FROM generation; DELETE FROM account")
                .unwrap(),
        }
        for (phase, n, who) in &stages {
            let p = lab.stage(phase, n);
            if *who == "link" {
                junction::create(&p, &away).unwrap();
                continue;
            }
            let login = if *phase == pur {
                p.join("login")
            } else {
                p.clone()
            };
            std::fs::create_dir_all(login.join("g1")).unwrap();
            std::fs::write(login.join("g1").join("login.txt"), "me").unwrap();
            if who.is_empty() {
                continue;
            }
            let o = owner("codex", X, who);
            if *phase == pur {
                marks::write_purge(
                    &p,
                    &Purge {
                        owner: o,
                        n: (*n).into(),
                    },
                )
                .unwrap();
            } else {
                marks::write_owner(&p, &o).unwrap();
            }
        }
        let (before, state) = (lab.profiles(), lab.digest());
        let pending = lab.s().reconcile(&NoHooks).unwrap();
        assert_eq!(lab.digest(), state, "{what}: the catalog never changes");
        let after = lab.profiles();
        match end {
            PutBack => {
                assert!(!after.keys().any(|p| p.to_string_lossy().contains(".del")));
                assert_eq!(
                    std::fs::read(dir.join("g1").join("login.txt")).unwrap(),
                    b"me"
                );
            }
            Purged => lab.nothing_left(&what),
            Kept => {
                assert_eq!(after, before, "{what}");
                let kept = lab.s().kept_folders().unwrap();
                for (phase, n, _) in &stages {
                    assert!(kept.contains(&lab.stage(phase, n)), "{what}: listed");
                }
                let mine = matches!(row, Deleted(Some(_))) && stages.iter().any(|s| s.1 == N);
                assert_eq!(pending.len(), usize::from(mine), "{what}");
            }
        }
        if row == Live && stages[0].0 == pur {
            let a = lab.s().account(X).unwrap();
            assert_eq!(lab.s().login_folder(&a), LoginFolder::PartlyDeleted);
        }
        lab.restart();
        lab.s().reconcile(&NoHooks).unwrap();
        assert_eq!(lab.profiles(), after, "{what}: twice equals once");
    }
}

/// Without the proof only the card goes: the folder keeps every byte and is listed.
#[test]
fn t58_an_unproven_folder_stays() {
    for who in ["", "you"] {
        let lab = Lab::new();
        let dir = lab.dir("codex", X);
        std::fs::remove_file(dir.join(marks::OWNER)).unwrap();
        if !who.is_empty() {
            marks::write_owner(&dir, &owner("codex", X, who)).unwrap();
        }
        let before = lab.profiles();
        let c = lab.confirm(X);
        assert!(!c.delete_folder);
        // A program that uses the folder does not matter: nothing is renamed.
        let _open = std::fs::File::open(dir.join("g1").join("login.txt")).unwrap();
        assert_eq!(lab.s().delete_account(&c, NOW, &NoHooks), Deletion::Done);
        assert_eq!(lab.s().purge_deleted(X, &NoHooks), None);
        assert_eq!(lab.s().reconcile(&NoHooks).unwrap(), []);
        assert_eq!(lab.profiles(), before);
        assert_eq!(lab.s().kept_folders().unwrap(), [dir]);
        // Its id is never given again, so no new account can find that login.
        assert!(lab.s().accounts().unwrap().is_empty());
        assert!(lab.s().add_account(&codex(X, "new"), NOW).is_err());
    }
}

/// A backup of the live state with the account in it, then the recovery that a later loss needs.
fn recover(lab: &mut Lab, branch: Branch) {
    lab.s = None;
    lab.w = None;
    Journal::new_recovery(EPOCH, "11111111-2222-3333-4444-555555555555", NOW)
        .publish(&lab.r.root, Duration::from_secs(1))
        .unwrap();
    let ch = Choose(branch);
    let out = e2e::recovery_run(&lab.r.root, EPOCH + 1, NOW, &Env::new(&NoHooks, &ch)).unwrap();
    assert!(matches!(out, Outcome::Done { .. }), "{out:?}");
    lab.restart();
}

/// T59: a deletion interrupted before its commit, after it, and in a half-done purge, then each
/// recovery choice; first a headless read, then the window, whose purge fails once more.
#[test]
fn t59_an_interrupted_deletion_and_then_a_recovery() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum When {
        BeforeCommit,
        AfterCommit,
        HalfPurged,
    }
    use When::*;
    for when in [BeforeCommit, AfterCommit, HalfPurged] {
        for registered in [false, true] {
            for branch in [Branch::MergeForward, Branch::BackupOnly, Branch::Empty] {
                let what = format!("{when:?} {branch:?} registered {registered}");
                let mut lab = Lab::new();
                make_backup(&lab.r.root, |f| {
                    f.account(X, "me", 100);
                    if registered {
                        f.c.execute_batch(
                            "DELETE FROM generation; UPDATE account SET kind = 'external',
                             external_path = 'C:\\x\\me', active_generation = NULL",
                        )
                        .unwrap();
                    }
                });
                let login = tree(&lab.dir("codex", X));
                let c = lab.confirm(X);
                let at = |points, dies| At { points, dies };
                match when {
                    BeforeCommit => {
                        let d = alive(|| {
                            lab.s()
                                .delete_account(&c, NOW, &at(&["delete:begin"], true))
                        });
                        assert!(d.is_none());
                    }
                    AfterCommit => {
                        lab.staged();
                    }
                    HalfPurged => {
                        let n = lab.staged();
                        lab.s().purge_deleted(X, &at(&["purge:c"], false)).unwrap();
                        let left = lab.stage("purging", &n).join("login").join("g1");
                        std::fs::remove_dir_all(left).unwrap();
                    }
                }
                let disk = lab.profiles();
                recover(&mut lab, branch);
                assert_eq!(lab.profiles(), disk, "{what}: a recovery moves no login");

                let live = lab.s().accounts().unwrap();
                let mine = live.iter().any(|a| a.id == X && a.kind == "managed");
                let back = lab.s().put_back_interrupted(&NoHooks).unwrap();
                if mine && when != HalfPurged {
                    assert_eq!(back, [X], "{what}");
                    assert_eq!(tree(&lab.dir("codex", X)), login, "{what}");
                } else {
                    assert!(back.is_empty(), "{what}");
                    assert_eq!(lab.profiles(), disk, "{what}");
                }
                if mine && when == HalfPurged {
                    let a = lab.s().account(X).unwrap();
                    assert_eq!(lab.s().login_folder(&a), LoginFolder::PartlyDeleted);
                }
                // Only the merge knows of the deletion, so only it finishes the purge.
                let merged = branch == Branch::MergeForward && when != BeforeCommit;
                let again = lab
                    .s()
                    .reconcile(&at(&["purge:c", "purge:a"], false))
                    .unwrap();
                assert_eq!(again.len(), usize::from(merged), "{what}");
                lab.restart();
                assert_eq!(lab.s().reconcile(&NoHooks).unwrap(), [], "{what}");
                if merged {
                    lab.nothing_left(&what);
                    assert!(live.is_empty(), "{what}");
                } else if !mine || when == HalfPurged {
                    assert_eq!(lab.profiles(), disk, "{what}: kept");
                    assert_eq!(lab.s().kept_folders().unwrap().len(), 1, "{what}: listed");
                }
            }
        }
    }
}

/// T59: a backup older than the Add of A; A is deleted without a proof, the backup restored, and
/// B added: B gets another id, also when the random generator repeats A's number.
#[test]
fn t59_an_older_backup_never_gives_the_folder_to_another_account() {
    let mut lab = Lab::new();
    make_backup(&lab.r.root, |_| {});
    let dir = lab.dir("codex", X);
    std::fs::remove_file(dir.join(marks::OWNER)).unwrap();
    let c = lab.confirm(X);
    assert_eq!(lab.s().delete_account(&c, NOW, &NoHooks), Deletion::Done);
    let before = tree(&dir);
    recover(&mut lab, Branch::BackupOnly);
    assert!(lab.s().accounts().unwrap().is_empty() && lab.deleted().is_empty());
    let draws = std::cell::Cell::new(0xa9_u64);
    let (id, _) = lab
        .s()
        .new_id("codex", "codex-acc", "acc", &|| {
            draws.set(draws.get() + 1);
            draws.get()
        })
        .unwrap();
    assert_eq!(id, "codex-acc1-00000000000000ab", "…aa is on disk");
    lab.managed("codex", &id, "you");
    assert_eq!(lab.s().reconcile(&NoHooks).unwrap(), []);
    assert_eq!(lab.s().kept_folders().unwrap(), std::slice::from_ref(&dir));
    assert_eq!(tree(&dir), before);
}
