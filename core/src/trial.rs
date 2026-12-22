use std::io;
use std::path::Path;

pub fn folder_size(folder: &Path) -> u64 {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let path = e.path();
            if path.is_dir() {
                folder_size(&path)
            } else {
                std::fs::metadata(&path).map_or(0, |m| m.len())
            }
        })
        .sum()
}

pub fn copy_with(of: &Path, to: &Path, on: &mut dyn FnMut(u64) -> bool) -> io::Result<bool> {
    copy_level(of, to, &mut 0, on)
}

fn copy_level(
    of: &Path,
    to: &Path,
    copied: &mut u64,
    on: &mut dyn FnMut(u64) -> bool,
) -> io::Result<bool> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(of)? {
        let e = e?;
        let (path, target) = (e.path(), to.join(e.file_name()));
        let go_on = if path.is_dir() {
            copy_level(&path, &target, copied, on)?
        } else {
            *copied += std::fs::copy(&path, target)?;
            on(*copied)
        };
        if !go_on {
            return Ok(false);
        }
    }
    Ok(true)
}
