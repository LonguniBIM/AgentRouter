//! A shipped `aq-gui.exe` as a screen reader sees it (UI Automation): the texts it shows, and a
//! click on a button by its name. Only the window of the process this test started is touched.

use super::*;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_InvokePatternId,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetCursorPos, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, PostMessageW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};
use windows::core::BOOL;

pub struct Window {
    pub p: Proc,
    auto: IUIAutomation,
}

fn window_of(pid: u32) -> Option<HWND> {
    unsafe extern "system" fn each(h: HWND, p: LPARAM) -> BOOL {
        // SAFETY: `p` is the address of the pair below, alive during EnumWindows.
        unsafe {
            let out = &mut *(p.0 as *mut (u32, Option<HWND>));
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let mut t = [0u16; 32];
            let n = GetWindowTextW(h, &mut t) as usize;
            if pid == out.0
                && IsWindowVisible(h).as_bool()
                && String::from_utf16_lossy(&t[..n]) == "AI Quota"
            {
                out.1 = Some(h);
                return BOOL(0);
            }
            BOOL(1)
        }
    }
    let mut out = (pid, None::<HWND>);
    // SAFETY: see `each`.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut out as isize)) };
    out.1
}

/// Moves the window beside the real mouse cursor if the cursor is over it: there, a posted click
/// on the card menu is lost (the likely cause: when a click ends, Windows reports where the cursor
/// really is). The cursor itself is the user's and stays.
fn clear_of_cursor(h: HWND) {
    // SAFETY: plain calls on the window this test started; the thread is per-monitor aware.
    unsafe {
        let (mut c, mut r) = (POINT::default(), RECT::default());
        GetCursorPos(&mut c).unwrap();
        GetWindowRect(h, &mut r).unwrap();
        if c.x < r.left || c.x >= r.right || c.y < r.top || c.y >= r.bottom {
            return;
        }
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(h, None, c.x + 40, r.top, 0, 0, flags).unwrap();
    }
    std::thread::sleep(Duration::from_millis(300));
}

impl Window {
    /// Starts `exe` on the data root and the fakes of `lab`.
    pub fn open(exe: &Path, lab: &Lab) -> Window {
        assert!(exe.is_file(), "{}", exe.display());
        let p = Proc(Command::new(exe).envs(lab.env()).spawn().unwrap());
        // SAFETY: plain COM start-up of this thread and one in-process object.
        let auto = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        let w = Window { p, auto };
        wait_until("the window", 30, || window_of(w.p.0.id()).is_some());
        w
    }

    fn elements(&self) -> Vec<IUIAutomationElement> {
        let Some(h) = window_of(self.p.0.id()) else {
            return vec![];
        };
        // SAFETY: COM calls on live interfaces; an element that is gone returns an error.
        unsafe {
            let find = || -> windows::core::Result<Vec<_>> {
                let all = self.auto.CreateTrueCondition()?;
                let v = self
                    .auto
                    .ElementFromHandle(h)?
                    .FindAll(TreeScope_Descendants, &all)?;
                (0..v.Length()?).map(|i| v.GetElement(i)).collect()
            };
            find().unwrap_or_default()
        }
    }

    fn name(e: &IUIAutomationElement) -> String {
        // SAFETY: as above.
        unsafe { e.CurrentName() }.map_or(String::new(), |n| n.to_string())
    }

    /// Every text on the window, one per line.
    pub fn text(&self) -> String {
        let v: Vec<String> = self.elements().iter().map(Window::name).collect();
        v.join("\n")
    }

    pub fn wait_text(&self, what: &str) {
        let mut last = String::new();
        let end = Instant::now() + Duration::from_secs(20);
        while !last.contains(what) {
            assert!(Instant::now() < end, "no '{what}' in the window:\n{last}");
            std::thread::sleep(Duration::from_millis(80));
            last = self.text();
        }
    }

    fn button(&self, name: &str) -> Option<IUIAutomationElement> {
        self.elements().into_iter().find(|e| {
            // SAFETY: as above.
            Window::name(e) == name
                && unsafe { e.CurrentControlType() }.is_ok_and(|t| t == UIA_ButtonControlTypeId)
        })
    }

    pub fn has_button(&self, name: &str) -> bool {
        self.button(name).is_some()
    }

    pub fn enabled(&self, name: &str) -> bool {
        // SAFETY: as above.
        self.button(name)
            .is_some_and(|b| unsafe { b.CurrentIsEnabled() }.is_ok_and(BOOL::as_bool))
    }

    pub fn click(&self, name: &str) {
        self.wait_text(name);
        wait_until(&format!("the button '{name}'"), 20, || self.enabled(name));
        let b = self.button(name).unwrap();
        // SAFETY: as above.
        unsafe {
            let p: IUIAutomationInvokePattern = b.GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            p.Invoke().unwrap();
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    /// A mouse click in the middle of the button; a menu opens only for the pointer.
    pub fn click_mouse(&self, name: &str) {
        self.wait_text(name);
        let h = window_of(self.p.0.id()).unwrap();
        // SAFETY: affects this test thread only.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        clear_of_cursor(h);
        let b = self.button(name).unwrap();
        // SAFETY: as above; the messages go to the window this test started.
        unsafe {
            let r = b.CurrentBoundingRectangle().unwrap();
            let mut p = POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            };
            assert!(ScreenToClient(h, &mut p).as_bool());
            let at = LPARAM(((p.y as isize) << 16) | p.x as isize);
            // The first move ends one pixel beside the target. A move to the position of the last
            // click is no move for the window, so a second click on the same button would be lost.
            let beside = LPARAM(at.0 - 1);
            for (m, w, at) in [
                (WM_MOUSEMOVE, 0, beside),
                (WM_MOUSEMOVE, 0, at),
                (WM_LBUTTONDOWN, 1, at),
                (WM_LBUTTONUP, 0, at),
            ] {
                PostMessageW(Some(h), m, WPARAM(w), at).unwrap();
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }

    /// Ends the process, as a crash does.
    pub fn kill(mut self) {
        self.p.0.kill().unwrap();
        self.p.0.wait().unwrap();
    }
}
