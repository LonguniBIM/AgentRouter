//! T11 and T12 (PLAN 5.1 §5, M2): identity through the adapters, on fakes.
//!
//! T11: same email and same workspace label in two workspaces; missing `chatgptAccountId`; full
//! match → two cards; `unverified` never `PRIMARY APP`; cyan only on a stable-identity match.
//! T12: default Antigravity login equals a managed profile → one primary card with all its groups.

mod common;
use aq_providers::Cancel;
use aq_providers::agy::{self, AgyTarget};
use aq_providers::codex::{self, CodexIdentity, PrimaryMatch};
use common::*;
use serde_json::json;
use std::time::Duration;

#[test]
fn t11_two_workspaces_same_email_and_label_give_two_cards_and_only_stable_match_is_primary() {
    let f = fakes();
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(15), Duration::from_secs(20));
    let mk = |tag: &str, acc: serde_json::Value| {
        codex_profile(
            tag,
            &json!({ "responses": { "account/read": acc, "account/rateLimits/read": limits(10, 20) } }),
        )
    };
    // The default login and acc1 are the same stable identity; acc2 shares the email and the
    // workspace label but is another workspace; acc3 has no chatgptAccountId.
    let default_home = mk(
        "t11-default",
        account(
            "Same@Example.invalid",
            Some("Team"),
            Some("user-1"),
            Some("ws-A"),
        ),
    );
    let acc1 = mk(
        "t11-acc1",
        account(
            "same@example.invalid",
            Some("Team"),
            Some("user-1"),
            Some("ws-A"),
        ),
    );
    let acc2 = mk(
        "t11-acc2",
        account(
            "same@example.invalid",
            Some("Team"),
            Some("user-1"),
            Some("ws-B"),
        ),
    );
    let acc3 = mk(
        "t11-acc3",
        account("same@example.invalid", Some("Team"), Some("user-1"), None),
    );

    let read = |home: &std::path::Path| {
        rt.block_on(ad.codex.read(&f.codex, home, &Cancel::new()))
            .expect("read")
            .observation
            .account
    };
    let d = read(&default_home);
    let (a1, a2, a3) = (read(&acc1), read(&acc2), read(&acc3));

    // Identity comes from (userId, chatgptAccountId) only.
    assert!(matches!(a1.identity, CodexIdentity::Verified(_)));
    assert_ne!(
        a1.identity, a2.identity,
        "two workspaces are two stable identities"
    );
    assert_eq!(a1.email, a2.email);
    assert_eq!(a1.workspace_name, a2.workspace_name);
    assert_eq!(
        a3.identity,
        CodexIdentity::Unverified {
            missing: vec!["chatgptAccountId"]
        }
    );

    // Primary marking: cyan only on a stable-identity match.
    assert_eq!(codex::primary_match(&d, &a1), PrimaryMatch::Primary);
    assert_eq!(codex::primary_match(&d, &a2), PrimaryMatch::EmailOnly);
    assert_eq!(
        codex::primary_match(&d, &a3),
        PrimaryMatch::EmailOnly,
        "unverified is never PRIMARY APP"
    );
    // An unverified default login is never primary for anything, not even itself.
    assert_ne!(codex::primary_match(&a3, &a3), PrimaryMatch::Primary);

    // Board: acc1 and acc2 stay two cards; the default login marks acc1 (no Desktop card).
    let board = codex::board(
        Some(&d),
        &[
            ("acc1".into(), a1.clone()),
            ("acc2".into(), a2.clone()),
            ("acc3".into(), a3.clone()),
        ],
    );
    assert_eq!(board.len(), 3);
    assert_eq!(
        board
            .iter()
            .filter(|c| c.primary == PrimaryMatch::Primary)
            .count(),
        1
    );
    assert_eq!(board[0].primary, PrimaryMatch::Primary);
    assert!(board.iter().all(|c| !c.desktop));

    // A default login with no stable match appears as its own Desktop card.
    let board = codex::board(Some(&d), &[("acc2".into(), a2), ("acc3".into(), a3)]);
    assert_eq!(board.len(), 3);
    assert!(board.last().unwrap().desktop);
    assert!(board.iter().all(|c| c.primary != PrimaryMatch::Primary));
}

