use std::fs;
use std::path::{Path, PathBuf};

use windows_sys::Win32::System::Registry::HKEY;

use crate::{CoreResult, Error, paths};

fn width(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn log_text(root: HKEY, key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
    let (key, value) = (width(key), width(value));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: buffers valid during the call; `size` is their size in bytes.
    let r = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let n = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
}

pub(crate) fn log_number(root: HKEY, key: &str, value: &str) -> Option<u32> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_DWORD, RegGetValueW};
    let (key, value) = (width(key), width(value));
    let mut n: u32 = 0;
    let mut size = 4u32;
    // SAFETY: `n` lives during the call and is 4 bytes long.
    let r = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut n as *mut u32).cast(),
            &mut size,
        )
    };
    (r == ERROR_SUCCESS).then_some(n)
}

pub(super) fn local_time(seconds: i64) -> Option<[u16; 6]> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = u64::try_from(seconds + 11_644_473_600).ok()? * 10_000_000;
    let file = FILETIME {
        dwLowDateTime: t as u32,
        dwHighDateTime: (t >> 32) as u32,
    };
    // SAFETY: plain structures of numbers, for which zero is a value.
    let (mut utc, mut here): (SYSTEMTIME, SYSTEMTIME) =
        unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
    // SAFETY: the pointers are to locals that outlive the calls; null = this computer's time zone.
    let ok = unsafe {
        FileTimeToSystemTime(&raw const file, &raw mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &raw const utc, &raw mut here) != 0
    };
    ok.then_some([
        here.wYear,
        here.wMonth,
        here.wDay,
        here.wHour,
        here.wMinute,
        here.wSecond,
    ])
}

pub(super) fn speaks_spanish() -> bool {
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    // SAFETY: no arguments; it only reads a setting.
    let language = unsafe { GetUserDefaultUILanguage() };
    const LANG_SPANISH: u16 = 0x0a;
    language & 0x3ff == LANG_SPANISH
}

