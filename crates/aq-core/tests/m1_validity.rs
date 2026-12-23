//! T01, T02, T03, T04, T05, T37 (PLAN 5.1 §5) — validity, cards, colours, eligibility.

mod common;
use aq_core::display::{CardBackground, MetricColour, card_background, metric_colour};
use aq_core::eligibility::{
    self, AdvisoryFlag, Exclusion, RecoveryGate, ResetExclusion, RoutingAction,
};
use aq_core::freshness::{self, FreshnessContext, StaleReason};
use aq_core::model::{
    Credit, CreditList, FieldState, ProfileKind, ResetCredits, Restrictions, Settings, UnitView,
    Window,
};
use aq_core::ranking::recommend;
use aq_core::validity::*;
use common::*;

fn bucket(window: &str, pct: Raw, reset: Raw) -> AgyRawBucket {
    AgyRawBucket {
        window: Raw::Str(window.into()),
        remaining_percent: pct,
        reset_time: reset,
    }
}

fn group(five: Raw, weekly: Raw) -> AgyGroupWindows {
    agy_group_windows(&[
        bucket("5h", five, Raw::Num(1.0e9)),
        bucket("weekly", weekly, Raw::Num(2.0e9)),
    ])
}

#[test]
fn t01_fifteen_groups_eight_emails_invalid_values_and_weekly_zero() {
    // 7 emails × 2 groups + 1 email × 1 group = 15 groups.
    let mut reads = Vec::new();
    for i in 0..8 {
        let mut groups = vec![(
            "Gemini Models".to_string(),
            group(Raw::Num(50.0), Raw::Num(60.0)),
        )];
        if i < 7 {
            groups.push((
                "Claude and GPT models".to_string(),
                group(Raw::Num(70.0), Raw::Num(80.0)),
            ));
        }
        reads.push(AgyProfileRead {
            profile_id: format!("p{i}"),
            email: format!("user{i}@example.test"),
            last_relogin_at: None,
            groups,
        });
    }
    reads[0].groups[0].1 = group(Raw::Obj, Raw::Num(0.0)); // 5h {}, weekly 0
    reads[1].groups[0].1 = group(Raw::Num(101.0), Raw::Num(50.0));
    reads[2].groups[0].1 = group(Raw::Num(-1.0), Raw::Num(50.0));
    assert_eq!(reads.iter().map(|r| r.groups.len()).sum::<usize>(), 15);

    let cards = agy_cards(&reads);
    assert_eq!(cards.len(), 8);
    let find = |pid: &str| cards.iter().find(|c| c.profile_id == pid).unwrap();
    let g0 = &find("p0").groups[0].1;
    assert_eq!(g0.five_hour.state, FieldState::Invalid);
    assert_eq!(g0.weekly.state, FieldState::Valid);
    assert_eq!(g0.weekly.remaining, Some(0.0), "weekly 0 shows 0%");
    assert_eq!(metric_colour(&g0.weekly), MetricColour::Red);
    assert_eq!(find("p1").groups[0].1.five_hour.state, FieldState::Invalid);
    assert_eq!(find("p2").groups[0].1.five_hour.state, FieldState::Invalid);
    // Other values in the same response survive (one bad field never drops the list).
    assert_eq!(find("p1").groups[0].1.weekly.remaining, Some(50.0));
    // NaN and wrong types are invalid as well (§3.4).
    assert_eq!(classify_percent(&Raw::Num(f64::NAN)).0, FieldState::Invalid);
    assert_eq!(
        classify_percent(&Raw::Str("50".into())).0,
        FieldState::Invalid
    );
}

#[test]
fn t02_one_email_two_profiles_one_card_with_preferred_groups() {
    let a = AgyProfileRead {
        profile_id: "older".into(),
        email: " Same@Example.test ".into(),
        last_relogin_at: Some(100),
        groups: vec![(
            "Gemini Models".into(),
            group(Raw::Num(10.0), Raw::Num(20.0)),
        )],
    };
    let b = AgyProfileRead {
        profile_id: "preferred".into(),
        email: "same@example.test".into(),
        last_relogin_at: Some(200),
        groups: vec![(
            "Gemini Models".into(),
            group(Raw::Num(90.0), Raw::Num(95.0)),
        )],
    };
    for order in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]] {
        let cards = agy_cards(&order);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].profile_id, "preferred");
        assert_eq!(cards[0].groups.len(), 1, "no doubled quota");
        assert_eq!(cards[0].groups[0].1.five_hour.remaining, Some(90.0));
        assert_eq!(cards[0].key, agy_key("same@example.test"));
    }
}

