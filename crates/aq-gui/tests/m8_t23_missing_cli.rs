//! T23 (window part, PLAN §5): with `codex` or `agy` missing, the tab names the missing piece and
//! keeps every account it has. The CLI part is in `aq-cli/tests/m8_release.rs`.

mod common;

use aq_core::model::Provider;
use common::*;
use egui_kittest::kittest::Queryable;

#[test]
fn t23_missing_cli_banner_names_the_piece() {
    for (missing, name) in [(Provider::Codex, "codex"), (Provider::Antigravity, "agy")] {
        let (lab, snap) = dashboard();
        let mut cfg = lab.cfg.clone();
        match missing {
            Provider::Codex => cfg.codex = None,
            Provider::Antigravity => cfg.agy = None,
        }
        // A clean install: nothing published for that provider yet.
        let b = Fixed::new(snap.clone());
        let tab = if missing == Provider::Codex {
            "codex"
        } else {
            "antigravity"
        };
        b.edit(|s| {
            s.settings.tab = tab.into();
            let mut m = (*s.model).clone();
            m.units.retain(|u| u.provider != missing);
            s.model = std::sync::Arc::new(m);
        });
        let h = window(cfg.clone(), Box::new(b.clone()), normal(), 1.0);
        h.get_by_label(&format!("The {name} command was not found"));

        // With accounts already known, the cards stay; nothing reports them as deleted.
        let b = Fixed::new(snap.clone());
        b.edit(|s| s.settings.tab = tab.into());
        let h = window(cfg, Box::new(b), normal(), 1.0);
        assert!(
            h.query_by_label(&format!("The {name} command was not found"))
                .is_none()
        );
        assert!(!ids(&h).is_empty(), "{name}: cards kept");
    }
}
