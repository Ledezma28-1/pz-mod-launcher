use std::path::{Path, PathBuf};

pub const WEBVIEW_CACHES: [&str; 8] = [
    r"Default\Cache",
    r"Default\Code Cache",
    r"Default\GPUCache",
    r"Default\DawnGraphiteCache",
    r"Default\DawnWebGPUCache",
    "GrShaderCache",
    "ShaderCache",
    "component_crx_cache",
];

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

fn cache_dirs(root: &Path) -> Vec<PathBuf> {
    if cfg!(windows) {
        WEBVIEW_CACHES.iter().map(|c| root.join(c)).collect()
    } else {
        vec![root.join("WebKitCache")]
    }
}

pub fn clear_webview_cache(root: &Path) -> u64 {
    cache_dirs(root)
        .into_iter()
        .filter(|p| p.is_dir())
        .map(|p| {
            let size = dir_size(&p);
            if std::fs::remove_dir_all(&p).is_ok() {
                size
            } else {
                0
            }
        })
        .sum()
}

pub fn forget_webview_forms(root: &Path) -> std::io::Result<()> {
    for name in ["Web Data", "Web Data-journal"] {
        match std::fs::remove_file(root.join("Default").join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

pub fn webview_cache_size(root: &Path) -> u64 {
    cache_dirs(root).iter().map(|p| dir_size(p)).sum()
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