#[test]
fn t03_colour_boundaries_and_neutral_background() {
    let c = |r| metric_colour(&Window::valid(r, None));
    assert_eq!(
        [c(15.0), c(15.1), c(40.0), c(40.1)],
        [
            MetricColour::Red,
            MetricColour::Amber,
            MetricColour::Amber,
            MetricColour::Green
        ]
    );
    assert_eq!(metric_colour(&Window::na()), MetricColour::Grey);
    assert_eq!(
        card_background(&Window::valid(50.0, None), true),
        CardBackground::ByWeekly(50.0)
    );
    for w in [Window::na(), Window::invalid(), Window::absent()] {
        assert_eq!(
            card_background(&w, true),
            CardBackground::Neutral,
            "weekly not valid → neutral"
        );
    }
    assert_eq!(
        card_background(&Window::valid(50.0, None), false),
        CardBackground::Neutral,
        "stale → neutral"
    );
}

#[test]
fn t04_badge_filter_na_usage_null_and_stale() {
    let s = Settings::default();
    let now = T0;
    let a = codex("a", 80.0, 40.0, 6.0, now);
    let b = codex("b", 100.0, 70.0, 120.0, now);
    let mut c = codex("c", 90.0, 0.0, 10.0, now);
    c.weekly = Window::na();
    let mut d = codex("d", 90.0, 10.0, 100.0, now);
    d.restrictions.ordinary_usage_allowed = None;
    d.opted_in_auto_switch = true;

    let all = [a.clone(), b.clone(), c.clone(), d.clone()];
    assert_eq!(recommend(&all, now, &s).badge.as_deref(), Some("a"));
    assert_eq!(
        recommend(std::slice::from_ref(&b), now, &s)
            .badge
            .as_deref(),
        Some("b"),
        "filter to B"
    );
    assert_eq!(
        recommend(&[c.clone()], now, &s).badge,
        None,
        "C never badged"
    );
    assert_eq!(
        eligibility::advisory(&d, &s),
        Ok(vec![AdvisoryFlag::UsagePermissionUnknown])
    );
    assert_eq!(
        eligibility::routing(&d, &s, RoutingAction::AutoSwitch),
        Err(Exclusion::UsagePermissionUnknown)
    );
    assert_eq!(
        eligibility::routing(&d, &s, RoutingAction::Wake),
        Err(Exclusion::UsagePermissionUnknown)
    );
    let stale_a = UnitView { fresh: false, ..a };
    assert_eq!(
        recommend(&[stale_a], now, &s).badge,
        None,
        "stale never badged"
    );
}

fn cw(used: f64, dur: f64, reset: f64) -> CodexRawWindow {
    CodexRawWindow {
        used_percent: Raw::Num(used),
        window_duration_mins: Raw::Num(dur),
        resets_at: Raw::Num(reset),
    }
}

