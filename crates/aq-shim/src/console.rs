//! Ctrl+C and Ctrl+Break (SPEC §5.7 "forward Ctrl+C/Ctrl+Break").
//!
//! The child shares the shim's console and process group, so the console delivers each event
//! to the child itself. The shim only has to survive it: its handler swallows the event, and the
//! shim keeps waiting and returns the child's exit code.

use windows::Win32::Foundation::TRUE;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::core::BOOL;

unsafe extern "system" fn swallow(_ctrl_type: u32) -> BOOL {
    // CTRL_C, CTRL_BREAK: the child decides. CLOSE, LOGOFF, SHUTDOWN: also returned as handled;
    // the system ends the process after the handler for those anyway.
    TRUE
}

/// Installs the handler once; harmless without a console.
pub fn ignore_ctrl_events() {
    // SAFETY: `swallow` is a valid handler for the life of the process.
    let _ = unsafe { SetConsoleCtrlHandler(Some(swallow), true) };
}
