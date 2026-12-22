use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs;
use std::path::{Path, PathBuf};

use crate::{CoreResult, Error};

pub(super) fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

pub(super) fn link_target(link: &Path) -> Option<PathBuf> {
    fs::read_link(link).ok()
}

pub(super) fn make_link(link: &Path, target: &Path) -> CoreResult<()> {
    std::os::unix::fs::symlink(target, link).map_err(Error::io(link))
}

pub(super) fn remove_link(link: &Path) -> CoreResult<()> {
    fs::remove_file(link).map_err(Error::io(link))
}

pub(super) fn game_processes() -> Vec<u32> {
    let Ok(dir) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let own = std::process::id();
    dir.flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            if pid == own {
                return None;
            }
            let raw = fs::read(e.path().join("cmdline")).ok()?;
            let args: Vec<String> = raw
                .split(|b| *b == 0)
                .filter(|a| !a.is_empty())
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect();
            let exe = fs::read_link(e.path().join("exe"))
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            super::is_game_process(&exe, &args).then_some(pid)
        })
        .collect()
}

pub(super) type Handle = *mut c_void;

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
    fn kill(pid: c_int, sig: c_int) -> c_int;
}

pub(super) fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
        !s.rsplit(')')
            .next()
            .unwrap_or("")
            .trim_start()
            .starts_with('Z')
    })
}

pub(super) fn terminate(pid: u32) -> std::io::Result<()> {
    let pid = c_int::try_from(pid).map_err(std::io::Error::other)?;
    // SAFETY: plain system call with a pid and a signal number.
    if unsafe { kill(pid, 15) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

const RTLD_NOW: c_int = 2;

pub(super) fn open_library(path: &Path) -> CoreResult<Handle> {
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| Error::NotFound(path.display().to_string()))?;
    // SAFETY: NUL-terminated path; the handle is never closed (see `platform::Library`).
    let h = unsafe { dlopen(c.as_ptr(), RTLD_NOW) };
    if h.is_null() {
        // SAFETY: `dlerror` returns the message of the last failure or NULL.
        let msg = unsafe {
            let e = dlerror();
            if e.is_null() {
                String::new()
            } else {
                CStr::from_ptr(e).to_string_lossy().into_owned()
            }
        };
        return Err(Error::io(path)(std::io::Error::other(msg)));
    }
    Ok(h)
}

pub(super) fn symbol(h: Handle, name: &CStr) -> Option<*const c_void> {
    // SAFETY: `h` comes from `dlopen` and is never closed; `name` is NUL-terminated.
    let p = unsafe { dlsym(h, name.as_ptr()) };
    (!p.is_null()).then_some(p.cast_const())
}

pub fn free_space(folder: &Path) -> Option<u64> {
    let out = std::process::Command::new("df")
        .arg("-Pk")
        .arg("--")
        .arg(folder)
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let columns: Vec<&str> = text.lines().nth(1)?.split_whitespace().collect();
    let used = columns.iter().position(|c| c.ends_with('%'))?;
    let kb: u64 = columns.get(used.checked_sub(1)?)?.parse().ok()?;
    Some(kb * 1024)
}
