//! Register an existing profile (SPEC §5.2) and Add an account (§5.3, OD-6).
//!
//! Register never writes into the folder: it checks names, runs one read and stores the path.
//! Add creates `g1` under the data root, runs the official interactive login there, reads the
//! identity back, and deletes `g1` again on every outcome except success.

use crate::config::Config;
use aq_core::model::Provider;
use aq_providers::agy::{AgyReader, AgyTarget};
use aq_providers::capabilities::Cli;
use aq_providers::codex::{CodexIdentity, CodexReader, LoginError};
use aq_providers::{Cancel, ReadError};
use aq_store::store::{AccountRow, NewAccount};
use aq_store::{DataRoot, Store};
use std::path::{Path, PathBuf};

/// Why Register or Add did not create a card. Every reason is shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowError {
    NotAFolder,
    NoLogin,
    IdentityUnverified,
    /// The catalog already has this identity: its id, and whether that card is hidden.
    AlreadyKnown {
        id: String,
        label: String,
        hidden: bool,
        external: bool,
    },
    /// The folder is already registered for another card (Q40).
    FolderInUse {
        label: String,
    },
    CliMissing(&'static str),
    CliUnsupported {
        cli: &'static str,
        version: String,
    },
    ReadFailed(String),
    Login(LoginError),
    Store(String),
}

impl FlowError {
    pub fn text(&self) -> String {
        match self {
            FlowError::NotAFolder => "Not a folder. Links and junctions are not accepted.".into(),
            FlowError::NoLogin => "No login found in this folder.".into(),
            FlowError::IdentityUnverified => {
                "The account's identity could not be verified, so it was not added.".into()
            }
            FlowError::AlreadyKnown {
                label,
                hidden: true,
                ..
            } => format!("Already in the list as {label}, but hidden. Restore it in Manage."),
            FlowError::AlreadyKnown {
                label,
                external: true,
                ..
            } => format!("Already registered as {label}."),
            FlowError::AlreadyKnown { label, .. } => format!("Already in the list as {label}."),
            FlowError::FolderInUse { label } => {
                format!("This folder is already registered as {label}.")
            }
            FlowError::CliMissing(c) => format!("The {c} command was not found on this PC."),
            FlowError::CliUnsupported { cli, version } => {
                format!("{cli} {version} is not supported for this.")
            }
            FlowError::ReadFailed(m) => format!("The verification read failed: {m}"),
            FlowError::Login(e) => match e {
                LoginError::Cancelled => "Sign-in cancelled. Nothing was added.".into(),
                LoginError::Timeout => "Sign-in timed out. Nothing was added.".into(),
                LoginError::PortBusy => {
                    "Sign-in could not start: its local port is in use. Close other sign-in windows and try again.".into()
                }
                LoginError::Network => "Sign-in failed: network error. Check the connection and try again.".into(),
                LoginError::Denied => "Sign-in was denied.".into(),
                LoginError::Spawn(m) => format!("Sign-in could not start: {m}"),
                LoginError::Failed(c) => match c {
                    Some(c) => format!("Sign-in ended with exit code {c}."),
                    None => "Sign-in ended unexpectedly.".into(),
                },
            },
            FlowError::Store(m) => format!("Could not save the account: {m}"),
        }
    }
}

/// An identity read back from a profile, ready for the catalog.
#[derive(Debug, Clone)]
pub struct Verified {
    pub provider: Provider,
    pub identity: String,
    pub groups: Vec<String>,
}

fn read_error(cli: &'static str, e: ReadError) -> FlowError {
    match e {
        ReadError::Auth(_) => FlowError::NoLogin,
        ReadError::IsolationUnverified(version) => FlowError::CliUnsupported { cli, version },
        ReadError::Cancelled => FlowError::Login(LoginError::Cancelled),
        other => FlowError::ReadFailed(other.to_string()),
    }
}

/// The folder checks of §5.2. File names only; nothing inside a file is read.
pub fn check_folder(
    root: &DataRoot,
    provider: Provider,
    path: &Path,
) -> Result<PathBuf, FlowError> {
    let dir = root
        .validate_external_dir(path)
        .map_err(|_| FlowError::NotAFolder)?;
    let found = match provider {
        Provider::Codex => dir.join("auth.json").is_file(),
        Provider::Antigravity => dir.join(".gemini").join("antigravity-cli").is_dir(),
    };
    if found {
        Ok(dir)
    } else {
        Err(FlowError::NoLogin)
    }
}

