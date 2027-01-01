use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::modinfo::ModInfo;
use crate::paths;
use crate::version::{self, Version};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind")]
pub enum Source {
    Workshop { id: u64 },
    Local,
}

#[derive(Debug, Clone, Serialize)]
pub enum Layout {
    B42 {
        folder_version: Option<String>,
        common: bool,
        versions: Vec<String>,
    },
    OnlyB41,
    Empty,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScannedMod {
    pub key: String,
    pub source: Source,
    pub folder: PathBuf,
    pub layout: Layout,
    pub path_info: Option<PathBuf>,
    pub info: Option<ModInfo>,
    pub error: Option<String>,
    #[serde(skip)]
    pub(crate) data: std::sync::Arc<ModData>,
}

#[derive(Debug, Default)]
pub(crate) struct ModData {
    pub(crate) index: OnceLock<FileIndex>,
    maps: OnceLock<Vec<String>>,
    pub(crate) scripts: OnceLock<Scripts>,
    pub(crate) lua_defs: OnceLock<LuaDefs>,
    pub(crate) lua_broken: OnceLock<LuaBroken>,
    pub(crate) java: Mutex<Option<crate::java_review::Kept>>,
    pub(crate) hashes: Mutex<HashMap<String, Option<String>>>,
    pub(crate) kept: Mutex<crate::mod_cache::Kept>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Scripts {
    objects: Vec<(String, Vec<crate::scripts::ScriptObject>)>,
    refs: BTreeSet<String>,
}

pub(crate) type LuaDefs = HashMap<String, Vec<crate::lua::Def>>;
pub(crate) type LuaBroken = Vec<(String, crate::lua::Broken)>;

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct FileIndex {
    paths: Vec<String>,
    roots: Vec<u8>,
    shadows: Vec<bool>,
    disk: Vec<String>,
    sizes: Vec<u64>,
    pub(crate) stamp: u64,
}

impl ScannedMod {
    pub fn id(&self) -> Option<&str> {
        self.info.as_ref().and_then(|i| i.id.as_deref())
    }

    pub fn roots(&self) -> Vec<PathBuf> {
        match &self.layout {
            Layout::B42 {
                folder_version,
                common,
                ..
            } => {
                let mut r = Vec::new();
                if *common {
                    r.push(self.folder.join("common"));
                }
                if let Some(v) = folder_version {
                    r.push(self.folder.join(v));
                }
                r
            }
            Layout::OnlyB41 => vec![self.folder.clone()],
            Layout::Empty => Vec::new(),
        }
    }

    pub fn files(&self) -> BTreeMap<String, PathBuf> {
        self.relative_paths()
            .iter()
            .filter_map(|r| Some((r.clone(), self.path_of(r)?)))
            .collect()
    }

    pub fn maps(&self) -> Vec<String> {
        self.data.maps.get_or_init(|| self.read_maps()).clone()
    }

