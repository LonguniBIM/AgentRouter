use crate::paths::PathError;
use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Sql(rusqlite::Error),
    Json(serde_json::Error),
    Path(PathError),
    /// `activation.lock` is owned by another process (§6.2): `aq activate` exits 9.
    ActivationBusy,
    /// `state.lock` is held by another writer (§6.2): `read --refresh` exits 6.
    WriterBusy,
    /// The admission lock was not obtained in time (§6.2). For a publication this is exit 8
    /// with nothing changed; for an admission it fails closed.
    AdmissionTimeout,
    /// A catalog id that does not exist.
    UnknownId(String),
    /// The database is open read-only (§6.7 schema policy) or the caller is not the writer.
    ReadOnly(String),
    /// `aq activate` refuses before anything is written (§6.7): a target older than v0.2.1, or a
    /// recovery of an older build is pending.
    Refused(String),
    /// A gate refused the operation (§6.7): journal not `done`, recovery pending, automation
    /// suspended, reset withheld.
    GateClosed(String),
    /// A conditional transition changed no row (§5.6 W4): the step stops.
    NoRowChanged(String),
    /// A journal was found that this process does not own or that is in another state.
    Journal(String),
    /// Input that is not valid (a setting, a choice).
    Invalid(String),
    /// A fault injected by a test hook (crash point). Never produced in production.
    Injected(String),
}

impl Error {
    /// Exit code of `aq activate` (§6.5): 9 when another process owns the journal, 8 when the
    /// admission lock cannot be taken or the run ended `blocked`, 7 when this build would open
    /// the state read-only (D25).
    pub fn activate_exit_code(&self) -> i32 {
        match self {
            Error::ActivationBusy => 9,
            Error::AdmissionTimeout => 8,
            // D25: this build would open the state read-only; nothing was changed.
            Error::ReadOnly(_) | Error::Refused(_) => 7,
            _ => 1,
        }
    }

    pub fn is_storage_full(&self) -> bool {
        matches!(self, Error::Io(e) if e.kind() == std::io::ErrorKind::StorageFull)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "io: {e}"),
            Error::Sql(e) => write!(f, "sqlite: {e}"),
            Error::Json(e) => write!(f, "json: {e}"),
            Error::Path(e) => write!(f, "path: {e}"),
            Error::ActivationBusy => write!(f, "activation already running"),
            Error::WriterBusy => write!(f, "another process holds the writer lock"),
            Error::AdmissionTimeout => write!(f, "admission lock not obtained in time"),
            Error::UnknownId(id) => write!(f, "unknown id: {id}"),
            Error::ReadOnly(r) => write!(f, "read-only: {r}"),
            Error::Refused(r) => write!(f, "refused: {r}"),
            Error::GateClosed(r) => write!(f, "gate closed: {r}"),
            Error::NoRowChanged(r) => write!(f, "no row changed: {r}"),
            Error::Journal(r) => write!(f, "journal: {r}"),
            Error::Invalid(r) => write!(f, "invalid: {r}"),
            Error::Injected(p) => write!(f, "injected fault at {p}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}
impl From<PathError> for Error {
    fn from(e: PathError) -> Self {
        Error::Path(e)
    }
}
