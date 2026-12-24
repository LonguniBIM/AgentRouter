//! Antigravity Add with the isolation protocol (SPEC §5.3, A2), and Re-login for both providers
//! (§5.4) with generations `g<N+1>` that are promoted only on a matching identity.
//!
//! Every login runs in a folder of its own under `profiles\`: a new `g1` (Add) or `g<N+1>`
//! (Re-login). The folder is deleted on every outcome except success. A promoted generation is
//! never deleted (§5.9): Re-login only adds one, and [`aq_store::Store::discard_generation`]
//! refuses a promoted one.

use crate::config::Config;
use crate::inventory::{self, FlowError, Verified};
use aq_core::model::Provider;
use aq_core::validity::agy_key;
use aq_providers::agy::{self, AgyLoginFailure, AgyReader, AgyRun, AgyTarget};
use aq_providers::codex::{CodexReader, LoginError};
use aq_providers::job::Job;
use aq_providers::{Cancel, ReadError};
use aq_store::Store;
use aq_store::store::AccountRow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What the protocol expects to find after the login: nothing (Add), or the card's bound
/// identity (Re-login).
#[derive(Debug, Clone)]
pub struct Expected {
    pub identity: String,
    pub label: String,
}

fn read_failed(what: &str, e: ReadError) -> FlowError {
    match e {
        ReadError::Cancelled => FlowError::AgyLogin(AgyLoginFailure::Cancelled),
        e => FlowError::ReadFailed(format!("{what}: {e}")),
    }
}

/// The key of the default Antigravity login, `None` when it is not signed in (§5.3 steps 1, 5).
async fn default_key(
    cfg: &Config,
    agy: &AgyReader,
    bin: &Path,
    cancel: &Cancel,
) -> Result<Option<String>, FlowError> {
    let run = AgyRun::DefaultLogin {
        home: cfg.user_home.clone(),
    };
    agy::login_status(bin, &run, &agy.job, agy.timeout, cancel)
        .await
        .map(|e| e.map(|e| agy_key(&e)))
        .map_err(|e| read_failed("the default login could not be read", e))
}

/// The isolation protocol of §5.3 in `dir`, a new and empty generation folder:
/// 1. the default login's key K0;
/// 2. a profile run `login --status` in `dir` must report not signed in, else `PROFILE`;
/// 3. a profile run `login` (bounded by the login timeout); each verification link it prints is
///    passed to `link` as text, and never opened by the app;
/// 4. a profile read in `dir` gives the key K (and the model groups);
/// 5. the default login must still be K0, else `MAIN_CHANGED`;
/// 6. Re-login only: K must be the card's bound key, else the wrong account signed in.
///
/// Binding K (step 6 of Add) is the caller's, in the catalog. On a version that is not
/// isolation-verified nothing runs.
pub async fn agy_protocol(
    cfg: &Config,
    agy: &AgyReader,
    dir: &Path,
    expected: Option<&Expected>,
    cancel: &Cancel,
    link: impl Fn(String) + Send + Sync + 'static,
) -> Result<Verified, FlowError> {
    let bin = cfg.agy.clone().ok_or(FlowError::CliMissing("agy"))?;
    let (version, _) = agy
        .versions
        .version_of(&bin, &agy.job, cancel)
        .await
        .map_err(|e| read_failed("agy --version", e))?;
    if !cfg.matrix.isolation_verified(&version) {
        return Err(FlowError::NotIsolated(version));
    }
    // (1)
    let k0 = default_key(cfg, agy, &bin, cancel).await?;
    // (2)
    let run = AgyRun::Profile {
        dir: dir.to_path_buf(),
    };
    match agy::login_status(&bin, &run, &agy.job, agy.timeout, cancel).await {
        Ok(None) => {}
        Ok(Some(_)) => return Err(FlowError::Profile),
        Err(e) => return Err(read_failed("the new folder could not be checked", e)),
    }
    // (3)
    agy::login(
        &bin,
        dir,
        &agy.job,
        cfg.login_timeout,
        cancel,
        move |line| {
            if let Some(l) = agy::find_link(line) {
                link(l);
            }
        },
    )
    .await
    .map_err(FlowError::AgyLogin)?;
    // (4)
    let read = match agy.read(&AgyTarget::profile(&bin, dir, None), cancel).await {
        Ok(r) => r,
        Err(ReadError::Auth(_)) => return Err(FlowError::NoSession),
        Err(e) => return Err(read_failed("the new login could not be read", e)),
    };
    // (5)
    if default_key(cfg, agy, &bin, cancel).await? != k0 {
        return Err(FlowError::MainChanged);
    }
    let v = Verified {
        provider: Provider::Antigravity,
        identity: read.observation.key(),
        groups: read
            .observation
            .groups
            .iter()
            .map(|g| g.name.clone())
            .collect(),
    };
    // (6)
    match expected {
        Some(x) if x.identity != v.identity => Err(FlowError::WrongAccount {
            label: x.label.clone(),
        }),
        _ => Ok(v),
    }
}