/// One verification read of a profile folder: `CODEX_HOME` for Codex, one profile run for
/// Antigravity (refused by the reader on a version that is not isolation-verified).
pub async fn verify(
    cfg: &Config,
    codex: &CodexReader,
    agy: &AgyReader,
    provider: Provider,
    dir: &Path,
    cancel: &Cancel,
) -> Result<Verified, FlowError> {
    match provider {
        Provider::Codex => {
            let bin = cfg.codex.as_ref().ok_or(FlowError::CliMissing("codex"))?;
            let r = codex
                .read(bin, dir, cancel)
                .await
                .map_err(|e| read_error("codex", e))?;
            let v = &r.observation.cli_version;
            if !cfg.matrix.lookup(Cli::Codex, v).supported {
                return Err(FlowError::CliUnsupported {
                    cli: "codex",
                    version: v.clone(),
                });
            }
            match &r.observation.account.identity {
                CodexIdentity::Verified(id) => Ok(Verified {
                    provider,
                    identity: id.key(),
                    groups: vec![String::new()],
                }),
                CodexIdentity::Unverified { .. } => Err(FlowError::IdentityUnverified),
            }
        }
        Provider::Antigravity => {
            let bin = cfg.agy.as_ref().ok_or(FlowError::CliMissing("agy"))?;
            let r = agy
                .read(&AgyTarget::profile(bin, dir, None), cancel)
                .await
                .map_err(|e| read_error("agy", e))?;
            Ok(Verified {
                provider,
                identity: r.observation.key(),
                groups: r
                    .observation
                    .groups
                    .iter()
                    .map(|g| g.name.clone())
                    .collect(),
            })
        }
    }
}

/// The smallest free number for a label, and an id whose folder does not exist either (an
/// interrupted Add may have left one behind; it is never reused).
fn next_name(
    store: &Store,
    provider: Provider,
    external: bool,
) -> aq_store::Result<(String, String)> {
    let accounts = store.accounts()?;
    let (id_prefix, label_prefix) = match (provider, external) {
        (Provider::Codex, false) => ("codex-acc", "acc"),
        (Provider::Codex, true) => ("codex-ext", "Ext "),
        (Provider::Antigravity, false) => ("agy-ag", "AG "),
        (Provider::Antigravity, true) => ("agy-ext", "Ext "),
    };
    for n in 1u32.. {
        let id = format!("{id_prefix}{n}");
        let dir_free = store
            .root()
            .managed_generation_dir(crate::model::provider_name(provider), &id, 1)
            .is_ok_and(|d| d.parent().is_some_and(|p| !p.exists()));
        if !accounts.iter().any(|a| a.id == id) && dir_free {
            return Ok((id, format!("{label_prefix}{n}")));
        }
    }
    unreachable!("the number of accounts is finite")
}

/// The card that already has this identity, if any.
pub fn known(store: &Store, v: &Verified) -> Result<(), FlowError> {
    let accounts = store
        .accounts()
        .map_err(|e| FlowError::Store(e.to_string()))?;
    match accounts.into_iter().find(|a| {
        a.provider == crate::model::provider_name(v.provider) && a.stable_identity == v.identity
    }) {
        None => Ok(()),
        Some(a) => Err(FlowError::AlreadyKnown {
            hidden: a.hidden,
            external: a.kind == "external",
            label: a.nickname.unwrap_or(a.label),
            id: a.id,
        }),
    }
}

/// Two folder paths name the same folder: Windows paths compare without case, and a trailing
/// separator does not count.
fn same_folder(a: &str, b: &str) -> bool {
    let n = |p: &str| {
        p.trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_lowercase()
    };
    n(a) == n(b)
}

/// Q40: a folder holds one login, so it is registered for at most one card.
pub fn folder_in_use(accounts: &[AccountRow], dir: &Path) -> Result<(), FlowError> {
    let d = dir.to_string_lossy();
    match accounts.iter().find(|a| {
        a.external_path
            .as_deref()
            .is_some_and(|p| same_folder(p, &d))
    }) {
        None => Ok(()),
        Some(a) => Err(FlowError::FolderInUse {
            label: a.nickname.clone().unwrap_or_else(|| a.label.clone()),
        }),
    }
}

