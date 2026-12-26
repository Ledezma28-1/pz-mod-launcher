use std::path::{Path, PathBuf};

pub fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

pub fn remove_dirs(dirs: &[PathBuf]) -> u64 {
    dirs.iter()
        .filter(|p| p.is_dir())
        .map(|p| {
            let size = dir_size(p);
            if std::fs::remove_dir_all(p).is_ok() {
                size
            } else {
                0
            }
        })
        .sum()
}

pub fn old_installers(temp: &Path) -> Vec<PathBuf> {
    let ours = |n: &str| {
        n.strip_prefix("PZ Mod Manager-")
            .and_then(|r| r.split_once("-updater-"))
            .is_some_and(|(v, _)| v.starts_with(|c: char| c.is_ascii_digit()))
    };
    let Ok(all) = std::fs::read_dir(temp) else {
        return Vec::new();
    };
    all.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| e.file_name().to_str().is_some_and(ours))
        .map(|e| e.path())
        .collect()
}

pub fn old_logs(folder: &Path, today: &str) -> Vec<PathBuf> {
    let is_log = |n: &str| {
        n.is_ascii()
            && n.len() == "pzmm-2026-10-28.log".len()
            && n.starts_with("pzmm-")
            && n.ends_with(".log")
            && n[5..15].bytes().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            })
    };
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| is_log(n) && n != today)
        })
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}
