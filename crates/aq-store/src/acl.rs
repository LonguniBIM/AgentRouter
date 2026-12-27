//! User-only ACLs for profile folders (SPEC §6.8, decision D23).
//!
//! `profiles\` gets a protected DACL with one entry: the current user, full control, inherited
//! by every folder and file below. Nothing is inherited from `%LOCALAPPDATA%`, so a group that
//! can read the parent folder cannot read the credentials a CLI writes into a managed profile.

use crate::{Error, Result};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    EXPLICIT_ACCESS_W, GetNamedSecurityInfoW, NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, SET_ACCESS,
    SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
    GetTokenInformation, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

/// `FILE_ALL_ACCESS`.
const FULL_CONTROL: u32 = 0x001F_01FF;
/// `SE_DACL_PROTECTED` in a security descriptor's control bits.
const SE_DACL_PROTECTED: u16 = 0x1000;
/// `ACCESS_ALLOWED_ACE_TYPE`.
const ACCESS_ALLOWED: u8 = 0;

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn win32(what: &str, code: windows::Win32::Foundation::WIN32_ERROR) -> Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(Error::Io(std::io::Error::other(format!(
            "{what}: {}",
            std::io::Error::from_raw_os_error(code.0 as i32)
        ))))
    }
}

fn io(what: &str, e: windows::core::Error) -> Error {
    Error::Io(std::io::Error::other(format!("{what}: {e}")))
}

/// The current user's SID, kept in its `TOKEN_USER` buffer.
struct UserSid(Vec<u64>);

impl UserSid {
    fn current() -> Result<UserSid> {
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
                .map_err(|e| io("OpenProcessToken", e))?;
            let mut len = 0u32;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
            let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
            let r = GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr().cast()),
                len,
                &mut len,
            );
            let _ = CloseHandle(token);
            r.map_err(|e| io("GetTokenInformation", e))?;
            Ok(UserSid(buf))
        }
    }

    fn psid(&self) -> PSID {
        unsafe { (*(self.0.as_ptr() as *const TOKEN_USER)).User.Sid }
    }
}

/// Gives `dir` a protected DACL with one inheritable entry, the current user with full
/// control. Existing children that inherit are updated by Windows.
pub fn protect_user_only(dir: &Path) -> Result<()> {
    let user = UserSid::current()?;
    unsafe {
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: FULL_CONTROL,
            grfAccessMode: SET_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: std::ptr::null_mut(),
                MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_USER,
                ptstrName: PWSTR(user.psid().0.cast()),
            },
        };
        let mut acl: *mut ACL = std::ptr::null_mut();
        win32(
            "SetEntriesInAcl",
            SetEntriesInAclW(Some(&[entry]), None, &mut acl),
        )?;
        let path = wide(dir);
        let r = SetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(acl),
            None,
        );
        let _ = LocalFree(Some(HLOCAL(acl.cast())));
        win32("SetNamedSecurityInfo", r)
    }
}

/// What a folder's DACL grants: `protected` (nothing inherited from above it) and whether
/// every entry is an allow entry for the current user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    pub protected: bool,
    pub entries: u32,
    pub user_only: bool,
}

/// Reads `path`'s DACL (T25, D23).
pub fn access_of(path: &Path) -> Result<Access> {
    let user = UserSid::current()?;
    unsafe {
        let w = wide(path);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        win32(
            "GetNamedSecurityInfo",
            GetNamedSecurityInfoW(
                PCWSTR(w.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut dacl),
                None,
                &mut sd,
            ),
        )?;
        let mut control = 0u16;
        let mut rev = 0u32;
        let _ = windows::Win32::Security::GetSecurityDescriptorControl(sd, &mut control, &mut rev);
        let mut out = Access {
            protected: control & SE_DACL_PROTECTED != 0,
            entries: 0,
            user_only: !dacl.is_null(),
        };
        if !dacl.is_null() {
            out.entries = (*dacl).AceCount as u32;
            for i in 0..out.entries {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(dacl, i, &mut ace).is_err() {
                    out.user_only = false;
                    continue;
                }
                let header = &*(ace as *const ACE_HEADER);
                let sid = PSID(
                    std::ptr::addr_of_mut!((*(ace as *mut ACCESS_ALLOWED_ACE)).SidStart).cast(),
                );
                if header.AceType != ACCESS_ALLOWED || EqualSid(sid, user.psid()).is_err() {
                    out.user_only = false;
                }
            }
        }
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        Ok(out)
    }
}

/// Creates `dir` (a managed profile folder under `profiles_root`) with user-only access:
/// `profiles_root` is created and protected first, so `dir` inherits only the user's entry.
pub fn create_private_dir(profiles_root: &Path, dir: &Path) -> Result<()> {
    private_parent(profiles_root, dir)?;
    std::fs::create_dir_all(dir)?;
    check_private(dir)
}

/// As [`create_private_dir`], but `dir` itself must not exist: the call that creates it fails
/// with `AlreadyExists` otherwise, whatever has that name (SPEC §5.4, §5.10 *New ids*).
pub fn create_private_dir_new(profiles_root: &Path, dir: &Path) -> Result<()> {
    private_parent(profiles_root, dir)?;
    std::fs::create_dir(dir)?;
    check_private(dir)
}

fn private_parent(profiles_root: &Path, dir: &Path) -> Result<()> {
    std::fs::create_dir_all(profiles_root)?;
    protect_user_only(profiles_root)?;
    if let Some(p) = dir.parent() {
        std::fs::create_dir_all(p)?;
    }
    Ok(())
}

fn check_private(dir: &Path) -> Result<()> {
    let a = access_of(dir)?;
    if !a.user_only {
        // `dir` existed with entries of its own: protect it too.
        protect_user_only(dir)?;
    }
    Ok(())
}
