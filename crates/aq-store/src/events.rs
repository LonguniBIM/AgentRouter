//! Named auto-reset events between processes of one data root (SPEC §6.2 focus, §6.7 step 2
//! quiesce). The GUI creates both; a second GUI signals focus, an activation signals exit.

use crate::fsutil::wide;
use crate::{Error, Result};
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::core::PCWSTR;

pub struct NamedEvent(HANDLE);

// SAFETY: an event handle may be used from any thread.
unsafe impl Send for NamedEvent {}
// SAFETY: as above; every method passes the handle to a thread-safe Win32 call.
unsafe impl Sync for NamedEvent {}

impl NamedEvent {
    pub fn create(name: &str) -> Result<NamedEvent> {
        let n = wide(Path::new(name));
        // SAFETY: `n` is NUL-terminated and outlives the call.
        unsafe { CreateEventW(None, false, false, PCWSTR(n.as_ptr())) }
            .map(NamedEvent)
            .map_err(|e| Error::Io(std::io::Error::other(e.to_string())))
    }

    /// Waits up to `timeout`; `true` when the event was signalled.
    pub fn wait(&self, timeout: Duration) -> bool {
        // SAFETY: the handle is owned by `self`.
        unsafe { WaitForSingleObject(self.0, timeout.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

impl Drop for NamedEvent {
    fn drop(&mut self) {
        // SAFETY: closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Signals an existing event. `false` when no process has created it.
pub fn signal(name: &str) -> bool {
    let n = wide(Path::new(name));
    // SAFETY: `n` is NUL-terminated; the handle is checked and closed.
    unsafe {
        match OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(n.as_ptr())) {
            Ok(h) => {
                let ok = SetEvent(h).is_ok();
                let _ = CloseHandle(h);
                ok
            }
            Err(_) => false,
        }
    }
}
