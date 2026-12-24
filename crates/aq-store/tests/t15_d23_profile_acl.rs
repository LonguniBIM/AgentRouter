//! T15 part, decision D23 (SPEC §6.8): managed profile folders get user-only ACLs.

use aq_store::acl::{access_of, create_private_dir, protect_user_only};

#[test]
fn t15_d23_profiles_folder_is_user_only_and_children_inherit_it() {
    let tmp = tempfile::tempdir().unwrap();
    let before = access_of(tmp.path()).unwrap();
    let profiles = tmp.path().join("profiles");
    let g1 = profiles.join("codex").join("codex-acc1").join("g1");
    create_private_dir(&profiles, &g1).unwrap();
    let p = access_of(&profiles).unwrap();
    assert!(p.protected, "{p:?}");
    assert_eq!(p.entries, 1);
    assert!(p.user_only);
    // A file a CLI writes later inherits the same single entry.
    std::fs::write(g1.join("auth.json"), b"{}").unwrap();
    for path in [g1.clone(), g1.join("auth.json")] {
        let a = access_of(&path).unwrap();
        assert!(a.user_only && a.entries == 1, "{}: {a:?}", path.display());
    }
    // The temporary folder itself is unchanged.
    assert_eq!(access_of(tmp.path()).unwrap(), before);
}

#[test]
fn t15_d23_existing_profiles_folder_is_protected_again() {
    let tmp = tempfile::tempdir().unwrap();
    let profiles = tmp.path().join("profiles");
    let old = profiles.join("codex").join("codex-acc1").join("g1");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("auth.json"), b"{}").unwrap();
    // A folder made by an earlier build inherits the parent's entries.
    protect_user_only(&profiles).unwrap();
    assert!(access_of(&old.join("auth.json")).unwrap().user_only);
    let g2 = profiles.join("codex").join("codex-acc1").join("g2");
    create_private_dir(&profiles, &g2).unwrap();
    assert!(access_of(&g2).unwrap().user_only);
}
