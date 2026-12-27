//! Register an existing profile (SPEC §5.2) and Add an account (§5.3, OD-6).
//!
//! Register never writes into the folder: it checks names, runs one read and stores the path.
//! Add creates `g1` under the data root, runs the official interactive login there, reads the
//! identity back, and deletes its folder again on every outcome except success.

use crate::config::Config;
use aq_core::model::Provider;
use aq_providers::agy::{AgyLoginFailure, AgyReader, AgyTarget};
use aq_providers::capabilities::Cli;
use aq_providers::codex::{CodexIdentity, CodexReader, LoginError};
use aq_providers::{Cancel, ReadError};
use aq_store::hooks::{Hooks, NoHooks};
use aq_store::store::{AccountRow, NewAccount};
use aq_store::{DataRoot, Store, marks};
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
    /// `agy login` failed; the reason from its output (§5.3).
    AgyLogin(AgyLoginFailure),
    /// §5.3 step 2: the new folder was already signed in before the login (`PROFILE`).
    Profile,
    /// §5.3 step 5: the default Antigravity login changed during the login (`MAIN_CHANGED`).
    MainChanged,
    /// The login ended without leaving a session in the folder.
    NoSession,
    /// Re-login: another account than the card's signed in (§5.4).
    WrongAccount {
        label: String,
    },
    /// Re-login: the card's folder holds another account's login (§5.4, D75).
    FolderOfAnother {
        label: String,
    },
    /// The installed `agy` is not isolation-verified: no Add or Re-login (§3.2, A2).
    NotIsolated(String),
    /// A deletion was refused or failed; the account is still there (§5.10).
    NotDeleted(String),
}

impl FlowError {
    pub fn text(&self) -> String {
        match self {
            FlowError::NotDeleted(why) => why.clone(),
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
            FlowError::AgyLogin(f) => agy_login_text(f),
            FlowError::Profile => "The new login folder was already signed in before the sign-in \
                 started, so it cannot be told apart from another login. Nothing was changed."
                .into(),
            FlowError::MainChanged => "The default Antigravity login on this PC changed during \
                 the sign-in. Nothing was added. Check which account the Antigravity app now uses."
                .into(),
            FlowError::NoSession => "The sign-in ended, but no login was saved. Nothing was changed."
                .into(),
            FlowError::WrongAccount { label } => format!(
                "You signed in to another account than {label}. Nothing was changed; sign in to \
                 the same account to renew its login."
            ),
            FlowError::FolderOfAnother { label } => format!(
                "The login folder of {label} holds another account, so its login cannot be \
                 renewed. Remove {label} from the list (the folder stays) and add the account \
                 again."
            ),
            FlowError::NotIsolated(v) => format!(
                "agy {v} is not yet verified to keep logins apart, so Add and Re-login are off."
            ),
        }
    }
}

