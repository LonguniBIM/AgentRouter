//! Directory junctions for activation step 7 (`bin\` → `versions\<x.y.z>\`, SPEC §6.7).

use crate::fsutil::wide;
use std::path::Path;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_NONE,
    OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::PCWSTR;

const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
const GENERIC_WRITE: u32 = 0x4000_0000;

fn os_err(e: windows::core::Error) -> std::io::Error {
    std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF)
}

/// The `REPARSE_DATA_BUFFER` of a mount point to the existing directory `target`.
fn mount_point_buffer(target: &Path) -> std::io::Result<Vec<u8>> {
    let target = std::fs::canonicalize(target)?;
    let t = target.to_string_lossy();
    let t = t.strip_prefix(r"\\?\").unwrap_or(&t).to_string();
    let subst: Vec<u16> = format!(r"\??\{t}").encode_utf16().collect();
    let print: Vec<u16> = t.encode_utf16().collect();
    let mut path_buf: Vec<u16> = Vec::new();
    path_buf.extend(&subst);
    path_buf.push(0);
    path_buf.extend(&print);
    path_buf.push(0);
    let data_len = 8 + path_buf.len() * 2;
    let mut buf: Vec<u8> = Vec::with_capacity(8 + data_len);
    buf.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf.extend((data_len as u16).to_le_bytes());
    buf.extend(0u16.to_le_bytes());
    buf.extend(0u16.to_le_bytes()); // substitute name offset
    buf.extend(((subst.len() * 2) as u16).to_le_bytes());
    buf.extend((((subst.len() + 1) * 2) as u16).to_le_bytes()); // print name offset
    buf.extend(((print.len() * 2) as u16).to_le_bytes());
    for w in path_buf {
        buf.extend(w.to_le_bytes());
    }
    Ok(buf)
}

/// Write `buf` as the reparse data of the existing directory `link`, in one call.
fn set_reparse(link: &Path, buf: &[u8]) -> std::io::Result<()> {
    let wl = wide(link);
    let h = unsafe {
        CreateFileW(
            PCWSTR(wl.as_ptr()),
            GENERIC_WRITE,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map_err(os_err)?;
    let r = unsafe {
        DeviceIoControl(
            h,
            FSCTL_SET_REPARSE_POINT,
            Some(buf.as_ptr() as *const _),
            buf.len() as u32,
            None,
            0,
            None,
            None,
        )
    };
    let _ = unsafe { CloseHandle(h) };
    r.map_err(os_err)
}

/// Create `link` as a junction to the absolute directory `target`. `link` must not exist.
pub fn create(link: &Path, target: &Path) -> std::io::Result<()> {
    let buf = mount_point_buffer(target)?;
    std::fs::create_dir(link)?;
    let result = set_reparse(link, &buf);
    if result.is_err() {
        let _ = std::fs::remove_dir(link);
    }
    result
}

/// Point the existing junction `link` at `target` in place: one `FSCTL_SET_REPARSE_POINT`
/// on the same directory, so `link` never disappears (SPEC question Q16, Owner decision).
pub fn retarget(link: &Path, target: &Path) -> std::io::Result<()> {
    if !is_junction(link) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a junction",
        ));
    }
    let buf = mount_point_buffer(target)?;
    set_reparse(link, &buf)
}

/// Whether `path` is itself a directory reparse point (not followed).
pub fn is_junction(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    // Rust reports a junction as a symlink, so test the attributes directly.
    const DIR_REPARSE: u32 = 0x10 | 0x400; // FILE_ATTRIBUTE_DIRECTORY | _REPARSE_POINT
    std::fs::symlink_metadata(path)
        .map(|m| m.file_attributes() & DIR_REPARSE == DIR_REPARSE)
        .unwrap_or(false)
}

/// Remove `path`: a junction loses only its link, a real directory its whole tree.
pub fn remove_link_or_dir(path: &Path) -> std::io::Result<()> {
    if is_junction(path) {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_dir_all(path)
    }
}

/// Whether `link` resolves to the same directory as `target`.
pub fn points_to(link: &Path, target: &Path) -> bool {
    match (std::fs::canonicalize(link), std::fs::canonicalize(target)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
