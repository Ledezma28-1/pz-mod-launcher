use std::fs;
use std::path::{Path, PathBuf};

use crate::{CoreResult, Error, paths, platform};

pub fn is_link(path: &Path) -> bool {
    platform::is_link(path)
}

pub fn target(link: &Path) -> Option<PathBuf> {
    platform::link_target(link)
}

fn same_path(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| {
        paths::display(&paths::long(p))
            .trim_end_matches(['\\', '/'])
            .to_string()
    };
    platform::same_name(&n(a), &n(b))
}

pub fn create_link(link: &Path, target: &Path) -> CoreResult<()> {
    let abs = std::path::absolute(target).map_err(Error::io(target))?;
    if !abs.is_dir() {
        return Err(Error::NotFound(abs.display().to_string()));
    }
    platform::make_link(link, &abs)
}

pub fn remove_link(link: &Path) -> CoreResult<()> {
    platform::remove_link(link)
}

pub fn wanted(entries: &[crate::conflicts::ProfileEntry]) -> Vec<(String, PathBuf)> {
    use crate::mods::Source;
    entries
        .iter()
        .filter(|x| x.enabled)
        .filter_map(|x| x.found)
        .filter(|m| m.source == Source::Local)
        .filter_map(|m| {
            let n = m.folder.file_name()?.to_string_lossy().to_string();
            Some((n, m.folder.clone()))
        })
        .collect()
}

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Changes {
    pub created: Vec<String>,
    pub removed: Vec<String>,
    pub taken: Vec<String>,
}

pub fn sync(dir: &Path, wanted: &[(String, PathBuf)]) -> CoreResult<Changes> {
    fs::create_dir_all(dir).map_err(Error::io(dir))?;
    let mut c = Changes::default();
    for e in fs::read_dir(dir).map_err(Error::io(dir))?.flatten() {
        let p = e.path();
        if !is_link(&p) {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let valid = wanted.iter().any(|(n, d)| {
            platform::same_name(n, &name) && target(&p).is_some_and(|x| same_path(&x, d))
        });
        if !valid {
            remove_link(&p)?;
            c.removed.push(name);
        }
    }
    for (name, d) in wanted {
        let p = dir.join(name);
        if is_link(&p) {
            continue;
        }
        if p.exists() {
            c.taken.push(name.clone());
            continue;
        }
        create_link(&p, d)?;
        c.created.push(name.clone());
    }
    Ok(c)
}
