//! The three lock files of the data root (SPEC §6.2).
//!
//! - `state.lock` and `activation.lock` are opened with exclusive sharing (`share_mode = 0`)
//!   and held for as long as the owner lives. The OS closes the handle when the process exits
//!   or crashes, so there is no stale-lock reclamation.
//! - `admission.lock` is locked with `LockFileEx` on one byte range: shared for an admission,
//!   exclusive for a publication of `activation.json`.

use crate::paths::DataRoot;
use crate::{Error, Result};
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, UnlockFileEx,
};
use windows::Win32::System::IO::OVERLAPPED;

const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const POLL: Duration = Duration::from_millis(5);

/// An admission waits at most 2 s for the shared lock (§6.2).
pub const ADMISSION_WAIT: Duration = Duration::from_secs(2);
/// A publication waits at most 10 s for the exclusive lock (§6.7 step 1).
pub const PUBLICATION_WAIT: Duration = Duration::from_secs(10);

/// A file held open with no sharing.
#[derive(Debug)]
pub struct HeldFile {
    _file: File,
    path: PathBuf,
}

impl HeldFile {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn open_unshared(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
}

/// Try once. `Ok(None)` when another handle holds the file.
pub fn try_hold(path: &Path) -> Result<Option<HeldFile>> {
    match open_unshared(path) {
        Ok(f) => Ok(Some(HeldFile {
            _file: f,
            path: path.to_path_buf(),
        })),
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Try until `wait` has passed.
pub fn hold_within(path: &Path, wait: Duration) -> Result<Option<HeldFile>> {
    let deadline = Instant::now() + wait;
    loop {
        if let Some(h) = try_hold(path)? {
            return Ok(Some(h));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(POLL);
    }
}

/// `state.lock`: the single writer (§6.2). `producer_epoch` is the writer's start time, stamped
/// on every published row (§3.5).
#[derive(Debug)]
pub struct WriterLock {
    _held: HeldFile,
    pub producer_epoch: i64,
}

impl WriterLock {
    /// Try without waiting. `Err(WriterBusy)` when another process holds it.
    pub fn try_acquire(root: &DataRoot, producer_epoch: i64) -> Result<WriterLock> {
        match try_hold(&root.state_lock())? {
            Some(h) => Ok(WriterLock {
                _held: h,
                producer_epoch,
            }),
            None => Err(Error::WriterBusy),
        }
    }

    pub fn acquire_within(root: &DataRoot, producer_epoch: i64, wait: Duration) -> Result<Self> {
        match hold_within(&root.state_lock(), wait)? {
            Some(h) => Ok(WriterLock {
                _held: h,
                producer_epoch,
            }),
            None => Err(Error::WriterBusy),
        }
    }
}

/// `activation.lock`: ownership of a journal (§6.2).
#[derive(Debug)]
pub struct ActivationLock {
    _held: HeldFile,
}

impl ActivationLock {
    /// A second initiator fails at once (exit 9).
    pub fn try_acquire(root: &DataRoot) -> Result<ActivationLock> {
        match try_hold(&root.activation_lock())? {
            Some(h) => Ok(ActivationLock { _held: h }),
            None => Err(Error::ActivationBusy),
        }
    }
}

/// `admission.lock`, one byte range.
#[derive(Debug)]
pub struct AdmissionLock {
    file: File,
    exclusive: bool,
}

impl AdmissionLock {
    /// Shared: an admission (§6.2). Waits at most `wait`; on timeout `AdmissionTimeout`.
    pub fn shared(root: &DataRoot, wait: Duration) -> Result<AdmissionLock> {
        Self::lock(root, false, wait)
    }

    /// Exclusive: a publication of `activation.json` (§6.2, §6.7).
    pub fn exclusive(root: &DataRoot, wait: Duration) -> Result<AdmissionLock> {
        Self::lock(root, true, wait)
    }

    pub fn is_exclusive(&self) -> bool {
        self.exclusive
    }

    /// Creates `admission.lock` if it is missing, without locking it or changing an existing
    /// file. The writer calls this when it opens, so the shim normally finds the file and only
    /// opens it (D42, SPEC 5.8 §5.7).
    pub fn ensure_file(root: &DataRoot) -> Result<()> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.admission_lock())?;
        Ok(())
    }

    fn lock(root: &DataRoot, exclusive: bool, wait: Duration) -> Result<AdmissionLock> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.admission_lock())?;
        let handle = HANDLE(file.as_raw_handle());
        let mut flags = LOCKFILE_FAIL_IMMEDIATELY;
        if exclusive {
            flags |= LOCKFILE_EXCLUSIVE_LOCK;
        }
        let deadline = Instant::now() + wait;
        loop {
            let mut ov = OVERLAPPED::default();
            match unsafe { LockFileEx(handle, flags, None, 1, 0, &mut ov) } {
                Ok(()) => return Ok(AdmissionLock { file, exclusive }),
                Err(e) => {
                    let code = e.code().0 & 0xFFFF;
                    if code != ERROR_LOCK_VIOLATION {
                        return Err(std::io::Error::from_raw_os_error(code).into());
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(Error::AdmissionTimeout);
            }
            std::thread::sleep(POLL);
        }
    }
}

impl Drop for AdmissionLock {
    fn drop(&mut self) {
        let handle = HANDLE(self.file.as_raw_handle());
        let mut ov = OVERLAPPED::default();
        let _ = unsafe { UnlockFileEx(handle, None, 1, 0, &mut ov) };
    }
}