/// Q41: the registered card that already has this identity, but in another folder that no longer
/// holds it. The old folder is checked with one more verification read: it must have no login,
/// or another account's. Any other outcome (the same account, a failed read, no CLI) keeps the
/// card where it is, and Register then reports the duplicate.
pub async fn moved_card(
    cfg: &Config,
    codex: &CodexReader,
    agy: &AgyReader,
    accounts: &[AccountRow],
    v: &Verified,
    dir: &Path,
    cancel: &Cancel,
) -> Option<String> {
    let provider = crate::model::provider_name(v.provider);
    let a = accounts.iter().find(|a| {
        a.provider == provider && a.stable_identity == v.identity && a.kind == "external"
    })?;
    let old = a.external_path.as_deref()?;
    if same_folder(old, &dir.to_string_lossy()) {
        return None;
    }
    let gone = match check_folder(&cfg.root, v.provider, Path::new(old)) {
        Err(FlowError::NoLogin | FlowError::NotAFolder) => true,
        Err(_) => false,
        Ok(d) => match verify(cfg, codex, agy, v.provider, &d, cancel).await {
            Ok(other) => other.identity != v.identity,
            Err(FlowError::NoLogin) => true,
            Err(_) => false,
        },
    };
    gone.then(|| a.id.clone())
}

/// Stores a verified external folder. Returns the id and label. With `moved` (from
/// [`moved_card`]), the existing card is pointed at this folder instead of adding a new one.
pub fn register(
    store: &Store,
    v: &Verified,
    dir: &Path,
    now: i64,
    moved: Option<&str>,
) -> Result<(String, String), FlowError> {
    let e = |e: aq_store::Error| FlowError::Store(e.to_string());
    folder_in_use(&store.accounts().map_err(e)?, dir)?;
    if let Some(id) = moved {
        let a = store.account(id).map_err(e)?;
        if a.kind == "external" && a.stable_identity == v.identity {
            store
                .set_external_path(id, &dir.to_string_lossy(), now)
                .map_err(e)?;
            return Ok((a.id, a.nickname.unwrap_or(a.label)));
        }
    }
    known(store, v)?;
    let (id, label) = next_name(store, v.provider, true).map_err(e)?;
    store
        .add_account(
            &NewAccount {
                id: id.clone(),
                provider: crate::model::provider_name(v.provider).into(),
                stable_identity: v.identity.clone(),
                label: label.clone(),
                external_path: Some(dir.to_string_lossy().into_owned()),
                groups: v.groups.clone(),
            },
            now,
        )
        .map_err(e)?;
    Ok((id, label))
}

/// A managed profile being created: `profiles\<provider>\<id>\g1`, not in the catalog yet.
#[derive(Debug, Clone)]
pub struct Pending {
    pub provider: Provider,
    pub id: String,
    pub label: String,
    pub dir: PathBuf,
}

impl Pending {
    pub fn create(store: &Store, provider: Provider) -> Result<Pending, FlowError> {
        let e = |e: aq_store::Error| FlowError::Store(e.to_string());
        let (id, label) = next_name(store, provider, false).map_err(e)?;
        let dir = store
            .root()
            .managed_generation_dir(crate::model::provider_name(provider), &id, 1)
            .map_err(|p| FlowError::Store(p.to_string()))?;
        // User-only access (SPEC §6.8, D23): the CLI writes its credentials here.
        aq_store::acl::create_private_dir(&store.root().profiles_dir(), &dir)
            .map_err(|e| FlowError::Store(e.to_string()))?;
        Ok(Pending {
            provider,
            id,
            label,
            dir,
        })
    }

    /// Writes the catalog entry, or deletes `g1` when the identity is already known.
    pub fn commit(&self, store: &Store, v: &Verified, now: i64) -> Result<(), FlowError> {
        let r = known(store, v).and_then(|()| {
            store
                .add_account(
                    &NewAccount {
                        id: self.id.clone(),
                        provider: crate::model::provider_name(self.provider).into(),
                        stable_identity: v.identity.clone(),
                        label: self.label.clone(),
                        external_path: None,
                        groups: v.groups.clone(),
                    },
                    now,
                )
                .map_err(|e| FlowError::Store(e.to_string()))
        });
        if r.is_err() {
            self.discard(store.root());
        }
        r
    }

    /// Deletes this Add's own `g1`. Only a path that still validates as a managed folder of an
    /// id that is not in the catalog can be deleted.
    pub fn discard(&self, root: &DataRoot) {
        if root.check_under_root(&self.dir).is_err() {
            return;
        }
        let _ = std::fs::remove_dir_all(&self.dir);
        if let Some(parent) = self.dir.parent() {
            let _ = std::fs::remove_dir(parent); // only when empty
        }
    }
}