pub(super) fn show_window(title: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    let title = width(title);
    let classes = [width("Tauri Window"), width("Window Class")];
    // SAFETY: NUL-terminated texts that live during the call; the window handle is only passed back.
    unsafe {
        let found = classes
            .iter()
            .map(|class| FindWindowW(class.as_ptr(), title.as_ptr()))
            .find(|w| !w.is_null());
        let Some(w) = found else {
            return false;
        };
        if IsIconic(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
    }
    true
}

pub(super) fn version() -> Option<Vec<u32>> {
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let major = log_number(HKEY_LOCAL_MACHINE, key, "CurrentMajorVersionNumber")?;
    let minor = log_number(HKEY_LOCAL_MACHINE, key, "CurrentMinorVersionNumber").unwrap_or(0);
    let build = log_text(HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber")?
        .parse()
        .ok()?;
    Some(vec![major, minor, build])
}

pub(super) fn steam_roots() -> Vec<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let from_registry = [
        (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
    ]
    .into_iter()
    .filter_map(|(root, key, value)| log_text(root, key, value))
    .map(|p| PathBuf::from(p.replace('/', "\\")));
    let mut out: Vec<PathBuf> = Vec::new();
    for p in from_registry.chain([PathBuf::from(r"C:\Program Files (x86)\Steam")]) {
        let seen = out
            .iter()
            .any(|o| super::same_name(&o.to_string_lossy(), &p.to_string_lossy()));
        if p.join("steamapps").is_dir() && !seen {
            out.push(p);
        }
    }
    out
}

pub(super) fn moved_downloads() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
    log_text(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        "{374DE290-123F-4565-9164-39C4925E467B}",
    )
    .map(std::path::PathBuf::from)
    .filter(|p| p.is_dir())
}

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;

pub(super) fn is_link(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(path)
        .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

pub(super) fn link_target(link: &Path) -> Option<PathBuf> {
    let d = fs::read_link(link).ok()?;
    let t = d.to_string_lossy();
    let t = t.strip_prefix(r"\??\").unwrap_or(&t);
    Some(PathBuf::from(paths::display(Path::new(t))))
}

pub(super) fn make_link(link: &Path, abs: &Path) -> CoreResult<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let plain = paths::display(&paths::long(abs));
    let replacement: Vec<u16> = format!(r"\??\{plain}").encode_utf16().collect();
    let printed: Vec<u16> = plain.encode_utf16().collect();
    let data = 8 + (replacement.len() + 1 + printed.len() + 1) * 2;
    if data > u16::MAX as usize {
        return Err(Error::Backup(format!(
            "ruta demasiado larga para un enlace: {plain}"
        )));
    }
    let mut buf: Vec<u8> = Vec::with_capacity(8 + data);
    buf.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf.extend((data as u16).to_le_bytes());
    buf.extend(0u16.to_le_bytes());
    let n_sub = (replacement.len() * 2) as u16;
    let n_imp = (printed.len() * 2) as u16;
    for v in [0, n_sub, n_sub + 2, n_imp] {
        buf.extend(v.to_le_bytes());
    }
    for c in replacement.iter().chain([&0]).chain(&printed).chain([&0]) {
        buf.extend(c.to_le_bytes());
    }

    fs::create_dir(link).map_err(Error::io(link))?;
    let wide: Vec<u16> = paths::long(&std::path::absolute(link).map_err(Error::io(link))?)
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: `wide` ends in NUL and `buf` lives for the whole call; the handle is closed.
    let ok = unsafe {
        let h = CreateFileW(
            wide.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            false
        } else {
            let mut returned = 0u32;
            let r = DeviceIoControl(
                h,
                FSCTL_SET_REPARSE_POINT,
                buf.as_ptr().cast(),
                buf.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            );
            CloseHandle(h);
            r != 0
        }
    };
    if !ok {
        let e = std::io::Error::last_os_error();
        let _ = fs::remove_dir(link);
        return Err(Error::io(link)(e));
    }
    Ok(())
}

pub(super) fn remove_link(link: &Path) -> CoreResult<()> {
    fs::remove_dir(link).map_err(Error::io(link))
}

pub(super) type Handle = windows_sys::Win32::Foundation::HMODULE;

pub(super) fn open_library(path: &Path) -> CoreResult<Handle> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: NUL-terminated path; the module is never freed (see `platform::Library`).
    let h = unsafe { LoadLibraryW(wide.as_ptr()) };
    if h.is_null() {
        return Err(Error::io(path)(std::io::Error::last_os_error()));
    }
    Ok(h)
}

pub(super) fn symbol(h: Handle, name: &std::ffi::CStr) -> Option<*const std::ffi::c_void> {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    // SAFETY: `h` comes from `LoadLibraryW` and is never freed; `name` is NUL-terminated.
    unsafe { GetProcAddress(h, name.as_ptr().cast()) }.map(|f| f as *const std::ffi::c_void)
}

pub(super) fn alive(pid: u32) -> bool {
    game_processes().contains(&pid)
}

pub(super) fn terminate(_pid: u32) -> std::io::Result<()> {
    Err(std::io::Error::other("no disponible en Windows"))
}

pub(super) fn game_processes() -> Vec<u32> {
    {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        };
        let mut out = Vec::new();
        // SAFETY: Windows process snapshot; `e` carries its size in `dwSize` and the
        // snapshot is closed at the end.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return out;
            }
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut has = Process32FirstW(snap, &mut e) != 0;
            while has {
                let length = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
                let name = String::from_utf16_lossy(&e.szExeFile[..length]).to_ascii_lowercase();
                let pid = e.th32ProcessID;
                let is_game = match name.as_str() {
                    "projectzomboid64.exe" | "projectzomboid32.exe" => true,
                    "java.exe" | "javaw.exe" => process_path(pid).is_some_and(|r| java_of_game(&r)),
                    _ => false,
                };
                if is_game {
                    out.push(pid);
                }
                has = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        out
    }
}

fn java_of_game(exe: &std::path::Path) -> bool {
    let Some(bin) = exe.parent() else {
        return false;
    };
    let Some(jre) = bin.parent() else {
        return false;
    };
    bin.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
        && jre
            .parent()
            .is_some_and(|j| j.join("projectzomboid.jar").is_file())
}

fn process_path(pid: u32) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    // SAFETY: the buffer and its size go together; the handle is always closed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        ok.then(|| std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
    }
}

pub fn total_memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain numbers, and the call asks for the size of the structure in its first field
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: `m` lives through the call
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.ullTotalPhys)
}

