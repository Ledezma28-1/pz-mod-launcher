use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
use linux as os;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;

const APP: &str = "PZModManager";

fn env(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

fn absolute(value: Option<OsString>) -> Option<PathBuf> {
    value
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub fn home_dir() -> Option<PathBuf> {
    home_from(env)
}

pub(crate) fn home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    absolute(var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }))
}

pub fn config_dir() -> Option<PathBuf> {
    config_dir_from(env)
}

pub(crate) fn config_dir_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let base = if cfg!(windows) {
        absolute(var("APPDATA"))
    } else {
        absolute(var("XDG_CONFIG_HOME")).or_else(|| home_from(&var).map(|h| h.join(".config")))
    };
    base.map(|b| b.join(APP))
}

pub fn downloads_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(moved) = windows::moved_downloads() {
        return Some(moved);
    }
    let home = home_dir()?;
    #[cfg(not(windows))]
    {
        let user_dirs = absolute(env("XDG_CONFIG_HOME"))
            .unwrap_or_else(|| home.join(".config"))
            .join("user-dirs.dirs");
        let text = std::fs::read_to_string(user_dirs).ok();
        downloads_in(&home, text.as_deref())
    }
    #[cfg(windows)]
    Some(home.join("Downloads")).filter(|d| d.is_dir())
}

#[cfg(not(windows))]
pub(crate) fn downloads_in(home: &Path, user_dirs: Option<&str>) -> Option<PathBuf> {
    [
        downloads_from(home, user_dirs),
        home.join("Downloads"),
        home.to_path_buf(),
    ]
    .into_iter()
    .find(|d| d.is_dir())
}

#[cfg(not(windows))]
pub(crate) fn downloads_from(home: &Path, user_dirs: Option<&str>) -> PathBuf {
    let set = user_dirs.and_then(|t| {
        t.lines().find_map(|l| {
            let v = l
                .trim()
                .strip_prefix("XDG_DOWNLOAD_DIR=")?
                .trim()
                .trim_matches('"');
            let p = match v.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(v),
            };
            p.is_absolute().then_some(p)
        })
    });
    set.unwrap_or_else(|| home.join("Downloads"))
}

pub fn is_link(path: &Path) -> bool {
    os::is_link(path)
}

pub fn link_target(link: &Path) -> Option<PathBuf> {
    os::link_target(link)
}

pub fn make_link(link: &Path, target: &Path) -> crate::CoreResult<()> {
    os::make_link(link, target)
}

pub fn remove_link(link: &Path) -> crate::CoreResult<()> {
    os::remove_link(link)
}

pub fn steam_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    return windows::steam_roots();
    #[cfg(not(windows))]
    home_dir().map_or_else(Vec::new, |h| steam_roots_in(&h))
}

#[cfg(not(windows))]
pub(crate) fn steam_roots_in(home: &Path) -> Vec<PathBuf> {
    let candidates = [
        ".local/share/Steam",
        ".steam/root",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        "snap/steam/common/.local/share/Steam",
    ];
    let mut out: Vec<PathBuf> = Vec::new();
    for c in candidates {
        let Ok(real) = std::fs::canonicalize(home.join(c)) else {
            continue;
        };
        if real.join("steamapps").is_dir() && !out.contains(&real) {
            out.push(real);
        }
    }
    out
}

pub fn sandbox_sees(sandbox: &Path, path: &Path) -> bool {
    if path.starts_with(sandbox) {
        return true;
    }
    let (Some(id), Some(home)) = (
        sandbox.file_name(),
        sandbox.ancestors().nth(3).map(Path::to_path_buf),
    ) else {
        return false;
    };
    let Ok(out) = std::process::Command::new("flatpak")
        .args(["info", "--show-permissions"])
        .arg(id)
        .env("HOME", &home)
        .output()
    else {
        return false;
    };
    out.status.success()
        && String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| l.strip_prefix("filesystems="))
            .any(|fs| sandbox_fs_sees(fs, &home, path))
}

pub(crate) fn sandbox_fs_sees(filesystems: &str, home: &Path, path: &Path) -> bool {
    filesystems
        .split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty() && !e.starts_with('!'))
        .any(|e| {
            let (place, mode) = e.split_once(':').unwrap_or((e, "rw"));
            if mode == "ro" {
                return false;
            }
            let root = match place {
                "host" => return true,
                "home" => home.to_path_buf(),
                p if p.starts_with("~/") => home.join(&p[2..]),
                p if p.starts_with('/') => PathBuf::from(p),
                _ => return false,
            };
            path.starts_with(root)
        })
}

pub fn game_processes() -> Vec<u32> {
    os::game_processes()
}

pub fn alive(pid: u32) -> bool {
    os::alive(pid)
}

pub fn terminate(pid: u32) -> std::io::Result<()> {
    os::terminate(pid)
}