/// Codex Re-login in `dir` (= `g<N+1>`): the official login with `CODEX_HOME` = `dir`, then one
/// read; the stable identity (`userId`, `chatgptAccountId`) must be the card's, so a login to
/// the same e-mail in another workspace is the wrong account too.
pub async fn codex_relogin(
    cfg: &Config,
    codex: &CodexReader,
    agy: &AgyReader,
    job: &Job,
    dir: &Path,
    expected: &Expected,
    cancel: &Cancel,
) -> Result<Verified, FlowError> {
    let bin = cfg.codex.clone().ok_or(FlowError::CliMissing("codex"))?;
    aq_providers::codex::login(&bin, dir, job, cfg.login_timeout, cancel)
        .await
        .map_err(FlowError::Login)?;
    let v = match inventory::verify(cfg, codex, agy, Provider::Codex, dir, cancel).await {
        Err(FlowError::NoLogin) => return Err(FlowError::NoSession),
        Err(FlowError::Login(LoginError::Cancelled)) => {
            return Err(FlowError::Login(LoginError::Cancelled));
        }
        r => r?,
    };
    if v.identity != expected.identity {
        return Err(FlowError::WrongAccount {
            label: expected.label.clone(),
        });
    }
    Ok(v)
}

/// A re-login in progress: `g<n>` recorded unpromoted, its folder created with user-only access.
#[derive(Debug, Clone)]
pub struct PendingGeneration {
    pub provider: Provider,
    pub id: String,
    pub label: String,
    pub n: u32,
    pub dir: PathBuf,
    pub expected: Expected,
}

impl PendingGeneration {
    /// Re-login is for managed accounts only; a registered folder belongs to the user.
    pub fn create(store: &Store, id: &str, now: i64) -> Result<PendingGeneration, FlowError> {
        let e = |e: aq_store::Error| FlowError::Store(e.to_string());
        let a: AccountRow = store.account(id).map_err(e)?;
        if a.kind != "managed" {
            return Err(FlowError::Store(format!(
                "{} is a registered folder; sign in there yourself",
                a.label
            )));
        }
        let provider = crate::model::parse_provider(&a.provider)
            .ok_or_else(|| FlowError::Store(format!("unknown provider {}", a.provider)))?;
        let n = store.begin_generation(id, now).map_err(e)?;
        let p = PendingGeneration {
            provider,
            id: id.to_string(),
            label: a.nickname.clone().unwrap_or_else(|| a.label.clone()),
            n,
            dir: PathBuf::new(),
            expected: Expected {
                identity: a.stable_identity.clone(),
                label: a.nickname.unwrap_or(a.label),
            },
        };
        let dir = match store.generation_dir(id, n) {
            Ok(d) => d,
            Err(err) => {
                p.discard(store);
                return Err(e(err));
            }
        };
        // User-only access (SPEC §6.4, D23), and the folder must be new and empty.
        if dir.exists()
            || aq_store::acl::create_private_dir(&store.root().profiles_dir(), &dir).is_err()
        {
            p.discard(store);
            return Err(FlowError::Store(format!(
                "could not create a new login folder g{n}"
            )));
        }
        Ok(PendingGeneration { dir, ..p })
    }

    /// Promotes `g<n>` (one transaction, `catalog.revision` + 1), or deletes it when the login
    /// read back is not the card's.
    pub fn commit(&self, store: &Store, v: &Verified, now: i64) -> Result<(), FlowError> {
        let r = if v.identity != self.expected.identity {
            Err(FlowError::WrongAccount {
                label: self.expected.label.clone(),
            })
        } else {
            store
                .promote_generation(&self.id, self.n, now)
                .map_err(|e| FlowError::Store(e.to_string()))
        };
        if r.is_err() {
            self.discard(store);
        }
        r
    }

    /// Deletes `g<n>` and its row. A promoted generation is refused by the store.
    pub fn discard(&self, store: &Store) {
        let _ = store.discard_generation(&self.id, self.n);
    }
}

/// Old generations of one managed account, for information only (§5.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OldGenerations {
    pub count: u32,
    pub bytes: u64,
}

fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            // Metadata only: no file is opened. Links are not followed.
            let Ok(m) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            if m.is_dir() {
                stack.push(e.path());
            } else {
                total += m.len();
            }
        }
    }
    total
}

/// The promoted generations other than the active one, per managed account: count and size.
pub fn old_generations(store: &Store) -> HashMap<String, OldGenerations> {
    let mut out = HashMap::new();
    for a in store.accounts().unwrap_or_default() {
        let Some(active) = a.active_generation else {
            continue;
        };
        let mut o = OldGenerations::default();
        for g in store.generations(&a.id).unwrap_or_default() {
            if g.promoted_at.is_some() && g.n != active {
                o.count += 1;
                if let Ok(d) = store.generation_dir(&a.id, g.n) {
                    o.bytes += dir_size(&d);
                }
            }
        }
        out.insert(a.id, o);
    }
    out
}