pub fn free_space(folder: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path = width(&folder.to_string_lossy());
    let mut free = 0u64;
    // SAFETY: `path` ends in NUL and `free` lives through the call; the other two outputs are optional
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

pub(crate) fn open_address(url: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (verb, url) = (width("open"), width(url));
    let none = std::ptr::null();
    // SAFETY: both texts end in 0 and outlive the call; the rest is optional.
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            none,
            none,
            SW_SHOWNORMAL,
        )
    };
    if r as usize > 32 {
        Ok(())
    } else {
        Err(format!("Windows no pudo abrir el enlace ({})", r as usize))
    }
}

pub(crate) fn animations() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut on: i32 = 1;
    // SAFETY: this query writes one BOOL where it is told, and `on` outlives the call.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}

pub(crate) fn can_download() -> bool {
    true
}

pub(crate) fn pick_file(title: &str, endings: &[&str]) -> Result<Option<PathBuf>, String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let globs: Vec<String> = endings.iter().map(|e| format!("*.{e}")).collect();
    let filter = width(&format!("{0}\0{1}\0", globs.join(", "), globs.join(";")));
    let title = width(title);
    let mut path = vec![0u16; 32_768];
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        // SAFETY: it only asks which window is in front, this one: the user has just clicked on it.
        hwndOwner: unsafe { GetForegroundWindow() },
        lpstrFilter: filter.as_ptr(),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: the structure and its texts live through the call, and `nMaxFile` is the size of `path`.
    if unsafe { GetOpenFileNameW(&mut ask) } == 0 {
        return Ok(None);
    }
    let end = path.iter().position(|c| *c == 0).unwrap_or(path.len());
    Ok(Some(PathBuf::from(String::from_utf16_lossy(&path[..end]))))
}

struct Http(*mut core::ffi::c_void);

impl Drop for Http {
    fn drop(&mut self) {
        // SAFETY: a handle of WinHTTP that nobody else closes.
        unsafe { windows_sys::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0) };
    }
}

pub(crate) fn https_get(
    url: &str,
    form: Option<&str>,
    most: usize,
    mut progress: Option<super::Progress>,
) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;
    let rest = url.trim_start_matches("https://");
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let failed = |what: &str| {
        let code = std::io::Error::last_os_error().raw_os_error();
        format!("{what} ({})", code.unwrap_or_default())
    };
    let open = |h: *mut core::ffi::c_void, what: &str| {
        if h.is_null() {
            Err(failed(what))
        } else {
            Ok(Http(h))
        }
    };
    let path = if path.is_empty() { "/" } else { path };
    let (agent, host, path, get) = (
        width("PZModManager"),
        width(host),
        width(path),
        width(if form.is_some() { "POST" } else { "GET" }),
    );
    // SAFETY: every text ends in 0 and every buffer lives through its call, with its size; the
    // handles are checked before they are used and closed by `Http`, the inner ones first.
    unsafe {
        let session = open(
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ),
            "WinHttpOpen",
        )?;
        let silence = if progress.is_some() { 60_000 } else { 15_000 };
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, silence);
        let server = open(
            WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0),
            "WinHttpConnect",
        )?;
        let request = open(
            WinHttpOpenRequest(
                server.0,
                get.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ),
            "WinHttpOpenRequest",
        )?;
        let head = width("Content-Type: application/x-www-form-urlencoded");
        let (head, head_len) = match form {
            Some(_) => (head.as_ptr(), head.len() as u32 - 1),
            None => (null(), 0),
        };
        let body = form.unwrap_or_default();
        let (at, len) = (body.as_ptr().cast(), body.len() as u32);
        if WinHttpSendRequest(request.0, head, head_len, at, len, len, 0) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return Err(failed("el servidor no responde"));
        }
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        );
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let (mut total, mut size) = (0u32, 4u32);
        let sized = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut total).cast(),
            &mut size,
            null_mut(),
        ) != 0;
        let total = sized.then_some(u64::from(total));
        let (mut out, mut buf) = (Vec::new(), vec![0u8; 1 << 16]);
        loop {
            let mut n = 0u32;
            if WinHttpReadData(request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return Err(failed("descarga cortada"));
            }
            if n == 0 {
                return match total {
                    Some(t) if t != out.len() as u64 => Err("descarga cortada".into()),
                    _ => Ok(out),
                };
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > most {
                return Err(format!("pasa de {most} bytes"));
            }
            if let Some(p) = progress.as_mut() {
                p(out.len() as u64, total);
            }
        }
    }
}