#[cfg(all(test, not(windows)))]
pub(crate) static FAKE_GAME: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn is_game_process(exe: &str, args: &[String]) -> bool {
    let base = |s: &str| {
        s.rsplit(['/', '\\'])
            .next()
            .unwrap_or(s)
            .to_ascii_lowercase()
    };
    let names: Vec<String> = std::iter::once(exe)
        .chain(args.first().map(String::as_str))
        .map(base)
        .collect();
    if names
        .iter()
        .any(|n| matches!(n.as_str(), "projectzomboid64" | "projectzomboid64.exe"))
    {
        return true;
    }
    let game_java = std::iter::once(exe)
        .chain(args.first().map(String::as_str))
        .any(|p| {
            let p = p.replace('\\', "/").to_ascii_lowercase();
            ["java", "java.exe", "javaw.exe"]
                .iter()
                .any(|j| p.ends_with(&format!("jre64/bin/{j}")))
        });
    game_java
        && args
            .iter()
            .any(|a| a.split([':', ';']).any(|p| base(p) == "projectzomboid.jar"))
}

pub struct Library(os::Handle);

impl Library {
    pub fn open(path: &Path) -> crate::CoreResult<Library> {
        os::open_library(path).map(Library)
    }

    pub fn symbol(&self, name: &std::ffi::CStr) -> Option<*const std::ffi::c_void> {
        os::symbol(self.0, name)
    }
}

pub fn show_window(title: &str) -> bool {
    #[cfg(windows)]
    return windows::show_window(title);
    #[cfg(not(windows))]
    {
        let _ = title;
        false
    }
}

pub fn same_name(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

pub fn windows_version() -> Option<Vec<u32>> {
    #[cfg(windows)]
    return windows::version();
    #[cfg(not(windows))]
    None
}

pub trait NoWindow {
    fn no_window(&mut self) -> &mut Self;
}

impl NoWindow for std::process::Command {
    fn no_window(&mut self) -> &mut Self {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            self.creation_flags(0x0800_0000)
        }
        #[cfg(not(windows))]
        self
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn config_dir_ignores_empty_xdg() {
        let v = vars(&[("XDG_CONFIG_HOME", ""), ("HOME", "/h")]);
        assert_eq!(
            config_dir_from(v),
            Some(PathBuf::from("/h/.config/PZModManager"))
        );
    }

    #[test]
    fn config_dir_uses_xdg() {
        let v = vars(&[("XDG_CONFIG_HOME", "/x"), ("HOME", "/h")]);
        assert_eq!(config_dir_from(v), Some(PathBuf::from("/x/PZModManager")));
    }

    #[test]
    fn config_dir_without_home_is_none() {
        assert_eq!(config_dir_from(vars(&[])), None);
        assert_eq!(config_dir_from(vars(&[("HOME", "h")])), None);
    }

    fn temp_home(name: &str) -> PathBuf {
        let h = std::env::temp_dir().join(format!("pzmm-home-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        std::fs::create_dir_all(&h).unwrap();
        h
    }

    #[test]
    fn steam_roots_dedupes_symlinks() {
        let h = temp_home("sym");
        let real = h.join(".local/share/Steam");
        std::fs::create_dir_all(real.join("steamapps")).unwrap();
        std::fs::create_dir_all(h.join(".steam")).unwrap();
        std::os::unix::fs::symlink(&real, h.join(".steam/steam")).unwrap();
        assert_eq!(steam_roots_in(&h), [real]);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn steam_roots_finds_flatpak() {
        let h = temp_home("flat");
        let flat = h.join(".var/app/com.valvesoftware.Steam/.local/share/Steam");
        std::fs::create_dir_all(flat.join("steamapps")).unwrap();
        assert_eq!(steam_roots_in(&h), [flat]);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn steam_roots_finds_snap() {
        let h = temp_home("snap");
        let snap = h.join("snap/steam/common/.local/share/Steam");
        std::fs::create_dir_all(snap.join("steamapps")).unwrap();
        assert_eq!(steam_roots_in(&h), [snap]);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn downloads_falls_back_to_home() {
        let h = temp_home("dl");
        assert_eq!(downloads_in(&h, None), Some(h.clone()));
        std::fs::create_dir_all(h.join("Downloads")).unwrap();
        assert_eq!(downloads_in(&h, None), Some(h.join("Downloads")));
        std::fs::create_dir_all(h.join("Descargas")).unwrap();
        let text = "XDG_DOWNLOAD_DIR=\"$HOME/Descargas\"\n";
        assert_eq!(downloads_in(&h, Some(text)), Some(h.join("Descargas")));
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn steam_roots_without_steam_is_empty() {
        let h = temp_home("none");
        assert!(steam_roots_in(&h).is_empty());
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn finds_a_running_fake_game() {
        let _one = super::FAKE_GAME.lock();
        let dir = std::env::temp_dir().join(format!("pzmm-proc-{}", std::process::id()));
        let bin = dir.join("jre64").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let java = bin.join("java");
        std::fs::copy("/bin/sh", &java).unwrap();
        let mut child = std::process::Command::new(&java)
            .args(["-c", "sleep 30", "projectzomboid.jar"])
            .spawn()
            .unwrap();
        let pid = child.id();
        let found = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            game_processes().contains(&pid)
        });
        let _ = child.kill();
        let _ = child.wait();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(found, "pid {pid} not found");
    }

    #[test]
    fn downloads_from_user_dirs() {
        let home = Path::new("/h");
        let text = "# comment\nXDG_DOWNLOAD_DIR=\"$HOME/Descargas\"\n";
        assert_eq!(
            downloads_from(home, Some(text)),
            PathBuf::from("/h/Descargas")
        );
        assert_eq!(downloads_from(home, None), PathBuf::from("/h/Downloads"));
    }
}
