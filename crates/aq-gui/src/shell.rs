//! Windows services of the window: tray icon, toasts, folder picker, named events.

use crate::app::{Outside, Shell};
use aq_store::DataRoot;
use aq_store::activation::{exit_event_name, focus_event_name};
use aq_store::events::NamedEvent;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, NIF_GUID, NIF_INFO,
    NIIF_NONE, NIM_MODIFY, NOTIFYICONDATAW, SIGDN_FILESYSPATH, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, HSTRING};

pub struct Desktop {
    rx: Receiver<Outside>,
    tray: Option<TrayIcon>,
    toasts: CheckMenuItem,
    guid: u128,
}

/// A 32 × 32 ring, three quarters full.
fn icon() -> Option<Icon> {
    let n = 32usize;
    let mut px = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let r = dx.hypot(dy);
            let cover = (3.6 - (r - 11.0).abs()).clamp(0.0, 1.0);
            let on = dx >= 0.0 || dy >= 0.0;
            let c: [u8; 3] = if on { [54, 211, 240] } else { [96, 108, 126] };
            let i = (y * n + x) * 4;
            px[i..i + 3].copy_from_slice(&c);
            px[i + 3] = (cover * 255.0) as u8;
        }
    }
    Icon::from_rgba(px, n as u32, n as u32).ok()
}

/// Windows ties a tray GUID to one executable path, so it is derived from the path.
fn tray_guid() -> u128 {
    let exe = std::env::current_exe().unwrap_or_default();
    // FNV-1a, 128 bit.
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for b in exe.to_string_lossy().to_lowercase().bytes() {
        h = (h ^ u128::from(b)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    h
}

impl Desktop {
    /// Creates the tray icon and listens for the exit and focus events of this data root.
    pub fn new(ctx: &egui::Context, root: &DataRoot) -> Desktop {
        let (tx, rx) = channel();
        for (name, what) in [
            (focus_event_name(root), Outside::Focus),
            (exit_event_name(root), Outside::Quit),
        ] {
            listen(ctx, name, what, tx.clone());
        }
        let open = MenuItem::new("Open AI Quota", true, None);
        let refresh = MenuItem::new("Refresh", true, None);
        let toasts =
            CheckMenuItem::new("Notify when the recommendation changes", true, false, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        let _ = menu.append_items(&[
            &open,
            &refresh,
            &PredefinedMenuItem::separator(),
            &toasts,
            &PredefinedMenuItem::separator(),
            &quit,
        ]);
        let ids = [
            (open.id().clone(), Outside::Focus),
            (refresh.id().clone(), Outside::Refresh),
            (toasts.id().clone(), Outside::ToggleToasts),
            (quit.id().clone(), Outside::Quit),
        ];
        let (c, t) = (ctx.clone(), tx.clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Some((_, o)) = ids.iter().find(|(id, _)| *id == e.id) {
                let _ = t.send(o.clone());
                c.request_repaint();
            }
        })));
        let c = ctx.clone();
        let tx = std::sync::Mutex::new(tx);
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = e
            {
                let _ = tx.lock().expect("tray").send(Outside::Focus);
                c.request_repaint();
            }
        }));
        let guid = tray_guid();
        let build = |guid: Option<u128>| {
            let mut b = TrayIconBuilder::new()
                .with_menu(Box::new(menu.clone()))
                .with_menu_on_left_click(false)
                .with_tooltip("AI Quota");
            if let Some(i) = icon() {
                b = b.with_icon(i);
            }
            if let Some(g) = guid {
                b = b.with_guid(g);
            }
            b.build().ok()
        };
        Desktop {
            rx,
            // Without its GUID (another instance has it) the icon still works; toasts do not.
            tray: build(Some(guid)).or_else(|| build(None)),
            toasts,
            guid,
        }
    }
}

fn listen(ctx: &egui::Context, name: String, what: Outside, tx: Sender<Outside>) {
    let Ok(event) = NamedEvent::create(&name) else {
        return;
    };
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        loop {
            if event.wait(Duration::from_secs(3600)) {
                if tx.send(what.clone()).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    });
}

fn copy_wide(dst: &mut [u16], text: &str) {
    let n = dst.len() - 1;
    for (d, s) in dst.iter_mut().zip(text.encode_utf16().take(n)) {
        *d = s;
    }
}

impl Shell for Desktop {
    fn events(&mut self) -> Vec<Outside> {
        self.rx.try_iter().collect()
    }

    fn tooltip(&mut self, text: &str) {
        if let Some(t) = &self.tray {
            let _ = t.set_tooltip(Some(text));
        }
    }

    fn toasts_checked(&mut self, on: bool) {
        if self.toasts.is_checked() != on {
            self.toasts.set_checked(on);
        }
    }

    fn toast(&mut self, title: &str, text: &str) {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            uFlags: NIF_INFO | NIF_GUID,
            guidItem: GUID::from_u128(self.guid),
            dwInfoFlags: NIIF_NONE,
            ..Default::default()
        };
        copy_wide(&mut d.szInfoTitle, title);
        copy_wide(&mut d.szInfo, text);
        // SAFETY: `d` is fully initialised and lives through the call.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }

    fn open_folder(&mut self, path: &std::path::Path) {
        if !path.is_dir() {
            return;
        }
        let p = HSTRING::from(path);
        // SAFETY: both strings live through the call; `explore` only shows a folder.
        unsafe {
            ShellExecuteW(
                None,
                windows::core::w!("explore"),
                &p,
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
    }

    fn pick_folder(&mut self, ctx: &egui::Context) -> Option<Receiver<PathBuf>> {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Some(p) = pick() {
                let _ = tx.send(p);
            }
            ctx.request_repaint();
        });
        Some(rx)
    }
}

/// The system folder dialog, on its own thread so that the window keeps drawing.
fn pick() -> Option<PathBuf> {
    // SAFETY: COM is initialised on this thread first and released last; the returned string is
    // copied before it is freed.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let run = || -> windows::core::Result<PathBuf> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            d.Show(None)?;
            let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let p = PathBuf::from(name.to_string().unwrap_or_default());
            CoTaskMemFree(Some(name.0 as *const _));
            Ok(p)
        };
        let r = run().ok();
        CoUninitialize();
        r
    }
}