#[test]
fn t05_declared_windows_without_history_inference() {
    let s = Settings::default();
    // Reversed order: classified by duration.
    let (five, week) = codex_windows(
        Some(&cw(46.0, 10080.0, 2.0e9)),
        Some(&cw(25.0, 300.0, 1.0e9)),
    );
    assert_eq!((five.remaining, week.remaining), (Some(75.0), Some(54.0)));
    // Same-duration pair → invalid.
    let (five, week) = codex_windows(Some(&cw(10.0, 300.0, 1.0e9)), Some(&cw(20.0, 300.0, 1.0e9)));
    assert_eq!(
        (five.state, week.state),
        (FieldState::Invalid, FieldState::Invalid)
    );
    // 5h null → na.
    let (five, week) = codex_windows(None, Some(&cw(46.0, 10080.0, 2.0e9)));
    assert_eq!(
        (five.state, week.state),
        (FieldState::Na, FieldState::Valid)
    );
    // Expired weekly reset → stale.
    let ctx = FreshnessContext {
        active_generation: 1,
        catalog_revision: 1,
        recovery_ok: true,
    };
    let mut row = published_ok(T0, 1, 1, 1820);
    row.values.as_mut().unwrap().weekly.resets_at = Some(T0 - 1);
    assert_eq!(
        freshness::evaluate(Some(&row), &ctx, T0 + 5),
        Err(StaleReason::ResetPassed)
    );
    // Antigravity weekly-only group: valid and eligible.
    let weekly_only = agy_group_windows(&[bucket(
        "weekly",
        Raw::Num(58.0),
        Raw::Num((T0 + 100 * H) as f64),
    )]);
    assert_eq!(weekly_only.five_hour.state, FieldState::Absent);
    let u = UnitView::antigravity("g", weekly_only.five_hour, weekly_only.weekly);
    assert!(eligibility::advisory(&u, &s).is_ok());
    // 5h disappears between reads: absent + `not reported`, eligibility from the current read.
    let previous = group(Raw::Num(5.0), Raw::Num(58.0));
    assert!(
        eligibility::advisory(
            &UnitView::antigravity("g", previous.five_hour, previous.weekly),
            &s
        )
        .is_err()
    );
    assert_eq!(not_reported(&previous, &weekly_only), vec!["5h"]);
    assert!(
        eligibility::advisory(&u, &s).is_ok(),
        "current read decides"
    );
    // Plan change (5h now declared): no inference either way, the current read decides.
    assert!(not_reported(&weekly_only, &previous).is_empty());
    // Unknown `window` values → unrecognised, not ranked.
    let odd = agy_group_windows(&[
        bucket("monthly", Raw::Num(50.0), Raw::Null),
        bucket("weekly", Raw::Num(50.0), Raw::Null),
    ]);
    assert_eq!(odd.unrecognised[0].1.state, FieldState::Unrecognised);
    // Duplicate bucket for a window → invalid.
    let dup = agy_group_windows(&[
        bucket("weekly", Raw::Num(50.0), Raw::Null),
        bucket("weekly", Raw::Num(40.0), Raw::Null),
    ]);
    assert_eq!(dup.weekly.state, FieldState::Invalid);
}

fn reset_ready(id: &str) -> UnitView {
    let mut u = codex(id, 50.0, 50.0, 72.0, T0);
    u.cli_reset_supported = true;
    u.credits = ResetCredits {
        available_count: Raw::Num(2.0),
        credits: CreditList::WellFormed(vec![Credit {
            id: "c1".into(),
            status: "available".into(),
        }]),
    };
    u
}

