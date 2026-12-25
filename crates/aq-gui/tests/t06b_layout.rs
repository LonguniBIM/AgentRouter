//! T06b and the screenshots of V2 / M4b: both tabs at 650, 958 and 1250 px and 100/125/150%.

mod common;

use common::*;
use eframe::egui::{Rect, vec2};
use egui_kittest::kittest::Queryable;

fn overlap(a: Rect, b: Rect) -> bool {
    let i = a.intersect(b);
    i.width() > 0.75 && i.height() > 0.75
}

/// Everything drawn in this frame is apart from its neighbours and inside its container.
fn check(h: &H, width: f32, what: &str) {
    let p = &h.state().probe;
    for (i, a) in p.iter().enumerate() {
        assert!(
            a.2.min.x >= -0.5 && a.2.max.x <= width + 0.5,
            "{what}: {}/{} leaves the window: {:?}",
            a.0,
            a.1,
            a.2
        );
        for b in &p[i + 1..] {
            if a.0 == b.0 {
                assert!(
                    !overlap(a.2, b.2),
                    "{what}: {}: {} {:?} overlaps {} {:?}",
                    a.0,
                    a.1,
                    a.2,
                    b.1,
                    b.2
                );
            }
        }
    }
    for (_, id, card) in p.iter().filter(|x| x.0 == "grid") {
        for (_, part, r) in p.iter().filter(|x| x.0 == *id) {
            let badge = matches!(
                part.as_str(),
                "RECOMMENDED" | "PRIMARY APP" | "EMAIL APP" | "AUTO TARGET"
            );
            let room = if badge { card.expand(9.0) } else { *card };
            assert!(
                room.contains_rect(*r),
                "{what}: {id}/{part} {r:?} leaves its card {card:?}"
            );
        }
    }
}

fn scroll_down(h: &mut H, by: f32) {
    let c = h.ctx.content_rect().center() + vec2(0.0, 100.0);
    h.hover_at(c);
    h.event(eframe::egui::Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -by),
        phase: eframe::egui::TouchPhase::Move,
        source: eframe::egui::MouseWheelSource::Wheel,
        modifiers: Default::default(),
    });
    for _ in 0..6 {
        h.step();
    }
}

fn layout(width: f32, columns: usize) {
    for scale in [1.0f32, 1.25, 1.5] {
        let (mut h, _) = fixture(vec2(width, 824.0), scale);
        for tab in ["Codex", "Antigravity"] {
            if tab == "Antigravity" {
                h.get_by_label_contains("Antigravity ").click();
                h.run();
            }
            let what = format!("{tab} {width} px {}%", scale * 100.0);
            shot(
                &mut h,
                &format!("{}-{width}-{}", tab.to_lowercase(), scale * 100.0),
            );
            let xs: std::collections::BTreeSet<i32> = h
                .state()
                .probe
                .iter()
                .filter(|p| p.0 == "grid")
                .map(|p| p.2.min.x as i32)
                .collect();
            assert_eq!(xs.len(), columns, "{what}: columns");
            let all = ids(&h);
            let mut seen = std::collections::BTreeSet::new();
            loop {
                check(&h, width, &what);
                for id in &all {
                    if card_rect(&h, id).is_some() {
                        seen.insert(id.clone());
                    }
                }
                let (at, max) = h.state().scroll;
                if at >= max - 1.0 {
                    break;
                }
                scroll_down(&mut h, 400.0);
                assert!(h.state().scroll.0 > at, "{what}: scrolling moves");
            }
            assert_eq!(seen.len(), all.len(), "{what}: every card can be reached");
        }
    }
}

/// T06b: 650 px, two columns.
#[test]
fn t06b_650_px_at_three_scales() {
    layout(650.0, 2);
}

/// T06b: 958 px, three columns.
#[test]
fn t06b_958_px_at_three_scales() {
    layout(958.0, 3);
}

/// T06b: 1250 px, four columns.
#[test]
fn t06b_1250_px_at_three_scales() {
    layout(1250.0, 4);
}
