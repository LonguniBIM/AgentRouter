//! D42 (SPEC 5.8 §5.7): the writer creates `admission.lock` when it opens, so the shim only opens
//! it. An existing file is left as it is, and a reader never creates it.

mod common;

use aq_store::lock::AdmissionLock;
use aq_store::store::Store;
use common::*;
use std::time::Duration;

#[test]
fn d42_writer_open_creates_the_admission_lock_file() {
    let r = root();
    let lock = r.root.admission_lock();
    assert!(!lock.exists());
    let (_w, s) = writer(&r.root);
    assert!(lock.is_file(), "created by the writer");
    drop(s);

    // A reader alone does not create it.
    std::fs::remove_file(&lock).unwrap();
    let rd = Store::open_reader(&r.root, aq_store::BUILD_SCHEMA).unwrap();
    drop(rd);
    assert!(!lock.exists(), "a reader never creates it");
}

#[test]
fn d42_an_existing_lock_file_is_kept_and_still_locks() {
    let r = root();
    std::fs::create_dir_all(r.root.path()).unwrap();
    std::fs::write(r.root.admission_lock(), b"x").unwrap();
    // Held shared by an admission while the writer opens.
    let held = AdmissionLock::shared(&r.root, Duration::from_millis(200)).unwrap();
    let (_w, _s) = writer(&r.root);
    assert_eq!(std::fs::read(r.root.admission_lock()).unwrap(), b"x");
    // The exclusive lock still waits for the shared one.
    assert!(AdmissionLock::exclusive(&r.root, Duration::from_millis(100)).is_err());
    drop(held);
    assert!(AdmissionLock::exclusive(&r.root, Duration::from_millis(500)).is_ok());
}