#[test]
fn t37_validity_and_restriction_tables_with_reset_independence() {
    let s = Settings::default();
    // Validity rows.
    assert_eq!(
        classify_percent(&Raw::Num(0.0)),
        (FieldState::Valid, Some(0.0))
    );
    assert_eq!(
        classify_percent(&Raw::Num(100.0)),
        (FieldState::Valid, Some(100.0))
    );
    for bad in [
        Raw::Num(-0.1),
        Raw::Num(100.1),
        Raw::Num(f64::NAN),
        Raw::Str("x".into()),
        Raw::Obj,
        Raw::Bool(true),
        Raw::Arr,
    ] {
        assert_eq!(classify_percent(&bad).0, FieldState::Invalid, "{bad:?}");
    }
    assert_eq!(classify_percent(&Raw::Null).0, FieldState::Na);
    assert_eq!(classify_percent(&Raw::Missing).0, FieldState::Na);
    let no_reset = window_from(&Raw::Num(50.0), &Raw::Missing);
    assert_eq!(
        (no_reset.state, no_reset.resets_at),
        (FieldState::Valid, None),
        "reset unknown, window valid"
    );
    assert_eq!(aq_core::urgency(&no_reset, T0), None, "urgency none");

    // Restriction rows: (restrictions) → (advisory, routing).
    let base = || {
        let mut u = codex("u", 50.0, 50.0, 72.0, T0);
        u.opted_in_auto_switch = true;
        u
    };
    let with = |r: Restrictions| UnitView {
        restrictions: r,
        ..base()
    };
    let r = |ok: Option<bool>, rl: Option<&str>, sc: Option<bool>| Restrictions {
        ordinary_usage_allowed: ok,
        rate_limit_reached_type: rl.map(str::to_string),
        spend_control_reached: sc,
    };
    let route = |u: &UnitView| eligibility::routing(u, &s, RoutingAction::AutoSwitch);
    let u = with(r(Some(false), None, None));
    assert_eq!(
        (eligibility::advisory(&u, &s), route(&u)),
        (
            Err(Exclusion::UsageNotAllowed),
            Err(Exclusion::UsageNotAllowed)
        )
    );
    let u = with(r(None, None, None));
    assert_eq!(
        eligibility::advisory(&u, &s),
        Ok(vec![AdvisoryFlag::UsagePermissionUnknown])
    );
    assert!(route(&u).is_err());
    let u = with(r(Some(true), Some("primary"), None));
    assert_eq!(eligibility::advisory(&u, &s), Err(Exclusion::RateLimited));
    assert!(route(&u).is_err());
    let u = with(r(Some(true), None, Some(true)));
    assert_eq!(
        eligibility::advisory(&u, &s),
        Ok(vec![AdvisoryFlag::SpendCap])
    );
    assert_eq!(route(&u), Ok(()));
    let u = with(r(None, None, Some(true)));
    assert_eq!(eligibility::advisory(&u, &s), Err(Exclusion::SpendCap));
    for u in [
        UnitView {
            fresh: false,
            ..base()
        },
        UnitView {
            identity_verified: false,
            ..base()
        },
        UnitView {
            hidden: true,
            ..base()
        },
    ] {
        assert!(eligibility::advisory(&u, &s).is_err());
        assert!(route(&u).is_err());
    }
    let u = UnitView {
        five_hour: Window::invalid(),
        ..base()
    };
    assert_eq!(eligibility::advisory(&u, &s), Err(Exclusion::InvalidWindow));
    // Routing needs a managed profile.
    assert_eq!(
        route(&UnitView {
            profile: ProfileKind::External,
            ..base()
        }),
        Err(Exclusion::NotManaged)
    );

    // Reset eligibility is independent of windows and restrictions.
    let ok = RecoveryGate::OK;
    let mut exhausted = reset_ready("x");
    exhausted.five_hour = Window::valid(0.0, Some(T0 + H));
    exhausted.weekly = Window::valid(0.0, Some(T0 + 10 * H));
    exhausted.restrictions = r(Some(false), Some("primary"), Some(true));
    assert_eq!(
        eligibility::reset_base(&exhausted, ok),
        Ok(()),
        "exhausted, rate-limited, with credits"
    );
    let mut invalid_window = reset_ready("y");
    invalid_window.five_hour = Window::invalid();
    assert_eq!(
        eligibility::reset_base(&invalid_window, ok),
        Ok(()),
        "invalid window, valid credits"
    );
    for (count, why) in [
        (Raw::Missing, ResetExclusion::CountInvalid),
        (Raw::Num(-1.0), ResetExclusion::CountInvalid),
        (Raw::Num(1.5), ResetExclusion::CountInvalid),
        (Raw::Str("2".into()), ResetExclusion::CountInvalid),
        (Raw::Num(0.0), ResetExclusion::NoCredit),
    ] {
        let mut u = reset_ready("z");
        u.credits.available_count = count;
        assert_eq!(eligibility::reset_base(&u, ok), Err(why));
    }
    let mut malformed = reset_ready("m");
    malformed.credits.credits = CreditList::Malformed;
    assert_eq!(
        eligibility::reset_base(&malformed, ok),
        Err(ResetExclusion::CreditsMalformed)
    );
    let mut absent = reset_ready("n");
    absent.credits.credits = CreditList::Absent;
    assert_eq!(
        eligibility::reset_base(&absent, ok),
        Ok(()),
        "credits[] absent is allowed"
    );
    // Stale, unverified, hidden, external, unsupported CLI, recovery → excluded.
    assert!(
        eligibility::reset_base(
            &UnitView {
                fresh: false,
                ..reset_ready("s")
            },
            ok
        )
        .is_err()
    );
    assert!(
        eligibility::reset_base(
            &UnitView {
                identity_verified: false,
                ..reset_ready("s")
            },
            ok
        )
        .is_err()
    );
    assert!(
        eligibility::reset_base(
            &UnitView {
                hidden: true,
                ..reset_ready("s")
            },
            ok
        )
        .is_err()
    );
    assert!(
        eligibility::reset_base(
            &UnitView {
                profile: ProfileKind::Desktop,
                ..reset_ready("s")
            },
            ok
        )
        .is_err()
    );
    assert!(
        eligibility::reset_base(
            &UnitView {
                cli_reset_supported: false,
                ..reset_ready("s")
            },
            ok
        )
        .is_err()
    );
    let withheld = RecoveryGate {
        recovery_ok: true,
        reset_withheld: true,
    };
    assert_eq!(
        eligibility::reset_base(&reset_ready("s"), withheld),
        Err(ResetExclusion::WithheldByRecovery)
    );
}
