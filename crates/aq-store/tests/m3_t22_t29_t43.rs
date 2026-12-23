//! T22 (paths, locked files, Unicode), T29 store part (published unit state at start-up),
//! T43 (schema policy, integrity failure, backup while the GUI runs). PLAN 5.3 §5.

mod common;

use aq_core::freshness::{AttemptStatus, BinaryId, StaleReason, UnitValues};
use aq_core::model::Window;
use aq_store::lock::WriterLock;
use aq_store::paths::PathError;
use aq_store::settings::{Loaded, Settings};
use aq_store::store::Store;
use aq_store::unit_state::Attempt;
use aq_store::{Access, Error, OpenOutcome, ReadOnlyReason, RecoveryTrigger, SchemaVersion};
use common::*;
use std::os::windows::fs::OpenOptionsExt;

// --- T22 ---------------------------------------------------------------------------------

#[test]
fn t22_unknown_id_refused_nothing_changed() {
    let r = root();
    let (_w, s) = writer(&r.root);
    s.add_account(&codex("acc1", "id-1"), NOW).unwrap();
    let rev = s.gates().unwrap().catalog_revision;
    assert!(matches!(
        s.set_nickname("acc9", Some("x"), NOW),
        Err(Error::UnknownId(_))
    ));
    assert!(matches!(
        s.set_hidden("acc9", true, NOW),
        Err(Error::UnknownId(_))
    ));
    assert!(matches!(s.account("acc9"), Err(Error::UnknownId(_))));
    assert!(matches!(
        s.generation_dir("acc9", 1),
        Err(Error::UnknownId(_))
    ));
    assert!(matches!(
        s.set_optin("acc9", "", "wake", true, NOW),
        Err(Error::UnknownId(_))
    ));
    // Ids outside ^[a-z0-9-]{1,40}$ never reach SQL.
    for bad in ["ACC1", "acc 1", "../acc1", "acc1/../x", "", "a\u{0301}"] {
        assert!(
            matches!(s.account(bad), Err(Error::Path(PathError::InvalidId(_)))),
            "{bad:?}"
        );
    }
    // The database refuses a bad id even if a caller skips validation.
    let e = s.conn().execute(
        "INSERT INTO account (id, provider, kind, stable_identity, label, active_generation,
                              created_at, updated_at) VALUES ('Bad!', 'codex', 'managed', 'x', 'x', 1, 0, 0)",
        [],
    );
    assert!(e.is_err());
    assert_eq!(s.gates().unwrap().catalog_revision, rev);
    assert_eq!(s.accounts().unwrap().len(), 1);
}

#[test]
fn t22_path_outside_data_root_refused() {
    let r = root();
    let root = &r.root;
    let outside = r._dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    assert!(matches!(
        root.check_under_root(
            &root
                .path()
                .join("profiles")
                .join("..")
                .join("..")
                .join("outside")
        ),
        Err(PathError::Traversal)
    ));
    assert!(matches!(
        root.check_under_root(&outside),
        Err(PathError::OutsideRoot)
    ));
    assert!(matches!(
        root.managed_generation_dir("codex", "..", 1),
        Err(PathError::InvalidId(_))
    ));
    assert!(matches!(
        root.managed_generation_dir("other", "acc1", 1),
        Err(PathError::InvalidId(_))
    ));
    assert!(
        root.managed_generation_dir("codex", "acc1", 1)
            .unwrap()
            .starts_with(root.path())
    );
    // External folders: absolute, real, outside the data root.
    assert!(matches!(
        root.validate_external_dir(std::path::Path::new("rel\\dir")),
        Err(PathError::NotAbsolute)
    ));
    std::fs::create_dir_all(root.profiles_dir()).unwrap();
    assert!(matches!(
        root.validate_external_dir(&root.profiles_dir()),
        Err(PathError::InsideRoot)
    ));
    assert!(matches!(
        root.validate_external_dir(&outside.join("missing")),
        Err(PathError::Missing)
    ));
    let file = outside.join("file.txt");
    std::fs::write(&file, "x").unwrap();
    assert!(matches!(
        root.validate_external_dir(&file),
        Err(PathError::NotADirectory)
    ));
    assert!(root.validate_external_dir(&outside).is_ok());
}

