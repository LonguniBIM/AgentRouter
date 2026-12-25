//! The real `aq-gui.exe` on the fakes: gate V9, and the real-window half of V2. Both open a
//! window on the desktop, so they run only when asked for:
//! `cargo test -p aq-gui --test real_window -- --ignored --nocapture <name>`.

use aq_app::testkit::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GR_GDIOBJECTS, GR_USEROBJECTS, GetGuiResources, OpenProcess, OpenThread,
    PROCESS_QUERY_INFORMATION, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F2, VK_PACKET};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos, WM_CHAR, WM_CLOSE,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};
use windows::core::BOOL;

/// Stops only the window this test started.
struct Gui(Child);
impl Drop for Gui {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The window as shipped: built on its own, because a test build of the same program carries the
/// test renderer too. `AQ_GUI_EXE` names a packaged `aq-gui.exe` instead (M8: the gates are
/// measured on the release package).
fn shipped() -> &'static PathBuf {
    static EXE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    EXE.get_or_init(|| {
        if let Some(exe) = std::env::var_os("AQ_GUI_EXE").filter(|v| !v.is_empty()) {
            return PathBuf::from(exe);
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let s = Command::new(cargo)
            .args(["build", "-q", "--release", "-p", "aq-gui", "--target-dir"])
            .arg(root.join("target"))
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(s.success(), "building aq-gui failed");
        root.join("target/release/aq-gui.exe")
    })
}

fn launch(lab: &Lab) -> Gui {
    let mut c = Command::new(shipped());
    c.envs(lab.env())
        .env("AQ_TRACE_START", "1")
        .stderr(Stdio::piped());
    Gui(c.spawn().expect("aq-gui"))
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

fn wait_window(g: &Gui) -> HWND {
    let mut w = None;
    wait_for("the window", 20, || {
        w = window_of(g.0.id());
        w.is_some()
    });
    w.unwrap()
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Usage {
    working_set: usize,
    /// Committed private memory: shows a leak even when Windows trims the working set.
    commit: usize,
    gdi: u32,
    user: u32,
}

fn usage(pid: u32) -> Usage {
    // SAFETY: the handle is closed below; the counters struct is sized correctly.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_INFORMATION, false, pid).expect("open");
        let mut m = PROCESS_MEMORY_COUNTERS::default();
        GetProcessMemoryInfo(h, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32).unwrap();
        let u = Usage {
            working_set: m.WorkingSetSize,
            commit: m.PagefileUsage,
            gdi: GetGuiResources(h, GR_GDIOBJECTS),
            user: GetGuiResources(h, GR_USEROBJECTS),
        };
        let _ = CloseHandle(h);
        u
    }
}

/// Live children of `pid`: how many, and their working sets together.
fn children(pid: u32) -> (usize, usize) {
    // SAFETY: the snapshot handle is closed below; the entry carries its size.
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let (mut n, mut bytes) = (0, 0);
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            if e.th32ParentProcessID == pid {
                n += 1;
                if let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION, false, e.th32ProcessID) {
                    let mut m = PROCESS_MEMORY_COUNTERS::default();
                    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                    if GetProcessMemoryInfo(h, &mut m, size).is_ok() {
                        bytes += m.WorkingSetSize;
                    }
                    let _ = CloseHandle(h);
                }
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        (n, bytes)
    }
}

fn evidence(name: &str) -> PathBuf {
    let dir = std::env::var_os("AQ_SHOTS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/shots"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn cycles(lab: &Lab) -> Vec<String> {
    let Ok(c) = rusqlite::Connection::open_with_flags(
        lab.cfg.root.state_db(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return vec![];
    };
    let Ok(mut q) =
        c.prepare("SELECT outcome FROM log WHERE event = 'refresh.cycle' ORDER BY rowid")
    else {
        return vec![];
    };
    q.query_map([], |r| r.get::<_, String>(0))
        .map(|r| r.flatten().collect())
        .unwrap_or_default()
}

fn number(line: &str, key: &str) -> u64 {
    let mut w = line.split(' ');
    while let Some(k) = w.next() {
        if k == key {
            return w.next().and_then(|v| v.parse().ok()).unwrap_or(u64::MAX);
        }
    }
    u64::MAX
}

/// The V9 fixture: 14 Codex and 8 Antigravity reads per cycle, the default logins included.
fn v9_lab() -> Lab {
    const SEED: u64 = 20_261_222;
    let lab = Lab::new();
    let codex = |n: u32| {
        let mut s = Cx::new(n, (f64::from(n) * 5.0, 3), (f64::from(n) * 4.0, 90)).scenario();
        s["latency"] = json!({ "dist": "lognormal", "p50Ms": 1600, "p95Ms": 3300, "seed": SEED + u64::from(n) });
        s["latencyOn"] = json!("account/rateLimits/read");
        s
    };
    let agy = |n: u32| -> (Ag, Value) {
        let a = Ag::new(n, (Some(0.6), 0.5), (Some(0.8), 0.4));
        let mut s = a.scenario();
        s["latency"] = json!({ "dist": "lognormal", "p50Ms": 3600, "p95Ms": 4700, "seed": SEED + 100 + u64::from(n) });
        s["latencyOn"] = json!("usage");
        (a, s)
    };
    {
        let (_w, store) = lab.writer();
        for n in 1..=13 {
            let c = Cx::new(n, (0.0, 1), (0.0, 1));
            lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &codex(n));
        }
        lab.write(&lab.cfg.codex_home, "fake-codex.json", &codex(14));
        for n in 1..=7 {
            let (a, s) = agy(n);
            let id = format!("agy-ext{n}");
            let home = lab.agy_folder(&id, &s);
            let key = aq_core::validity::agy_key(&a.email);
            let groups = [GEMINI, CLAUDE];
            let acc = account(
                "antigravity",
                &id,
                &format!("Ext {n}"),
                &key,
                Some(&home),
                &groups,
            );
            store.add_account(&acc, aq_store::now_epoch()).unwrap();
        }
        lab.write(&lab.cfg.user_home, "fake-agy.json", &agy(8).1);
    }
    lab.save_settings(|s| s.interval_minutes = 1);
    lab
}

/// Milliseconds from process start to the first frame with cards, `n` times.
fn start_ups(lab: &Lab, n: usize) -> Vec<u64> {
    use std::io::BufRead;
    (0..n)
        .map(|_| {
            let mut g = launch(lab);
            let err = std::io::BufReader::new(g.0.stderr.take().unwrap());
            for l in err.lines().map_while(Result::ok) {
                println!("  {l}");
                if l.starts_with("first-cards-ms") {
                    return number(&l, "first-cards-ms");
                }
            }
            panic!("no start-up trace")
        })
        .collect()
}

/// Start-up alone, after a window that was killed in the middle of its reads.
#[test]
#[ignore = "opens windows; part of gate V9"]
fn v9_start_up() {
    let lab = v9_lab();
    let g = launch(&lab);
    wait_window(&g);
    wait_for("a first cycle", 40, || !cycles(&lab).is_empty());
    drop(g);
    let v = start_ups(&lab, 6);
    println!("{v:?}");
    assert!(v.iter().all(|s| *s <= 1000), "{v:?}");
}

/// Gate V9 (PLAN §5). `AQ_V9_CYCLES` shortens a trial run; the gate itself is 30.
#[test]
#[ignore = "opens a window for 30 minutes; gate V9"]
fn v9_thirty_cycles() {
    let total: usize = std::env::var("AQ_V9_CYCLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let lab = v9_lab();
    let g = launch(&lab);
    let pid = g.0.id();
    wait_window(&g);
    let mut report = vec![];
    let mut rows: Vec<(usize, Usage, usize)> = vec![];
    let mut peak = (0usize, 0usize);
    let mut bad = vec![];
    for n in 1..=total {
        let end = Instant::now() + Duration::from_secs(120);
        while cycles(&lab).len() < n {
            assert!(Instant::now() < end, "cycle {n} did not end");
            let c = children(pid);
            peak = (peak.0.max(c.0), peak.1.max(c.1));
            std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_secs(2));
        let (u, (live, _)) = (usage(pid), children(pid));
        let line = cycles(&lab)[n - 1].clone();
        report.push(format!(
            "cycle {n}: {line} | ws {:.1} MiB commit {:.1} MiB gdi {} user {} children {live}",
            u.working_set as f64 / 1_048_576.0,
            u.commit as f64 / 1_048_576.0,
            u.gdi,
            u.user
        ));
        println!("{}", report.last().unwrap());
        // ceil(14/4) x 3.3 s + 2 s; ceil(8/2) x 4.7 s + 2 s; first within p95 + 1 s.
        for (key, limit) in [("firstMs", 4300), ("codexMs", 15_200), ("agyMs", 20_800)] {
            if number(&line, key) > limit {
                bad.push(format!("cycle {n}: {key} {} > {limit}", number(&line, key)));
            }
        }
        if number(&line, "applied") != 22 || number(&line, "failed") != 0 {
            bad.push(format!("cycle {n}: {line}"));
        }
        rows.push((n, u, live));
    }
    let late: Vec<_> = rows.iter().filter(|r| r.0 >= 5.min(total)).collect();
    // D22: committed private memory. Windows trims the working set by itself, so that is only
    // recorded.
    let commit: Vec<usize> = late.iter().map(|r| r.1.commit).collect();
    let handles: Vec<u32> = late.iter().map(|r| r.1.gdi + r.1.user).collect();
    let (lo, hi) = (*commit.iter().min().unwrap(), *commit.iter().max().unwrap());
    let spread = (hi - lo) as f64 / lo as f64 * 100.0;
    let dh = handles.iter().max().unwrap() - handles.iter().min().unwrap();
    if spread > 5.0 {
        bad.push(format!("committed memory spread {spread:.2}% > 5%"));
    }
    if dh > 4 {
        bad.push(format!("GDI+USER handles vary by {dh} > 4"));
    }
    if late.iter().any(|r| r.2 != 0) {
        bad.push("live children after a cycle".into());
    }
    report.push(format!(
        "cycles 5-{total}: committed memory spread {spread:.2}% ({:.1} to {:.1} MiB), handles vary by \
         {dh}; peak children {} using {:.1} MiB",
        lo as f64 / 1_048_576.0,
        hi as f64 / 1_048_576.0,
        peak.0,
        peak.1 as f64 / 1_048_576.0
    ));
    drop(g);

    // Launch again: the published state must be on screen within one second.
    let starts = start_ups(&lab, 5);
    report.push(format!("published state on screen after (ms): {starts:?}"));
    if starts.iter().any(|s| *s > 1000) {
        bad.push(format!("start-up {starts:?} > 1000 ms"));
    }
    report.push(format!(
        "result: {}",
        if bad.is_empty() {
            "PASS".into()
        } else {
            format!("FAIL {bad:#?}")
        }
    ));
    let text = report.join("\n");
    println!("{text}");
    std::fs::write(evidence("v9-output.txt"), text + "\n").unwrap();
    assert!(bad.is_empty(), "{bad:#?}");
}

fn capture(h: HWND, name: &str) {
    // SAFETY: every GDI object is created, used and released here; the buffer fits the bitmap.
    unsafe {
        let mut r = RECT::default();
        GetClientRect(h, &mut r).unwrap();
        let (w, ht) = (r.right, r.bottom);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, ht);
        let old = SelectObject(dc, bmp.into());
        // 1 = client area, 2 = include what DirectComposition/OpenGL drew.
        assert!(PrintWindow(h, dc, PRINT_WINDOW_FLAGS(3)).as_bool());
        let mut px = vec![0u8; (w * ht * 4) as usize];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -ht,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        SelectObject(dc, old);
        let buf = Some(px.as_mut_ptr().cast());
        GetDIBits(dc, bmp, 0, ht as u32, buf, &mut info, DIB_RGB_COLORS);
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        image::RgbaImage::from_raw(w as u32, ht as u32, px)
            .unwrap()
            .save(evidence(name))
            .unwrap();
    }
}

fn post(h: HWND, m: u32, w: usize, l: isize) {
    // SAFETY: posts to the window this test started.
    unsafe { PostMessageW(Some(h), m, WPARAM(w), LPARAM(l)).unwrap() };
}

/// One character of a Unicode keyboard. For a real key, Windows queues the character before the
/// key press is delivered; two separate posts could be split. The window's thread is held for the
/// moment in between so that they arrive together.
fn post_char(h: HWND, unit: u16) {
    // SAFETY: the thread belongs to the program this test started; it is always resumed.
    unsafe {
        let id = GetWindowThreadProcessId(h, None);
        let t = OpenThread(THREAD_SUSPEND_RESUME, false, id).unwrap();
        SuspendThread(t);
        let k = usize::from(VK_PACKET.0);
        let down = PostMessageW(Some(h), WM_KEYDOWN, WPARAM(k), LPARAM(1));
        let char = PostMessageW(Some(h), WM_CHAR, WPARAM(unit.into()), LPARAM(1));
        let up = PostMessageW(Some(h), WM_KEYUP, WPARAM(k), LPARAM(0xC000_0001));
        ResumeThread(t);
        let _ = CloseHandle(t);
        assert!(down.is_ok() && char.is_ok() && up.is_ok());
    }
}

fn click(h: HWND, x: f32, y: f32) {
    // SAFETY: plain query.
    let s = unsafe { GetDpiForWindow(h) } as f32 / 96.0;
    let at = (((y * s) as isize) << 16) | (x * s) as isize;
    // Together: the real pointer is elsewhere, so Windows soon reports that the mouse left.
    for _ in 0..2 {
        post(h, WM_MOUSEMOVE, 0, at);
    }
    post(h, WM_LBUTTONDOWN, 1, at);
    post(h, WM_LBUTTONUP, 0, at);
    std::thread::sleep(Duration::from_millis(400));
}

/// V2 on the real window at the screen's own scale: the text of a Vietnamese keyboard goes
/// through the Windows message queue as such keyboards send it (`VK_PACKET`), is saved, and
/// survives a restart byte for byte.
#[test]
#[ignore = "opens a window; gate V2"]
fn v2_real_window_rename_and_restart() {
    // SAFETY: affects this test thread only.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    for name in ["Tên có dấu", "Te\u{302}n co\u{301} da\u{302}\u{301}u"] {
        let lab = Lab::new();
        {
            let (_w, store) = lab.writer();
            for n in 1..=3 {
                let c = Cx::new(n, (20.0, 3), (40.0, 90));
                lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario());
            }
        }
        let g = launch(&lab);
        let h = wait_window(&g);
        wait_for("a first cycle", 20, || !cycles(&lab).is_empty());
        std::thread::sleep(Duration::from_millis(500));
        // The first card's email line: selects the card.
        click(h, 120.0, 215.0);
        post(h, WM_KEYDOWN, VK_F2.0.into(), 0x003C_0001);
        post(h, WM_KEYUP, VK_F2.0.into(), 0xC03C_0001);
        std::thread::sleep(Duration::from_millis(400));
        for u in name.encode_utf16() {
            post_char(h, u);
            std::thread::sleep(Duration::from_millis(30));
        }
        std::thread::sleep(Duration::from_millis(300));
        let form = if name.contains('\u{302}') {
            "decomposed"
        } else {
            "precomposed"
        };
        capture(h, &format!("real-rename-{form}.png"));
        post(h, WM_KEYDOWN, 0x0D, 0x001C_0001);
        post(h, WM_KEYUP, 0x0D, 0xC01C_0001);
        std::thread::sleep(Duration::from_millis(600));
        post(h, WM_CLOSE, 0, 0);
        let mut g = g;
        wait_for("the window to close by itself", 10, || {
            matches!(g.0.try_wait(), Ok(Some(_)))
        });

        let g = launch(&lab);
        let h = wait_window(&g);
        std::thread::sleep(Duration::from_secs(2));
        for w in [650, 958, 1250] {
            // SAFETY: resizes the window this test started.
            unsafe {
                let s = GetDpiForWindow(h) as i32;
                let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
                SetWindowPos(h, None, 0, 0, w * s / 96, 700 * s / 96, flags).unwrap();
                std::thread::sleep(Duration::from_millis(500));
                capture(h, &format!("real-{form}-{w}-dpi{s}.png"));
            }
        }
        post(h, WM_CLOSE, 0, 0);
        let mut g = g;
        wait_for("the window to close", 10, || {
            matches!(g.0.try_wait(), Ok(Some(_)))
        });
        let (_w, store) = lab.writer();
        let a = store.accounts().unwrap();
        let a = a.iter().find(|a| a.id == "codex-acc1").unwrap();
        assert_eq!(
            a.nickname.as_deref().map(str::as_bytes),
            Some(name.as_bytes()),
            "{:?}",
            a.nickname
        );
        println!("{form}: {} bytes stored identically", name.len());
    }
}

/// V2, the part only a person can do: type with the real Telex keyboard, at the Windows scaling
/// of the moment. Opens the fixture dashboard (invented accounts, fakes only); rename cards,
/// close the window, and it opens again to look at; close it again and the stored bytes are
/// printed.
#[test]
#[ignore = "interactive; gate V2 by hand"]
fn v2_by_hand() {
    let lab = Lab::new();
    lab.seed_dashboard();
    for round in [
        "rename cards, then close the window",
        "check the names, then close it",
    ] {
        println!("AI Quota is open: {round}.");
        let mut g = launch(&lab);
        g.0.wait().unwrap();
    }
    let (_w, store) = lab.writer();
    for a in store.accounts().unwrap() {
        if let Some(n) = &a.nickname {
            let form = if n.chars().any(|c| ('\u{300}'..='\u{36f}').contains(&c)) {
                "decomposed"
            } else {
                "precomposed"
            };
            let hex: Vec<String> = n.bytes().map(|b| format!("{b:02x}")).collect();
            println!("{} = {n:?} ({form}): {}", a.label, hex.join(" "));
        }
    }
}

/// D40 in the real window: "Auto-switch" in the card menu and the Settings switch, clicked with
/// the mouse. It runs the debug `aq-gui.exe`, where `AQ_TEST_PATH_FILE` stands for the User PATH:
/// the real one is never touched. Screenshots `real-d40-*.png` show each step.
#[test]
#[ignore = "opens a window; D40"]
fn d40_real_window_switches() {
    // SAFETY: affects this test thread only.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let lab = Lab::new();
    {
        let (_w, store) = lab.writer();
        for n in 1..=3 {
            let c = Cx::new(n, (20.0, 3), (40.0, 90));
            lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario());
        }
    }
    let bin = lab.cfg.root.bin_dir();
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("codex.exe"), b"the shim").unwrap();
    let path = lab.dir.join("user-path.txt");
    std::fs::write(&path, r"C:\Tools").unwrap();
    let mut g = Gui(Command::new(env!("CARGO_BIN_EXE_aq-gui"))
        .envs(lab.env())
        // No desktop bundle of this PC.
        .env("LOCALAPPDATA", &lab.dir)
        .env("AQ_TEST_PATH_FILE", &path)
        .spawn()
        .expect("aq-gui"));
    let h = wait_window(&g);
    wait_for("a first cycle", 30, || !cycles(&lab).is_empty());
    std::thread::sleep(Duration::from_millis(500));
    let opted = || {
        let c = rusqlite::Connection::open_with_flags(
            lab.cfg.root.state_db(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        c.query_row(
            "SELECT count(*) FROM optin WHERE kind = 'auto_switch' AND enabled = 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };

    // The menu of the first card, then "Auto-switch".
    click(h, 256.0, 192.0);
    capture(h, "real-d40-1-menu.png");
    click(h, 262.0, 344.0);
    wait_for("the opt-in", 10, || opted() == 1);

    // Settings, then the switch on.
    click(h, 838.0, 109.0);
    capture(h, "real-d40-2-settings.png");
    let entry = bin.to_string_lossy().into_owned();
    let text = || std::fs::read_to_string(&path).unwrap();
    click(h, 286.0, 338.0);
    wait_for("the entry", 20, || text() == format!(r"{entry};C:\Tools"));
    std::thread::sleep(Duration::from_millis(500));
    capture(h, "real-d40-3-on.png");

    // And off again: the PATH is as it was.
    click(h, 286.0, 320.0);
    wait_for("the entry to go", 20, || text() == r"C:\Tools");
    std::thread::sleep(Duration::from_millis(500));
    capture(h, "real-d40-4-off.png");
    post(h, WM_CLOSE, 0, 0);
    wait_for("the window to close", 10, || {
        matches!(g.0.try_wait(), Ok(Some(_)))
    });
}
