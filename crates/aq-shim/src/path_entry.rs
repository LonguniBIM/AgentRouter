//! The shim's User PATH entry (SPEC §6.7 "Shim PATH entry", §6.8): owned by the app, added at
//! shim enable as the **first** entry and removed at disable or uninstall, matched by exact path
//! (compared without case, nothing else normalized). Every other entry, and the value's type
//! (`REG_EXPAND_SZ` or `REG_SZ`), is kept byte for byte.
//!
//! [`Registry::user_path`] is the real `HKCU\Environment\Path`; tests use a scratch key or
//! [`Memory`].

use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW,
    RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::PCWSTR;

/// The PATH value: its text and whether it is `REG_EXPAND_SZ`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    pub text: String,
    pub expand: bool,
}

/// Where the PATH value lives.
pub trait PathStore: std::fmt::Debug {
    /// `Ok(None)` when the value does not exist.
    fn read(&self) -> std::io::Result<Option<Value>>;
    fn write(&self, v: &Value) -> std::io::Result<()>;
    /// Tell running programs that the environment changed (only for the real one).
    fn announce(&self) {}
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The entries of `text` other than `entry`, in order, unchanged.
fn without(text: &str, entry: &str) -> (Vec<String>, usize) {
    if text.is_empty() {
        return (Vec::new(), 0);
    }
    let mut removed = 0;
    let rest = text
        .split(';')
        .filter(|e| {
            let m = same(e, entry);
            removed += usize::from(m);
            !m
        })
        .map(str::to_string)
        .collect();
    (rest, removed)
}

/// Whether `entry` is the first PATH entry.
pub fn is_first(store: &dyn PathStore, entry: &Path) -> std::io::Result<bool> {
    let e = entry.to_string_lossy();
    Ok(store
        .read()?
        .is_some_and(|v| v.text.split(';').next().is_some_and(|f| same(f, &e))))
}

/// Whether `entry` is in the PATH at all.
pub fn is_present(store: &dyn PathStore, entry: &Path) -> std::io::Result<bool> {
    let e = entry.to_string_lossy();
    Ok(store
        .read()?
        .is_some_and(|v| v.text.split(';').any(|f| same(f, &e))))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    /// Already first and the only copy: nothing written.
    Unchanged,
    /// Moved to the front, or extra copies removed.
    Moved,
    Removed,
    /// Not present: nothing written.
    Absent,
}

/// Put `entry` first, removing any other copy of it.
pub fn install(store: &dyn PathStore, entry: &Path) -> std::io::Result<Change> {
    let e = entry.to_string_lossy().into_owned();
    let cur = store.read()?;
    let (text, expand) = match &cur {
        Some(v) => (v.text.as_str(), v.expand),
        None => ("", true),
    };
    let (rest, removed) = without(text, &e);
    let first = text.split(';').next().is_some_and(|f| same(f, &e));
    if first && removed == 1 {
        return Ok(Change::Unchanged);
    }
    let mut parts = vec![e];
    parts.extend(rest);
    store.write(&Value {
        text: parts.join(";"),
        expand,
    })?;
    store.announce();
    Ok(if removed == 0 {
        Change::Added
    } else {
        Change::Moved
    })
}

/// Remove every copy of `entry`; every other entry stays as it was.
pub fn uninstall(store: &dyn PathStore, entry: &Path) -> std::io::Result<Change> {
    let e = entry.to_string_lossy().into_owned();
    let Some(cur) = store.read()? else {
        return Ok(Change::Absent);
    };
    let (rest, removed) = without(&cur.text, &e);
    if removed == 0 {
        return Ok(Change::Absent);
    }
    store.write(&Value {
        text: rest.join(";"),
        expand: cur.expand,
    })?;
    store.announce();
    Ok(Change::Removed)
}

/// An in-memory value (tests).
#[derive(Debug, Default)]
pub struct Memory(pub std::sync::Mutex<Option<Value>>);

impl PathStore for Memory {
    fn read(&self) -> std::io::Result<Option<Value>> {
        Ok(self.0.lock().expect("memory").clone())
    }
    fn write(&self, v: &Value) -> std::io::Result<()> {
        *self.0.lock().expect("memory") = Some(v.clone());
        Ok(())
    }
}

/// A value kept in a file: debug builds only, so that the window and `aq` can be tried on fakes
/// without touching the real User PATH.
#[cfg(debug_assertions)]
#[derive(Debug, Clone)]
pub struct File(pub std::path::PathBuf);

#[cfg(debug_assertions)]
impl PathStore for File {
    fn read(&self) -> std::io::Result<Option<Value>> {
        match std::fs::read_to_string(&self.0) {
            Ok(text) => Ok(Some(Value { text, expand: true })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn write(&self, v: &Value) -> std::io::Result<()> {
        std::fs::write(&self.0, &v.text)
    }
}

/// A value under `HKEY_CURRENT_USER`.
#[derive(Debug, Clone)]
pub struct Registry {
    pub subkey: String,
    pub name: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn err(code: u32) -> std::io::Error {
    std::io::Error::from_raw_os_error(code as i32)
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open` and is closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

impl Registry {
    /// The real User PATH: `HKCU\Environment`, value `Path`.
    pub fn user_path() -> Registry {
        Registry {
            subkey: "Environment".into(),
            name: "Path".into(),
        }
    }

    fn open(&self) -> std::io::Result<Key> {
        let sub = wide(&self.subkey);
        let mut h = HKEY::default();
        // SAFETY: valid, NUL-terminated strings and an out pointer on the stack.
        let r = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                None,
                &mut h,
                None,
            )
        };
        if r != ERROR_SUCCESS {
            return Err(err(r.0));
        }
        Ok(Key(h))
    }

    /// Deletes the whole subkey (tests' scratch keys only; refused for `Environment`).
    pub fn delete_scratch(&self) -> std::io::Result<()> {
        if self.subkey.eq_ignore_ascii_case("Environment") {
            return Err(std::io::Error::other("refused: the real Environment key"));
        }
        let sub = wide(&self.subkey);
        // SAFETY: valid NUL-terminated string.
        let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr())) };
        if r != ERROR_SUCCESS && r != ERROR_FILE_NOT_FOUND {
            return Err(err(r.0));
        }
        Ok(())
    }
}

impl PathStore for Registry {
    fn read(&self) -> std::io::Result<Option<Value>> {
        let key = self.open()?;
        let name = wide(&self.name);
        let mut kind = REG_VALUE_TYPE::default();
        let mut len = 0u32;
        // SAFETY: size query with null data.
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
        if r == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if r != ERROR_SUCCESS {
            return Err(err(r.0));
        }
        let mut buf = vec![0u8; len as usize];
        // SAFETY: `buf` holds `len` bytes.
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
            return Err(err(r.0));
        }
        if kind != REG_SZ && kind != REG_EXPAND_SZ {
            return Err(std::io::Error::other("PATH is not a string value"));
        }
        let units: Vec<u16> = buf[..len as usize]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        Ok(Some(Value {
            text: String::from_utf16_lossy(&units[..end]),
            expand: kind == REG_EXPAND_SZ,
        }))
    }

    fn write(&self, v: &Value) -> std::io::Result<()> {
        let key = self.open()?;
        let name = wide(&self.name);
        let bytes: Vec<u8> = wide(&v.text).iter().flat_map(|u| u.to_le_bytes()).collect();
        // SAFETY: `bytes` is a NUL-terminated UTF-16 string.
        let r = unsafe {
            RegSetValueExW(
                key.0,
                PCWSTR(name.as_ptr()),
                None,
                if v.expand { REG_EXPAND_SZ } else { REG_SZ },
                Some(&bytes),
            )
        };
        if r != ERROR_SUCCESS {
            return Err(err(r.0));
        }
        Ok(())
    }

    fn announce(&self) {
        if !self.subkey.eq_ignore_ascii_case("Environment") {
            return;
        }
        let env = wide("Environment");
        // SAFETY: a broadcast with a NUL-terminated string that outlives the call.
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(env.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                5000,
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(t: Option<&str>) -> Memory {
        Memory(std::sync::Mutex::new(t.map(|t| Value {
            text: t.into(),
            expand: true,
        })))
    }

    #[test]
    fn install_then_uninstall_restores_bytes() {
        let e = Path::new(r"C:\Data\AI-Quota\bin");
        for before in [r"C:\A;%USERPROFILE%\B;;C:\C\", r"C:\A", "", r"C:\A;"] {
            let m = mem(Some(before));
            assert_eq!(install(&m, e).unwrap(), Change::Added);
            let after = m.read().unwrap().unwrap().text;
            assert!(after.starts_with(r"C:\Data\AI-Quota\bin"), "{after}");
            assert!(is_first(&m, e).unwrap());
            assert_eq!(install(&m, e).unwrap(), Change::Unchanged);
            assert_eq!(uninstall(&m, e).unwrap(), Change::Removed);
            assert_eq!(m.read().unwrap().unwrap().text, before);
            assert_eq!(uninstall(&m, e).unwrap(), Change::Absent);
        }
    }

    #[test]
    fn only_the_exact_entry_is_touched() {
        let e = Path::new(r"C:\Data\AI-Quota\bin");
        let m = mem(Some(
            r"C:\X;c:\data\ai-quota\BIN;C:\Data\AI-Quota\bin\;C:\Data\AI-Quota\bin2",
        ));
        assert_eq!(install(&m, e).unwrap(), Change::Moved);
        assert_eq!(
            m.read().unwrap().unwrap().text,
            r"C:\Data\AI-Quota\bin;C:\X;C:\Data\AI-Quota\bin\;C:\Data\AI-Quota\bin2"
        );
        uninstall(&m, e).unwrap();
        assert_eq!(
            m.read().unwrap().unwrap().text,
            r"C:\X;C:\Data\AI-Quota\bin\;C:\Data\AI-Quota\bin2"
        );
    }

    #[test]
    fn missing_value_is_created_expandable() {
        let e = Path::new(r"C:\Data\AI-Quota\bin");
        let m = mem(None);
        assert_eq!(uninstall(&m, e).unwrap(), Change::Absent);
        assert_eq!(install(&m, e).unwrap(), Change::Added);
        assert_eq!(
            m.read().unwrap().unwrap(),
            Value {
                text: r"C:\Data\AI-Quota\bin".into(),
                expand: true
            }
        );
    }
}
