//! Where things are: the data root, and the real `codex` (SPEC §5.7 "Real binary").
//!
//! - The real binary is the path stored in `settings.json` at shim enable; the shim never
//!   searches PATH (it would find itself).
//! - At enable, the desktop bundle is preferred; the npm `codex` (C06) is never wrapped, and
//!   neither is anything inside the data root.

use aq_store::DataRoot;
use aq_store::settings::Settings;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, REG_EXPAND_SZ, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{PCWSTR, PWSTR};

/// The data root of this shim, without creating anything:
/// 1. `AQ_DATA_ROOT`, for development and tests;
/// 2. else, when the program sits in a folder named `bin` whose parent holds `settings.json` or
///    `state.db`, that parent (the installed layout `<root>\bin\codex.exe`);
/// 3. else `%LOCALAPPDATA%\AI-Quota`.
///
/// Returns `None` when the folder does not exist.
pub fn data_root() -> Option<PathBuf> {
    let env = std::env::var_os("AQ_DATA_ROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let beside = || {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?;
        if !dir
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
        {
            return None;
        }
        let root = dir.parent()?;
        (root.join("settings.json").is_file() || root.join("state.db").is_file())
            .then(|| root.to_path_buf())
    };
    env.or_else(beside)
        .or_else(aq_store::default_root)
        .filter(|p| p.is_dir())
}

/// The real `codex` stored at enable, if it still exists. `settings.json` is only read.
pub fn stored_real_codex(root: &Path) -> Option<PathBuf> {
    // `DataRoot::new` would create a missing folder; the caller passes an existing one.
    let root = DataRoot::new(root).ok()?;
    let s = Settings::load(&root).ok()?.settings();
    let p = PathBuf::from(s.real_codex_path?);
    (p.is_file() && acceptable(&p, root.path()).is_ok()).then_some(p)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    Missing,
    NotExe,
    Npm,
    InsideDataRoot,
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Rejected::Missing => "the file does not exist",
            Rejected::NotExe => "not a codex.exe program",
            Rejected::Npm => "the npm codex is never wrapped",
            Rejected::InsideDataRoot => "inside the AI Quota folder (the shim itself)",
        })
    }
}

/// The npm `codex` lives under `%APPDATA%\npm` (`codex`, `codex.cmd`, `codex.ps1`) or in a
/// `node_modules` tree.
pub fn is_npm(p: &Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    s.contains("\\node_modules\\")
        || std::env::var_os("APPDATA").is_some_and(|a| {
            let npm = Path::new(&a).join("npm");
            p.parent().is_some_and(|d| {
                d.to_string_lossy()
                    .eq_ignore_ascii_case(&npm.to_string_lossy())
            })
        })
        || s.contains("\\appdata\\roaming\\npm\\")
}

/// Whether `p` may be the real binary: an existing `codex.exe`, not npm, not under the data root.
pub fn acceptable(p: &Path, data_root: &Path) -> Result<(), Rejected> {
    if !p.is_file() {
        return Err(Rejected::Missing);
    }
    if is_npm(p) {
        return Err(Rejected::Npm);
    }
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Err(Rejected::NotExe);
    }
    let canon = |x: &Path| std::fs::canonicalize(x).unwrap_or_else(|_| x.to_path_buf());
    if canon(p).starts_with(canon(data_root)) {
        return Err(Rejected::InsideDataRoot);
    }
    Ok(())
}

/// At enable: the desktop bundle first (C06), else the `codex.exe` found by the app's own
/// configuration (`candidates`, in order). The first acceptable one wins.
pub fn choose_real_codex(
    candidates: &[PathBuf],
    data_root: &Path,
) -> Result<PathBuf, Vec<(PathBuf, Rejected)>> {
    let mut why = Vec::new();
    for c in candidates {
        match acceptable(c, data_root) {
            Ok(()) => return Ok(c.clone()),
            Err(r) => why.push((c.clone(), r)),
        }
    }
    Err(why)
}

/// The desktop bundle's usual place (C06): the classic per-user installer path first, then
/// the Microsoft Store / MSIX `OpenAI.Codex_*` package (`app\resources\codex.exe`).
pub fn desktop_bundle() -> Option<PathBuf> {
    let classic = std::env::var_os("LOCALAPPDATA")
        .map(|l| PathBuf::from(l).join(r"Programs\OpenAI\Codex\bin\codex.exe"));
    if classic.as_ref().is_some_and(|p| p.is_file()) {
        return classic;
    }
    windowsapps_desktop_bundle().or(classic)
}

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: `self.0` was opened by `RegOpenKeyExW` and is closed once.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_hkcu(
    subkey: &str,
    access: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Option<RegKey> {
    let sub = wide(subkey);
    let mut h = HKEY::default();
    // SAFETY: valid NUL-terminated UTF-16 string and stack out-pointer.
    let r = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            None,
            access,
            &mut h,
        )
    };
    (r == ERROR_SUCCESS).then_some(RegKey(h))
}

fn read_reg_string(key: &RegKey, name: &str) -> Option<String> {
    let name = wide(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    // SAFETY: size query with null data pointer.
    let r = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut len),
        )
    };
    if r != ERROR_SUCCESS || (kind != REG_SZ && kind != REG_EXPAND_SZ) || len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    // SAFETY: `buf` has `len` bytes.
    let r = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let units: Vec<u16> = buf[..len as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    Some(String::from_utf16_lossy(&units[..end]))
}

/// Finds `app\resources\codex.exe` inside the installed `OpenAI.Codex_*` MSIX package via the
/// per-user AppModel registry (no elevation and no subprocess required).
fn windowsapps_desktop_bundle() -> Option<PathBuf> {
    const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let root = open_hkcu(PACKAGES, KEY_ENUMERATE_SUB_KEYS)?;
    let mut matches: Vec<(String, PathBuf)> = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        // SAFETY: `name_buf` has `name_len` u16 elements.
        let r = unsafe {
            RegEnumKeyExW(
                root.0,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        idx += 1;
        if r == ERROR_NO_MORE_ITEMS {
            break;
        }
        if r != ERROR_SUCCESS {
            continue;
        }
        let subname = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if !subname
            .get(..13)
            .is_some_and(|p| p.eq_ignore_ascii_case("OpenAI.Codex_"))
        {
            continue;
        }
        let full_sub = format!(r"{PACKAGES}\{subname}");
        if let Some(pkg) = open_hkcu(&full_sub, KEY_QUERY_VALUE)
            && let Some(folder) = read_reg_string(&pkg, "PackageRootFolder")
        {
            let exe = PathBuf::from(folder).join(r"app\resources\codex.exe");
            if exe.is_file() {
                matches.push((subname, exe));
            }
        }
    }
    // Prefer the highest package name when multiple versions are registered.
    matches.sort_by(|a, b| b.0.cmp(&a.0));
    matches.into_iter().next().map(|(_, p)| p)
}