    fn read_maps(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for root in self.roots() {
            let dir = paths::long(&root.join("media").join("maps"));
            let Ok(it) = fs::read_dir(&dir) else { continue };
            let mut names: Vec<String> = it
                .flatten()
                .filter(|e| e.path().join("map.info").is_file())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            names.sort();
            for n in names {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        out
    }

    pub fn relative_paths(&self) -> &[String] {
        &self.index().paths
    }

    pub fn shadowed_paths(&self) -> impl Iterator<Item = &str> {
        let ix = self.index();
        ix.paths
            .iter()
            .zip(&ix.shadows)
            .filter(|(_, s)| **s)
            .map(|(p, _)| p.as_str())
    }

    fn index(&self) -> &FileIndex {
        self.data.index.get_or_init(|| self.read_index())
    }

    pub(crate) fn read_index(&self) -> FileIndex {
        let mut all: Vec<(String, u8, Walked)> = Vec::new();
        for (n, root) in self.roots().iter().enumerate() {
            all.extend(
                walk(&paths::long(root), true)
                    .into_iter()
                    .filter(|f| !f.rel.eq_ignore_ascii_case("mod.info"))
                    .map(|f| (f.rel.to_lowercase(), n as u8, f)),
            );
        }
        all.sort_unstable_by(|a, b| (&a.0, a.1, &a.2.rel).cmp(&(&b.0, b.1, &b.2.rel)));
        let mut ix = FileIndex::default();
        let mut stamp = std::hash::DefaultHasher::new();
        for (key, root, f) in all {
            (root, &f.rel, f.size, f.date).hash(&mut stamp);
            let shadows = ix.paths.last() == Some(&key);
            if shadows {
                ix.paths.pop();
                ix.roots.pop();
                ix.shadows.pop();
                ix.disk.pop();
                ix.sizes.pop();
            }
            ix.disk
                .push(if f.rel == key { String::new() } else { f.rel });
            ix.paths.push(key);
            ix.roots.push(root);
            ix.shadows.push(shadows);
            ix.sizes.push(f.size);
        }
        ix.stamp = stamp.finish();
        ix
    }

    pub fn size_of(&self, rel: &str) -> Option<u64> {
        let ix = self.index();
        ix.find(rel).map(|i| ix.sizes[i])
    }

    pub fn hash_of(&self, rel: &str) -> Option<String> {
        if let Some(h) = self
            .data
            .hashes
            .lock()
            .ok()
            .and_then(|g| g.get(rel).cloned())
        {
            return h;
        }
        let h = self
            .path_of(rel)
            .and_then(|p| crate::backups::sha256(&p).ok());
        if let Ok(mut g) = self.data.hashes.lock() {
            g.insert(rel.to_string(), h.clone());
        }
        h
    }

    fn scripts(&self) -> &Scripts {
        self.data.scripts.get_or_init(|| {
            let mut out = Scripts::default();
            for r in self
                .relative_paths()
                .iter()
                .filter(|r| r.starts_with("media/scripts/") && r.ends_with(".txt"))
            {
                let Some(path) = self.path_of(r) else {
                    continue;
                };
                let (objects, refs) = crate::scripts::read(&path);
                out.objects.push((r.clone(), objects));
                out.refs.extend(refs);
            }
            out
        })
    }

    pub fn script_objects(&self) -> &[(String, Vec<crate::scripts::ScriptObject>)] {
        &self.scripts().objects
    }

    pub fn objects_in(&self, rel: &str) -> &[crate::scripts::ScriptObject] {
        let all = self.script_objects();
        all.binary_search_by(|(r, _)| r.as_str().cmp(rel))
            .map_or(&[], |i| &all[i].1)
    }

    pub fn script_refs(&self) -> &BTreeSet<String> {
        &self.scripts().refs
    }

    pub fn lua_definitions(&self) -> &std::collections::HashMap<String, Vec<crate::lua::Def>> {
        self.data.lua_defs.get_or_init(|| {
            let mut broken = Vec::new();
            let defs = self
                .relative_paths()
                .iter()
                .filter(|r| crate::lua::is_code(r))
                .filter_map(|r| {
                    let (defs, fault) = crate::lua::read_of(&self.path_of(r)?);
                    broken.extend(fault.map(|f| (r.clone(), f)));
                    Some((r.clone(), defs))
                })
                .collect();
            broken.sort_by(|a: &(String, _), b| a.0.cmp(&b.0));
            let _ = self.data.lua_broken.set(broken);
            defs
        })
    }

    pub fn lua_broken(&self) -> &[(String, crate::lua::Broken)] {
        self.lua_definitions();
        self.data.lua_broken.get().map_or(&[], Vec::as_slice)
    }

    pub fn lua_all(mods: &[&ScannedMod]) {
        Self::lua_all_with(mods, &|_, _| {});
    }

    pub fn lua_all_with(mods: &[&ScannedMod], progress: &(dyn Fn(usize, usize) + Sync)) {
        in_threads(
            mods,
            |m| {
                m.lua_definitions();
            },
            progress,
        );
    }

    pub fn scripts_all(mods: &[&ScannedMod]) {
        Self::scripts_all_with(mods, &|_, _| {});
    }

    pub fn scripts_all_with(mods: &[&ScannedMod], progress: &(dyn Fn(usize, usize) + Sync)) {
        in_threads(
            mods,
            |m| {
                m.script_objects();
            },
            progress,
        );
    }

    pub fn index_all(mods: &[&ScannedMod]) {
        Self::index_all_with(mods, &|_, _| {});
    }

    pub fn index_all_with(mods: &[&ScannedMod], progress: &(dyn Fn(usize, usize) + Sync)) {
        in_threads(
            mods,
            |m| {
                m.relative_paths();
            },
            progress,
        );
    }

    pub fn path_of(&self, rel: &str) -> Option<PathBuf> {
        let ix = self.index();
        let i = ix.find(rel)?;
        let root = self.roots().into_iter().nth(ix.roots[i] as usize)?;
        let disk = ix.disk[i].as_str();
        Some(paths::long(&root.join(if disk.is_empty() {
            rel
        } else {
            disk
        })))
    }
}

impl FileIndex {
    fn find(&self, rel: &str) -> Option<usize> {
        self.paths.binary_search_by(|p| p.as_str().cmp(rel)).ok()
    }
}

#[derive(Debug)]
pub(crate) struct Walked {
    pub(crate) rel: String,
    pub(crate) size: u64,
    pub(crate) date: u64,
}

pub(crate) enum Visit {
    Enter,
    List(bool),
}

pub(crate) fn walk(root: &Path, stat: bool) -> Vec<Walked> {
    walk_with(root, stat, &|_| Visit::Enter)
}

pub(crate) fn walk_with(
    root: &Path,
    stat: bool,
    visit: &(dyn Fn(&str) -> Visit + Sync),
) -> Vec<Walked> {
    type Dir = (PathBuf, String);
    let list = |(dir, start): &Dir, files: &mut Vec<Walked>, below: &mut Vec<Dir>| {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let rel = format!("{start}{}", e.file_name().to_string_lossy());
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    let rel_dir = rel + "/";
                    let enter = match visit(&rel_dir) {
                        Visit::Enter => true,
                        Visit::List(enter) => {
                            files.push(Walked {
                                rel: rel_dir.clone(),
                                size: 0,
                                date: e.metadata().map_or(0, |m| date_of(&m)),
                            });
                            enter
                        }
                    };
                    if enter {
                        below.push((e.path(), rel_dir));
                    }
                }
                Ok(t) if t.is_file() => {
                    let md = stat.then(|| e.metadata().ok()).flatten();
                    files.push(Walked {
                        rel,
                        size: md.as_ref().map_or(0, fs::Metadata::len),
                        date: md.as_ref().map_or(0, date_of),
                    });
                }
                _ => {}
            }
        }
    };
    let mut files = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while pending.len() < 32 {
        let Some(dir) = pending.pop() else {
            return files;
        };
        list(&dir, &mut files, &mut pending);
    }
    let queue = Mutex::new((pending, 0usize));
    let more = std::sync::Condvar::new();
    let all = Mutex::new(files);
    std::thread::scope(|s| {
        for _ in 0..threads() {
            s.spawn(|| {
                let (mut files, mut below) = (Vec::new(), Vec::new());
                loop {
                    let dir = {
                        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if let Some(dir) = q.0.pop() {
                                q.1 += 1;
                                break dir;
                            }
                            if q.1 == 0 {
                                drop(q);
                                more.notify_all();
                                all.lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .append(&mut files);
                                return;
                            }
                            q = more.wait(q).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    list(&dir, &mut files, &mut below);
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    q.0.append(&mut below);
                    q.1 -= 1;
                    drop(q);
                    more.notify_all();
                }
            });
        }
    });
    all.into_inner().unwrap_or_else(|e| e.into_inner())
}

fn date_of(m: &fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64)
}

fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(2, 8)
}

