//! Where things are: the data root, and the real `codex` (SPEC §5.7 "Real binary").
//!
//! - The real binary is the path stored in `settings.json` at shim enable; the shim never
//!   searches PATH (it would find itself).
//! - At enable, the desktop bundle is preferred; the npm `codex` (C06) is never wrapped, and
//!   neither is anything inside the data root.

use aq_store::DataRoot;
use aq_store::settings::Settings;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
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

/// The real `codex` in use, and the stored path when that one is gone and another is used (D80).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealCodex {
    pub path: PathBuf,
    pub gone: Option<PathBuf>,
}

/// The real `codex`: the path stored at enable, or what `desktop` follows it to (§5.7).
/// `settings.json` is only read.
pub fn real_codex(root: &Path, desktop: &Desktop) -> Option<RealCodex> {
    // `DataRoot::new` would create a missing folder; the caller passes an existing one.
    let root = DataRoot::new(root).ok()?;
    let s = Settings::load(&root).ok()?.settings();
    let stored = PathBuf::from(s.real_codex_path?);
    let real = match desktop.follow(&stored) {
        Some(path) => RealCodex {
            path,
            gone: Some(stored),
        },
        None => RealCodex {
            path: stored,
            gone: None,
        },
    };
    acceptable(&real.path, root.path()).is_ok().then_some(real)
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

/// The Codex Desktop of this user (C06): where the classic installer puts it, and the Microsoft
/// Store packages. The default has neither.
#[derive(Debug, Clone, Default)]
pub struct Desktop {
    /// `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe`, whether it exists or not.
    pub classic: Option<PathBuf>,
    pub packages: Packages,
}

/// Where the installed Store packages are listed.
#[derive(Debug, Clone, Default)]
pub enum Packages {
    #[default]
    None,
    /// The AppModel registry of this user.
    Registry,
    /// Tests: every folder in this one is a package.
    Folder(PathBuf),
}

impl Desktop {
    pub fn of_this_user() -> Desktop {
        Desktop {
            classic: std::env::var_os("LOCALAPPDATA")
                .map(|l| PathBuf::from(l).join(r"Programs\OpenAI\Codex\bin\codex.exe")),
            packages: Packages::of_this_user(),
        }
    }

    /// The installed one: the classic one first, then the newest Store package.
    pub fn installed(&self) -> Option<PathBuf> {
        self.classic
            .clone()
            .filter(|p| p.is_file())
            .or_else(|| self.packages.newest_codex())
    }

    /// Whether `p` is a place of Codex Desktop, installed there or not (§5.7 "desktop path").
    pub fn is_desktop_path(&self, p: &Path) -> bool {
        let same = |a: &Path| {
            a.to_string_lossy()
                .eq_ignore_ascii_case(&p.to_string_lossy())
        };
        self.classic.as_deref().is_some_and(same)
            || p.ancestors().nth(3).is_some_and(|folder| {
                same(&folder.join(CODEX_IN_PACKAGE))
                    && folder
                        .file_name()
                        .is_some_and(|n| is_codex_package(&n.to_string_lossy()))
            })
    }

    /// The Codex Desktop to use instead of `p` (D80, D81): only when `p` is a desktop path that
    /// no longer exists and another one is installed.
    pub fn follow(&self, p: &Path) -> Option<PathBuf> {
        if p.is_file() || !self.is_desktop_path(p) {
            return None;
        }
        self.installed()
    }
}

impl Packages {
    fn of_this_user() -> Packages {
        // Test builds only: a folder stands for the installed packages.
        #[cfg(any(debug_assertions, feature = "test-matrix"))]
        if let Some(d) = std::env::var_os("AQ_TEST_STORE_PACKAGES") {
            return Packages::Folder(d.into());
        }
        Packages::Registry
    }

    fn newest_codex(&self) -> Option<PathBuf> {
        match self {
            Packages::None => None,
            Packages::Registry => registered_codex(),
            Packages::Folder(d) => {
                let names = std::fs::read_dir(d).ok()?.flatten();
                let names = names.map(|e| e.file_name().to_string_lossy().into_owned());
                newest_store_codex(names.collect(), |n| Some(d.join(n)))
            }
        }
    }
}

const CODEX_IN_PACKAGE: &str = r"app\resources\codex.exe";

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
fn registered_codex() -> Option<PathBuf> {
    const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let root = open_hkcu(PACKAGES, KEY_ENUMERATE_SUB_KEYS)?;
    let names = key_names(|idx| {
        // A key name has at most 255 characters.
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
        if r != ERROR_SUCCESS {
            return Err(r);
        }
        Ok(String::from_utf16_lossy(&name_buf[..name_len as usize]))
    });
    newest_store_codex(names, |name| {
        let pkg = open_hkcu(&format!(r"{PACKAGES}\{name}"), KEY_QUERY_VALUE)?;
        read_reg_string(&pkg, "PackageRootFolder").map(PathBuf::from)
    })
}

/// The names that `at(0)`, `at(1)`, … give, up to the first error. The end of the list is one
/// (`ERROR_NO_MORE_ITEMS`); any other would come back for every index, so it ends the list too.
fn key_names(at: impl FnMut(u32) -> Result<String, WIN32_ERROR>) -> Vec<String> {
    (0..).map(at).map_while(Result::ok).collect()
}

/// Whether a package full name (`<name>_<version>_<arch>_<resource>_<publisher>`) is that of Codex
/// Desktop from OpenAI. The publisher id is derived from the signature, so another publisher's
/// package of the same name does not have it.
fn is_codex_package(full_name: &str) -> bool {
    let parts: Vec<&str> = full_name.split('_').collect();
    matches!(parts[..], [name, _, _, _, publisher]
        if name.eq_ignore_ascii_case("OpenAI.Codex")
            && publisher.eq_ignore_ascii_case("2p2nqsd0c76g0"))
}

/// The `codex.exe` of the highest Codex Desktop version whose folder, named like the package,
/// still has one.
fn newest_store_codex(
    names: Vec<String>,
    folder: impl Fn(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    let mut packages: Vec<String> = names.into_iter().filter(|n| is_codex_package(n)).collect();
    packages.sort_by_cached_key(|n| std::cmp::Reverse(package_version(n)));
    packages
        .iter()
        .filter_map(|n| {
            folder(n).filter(|f| f.file_name().is_some_and(|x| x.eq_ignore_ascii_case(n)))
        })
        .map(|f| f.join(CODEX_IN_PACKAGE))
        .find(|exe| exe.is_file())
}

/// The version in a package full name (`<name>_<a.b.c.d>_<arch>_<resource>_<publisher>`), as
/// numbers: 26 is above 9. `None`, below every version, when it is not one.
fn package_version(full_name: &str) -> Option<Vec<u32>> {
    full_name
        .split('_')
        .nth(1)?
        .split('.')
        .map(|n| n.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_NO_MORE_ITEMS};

    fn name(version: &str) -> String {
        format!("OpenAI.Codex_{version}_x64__2p2nqsd0c76g0")
    }

    #[test]
    fn key_names_end_at_the_first_error_whatever_it_is() {
        for end in [ERROR_NO_MORE_ITEMS, ERROR_ACCESS_DENIED] {
            let mut calls = 0;
            let got = key_names(|i| {
                calls += 1;
                assert!(calls < 10, "it goes on after {end:?}");
                if i < 2 { Ok(i.to_string()) } else { Err(end) }
            });
            assert_eq!((got, calls), (vec!["0".into(), "1".into()], 3));
        }
    }

    #[test]
    fn the_newest_store_codex_is_chosen_by_version_number() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = |n: &str| tmp.path().join(n).join(r"app\resources\codex.exe");
        let install = |n: &str| {
            std::fs::create_dir_all(exe(n).parent().unwrap()).unwrap();
            std::fs::write(exe(n), "").unwrap();
        };
        let (v9, v26, v26_later) = (name("9.1.0.0"), name("26.930.10.0"), name("26.1218.6710.0"));
        let other = "OpenAI.CodexTools_99.0.0.0_x64__2p2nqsd0c76g0".to_string();
        for n in [&v9, &v26, &v26_later, &other, &name("beta")] {
            install(n);
        }
        let pick = |names: &[&String]| {
            newest_store_codex(names.iter().map(|n| n.to_string()).collect(), |n| {
                Some(tmp.path().join(n))
            })
        };
        assert_eq!(pick(&[&v26, &v9]), Some(exe(&v26)));
        assert_eq!(pick(&[&v9, &v26_later, &v26]), Some(exe(&v26_later)));
        assert_eq!(pick(&[&name("beta"), &v9]), Some(exe(&v9)));
        // Registered, but its program is gone: the next one.
        assert_eq!(pick(&[&name("30.0.0.0"), &v26]), Some(exe(&v26)));
        assert_eq!(pick(&[&other]), None);
        let one = |n: &String, folder: Option<PathBuf>| {
            newest_store_codex(vec![n.clone()], |_| folder.clone())
        };
        assert_eq!(one(&v26, None), None, "no folder in the registry");
        let elsewhere = Some(tmp.path().join(&v9));
        assert_eq!(one(&v26, elsewhere), None, "a folder with another name");
        let stranger = "OpenAI.Codex_99.0.0.0_x64__aaaaaaaaaaaaa".to_string();
        install(&stranger);
        assert_eq!(pick(&[&stranger]), None, "another publisher");
    }

    #[test]
    fn a_desktop_path_is_recognized_by_its_place() {
        let d = Desktop {
            classic: Some(r"C:\L\Programs\OpenAI\Codex\bin\codex.exe".into()),
            packages: Packages::None,
        };
        let yes = |p: &str| d.is_desktop_path(Path::new(p));
        let pkg = r"D:\WindowsApps\OpenAI.Codex_9.0.0.0_x64__2p2nqsd0c76g0";
        assert!(yes(r"c:\l\programs\openai\codex\BIN\codex.exe"));
        assert!(yes(&format!(r"{pkg}\app\resources\codex.exe")));
        assert!(!yes(&format!(r"{pkg}\app\codex.exe")));
        assert!(!yes(&format!(r"{pkg}\app\resources\other.exe")));
        assert!(!yes(r"C:\tools\app\resources\codex.exe"));
        assert!(!yes(
            r"C:\W\OpenAI.Codex_9.0.0.0_x64__aaaaaaaaaaaaa\app\resources\codex.exe"
        ));
        assert!(!yes(r"C:\tools\codex.exe"));
    }

    /// T63 on this PC, read-only: what following adds to a launch.
    #[test]
    #[ignore = "a measurement: run it alone"]
    fn t63_the_store_lookup_takes_at_most_30_ms() {
        let mut t: Vec<_> = (0..200)
            .map(|_| {
                let t = std::time::Instant::now();
                std::hint::black_box(registered_codex());
                t.elapsed()
            })
            .collect();
        t.sort();
        println!("p50 {:?} p95 {:?} max {:?}", t[100], t[190], t[199]);
        assert!(t[190].as_millis() < 30);
    }

    /// Read-only, on this PC: the lookup ends, and what it finds is a program.
    #[test]
    fn the_store_lookup_ends_on_this_pc() {
        if let Some(p) = registered_codex() {
            println!("{}", p.display());
            assert!(p.is_file() && p.ends_with(r"app\resources\codex.exe"));
        }
    }
}
