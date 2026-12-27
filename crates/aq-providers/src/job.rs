//! Kill-on-close Job Object (SPEC 5.1 §5.4, §5.6 W6, §6.2).
//!
//! Every child the app starts is created suspended, assigned to one [`Job`], and only then
//! resumed, so it cannot start a grandchild outside the job. The job carries
//! `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: when its last handle closes, Windows terminates every
//! process in it. The handle closes when the [`Job`] is dropped or when the owning process exits
//! or crashes, so a closed or crashed app leaves no orphan child. The job holds only children the
//! app started.

use std::ffi::c_void;
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr::null;
use tokio::process::{Child, Command};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, GetExitCodeProcess, OpenProcess, OpenThread,
    PROCESS_QUERY_LIMITED_INFORMATION, ResumeThread, THREAD_SUSPEND_RESUME,
};

/// A kill-on-close Job Object.
#[derive(Debug)]
pub struct Job {
    handle: HANDLE,
}

// SAFETY: a job handle may be used from any thread; Windows serializes job operations.
unsafe impl Send for Job {}
// SAFETY: as above; every method only passes the handle to thread-safe Win32 calls.
unsafe impl Sync for Job {}

impl Job {
    pub fn new() -> io::Result<Self> {
        // SAFETY: null attributes and name create an anonymous job; the handle is checked.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self { handle };
        // SAFETY: a zeroed JOBOBJECT_EXTENDED_LIMIT_INFORMATION is a valid "no limits" value.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the pointer and size describe `info`, which outlives the call.
        let ok = unsafe {
            SetInformationJobObject(
                job.handle,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    fn assign(&self, process: HANDLE) -> io::Result<()> {
        // SAFETY: both handles are valid for the duration of the call.
        if unsafe { AssignProcessToJobObject(self.handle, process) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Number of processes currently alive in the job (children and their descendants).
    pub fn active_processes(&self) -> io::Result<u32> {
        // SAFETY: zeroed accounting information is a valid output buffer.
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
        // SAFETY: the pointer and size describe `info`; the return length is optional.
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle,
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast::<c_void>(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info.ActiveProcesses)
    }

    /// Spawns `cmd` inside the job: created suspended (no console window), assigned, resumed.
    /// The child is also `kill_on_drop`, so dropping it kills it even while the job lives on.
    pub fn spawn(&self, cmd: &mut Command) -> io::Result<Child> {
        cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
        cmd.kill_on_drop(true);
        let mut child = cmd.spawn()?;
        let assigned = match child.raw_handle() {
            Some(h) => self.assign(h as HANDLE),
            None => Err(io::Error::other("child has no process handle")),
        };
        let resumed = assigned.and_then(|()| {
            let pid = child
                .id()
                .ok_or_else(|| io::Error::other("child has no pid"))?;
            match resume_threads(pid)? {
                0 => Err(io::Error::other("no thread to resume")),
                _ => Ok(()),
            }
        });
        if let Err(e) = resumed {
            let _ = child.start_kill();
            return Err(e);
        }
        Ok(child)
    }
}

/// Puts this whole process in its own kill-on-close job, for its lifetime. Called first in `main`.
///
/// [`Job::spawn`] assigns a child just after creating it. A process killed between the two would
/// leave that child behind, suspended and in no job. A child of a process that is itself in a job
/// starts inside that job, so with this there is no such moment: when this process ends for any
/// reason, the last handle closes and Windows ends the child too.
pub fn contain_process() -> io::Result<()> {
    let job = Job::new()?;
    // SAFETY: the pseudo-handle of the current process is always valid.
    job.assign(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() })?;
    // Closing the handle would end this process. Only its exit may do that.
    std::mem::forget(job);
    Ok(())
}

impl Job {
    /// Runs `cmd` (stdout piped) in the job and returns its stdout and exit code. Completion is
    /// the child's **exit**, not end-of-file: a descendant that inherited the pipe cannot hold the
    /// read open. After the exit, output still buffered is collected for up to [`DRAIN_GRACE`].
    pub async fn run_captured(
        &self,
        cmd: &mut Command,
    ) -> Result<(Vec<u8>, Option<i32>), crate::ReadError> {
        let (stdout, _, code) = self.run_captured_both(cmd).await?;
        Ok((stdout, code))
    }

    /// As [`Job::run_captured`], with stderr as the second value; empty if it is not piped.
    pub async fn run_captured_both(
        &self,
        cmd: &mut Command,
    ) -> Result<(Vec<u8>, Vec<u8>, Option<i32>), crate::ReadError> {
        let mut child = self
            .spawn(cmd)
            .map_err(|e| crate::ReadError::Spawn(e.to_string()))?;
        let (out, out_reader) = collect(child.stdout.take().expect("stdout must be piped"));
        let (err, err_reader) = child.stderr.take().map(collect).unzip();
        let status = child
            .wait()
            .await
            .map_err(|e| crate::ReadError::Provider(e.to_string()))?;
        let drain = async {
            let _ = out_reader.await;
            if let Some(r) = err_reader {
                let _ = r.await;
            }
        };
        if tokio::time::timeout(DRAIN_GRACE, drain).await.is_err() {
            // A descendant still holds a pipe; what the child wrote is already buffered.
        }
        let take = |b: &Buffer| std::mem::take(&mut *b.lock().expect("buffer"));
        Ok((
            take(&out),
            err.as_ref().map(take).unwrap_or_default(),
            status.code(),
        ))
    }
}

type Buffer = std::sync::Arc<std::sync::Mutex<Vec<u8>>>;

/// Reads `pipe` to its end into a buffer that can be taken before the end.
fn collect(
    mut pipe: impl tokio::io::AsyncRead + Unpin + Send + 'static,
) -> (Buffer, tokio::task::JoinHandle<()>) {
    use tokio::io::AsyncReadExt;
    let buf = Buffer::default();
    let sink = buf.clone();
    let reader = tokio::spawn(async move {
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => sink.lock().expect("buffer").extend_from_slice(&chunk[..n]),
            }
        }
    });
    (buf, reader)
}

/// How long output is still collected after a child exits.
pub const DRAIN_GRACE: std::time::Duration = std::time::Duration::from_millis(500);

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed exactly once. Closing the last
        // handle terminates every process in the job (KILL_ON_JOB_CLOSE).
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

/// Resumes every thread of a process created with `CREATE_SUSPENDED` (it has exactly one).
fn resume_threads(pid: u32) -> io::Result<u32> {
    // SAFETY: a thread snapshot of the whole system; the handle is checked and closed below.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut resumed = 0;
    // SAFETY: a zeroed THREADENTRY32 with dwSize set is the documented input.
    let mut entry: THREADENTRY32 = unsafe { zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    // SAFETY: `snap` is valid and `entry` is initialised as required.
    let mut more = unsafe { Thread32First(snap, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: OpenThread returns null on failure, which is checked.
            let th = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if !th.is_null() {
                // SAFETY: `th` is a valid thread handle with THREAD_SUSPEND_RESUME access.
                unsafe {
                    ResumeThread(th);
                    CloseHandle(th);
                }
                resumed += 1;
            }
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(snap, &mut entry) } != 0;
    }
    // SAFETY: `snap` is a valid handle owned here.
    unsafe {
        CloseHandle(snap);
    }
    Ok(resumed)
}

/// Whether a process id still names a running process (tests use it to find orphans).
pub fn process_alive(pid: u32) -> bool {
    // SAFETY: OpenProcess returns null for a dead or inaccessible pid, which is checked.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return false;
    }
    let mut code: u32 = 0;
    // SAFETY: `h` is valid; `code` is a valid output location.
    let ok = unsafe { GetExitCodeProcess(h, &mut code) };
    // SAFETY: `h` is owned here.
    unsafe {
        CloseHandle(h);
    }
    ok != 0 && code == STILL_ACTIVE as u32
}
