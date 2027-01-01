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

pub fn total_memory() -> Option<u64> {
    let t = std::fs::read_to_string("/proc/meminfo").ok()?;
    let l = t.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    Some(l.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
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
#[repr(C)]
#[derive(Default)]
struct Tm {
    parts: [i32; 9],
    offset: std::ffi::c_long,
    zone: usize,
}

unsafe extern "C" {
    fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
}

pub(super) fn local_time(seconds: i64) -> Option<[u16; 6]> {
    let mut tm = Tm::default();
    // SAFETY: both pointers are to locals that outlive the call, with the C library's own layout.
    if unsafe { localtime_r(&raw const seconds, &raw mut tm) }.is_null() {
        return None;
    }
    let [s, m, h, d, month, year, ..] = tm.parts;
    let to = |n: i32| u16::try_from(n).unwrap_or_default();
    Some([to(year + 1900), to(month + 1), to(d), to(h), to(m), to(s)])
}

pub(crate) fn open_address(url: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("xdg-open: {e}"))
}

pub(crate) fn animations() -> bool {
    !std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
        .is_ok_and(|o| o.stdout.starts_with(b"false"))
}

pub(crate) fn pick_file(title: &str, endings: &[&str]) -> Result<Option<PathBuf>, String> {
    let globs = endings
        .iter()
        .map(|e| format!("*.{e}"))
        .collect::<Vec<_>>()
        .join(" ");
    let filter = format!("--file-filter={globs}");
    let gnome = ["--file-selection", "--title", title, &filter];
    let kde = ["--title", title, "--getopenfilename", ".", &globs];
    let run =
        |program: &str, args: &[&str]| std::process::Command::new(program).args(args).output();
    let out = run("zenity", &gnome)
        .or_else(|_| run("kdialog", &kde))
        .map_err(|_| "para elegir un archivo hace falta zenity o kdialog")?;
    let path = String::from_utf8_lossy(&out.stdout);
    let path = path.trim_end_matches('\n');
    Ok((out.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}

const FETCHERS: [(&str, &[&str]); 2] = [
    (
        "curl",
        &[
            "-fsSL",
            "--proto",
            "=https",
            "--connect-timeout",
            "10",
            "--speed-limit",
            "1",
            "--speed-time",
            "60",
            "--dump-header",
            "/dev/stderr",
            "--",
        ],
    ),
    (
        "wget",
        &[
            "--no-verbose",
            "--server-response",
            "--tries=1",
            "--connect-timeout=10",
            "--read-timeout=60",
            "--output-document=-",
            "--",
        ],
    ),
];

pub(crate) fn can_download() -> bool {
    FETCHERS.iter().any(|(program, _)| in_path(program))
}

fn in_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

pub(crate) fn https_get(
    url: &str,
    form: Option<&str>,
    most: usize,
    mut progress: Option<super::Progress>,
) -> Result<Vec<u8>, String> {
    use std::io::Read;
    use std::process::Stdio;
    let (program, args) = FETCHERS
        .iter()
        .find(|(program, _)| in_path(program))
        .ok_or("para usar la red hace falta curl o wget")?;
    let mut child = std::process::Command::new(program)
        .args(*args)
        .args(form.into_iter().flat_map(|f| {
            let curl = *program == "curl";
            [if curl { "--data-raw" } else { "--post-data" }, f]
        }))
        .arg(url)
        .env("LC_ALL", "C")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let (mut body, errors) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let size = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let seen = size.clone();
    let said = std::thread::spawn(move || {
        use std::io::BufRead;
        let mut last = String::new();
        for l in std::io::BufReader::new(errors)
            .lines()
            .map_while(Result::ok)
        {
            let l = l.trim();
            if let Some(n) = content_length(l) {
                seen.store(n, std::sync::atomic::Ordering::Relaxed);
            } else if !l.is_empty() {
                last = l.into();
            }
        }
        last
    });
    let (mut out, mut buf) = (Vec::new(), vec![0u8; 1 << 16]);
    let mut cut = None;
    loop {
        match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) => cut = Some(e.to_string()),
        }
        if out.len() > most {
            cut = Some(format!("pasa de {most} bytes"));
        }
        if cut.is_some() {
            let _ = child.kill();
            break;
        }
        if let Some(progress) = &mut progress {
            let total = size.load(std::sync::atomic::Ordering::Relaxed);
            progress(out.len() as u64, (total > 0).then_some(total));
        }
    }
    let ended = child.wait().map_err(|e| format!("{program}: {e}"))?;
    let last = said.join().unwrap_or_default();
    match cut {
        Some(e) => Err(e),
        None if !ended.success() => {
            let last = last.trim_start_matches("curl: ");
            Err(format!("{program}: {last}"))
        }
        None => Ok(out),
    }
}

fn content_length(header: &str) -> Option<u64> {
    let (name, value) = header.split_once(':')?;
    name.eq_ignore_ascii_case("content-length")
        .then(|| value.trim().parse().ok())?
}
