use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::mods::{FileIndex, LuaBroken, LuaDefs, ScannedMod, Scripts, Source, in_threads};

const FORMAT: u32 = 2;

fn app() -> String {
    format!("{}-{FORMAT}", env!("CARGO_PKG_VERSION"))
}

pub type Manifest<'a> = &'a (dyn Fn(u64) -> Option<String> + Sync);

#[derive(Debug, Default)]
pub(crate) struct Kept {
    saved: Option<(usize, Option<String>)>,
    unchecked: bool,
}

#[derive(Serialize)]
struct Out<'a> {
    app: String,
    manifest: &'a Option<String>,
    roots: Vec<PathBuf>,
    index: &'a FileIndex,
    scripts: Option<&'a Scripts>,
    lua: Option<&'a LuaDefs>,
    lua_broken: Option<&'a LuaBroken>,
    hashes: HashMap<&'a str, &'a str>,
}

#[derive(Deserialize)]
struct Saved {
    app: String,
    manifest: Option<String>,
    roots: Vec<PathBuf>,
    index: FileIndex,
    scripts: Option<Scripts>,
    lua: Option<LuaDefs>,
    lua_broken: Option<LuaBroken>,
    hashes: HashMap<String, String>,
}

fn file(dir: &Path, m: &ScannedMod) -> Option<PathBuf> {
    if !m.key.starts_with("ws:") && !m.key.starts_with("local:") {
        return None;
    }
    let mut h = std::hash::DefaultHasher::new();
    (&m.key, &m.folder).hash(&mut h);
    Some(dir.join(format!("{:016x}.json", h.finish())))
}

fn manifest_of(m: &ScannedMod, manifest: Manifest) -> Option<String> {
    match m.source {
        Source::Workshop { id } => manifest(id).filter(|x| !x.is_empty()),
        Source::Local => None,
    }
}

fn weight(m: &ScannedMod) -> usize {
    let d = &m.data;
    let parts = [
        d.index.get().is_some(),
        d.scripts.get().is_some(),
        d.lua_defs.get().is_some(),
    ];
    let hashes = lock(&d.hashes).len();
    parts.into_iter().filter(|x| *x).count() + hashes * 8
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn fill(dir: &Path, mods: &[&ScannedMod], manifest: Manifest) {
    let todo: Vec<&ScannedMod> = mods
        .iter()
        .copied()
        .filter(|m| m.data.index.get().is_none())
        .collect();
    in_threads(
        &todo,
        |m| {
            fill_one(dir, m, manifest);
        },
        &|_, _| {},
    );
}

fn fill_one(dir: &Path, m: &ScannedMod, manifest: Manifest) -> Option<()> {
    let text = std::fs::read(file(dir, m)?).ok()?;
    let s: Saved = serde_json::from_slice(&text).ok()?;
    if s.app != app() || s.roots != m.roots() {
        return None;
    }
    let current = manifest_of(m, manifest);
    let trusted = current.is_some() && current == s.manifest;
    let stamp = s.index.stamp;
    let index = if trusted { s.index } else { m.read_index() };
    let same = index.stamp == stamp;
    let d = &m.data;
    d.index.set(index).ok()?;
    if !same {
        return None;
    }
    if let Some(x) = s.scripts {
        let _ = d.scripts.set(x);
    }
    if let Some(x) = s.lua {
        let _ = d.lua_broken.set(s.lua_broken.unwrap_or_default());
        let _ = d.lua_defs.set(x);
    }
    lock(&d.hashes).extend(s.hashes.into_iter().map(|(k, v)| (k, Some(v))));
    let mut kept = lock(&d.kept);
    kept.unchecked = trusted;
    kept.saved = Some((weight(m), s.manifest));
    Some(())
}

pub fn save(dir: &Path, mods: &[&ScannedMod], manifest: Manifest) -> usize {
    mods.iter()
        .filter(|m| save_one(dir, m, manifest).is_some())
        .count()
}

fn save_one(dir: &Path, m: &ScannedMod, manifest: Manifest) -> Option<()> {
    let path = file(dir, m)?;
    let index = m.data.index.get()?;
    let manifest = manifest_of(m, manifest);
    let weight = weight(m);
    if lock(&m.data.kept).saved == Some((weight, manifest.clone())) {
        return None;
    }
    let hashes = lock(&m.data.hashes).clone();
    let json = serde_json::to_vec(&Out {
        app: app(),
        manifest: &manifest,
        roots: m.roots(),
        index,
        scripts: m.data.scripts.get(),
        lua: m.data.lua_defs.get(),
        lua_broken: m.data.lua_broken.get(),
        hashes: hashes
            .iter()
            .filter_map(|(k, v)| Some((k.as_str(), v.as_deref()?)))
            .collect(),
    })
    .ok()?;
    std::fs::create_dir_all(dir).ok()?;
    let tmp = path.with_extension(format!("pzmm-tmp-{}", std::process::id()));
    if std::fs::write(&tmp, json).is_err() || std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    lock(&m.data.kept).saved = Some((weight, manifest));
    Some(())
}

pub fn verify(dir: &Path, mods: &[ScannedMod]) -> Vec<String> {
    let mut changed = Vec::new();
    for m in mods {
        if !lock(&m.data.kept).unchecked {
            continue;
        }
        let now = m.read_index().stamp;
        if m.data.index.get().is_some_and(|i| i.stamp == now) {
            lock(&m.data.kept).unchecked = false;
            continue;
        }
        if let Some(f) = file(dir, m) {
            let _ = std::fs::remove_file(f);
        }
        changed.push(m.key.clone());
    }
    changed
}

pub fn clean(dir: &Path, installed: &[ScannedMod]) {
    let used: BTreeSet<PathBuf> = installed.iter().filter_map(|m| file(dir, m)).collect();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if !used.contains(&e.path()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub fn clear(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}
