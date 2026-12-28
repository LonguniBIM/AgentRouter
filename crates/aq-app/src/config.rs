//! Where everything is: the data root, the CLIs, the default logins. Tests replace every path;
//! production reads them from the environment.

use crate::clock::{Clock, SystemClock};
use aq_providers::capabilities::{Cli, Matrix};
use aq_shim::path_entry::PathStore;
use aq_shim::resolve::Desktop;
use aq_store::DataRoot;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Config {
    pub root: DataRoot,
    /// `None` = the CLI was not found.
    pub codex: Option<PathBuf>,
    /// The desktop bundle's `codex.exe`, the shim's first choice for the real one (§5.7, C06).
    pub desktop_codex: Option<PathBuf>,
    /// Where Codex Desktop can be, to follow it when an update moves it (D81).
    pub desktop: Desktop,
    /// The User PATH the shim's entry goes into (§6.7).
    pub user_path: Arc<dyn PathStore + Send + Sync>,
    pub agy: Option<PathBuf>,
    /// Default Codex login (`~/.codex`), read-only.
    pub codex_home: PathBuf,
    /// The real `USERPROFILE`, for the default Antigravity login.
    pub user_home: PathBuf,
    pub matrix: Arc<Matrix>,
    pub codex_timeout: Duration,
    pub agy_timeout: Duration,
    /// Login timeout (§5.3).
    pub login_timeout: Duration,
    /// Hard timeout of a wake request (§5.6 W6 step 4).
    pub wake_timeout: Duration,
    pub clock: Arc<dyn Clock>,
    /// The folder this program was started from.
    pub exe_dir: Option<PathBuf>,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn on_path(exe: &str, skip_under: &Path) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        // The data root holds our own `bin\codex.exe` shim (v0.2): never a real CLI.
        .filter(|d| !d.starts_with(skip_under))
        .map(|d| d.join(exe))
        .find(|p| p.is_file())
}

fn user_path() -> Arc<dyn PathStore + Send + Sync> {
    // Debug builds only: a file stands for the User PATH when the window is tried on fakes.
    #[cfg(debug_assertions)]
    if let Some(f) = env_path("AQ_TEST_PATH_FILE") {
        return Arc::new(aq_shim::path_entry::File(f));
    }
    Arc::new(aq_shim::path_entry::Registry::user_path())
}

impl Config {
    /// Paths of this user, with overrides for development and tests: `AQ_DATA_ROOT`,
    /// `AQ_CODEX_BIN`, `AQ_AGY_BIN`, `AQ_CODEX_HOME`, `AQ_USER_HOME`.
    pub fn from_env() -> std::io::Result<Config> {
        let missing = |w: &str| std::io::Error::other(format!("{w} is not set"));
        let root = env_path("AQ_DATA_ROOT")
            .or_else(aq_store::default_root)
            .ok_or_else(|| missing("LOCALAPPDATA"))?;
        let user_home = env_path("AQ_USER_HOME")
            .or_else(|| env_path("USERPROFILE"))
            .ok_or_else(|| missing("USERPROFILE"))?;
        let local = env_path("LOCALAPPDATA").unwrap_or_default();
        let first_file = |c: Vec<PathBuf>| c.into_iter().find(|p| p.is_file());
        let desktop = Desktop::of_this_user();
        let desktop_codex = desktop.installed();
        // The desktop bundle first: it is the version the capability matrix verifies (C06).
        let codex = env_path("AQ_CODEX_BIN").or_else(|| {
            desktop_codex
                .clone()
                .or_else(|| on_path("codex.exe", &root))
        });
        let agy = env_path("AQ_AGY_BIN").or_else(|| {
            first_file(vec![local.join(r"agy\bin\agy.exe")]).or_else(|| on_path("agy.exe", &root))
        });
        let root = DataRoot::new(root)?;
        // §6.3: local overrides, so that every process sees the same capabilities.
        let (matrix, _) = Matrix::builtin()
            .with_override_file(&root.capability_overrides(), env!("CARGO_PKG_VERSION"));
        Ok(Config {
            desktop_codex,
            desktop,
            user_path: user_path(),
            codex_home: env_path("AQ_CODEX_HOME").unwrap_or_else(|| user_home.join(".codex")),
            root,
            codex: codex.filter(|p| p.is_file()),
            agy: agy.filter(|p| p.is_file()),
            user_home,
            matrix: Arc::new(matrix),
            codex_timeout: aq_providers::codex::TIMEOUT,
            agy_timeout: aq_providers::agy::TIMEOUT,
            login_timeout: Duration::from_secs(300),
            wake_timeout: aq_providers::wake::TIMEOUT,
            clock: Arc::new(SystemClock),
            exe_dir: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(PathBuf::from)),
        })
    }

    /// This configuration with the Codex Desktop that is installed now, when the one in use is
    /// gone (D81). `None` = nothing to change.
    pub fn follow_codex(&self) -> Option<Config> {
        let now = self.desktop.follow(self.codex.as_deref()?)?;
        Some(Config {
            codex: Some(now.clone()),
            desktop_codex: Some(now),
            ..self.clone()
        })
    }

    /// Whether this program is the build that `bin\` points to. Only that window finishes an
    /// update by itself (§6.7 *A 1.0 state is never used by v0.2.1*).
    pub fn is_active_build(&self) -> bool {
        self.exe_dir
            .as_ref()
            .is_some_and(|d| aq_store::junction::points_to(&self.root.bin_dir(), d))
    }

    pub fn supported(&self, provider: aq_core::model::Provider, version: Option<&str>) -> bool {
        let cli = match provider {
            aq_core::model::Provider::Codex => Cli::Codex,
            aq_core::model::Provider::Antigravity => Cli::Agy,
        };
        version.is_some_and(|v| self.matrix.lookup(cli, v).supported)
    }
}
