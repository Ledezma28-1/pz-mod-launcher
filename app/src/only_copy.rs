use std::fs::File;
use std::time::Duration;

use crate::app_data;

pub const TITLE: &str = "PZ Mod Manager";

fn another_has(lock: &File) -> bool {
    matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}

fn take(lock: &File) -> bool {
    for _ in 0..20 {
        if !another_has(lock) {
            return true;
        }
        if pzmm_core::platform::show_window(TITLE) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    cfg!(windows)
}

pub fn only_copy() -> Option<Option<File>> {
    let file = app_data("app.lock").ok().and_then(|f| {
        std::fs::create_dir_all(f.parent()?).ok()?;
        File::create(f).ok()
    });
    match file {
        Some(f) if !take(&f) => None,
        file => Some(file),
    }
}
