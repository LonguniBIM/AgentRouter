//! `settings.json` (SPEC §6.6): UI options, interval, working hours, floors, dwell, the real
//! `codex` path, and `schemaVersion`. Written with a temp file plus rename. A file that cannot
//! be read or parsed is never overwritten silently: `load` reports it and `save` refuses until
//! the caller decides.

use crate::paths::DataRoot;
use crate::{Error, Result, fsutil};
use serde::{Deserialize, Serialize};

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema_version: u32,
    /// 1, 5 or 10 (§2), default 5.
    pub interval_minutes: u32,
    pub auto_refresh: bool,
    /// Working hours for wake, local time (§5.6 W6), default 07–23.
    pub working_hours_start: u8,
    pub working_hours_end: u8,
    /// Percent; defaults 10 and 3 (§4.1).
    pub switch_floor: f64,
    pub weekly_floor: f64,
    pub dwell_minutes: u32,
    /// Path of the real `codex`, stored at shim install (§5.7).
    pub real_codex_path: Option<String>,
    pub tab: String,
    pub antigravity_group: String,
    pub sort: String,
    /// Pinned account ids, in pin order.
    pub pins: Vec<String>,
    /// Optional toasts on a recommendation change (§2 Tray). Off by default.
    pub toasts: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            schema_version: SETTINGS_SCHEMA_VERSION,
            interval_minutes: 5,
            auto_refresh: true,
            working_hours_start: 7,
            working_hours_end: 23,
            switch_floor: 10.0,
            weekly_floor: 3.0,
            dwell_minutes: 15,
            real_codex_path: None,
            tab: "codex".into(),
            antigravity_group: "gemini".into(),
            sort: "default".into(),
            pins: Vec::new(),
            toasts: false,
        }
    }
}

#[derive(Debug)]
pub enum Loaded {
    /// No file yet: defaults.
    Missing(Settings),
    Ok(Settings),
}

impl Loaded {
    pub fn settings(self) -> Settings {
        match self {
            Loaded::Missing(s) | Loaded::Ok(s) => s,
        }
    }
}

impl Settings {
    /// Read `settings.json`. A locked or unparsable file is an error and is left untouched.
    pub fn load(root: &DataRoot) -> Result<Loaded> {
        let bytes = match std::fs::read(root.settings_json()) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Loaded::Missing(Settings::default()));
            }
            Err(e) => return Err(e.into()),
        };
        let s: Settings = serde_json::from_slice(&bytes)?;
        if s.schema_version > SETTINGS_SCHEMA_VERSION {
            return Err(Error::ReadOnly(format!(
                "settings.json schemaVersion {} is newer than this build",
                s.schema_version
            )));
        }
        if ![1, 5, 10].contains(&s.interval_minutes) {
            return Err(Error::Invalid(
                "settings.json: interval must be 1, 5 or 10".into(),
            ));
        }
        Ok(Loaded::Ok(s))
    }

    /// Write through `settings.json.tmp` and rename. If the live file is locked by another
    /// handle, the rename fails and the live file keeps its old content.
    pub fn save(&self, root: &DataRoot) -> Result<()> {
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        fsutil::atomic_write(&root.settings_json(), &bytes)?;
        Ok(())
    }
}
