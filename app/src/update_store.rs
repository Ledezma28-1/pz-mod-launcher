use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};

use pzmm_core::zb::compare;

const PREFIX: &str = "update-";
const SUFFIX: &str = ".bin";
const ATTEMPT: &str = "attempt.txt";

fn file(dir: &Path, version: &str) -> Option<PathBuf> {
    let ok = version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    ok.then(|| dir.join(format!("{PREFIX}{version}{SUFFIX}")))
}

fn remove(dir: &Path, drop: impl Fn(&str) -> bool) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(PREFIX) else {
            continue;
        };
        if rest.strip_suffix(SUFFIX).is_none_or(&drop) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub fn save(dir: &Path, version: &str, bytes: &[u8]) -> io::Result<()> {
    let to = file(dir, version).ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    remove(dir, |_| true);
    let half = to.with_extension("tmp");
    std::fs::write(&half, bytes)?;
    std::fs::rename(half, to)
}

pub fn load(dir: &Path, version: &str, verify: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    let path = file(dir, version)?;
    let bytes = std::fs::read(&path).ok()?;
    if verify(&bytes) {
        return Some(bytes);
    }
    let _ = std::fs::remove_file(path);
    None
}

pub fn clear_old(dir: &Path, current: &str) {
    remove(dir, |v| compare(v, current) != Ordering::Greater);
}

pub fn mark_attempt(dir: &Path, version: &str) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(ATTEMPT), version)
}

pub fn clear_attempt(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(ATTEMPT));
}

pub fn failed_attempt(dir: &Path, current: &str) -> Option<String> {
    let tried = std::fs::read_to_string(dir.join(ATTEMPT)).ok()?;
    let tried = tried.trim();
    if file(dir, tried).is_some() && compare(tried, current) == Ordering::Greater {
        return Some(tried.to_string());
    }
    clear_attempt(dir);
    None
}