pub(crate) fn in_threads<T: Sync>(
    items: &[T],
    f: impl Fn(&T) + Sync,
    progress: &(dyn Fn(usize, usize) + Sync),
) {
    let threads = threads().min(items.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(x) = items.get(i) else { break };
                    f(x);
                    let d = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    progress(d, items.len());
                }
            });
        }
    });
}

fn subfolders(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(paths::long(dir))
        .map(|it| {
            it.flatten()
                .filter(|e| match e.file_type() {
                    Ok(t) if t.is_dir() => true,
                    Ok(t) if t.is_file() => false,
                    _ => e.path().is_dir(),
                })
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

pub fn resolve(folder: &Path, source: Source, key: String, game: Version) -> ScannedMod {
    let subs = subfolders(folder);
    let versions: Vec<String> = subs
        .iter()
        .filter(|s| Version::parse(s).is_some())
        .cloned()
        .collect();
    let common = subs.iter().any(|s| s == "common");
    let (layout, path_info) = if common || !versions.is_empty() {
        let chosen =
            version::pick_folder(versions.iter().map(String::as_str), game).map(str::to_string);
        let info = chosen
            .as_ref()
            .map(|v| folder.join(v).join("mod.info"))
            .filter(|p| p.is_file())
            .or_else(|| Some(folder.join("common").join("mod.info")).filter(|p| p.is_file()));
        (
            Layout::B42 {
                folder_version: chosen,
                common,
                versions,
            },
            info,
        )
    } else if folder.join("mod.info").is_file() {
        (Layout::OnlyB41, Some(folder.join("mod.info")))
    } else {
        (Layout::Empty, None)
    };
    let (info, error) = match &path_info {
        Some(p) => match ModInfo::read_file(p) {
            Ok(i) if i.id.is_some() => (Some(i), None),
            Ok(i) => (Some(i), Some("mod.info sin id".to_string())),
            Err(e) => (None, Some(e.to_string())),
        },
        None => match &layout {
            Layout::B42 {
                folder_version: None,
                ..
            } => (
                None,
                Some(format!(
                    "ninguna carpeta de versión vale para {game} y common no tiene mod.info"
                )),
            ),
            _ => (None, Some("sin mod.info".to_string())),
        },
    };
    ScannedMod {
        key,
        source,
        folder: folder.to_path_buf(),
        layout,
        path_info,
        info,
        error,
        data: Default::default(),
    }
}

pub fn scan_folder(dir: &Path, source: Source, prefix: &str, game: Version) -> Vec<ScannedMod> {
    subfolders(dir)
        .into_iter()
        .map(|n| resolve(&dir.join(&n), source.clone(), format!("{prefix}{n}"), game))
        .collect()
}

pub fn scan_profile_folder(cache: &Path, game: Version) -> Vec<ScannedMod> {
    let dir = cache.join("mods");
    let mut out: Vec<ScannedMod> = subfolders(&dir)
        .into_iter()
        .filter(|n| {
            n != crate::probe::ID && n != crate::meter::ID && !crate::links::is_link(&dir.join(n))
        })
        .map(|n| resolve(&dir.join(&n), Source::Local, format!("cache:{n}"), game))
        .collect();
    let stage = cache.join("Workshop");
    for item in subfolders(&stage).iter().filter(|i| *i != "ModTemplate") {
        let mods = stage.join(item).join("Contents").join("mods");
        let prefix = format!("{STAGED}{item}/");
        out.extend(scan_folder(&mods, Source::Local, &prefix, game));
    }
    out
}

pub const STAGED: &str = "stage:";

pub fn scan_workshop(content: &Path, game: Version) -> Vec<ScannedMod> {
    scan_workshop_reusing(content, game, &[], &|_| false)
}

pub fn scan_workshop_reusing(
    content: &Path,
    game: Version,
    old: &[ScannedMod],
    keep: &dyn Fn(u64) -> bool,
) -> Vec<ScannedMod> {
    let items: Vec<(u64, Vec<ScannedMod>)> = subfolders(content)
        .into_iter()
        .filter_map(|item| item.parse::<u64>().ok())
        .map(|id| {
            let before: Vec<ScannedMod> = if keep(id) {
                old.iter()
                    .filter(|m| m.source == Source::Workshop { id })
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            (id, before)
        })
        .collect();
    let read: std::sync::Mutex<BTreeMap<u64, Vec<ScannedMod>>> = Default::default();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads() {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((id, before)) = items.get(i) else {
                        break;
                    };
                    if !before.is_empty() {
                        continue;
                    }
                    let mods = scan_item(content, *id, game);
                    if let Ok(mut g) = read.lock() {
                        g.insert(*id, mods);
                    }
                }
            });
        }
    });
    let mut read = read.into_inner().unwrap_or_default();
    let mut out = Vec::new();
    for (id, before) in items {
        if before.is_empty() {
            out.extend(read.remove(&id).unwrap_or_default());
        } else {
            out.extend(before);
        }
    }
    out
}

fn scan_item(content: &Path, id: u64, game: Version) -> Vec<ScannedMod> {
    scan_folder(
        &content.join(id.to_string()).join("mods"),
        Source::Workshop { id },
        &format!("ws:{id}/"),
        game,
    )
}