#[test]
fn t11_missing_user_id_or_account_object_is_unverified_or_auth_failure() {
    let f = fakes();
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(15), Duration::from_secs(20));
    let home = codex_profile(
        "t11-nouser",
        &json!({ "responses": { "account/read": account("x@example.invalid", None, None, Some("ws-A")), "account/rateLimits/read": limits(0, 0) } }),
    );
    let a = rt
        .block_on(ad.codex.read(&f.codex, &home, &Cancel::new()))
        .unwrap()
        .observation
        .account;
    assert_eq!(
        a.identity,
        CodexIdentity::Unverified {
            missing: vec!["userId"]
        }
    );

    let home = codex_profile(
        "t11-signedout",
        &json!({ "responses": { "account/read": { "account": null, "requiresOpenaiAuth": true } } }),
    );
    let e = rt
        .block_on(ad.codex.read(&f.codex, &home, &Cancel::new()))
        .unwrap_err();
    assert_eq!(
        e.attempt_status(),
        aq_core::freshness::AttemptStatus::AuthFailure
    );
}

#[test]
fn t12_default_antigravity_login_equal_to_managed_profile_gives_one_primary_card_with_all_groups() {
    let f = fakes();
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(15), Duration::from_secs(20));
    let groups = usage(&[
        (
            "Gemini Models",
            &[
                ("weekly", 0.5, Some("2026-12-28T00:00:00Z")),
                ("5h", 0.25, Some("2026-12-23T05:00:00Z")),
            ],
        ),
        (
            "Claude and GPT models",
            &[("weekly", 1.0, None), ("5h", 1.0, None)],
        ),
    ]);
    // Same account, different case and spacing in the email (normalized for the key).
    let default_profile = agy_profile(
        "t12-default",
        &json!({ "email": " User@Example.invalid", "usage": groups }),
    );
    let managed = agy_profile(
        "t12-managed",
        &json!({ "email": "user@example.invalid", "usage": groups }),
    );
    let other = agy_profile(
        "t12-other",
        &json!({ "email": "other@example.invalid", "usage": usage(&[("Gemini Models", &[("weekly", 0.3, Some("2026-12-28T00:00:00Z"))])]) }),
    );

    let read = |p: &std::path::Path| {
        rt.block_on(
            ad.agy
                .read(&AgyTarget::default_login(&f.agy, p), &Cancel::new()),
        )
        .expect("agy read")
        .observation
    };
    let d = read(&default_profile).profile_read("Desktop", None);
    let m = read(&managed).profile_read("ag1", Some(100));
    let o = read(&other).profile_read("ag2", Some(50));

    let board = agy::board(Some(&d), &[m.clone(), o]);
    assert_eq!(
        board.len(),
        2,
        "no separate Desktop card when the default login is a managed profile"
    );
    let primary: Vec<_> = board.iter().filter(|c| c.primary).collect();
    assert_eq!(primary.len(), 1);
    let card = &primary[0];
    assert!(!card.desktop);
    assert_eq!(card.card.profile_id, "ag1");
    assert_eq!(card.card.groups.len(), 2, "all groups of the card");
    assert_eq!(card.card.groups, m.groups);

    // Without a matching managed profile, the default login is its own Desktop card.
    let board = agy::board(Some(&d), &[read(&other).profile_read("ag2", None)]);
    assert_eq!(board.len(), 2);
    assert!(board.iter().any(|c| c.desktop && !c.primary));

    // Sanity: the target struct is what the refresh driver uses.
    let _ = AgyTarget::default_login(&f.agy, managed);
}