fn agy_login_text(f: &AgyLoginFailure) -> String {
    use AgyLoginFailure as F;
    match f {
        F::RateLimit => "Sign-in failed: too many attempts. Wait a while and try again.".into(),
        F::VerificationRequired => {
            "Google needs to verify this account first. Finish the verification in a browser, \
             then try again."
                .into()
        }
        F::Ineligible => "This account is not eligible for Antigravity.".into(),
        F::WorkspacePolicy => {
            "The account's workspace or administrator does not allow this sign-in.".into()
        }
        F::SetupRequired => {
            "The account needs to finish its Antigravity setup first. Open Antigravity once with \
             it, then try again."
                .into()
        }
        F::ExpiredCode => "The sign-in code or link expired. Try again.".into(),
        F::Denied => "Sign-in was denied.".into(),
        F::Callback => {
            "Sign-in could not finish: its local callback or port failed. Close other sign-in \
             windows and try again."
                .into()
        }
        F::Timeout => "Sign-in timed out. Nothing was changed.".into(),
        F::Browser => "Sign-in could not use a browser. Open the link shown and try again.".into(),
        F::Network => "Sign-in failed: network error. Check the connection and try again.".into(),
        F::Storage => "Sign-in could not save its login file.".into(),
        F::CodeExchange => "Sign-in failed while exchanging its code. Try again.".into(),
        F::Cancelled => "Sign-in cancelled. Nothing was changed.".into(),
        F::Spawn(m) => format!("Sign-in could not start: {m}"),
        F::Unknown(Some(c)) => format!("Sign-in ended with exit code {c}."),
        F::Unknown(None) => "Sign-in ended unexpectedly.".into(),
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

/// A new id with 16 random hex digits, and its label (SPEC §5.10 *New ids*).
fn next_name(
    store: &Store,
    provider: Provider,
    external: bool,
) -> aq_store::Result<(String, String)> {
    let (id_prefix, label_prefix) = match (provider, external) {
        (Provider::Codex, false) => ("codex-acc", "acc"),
        (Provider::Codex, true) => ("codex-ext", "Ext "),
        (Provider::Antigravity, false) => ("agy-ag", "AG "),
        (Provider::Antigravity, true) => ("agy-ext", "Ext "),
    };
    store.new_id(
        crate::model::provider_name(provider),
        id_prefix,
        label_prefix,
        &aq_store::store::os_random,
    )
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
    /// Creates `<id>\` with a call that fails if the name exists (another id is then drawn),
    /// the `.aq-adding` mark, and `g1`, in this order (D75).
    pub fn create(store: &Store, provider: Provider) -> Result<Pending, FlowError> {
        Self::create_with(store, provider, &NoHooks)
    }

    /// As [`Pending::create`], with the points where a test can stop it as a crash would.
    pub fn create_with(
        store: &Store,
        provider: Provider,
        hooks: &dyn Hooks,
    ) -> Result<Pending, FlowError> {
        let e = |e: aq_store::Error| FlowError::Store(e.to_string());
        let (name, root) = (crate::model::provider_name(provider), store.root());
        for _ in 0..10 {
            let (id, label) = next_name(store, provider, false).map_err(e)?;
            let own = root
                .managed_account_dir(name, &id)
                .map_err(|p| FlowError::Store(p.to_string()))?;
            // User-only access (SPEC §6.8, D23): the CLI writes its credentials here.
            match aq_store::acl::create_private_dir_new(&root.profiles_dir(), &own) {
                Ok(()) => {}
                Err(aq_store::Error::Io(x)) if x.kind() == std::io::ErrorKind::AlreadyExists => {
                    continue;
                }
                Err(x) => return Err(e(x)),
            }
            let p = Pending {
                provider,
                id,
                label,
                dir: own.join("g1"),
            };
            let made = hooks
                .at("add:folder")
                .and_then(|()| marks::write_adding(&own, name, &p.id))
                .and_then(|()| hooks.at("add:adding"))
                .and_then(|()| Ok(std::fs::create_dir(&p.dir)?))
                .and_then(|()| hooks.at("add:g1"));
            if let Err(x) = made {
                if matches!(x, aq_store::Error::Injected(_)) {
                    return Err(e(x)); // a crash cleans nothing up
                }
                p.discard(store);
                return Err(e(x));
            }
            return Ok(p);
        }
        Err(FlowError::Store("no free login folder was found".into()))
    }

    /// Marks the folder with its owner, ends the Add mark, and writes the catalog row, in this
    /// order (D75): a folder whose row was ever committed always says whose login it holds.
    /// Deletes the folder when the identity is already known or a step fails.
    pub fn commit(&self, store: &Store, v: &Verified, now: i64) -> Result<(), FlowError> {
        self.commit_with(store, v, now, &NoHooks)
    }

    /// As [`Pending::commit`], with the points where a test can stop it as a crash would.
    pub fn commit_with(
        &self,
        store: &Store,
        v: &Verified,
        now: i64,
        hooks: &dyn Hooks,
    ) -> Result<(), FlowError> {
        let mut crashed = false;
        let provider = crate::model::provider_name(self.provider);
        let mark = || -> aq_store::Result<()> {
            let own = store.root().managed_account_dir(provider, &self.id)?;
            marks::write_owner(
                &own,
                &marks::Owner {
                    provider: provider.into(),
                    id: self.id.clone(),
                    h: marks::identity_hash(provider, &v.identity),
                },
            )?;
            hooks.at("add:owner")?;
            std::fs::remove_file(own.join(marks::ADDING))?;
            hooks.at("add:unmarked")
        };
        let r = known(store, v).and_then(|()| {
            mark()
                .and_then(|()| {
                    store.add_account(
                        &NewAccount {
                            id: self.id.clone(),
                            provider: provider.into(),
                            stable_identity: v.identity.clone(),
                            label: self.label.clone(),
                            external_path: None,
                            groups: v.groups.clone(),
                        },
                        now,
                    )
                })
                .map_err(|e| {
                    crashed = matches!(e, aq_store::Error::Injected(_));
                    FlowError::Store(e.to_string())
                })
        });
        if r.is_err() && !crashed {
            self.discard(store);
        }
        r
    }

    /// Deletes this Add's own folder. Only a path that still validates as the managed folder of
    /// an id that is certainly not in the catalog can be deleted: if the catalog cannot say, the
    /// row may have been committed, and the folder is kept.
    pub fn discard(&self, store: &Store) {
        let provider = crate::model::provider_name(self.provider);
        let Ok(own) = store.root().managed_account_dir(provider, &self.id) else {
            return;
        };
        if matches!(store.account(&self.id), Err(aq_store::Error::UnknownId(_))) {
            let _ = aq_store::store::remove_added(&own);
        }
    }
}
