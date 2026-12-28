//! M6a test lab: a temporary data root with a managed Codex account, its published state, its
//! opt-in and a routing target, a fake "real" `codex`, and a default `~/.codex` to copy from.
//! Shared by the aq-shim and aq-cli tests (included by path). Nothing outside the temp folder is
//! read or written.

#![allow(dead_code)]

use aq_core::freshness::{BinaryId, UnitValues};
use aq_core::model::Window;
use aq_core::routing::{ShimTarget, VALID_FOR_SECS};
use aq_shim::capabilities::Matrix;
use aq_shim::launch::{Context, Hooks, NoHooks, Plan, decide_and_spawn};
use aq_store::lock::WriterLock;
use aq_store::settings::Settings;
use aq_store::store::NewAccount;
use aq_store::unit_state::Attempt;
use aq_store::{BUILD_SCHEMA, DataRoot, OpenOutcome, Store};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const ID1: &str = "codex-acc1";
pub const ID2: &str = "codex-acc2";
pub const IDENT1: &str = "codex:user-0001:acct-0001";
pub const IDENT2: &str = "codex:user-0002:acct-0002";

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

/// Builds `fake-codex` once per test process; returns its path.
pub fn fake_codex() -> &'static PathBuf {
    static P: OnceLock<PathBuf> = OnceLock::new();
    P.get_or_init(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let st = std::process::Command::new(cargo)
            .args(["build", "-q", "-p", "fake-codex"])
            .current_dir(workspace_root())
            .status()
            .expect("cargo build fake-codex");
        assert!(st.success());
        std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(|| workspace_root().join("target"), PathBuf::from)
            .join("debug")
            .join("fake-codex.exe")
    })
}

pub fn now() -> i64 {
    aq_store::now_epoch()
}

/// The built-in matrix with `shimWraps` on for `codex 0.179.0` (the fake's version). Since D45 the
/// built-in matrix already says so; tests still pin it in a file for child processes
/// (`AQ_TEST_SHIM_MATRIX`), so they do not depend on later matrix changes.
pub fn wraps_matrix_text() -> String {
    let mut m: serde_json::Value =
        serde_json::from_str(aq_shim::capabilities::BUILTIN_MATRIX).unwrap();
    for e in m["entries"].as_array_mut().unwrap() {
        if e["cli"] == "codex" && e["version"] == "0.179.0" {
            e["shimWraps"] = json!(true);
        }
    }
    m.to_string()
}

pub struct Lab {
    pub tmp: tempfile::TempDir,
    pub dir: PathBuf,
    pub root: DataRoot,
    /// The "real" codex: a copy of `fake-codex.exe`.
    pub real: PathBuf,
    /// The default login `~/.codex`, source of the copied config.
    pub home: PathBuf,
    pub matrix_file: PathBuf,
    pub store: Store,
    pub writer: WriterLock,
}

impl Lab {
    pub fn new() -> Lab {
        let tmp = tempfile::Builder::new()
            .prefix("aq-m6a-")
            .tempdir()
            .unwrap();
        let dir = tmp.path().to_path_buf();
        let real = dir.join("real").join("codex.exe");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::copy(fake_codex(), &real).unwrap();
        let home = dir.join("home").join(".codex");
        std::fs::create_dir_all(home.join("skills")).unwrap();
        std::fs::write(home.join("config.toml"), "model = \"x\"\n").unwrap();
        std::fs::write(home.join("AGENTS.md"), "# agents\n").unwrap();
        std::fs::write(home.join("auth.json"), "{\"never\":\"copied\"}").unwrap();
        let matrix_file = dir.join("wraps-matrix.json");
        std::fs::write(&matrix_file, wraps_matrix_text()).unwrap();
        let root = DataRoot::new(dir.join("AI-Quota")).unwrap();
        let writer = WriterLock::try_acquire(&root, now()).unwrap();
        let store = match Store::open_writer(&root, &writer, BUILD_SCHEMA, now()).unwrap() {
            OpenOutcome::Opened(s) => s,
            other => panic!("{other:?}"),
        };
        let s = Settings {
            real_codex_path: Some(real.to_string_lossy().into_owned()),
            ..Settings::default()
        };
        s.save(&root).unwrap();
        Lab {
            tmp,
            dir,
            root,
            real,
            home,
            matrix_file,
            store,
            writer,
        }
    }