#[test]
fn t22_reparse_point_refused() {
    let r = root();
    let root = &r.root;
    let (_w, s) = writer(root);
    let elsewhere = r._dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    // A junction inside the data root: managed paths through it are refused.
    std::fs::create_dir_all(root.profiles_dir()).unwrap();
    aq_store::junction::create(&root.profiles_dir().join("codex"), &elsewhere).unwrap();
    assert!(matches!(
        root.managed_generation_dir("codex", "acc1", 1),
        Err(PathError::ReparsePoint(_))
    ));
    // A registered folder that is a junction is refused, and so is registering it.
    let link = r._dir.path().join("link-to-elsewhere");
    aq_store::junction::create(&link, &elsewhere).unwrap();
    assert!(matches!(
        root.validate_external_dir(&link),
        Err(PathError::ReparsePoint(_))
    ));
    let mut a = codex("ext1", "id-ext");
    a.external_path = Some(link.to_string_lossy().into_owned());
    assert!(matches!(
        s.add_account(&a, NOW),
        Err(Error::Path(PathError::ReparsePoint(_)))
    ));
    assert!(s.accounts().unwrap().is_empty());
    // The junction target was never written.
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn t22_locked_files_handled_nothing_lost() {
    let r = root();
    let st = Settings {
        pins: vec!["acc1".into()],
        ..Default::default()
    };
    st.save(&r.root).unwrap();
    let before = std::fs::read(r.root.settings_json()).unwrap();
    {
        // Another process holds settings.json with no sharing.
        let _held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(r.root.settings_json())
            .unwrap();
        assert!(Settings::load(&r.root).is_err());
        let mut changed = st.clone();
        changed.interval_minutes = 1;
        assert!(changed.save(&r.root).is_err());
    }
    assert_eq!(
        std::fs::read(r.root.settings_json()).unwrap(),
        before,
        "nothing lost"
    );
    assert!(matches!(Settings::load(&r.root).unwrap(), Loaded::Ok(s) if s == st));
    // A corrupt settings.json is reported, not replaced.
    std::fs::write(r.root.settings_json(), b"{ not json").unwrap();
    assert!(Settings::load(&r.root).is_err());
    assert_eq!(
        std::fs::read(r.root.settings_json()).unwrap(),
        b"{ not json"
    );
    // The writer lock held by another process: a second writer is refused (exit 6 path).
    let _w = WriterLock::try_acquire(&r.root, 1).unwrap();
    assert!(matches!(
        WriterLock::try_acquire(&r.root, 2),
        Err(Error::WriterBusy)
    ));
}

#[test]
fn t22_non_ascii_nickname_kept_byte_for_byte() {
    let r = root();
    let precomposed = "Tên có dấu";
    let decomposed = "Te\u{302}n co\u{301} da\u{302}\u{301}u";
    assert_ne!(precomposed.as_bytes(), decomposed.as_bytes());
    {
        let (_w, s) = writer(&r.root);
        s.add_account(&codex("acc1", "id-1"), NOW).unwrap();
        s.add_account(&codex("acc2", "id-2"), NOW).unwrap();
        s.set_nickname("acc1", Some(precomposed), NOW).unwrap();
        s.set_nickname("acc2", Some(decomposed), NOW).unwrap();
    }
    // Restart.
    let (_w, s) = writer(&r.root);
    assert_eq!(
        s.account("acc1").unwrap().nickname.unwrap().as_bytes(),
        precomposed.as_bytes()
    );
    assert_eq!(
        s.account("acc2").unwrap().nickname.unwrap().as_bytes(),
        decomposed.as_bytes()
    );
    // Empty restores the default name.
    s.set_nickname("acc1", None, NOW).unwrap();
    assert_eq!(s.account("acc1").unwrap().nickname, None);
}

// --- T29 (store part) ------------------------------------------------------------------------

fn values(now: i64) -> UnitValues {
    UnitValues {
        five_hour: Window::valid(60.0, Some(now + 3_600)),
        weekly: Window::valid(40.0, Some(now + 300_000)),
    }
}

fn ok_attempt(unit: &str, provider: &str, at: i64, rev: u64) -> Attempt {
    Attempt {
        unit: unit.into(),
        grp: if provider == "antigravity" {
            "gemini".into()
        } else {
            "".into()
        },
        provider: provider.into(),
        attempt_at: at,
        status: "ok".into(),
        ttl_seconds: aq_core::freshness::ttl_seconds(15 * 60, 20),
        generation: Some(1),
        catalog_revision: rev,
        cli_version: Some("0.179.0".into()),
        binary: Some(BinaryId {
            path: "C:\\bin\\codex.exe".into(),
            size: 10,
            mtime: 5,
        }),
        values: Some(values(at)),
    }
}

#[test]
fn t29_start_with_state_older_than_ttl_both_clis_failing_cards_shown_all_stale() {
    let r = root();
    let t0 = NOW;
    {
        let (_w, s) = writer(&r.root);
        s.add_account(&codex("acc1", "id-1"), t0).unwrap();
        let mut ag = codex("ag1", "Antigravity:agy-abc");
        ag.provider = "antigravity".into();
        ag.groups = vec!["gemini".into()];
        s.add_account(&ag, t0).unwrap();
        let rev = s.gates().unwrap().catalog_revision;
        s.publish(&ok_attempt("acc1", "codex", t0, rev)).unwrap();
        s.publish(&ok_attempt("ag1", "antigravity", t0, rev))
            .unwrap();
    }
    // Next start, both CLIs failing.
    let later = t0 + 1_820 + 600;
    {
        let (_w, s) = writer(&r.root);
        let rev = s.gates().unwrap().catalog_revision;
        let mut a = ok_attempt("acc1", "codex", later, rev);
        a.status = "timeout".into();
        a.values = None;
        s.publish(&a).unwrap();
        let mut b = ok_attempt("ag1", "antigravity", later, rev);
        b.status = "error".into();
        b.values = None;
        s.publish(&b).unwrap();
    }
    // A reader (another process) shows the cards at once: the values are kept, all stale.
    let s = Store::open_reader(&r.root, aq_store::BUILD_SCHEMA).unwrap();
    for (unit, grp, status) in [
        ("acc1", "", AttemptStatus::Timeout),
        ("ag1", "gemini", AttemptStatus::Error),
    ] {
        let row = s.published(unit, grp).unwrap().unwrap();
        assert_eq!(row.values, Some(values(t0)), "previous values kept");
        assert_eq!(row.observed_at, Some(t0));
        assert_eq!(row.attempt_at, Some(later));
        assert_eq!(
            s.freshness(unit, grp, later + 1).unwrap(),
            Err(StaleReason::LatestAttemptFailed(status))
        );
    }
}

#[test]
fn t29_start_with_state_3_min_old_fresh_without_new_read() {
    let r = root();
    {
        let (_w, s) = writer(&r.root);
        s.add_account(&codex("acc1", "id-1"), NOW).unwrap();
        let rev = s.gates().unwrap().catalog_revision;
        s.publish(&ok_attempt("acc1", "codex", NOW, rev)).unwrap();
    }
    let s = Store::open_reader(&r.root, aq_store::BUILD_SCHEMA).unwrap();
    assert_eq!(s.freshness("acc1", "", NOW + 180).unwrap(), Ok(()));
    // Older than TTL with no failure: stale (expired).
    assert_eq!(
        s.freshness("acc1", "", NOW + 1_821).unwrap(),
        Err(StaleReason::Expired)
    );
    drop(s);
    let (_w, w) = writer(&r.root);
    // Display changes (hide, rename) stale nothing (Q7, Owner decision).
    let rev = w.gates().unwrap().catalog_revision;
    w.set_hidden("acc1", true, NOW).unwrap();
    w.set_hidden("acc1", false, NOW).unwrap();
    w.set_nickname("acc1", Some("Work"), NOW).unwrap();
    assert_eq!(w.gates().unwrap().catalog_revision, rev);
    assert_eq!(w.freshness("acc1", "", NOW + 180).unwrap(), Ok(()));
    // A structural catalog change since the observation: stale.
    w.add_account(&codex("acc2", "id-2"), NOW).unwrap();
    assert_eq!(
        w.freshness("acc1", "", NOW + 180).unwrap(),
        Err(StaleReason::RevisionChanged)
    );
}

#[test]
fn t29_first_attempt_failing_publishes_a_stale_row_without_values() {
    let r = root();
    let (_w, s) = writer(&r.root);
    s.add_account(&codex("acc1", "id-1"), NOW).unwrap();
    let mut a = ok_attempt("acc1", "codex", NOW, 1);
    a.status = "authFailure".into();
    a.values = None;
    s.publish(&a).unwrap();
    let row = s.published("acc1", "").unwrap().unwrap();
    assert_eq!(row.values, None);
    assert!(s.freshness("acc1", "", NOW).unwrap().is_err());
    // Readers never publish.
    let rd = Store::open_reader(&r.root, aq_store::BUILD_SCHEMA).unwrap();
    assert!(matches!(
        rd.publish(&ok_attempt("acc1", "codex", NOW, 1)),
        Err(Error::ReadOnly(_))
    ));
}

// --- T43 -----------------------------------------------------------------------------------

fn reopen(r: &Root) -> OpenOutcome {
    let w = WriterLock::try_acquire(&r.root, EPOCH).unwrap();
    let o = Store::open_writer(&r.root, &w, aq_store::BUILD_SCHEMA, NOW).unwrap();
    drop(w);
    o
}

#[test]
fn t43_newer_major_read_only() {
    let r = root();
    drop(writer(&r.root));
    rusqlite::Connection::open(r.root.state_db())
        .unwrap()
        .pragma_update(None, "user_version", 200)
        .unwrap();
    match reopen(&r) {
        OpenOutcome::Opened(s) => {
            assert_eq!(
                s.access(),
                &Access::ReadOnly(ReadOnlyReason::OtherMajor {
                    found: SchemaVersion { major: 2, minor: 0 }
                })
            );
            assert!(s.add_account(&codex("acc1", "id-1"), NOW).is_err());
        }
        o => panic!("{o:?}"),
    }
    let rd = Store::open_reader(&r.root, aq_store::BUILD_SCHEMA).unwrap();
    assert!(matches!(
        rd.access(),
        Access::ReadOnly(ReadOnlyReason::OtherMajor { .. })
    ));
}

#[test]
fn t43_newer_minor_with_higher_min_writer_minor_read_only() {
    let r = root();
    drop(writer(&r.root));
    let c = rusqlite::Connection::open(r.root.state_db()).unwrap();
    // 1.1, additive, min_writer_minor unchanged: this 1.0 build still writes.
    c.pragma_update(None, "user_version", 101).unwrap();
    match reopen(&r) {
        OpenOutcome::Opened(s) => assert_eq!(s.access(), &Access::ReadWrite),
        o => panic!("{o:?}"),
    }
    // 1.2 adds an action invariant and raises min_writer_minor: read-only.
    c.pragma_update(None, "user_version", 102).unwrap();
    c.execute("UPDATE meta SET min_writer_minor = 2", [])
        .unwrap();
    drop(c);
    match reopen(&r) {
        OpenOutcome::Opened(s) => assert_eq!(
            s.access(),
            &Access::ReadOnly(ReadOnlyReason::WriterMinor {
                min_writer_minor: 2
            })
        ),
        o => panic!("{o:?}"),
    }
}

#[test]
fn t43_integrity_failure_goes_to_recovery_not_a_silent_new_db() {
    let r = root();
    {
        let (_w, s) = writer(&r.root);
        for i in 0..40 {
            s.add_account(&codex(&format!("acc{i}"), &format!("id-{i}")), NOW)
                .unwrap();
        }
        s.conn()
            .pragma_update(None, "journal_mode", "DELETE")
            .unwrap();
    }
    // Corrupt the account_identity index page.
    let page: i64 = rusqlite::Connection::open(r.root.state_db())
        .unwrap()
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name = 'account_identity'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut bytes = std::fs::read(r.root.state_db()).unwrap();
    let start = (page as usize - 1) * 4096;
    bytes[start..start + 4096].fill(0x5A);
    std::fs::write(r.root.state_db(), &bytes).unwrap();
    let before = sha(&r.root.state_db());
    match reopen(&r) {
        OpenOutcome::RecoveryRequired(RecoveryTrigger::IntegrityFailed(_)) => {}
        o => panic!("{o:?}"),
    }
    assert_eq!(
        sha(&r.root.state_db()),
        before,
        "the database was not replaced"
    );
    // Garbage: unreadable, also recovery.
    std::fs::write(r.root.state_db(), b"garbage garbage garbage").unwrap();
    assert!(matches!(
        reopen(&r),
        OpenOutcome::RecoveryRequired(RecoveryTrigger::Unreadable(_))
    ));
}

#[test]
fn t43_backup_while_gui_runs_opens_and_passes_integrity_check() {
    let r = root();
    let (_w, gui) = writer(&r.root);
    gui.add_account(&codex("acc1", "id-1"), NOW).unwrap();
    let root2 = r.root.clone();
    // The GUI keeps writing while another process takes the online backup.
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop2 = stop.clone();
    let t = std::thread::spawn(move || {
        let c = rusqlite::Connection::open(root2.state_db()).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        let mut i = 0;
        while !stop2.load(std::sync::atomic::Ordering::Relaxed) {
            c.execute(
                "INSERT INTO log (id, ts, app_version, component, event) VALUES (?1, ?2, 'v', 'gui', 'tick')",
                rusqlite::params![format!("t{i}"), i],
            )
            .unwrap();
            i += 1;
        }
        i
    });
    let reader = Store::open_reader(&r.root, aq_store::BUILD_SCHEMA).unwrap();
    let mut paths = vec![];
    for k in 0..3 {
        paths.push(reader.backup(NOW + k).unwrap());
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let written = t.join().unwrap();
    assert!(written > 0);
    for p in paths {
        let c = rusqlite::Connection::open(&p).unwrap();
        assert_eq!(q1::<String>(&c, "PRAGMA integrity_check"), "ok");
        assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM account"), 1);
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("state-100-")
        );
    }
}

#[test]
fn t43_clean_install_creates_empty_db_but_journal_pending_does_not_open() {
    let r = root();
    let (_w, s) = writer(&r.root);
    assert_eq!(s.found_schema(), aq_store::BUILD_SCHEMA);
    assert!(s.gates().unwrap().recovery_ok);
    drop(s);
    drop(_w);
    aq_store::journal::Journal::new_activation(1, "0.1.0", "0.2.0")
        .publish(&r.root, std::time::Duration::from_secs(1))
        .unwrap();
    assert!(matches!(reopen(&r), OpenOutcome::JournalPending(_)));
}