    /// A lab with `acc1` routed: managed, g1, published fresh, opted in, target set.
    pub fn routed() -> Lab {
        let lab = Lab::new();
        lab.add(ID1, IDENT1);
        lab.publish(ID1, IDENT1, 60.0, now());
        lab.store.set_auto_switch(ID1, true, now()).unwrap();
        lab.set_target(ID1, IDENT1, 1, now());
        lab
    }

    pub fn add(&self, id: &str, ident: &str) -> PathBuf {
        self.store
            .add_account(
                &NewAccount {
                    id: id.into(),
                    provider: "codex".into(),
                    stable_identity: ident.into(),
                    label: id.into(),
                    external_path: None,
                    groups: vec![String::new()],
                },
                now(),
            )
            .unwrap();
        let g1 = self.gen_dir(id, 1);
        std::fs::create_dir_all(&g1).unwrap();
        g1
    }

    pub fn gen_dir(&self, id: &str, n: u32) -> PathBuf {
        self.root.managed_generation_dir("codex", id, n).unwrap()
    }

    pub fn binary(&self) -> BinaryId {
        aq_shim::launch::binary_id(&self.real).unwrap()
    }

    pub fn revision(&self) -> u64 {
        self.store.gates().unwrap().catalog_revision
    }

    /// A successful read of `id` at `at` with 5h remaining `five`.
    pub fn publish(&self, id: &str, ident: &str, five: f64, at: i64) {
        self.publish_as(id, ident, five, at, "0.179.0", Some(self.binary()));
    }

    pub fn publish_as(
        &self,
        id: &str,
        ident: &str,
        five: f64,
        at: i64,
        version: &str,
        binary: Option<BinaryId>,
    ) {
        let generation = self.store.account(id).unwrap().active_generation;
        self.store
            .publish_with_info(
                &Attempt {
                    unit: id.into(),
                    grp: String::new(),
                    provider: "codex".into(),
                    attempt_at: at,
                    status: "ok".into(),
                    ttl_seconds: 1820,
                    generation,
                    catalog_revision: self.revision(),
                    cli_version: Some(version.into()),
                    binary,
                    values: Some(UnitValues {
                        five_hour: Window::valid(five, Some(at + 6000)),
                        weekly: Window::valid(54.0, Some(at + 500_000)),
                    }),
                },
                Some(&json!({ "identity": ident, "restrictions": null })),
            )
            .unwrap();
    }

    pub fn fail_attempt(&self, id: &str, status: &str, at: i64) {
        self.store
            .publish(&Attempt {
                unit: id.into(),
                grp: String::new(),
                provider: "codex".into(),
                attempt_at: at,
                status: status.into(),
                ttl_seconds: 1820,
                generation: Some(1),
                catalog_revision: self.revision(),
                cli_version: None,
                binary: None,
                values: None,
            })
            .unwrap();
    }

    pub fn set_target(&self, id: &str, ident: &str, generation: u32, at: i64) {
        self.store
            .set_shim_target(Some(&ShimTarget {
                account_ref: id.into(),
                stable_identity: ident.into(),
                generation,
                catalog_revision: self.revision(),
                last_switched_at: at,
                renewed_at: at,
                valid_until: at + VALID_FOR_SECS,
                reason: "set".into(),
            }))
            .unwrap();
    }

    pub fn sql(&self, sql: &str) {
        self.store.conn().execute_batch(sql).unwrap();
    }

    pub fn ctx(&self) -> Context {
        Context {
            root: Some(self.root.path().to_path_buf()),
            default_home: Some(self.home.clone()),
            codex_home_set: false,
            bypass: false,
            matrix: Matrix::parse(&wraps_matrix_text()).unwrap(),
            desktop: Default::default(),
        }
    }

    pub fn plan_at(&self, ctx: &Context, at: i64, hooks: &dyn Hooks) -> Plan {
        decide_and_spawn(ctx, at, hooks, |p| p.clone()).unwrap().0
    }

    pub fn plan(&self) -> Plan {
        self.plan_at(&self.ctx(), now(), &NoHooks)
    }

    /// Environment for a child shim or `aq run codex` run against this lab.
    pub fn child_env(&self, cmd: &mut std::process::Command) {
        cmd.env("AQ_DATA_ROOT", self.root.path())
            .env("AQ_CODEX_HOME", &self.home)
            .env("AQ_TEST_SHIM_MATRIX", &self.matrix_file)
            // No Codex Desktop of this PC.
            .env("LOCALAPPDATA", self.dir.join("local"))
            .env("AQ_TEST_STORE_PACKAGES", self.dir.join("WindowsApps"))
            .env_remove("CODEX_HOME")
            .env_remove("AQ_BYPASS");
    }
}
