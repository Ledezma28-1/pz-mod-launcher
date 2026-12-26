use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::long;
use crate::profiles::write_atomic;
use crate::system::{now, timestamp};
use crate::{CoreResult, Error};

const SEEN: &str = "vistas.json";
pub const THUMB: &str = "thumb.png";
const HALF: &str = "pzmm-recuperando";
const MARK: &str = "_copia_";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Game,
    Profile(String),
}

impl Place {
    pub fn folder(&self) -> String {
        match self {
            Place::Game => "juego".into(),
            Place::Profile(id) => format!("perfil-{id}"),
        }
    }

    pub fn of(folder: &str) -> Option<Place> {
        match folder.strip_prefix("perfil-") {
            Some(id) => Some(Place::Profile(id.into())),
            None => (folder == "juego").then_some(Place::Game),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Save {
    pub place: Place,
    pub mode: String,
    pub name: String,
    pub dir: PathBuf,
    pub changed: u64,
}

impl Save {
    pub fn key(&self) -> String {
        key(&self.place, &self.mode, &self.name)
    }
}

pub fn split_key(key: &str) -> Option<(Place, String, String)> {
    let parts: Vec<&str> = key.split('/').collect();
    let bad = |p: &&str| p.is_empty() || p.trim_matches('.').is_empty() || p.contains(['\\', ':']);
    match parts[..] {
        [place, mode, name] if !parts.iter().any(bad) => {
            Some((Place::of(place)?, mode.into(), name.into()))
        }
        _ => None,
    }
}

pub fn save_at(cache: &Path, place: Place, mode: &str, name: &str) -> Option<Save> {
    let dir = cache.join("Saves").join(mode).join(name);
    dir.is_dir().then(|| Save {
        place,
        mode: mode.into(),
        name: name.into(),
        changed: changed_at(&dir),
        dir,
    })
}

fn key(place: &Place, mode: &str, name: &str) -> String {
    format!("{}/{mode}/{name}", place.folder())
}

fn seconds(m: &fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

pub fn changed_at(dir: &Path) -> u64 {
    let files = fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter_map(|e| e.metadata().ok().filter(fs::Metadata::is_file))
        .chain(fs::metadata(dir).ok())
        .map(|m| seconds(&m))
        .max()
        .unwrap_or(0)
}

fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().to_string(), e.path()))
        .collect()
}

pub fn saves(cache: &Path, place: Place) -> Vec<Save> {
    let mut out: Vec<Save> = folders(&cache.join("Saves"))
        .into_iter()
        .filter(|(mode, _)| !mode.eq_ignore_ascii_case("Multiplayer"))
        .flat_map(|(mode, dir)| folders(&dir).into_iter().map(move |s| (mode.clone(), s)))
        .map(|(mode, (name, dir))| Save {
            place: place.clone(),
            mode,
            name,
            changed: changed_at(&dir),
            dir,
        })
        .collect();
    out.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.name.cmp(&b.name)));
    out
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen(BTreeMap<String, u64>);

impl Seen {
    pub fn baseline(saves: &[Save]) -> Seen {
        Seen(saves.iter().map(|s| (s.key(), s.changed)).collect())
    }

    pub fn read(root: &Path) -> Option<Seen> {
        serde_json::from_str(&fs::read_to_string(root.join(SEEN)).ok()?).ok()
    }

    pub fn write(&self, root: &Path) -> CoreResult<()> {
        fs::create_dir_all(root).map_err(Error::io(root))?;
        let text = serde_json::to_string(self).expect("a map of dates serializes");
        write_atomic(&root.join(SEEN), &text)
    }

    pub fn changed(&self, saves: &[Save]) -> Vec<Save> {
        saves
            .iter()
            .filter(|s| self.0.get(&s.key()) != Some(&s.changed))
            .cloned()
            .collect()
    }

    pub fn mark(&mut self, save: &Save) {
        self.0.insert(save.key(), save.changed);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CopyMod {
    pub id: String,
    #[serde(rename = "version")]
    pub stamp: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct Data {
    #[serde(rename = "hecha")]
    made: u64,
    #[serde(rename = "partida_cambio")]
    changed: u64,
    #[serde(rename = "tamaño")]
    bytes: u64,
    #[serde(rename = "juego")]
    game: Option<String>,
    mods: Option<Vec<CopyMod>>,
    #[serde(rename = "fijada", default)]
    pinned: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CopyInfo {
    pub id: String,
    pub place: Place,
    pub mode: String,
    pub name: String,
    pub made: u64,
    pub changed: u64,
    pub bytes: u64,
    pub game: Option<String>,
    pub mods: Option<Vec<CopyMod>>,
    pub pinned: bool,
    pub damaged: bool,
}

impl CopyInfo {
    pub fn key(&self) -> String {
        key(&self.place, &self.mode, &self.name)
    }
}

fn file(root: &Path, id: &str, extension: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    p.extend(id.split('/'));
    p.with_extension(extension)
}

fn read_copy(root: &Path, id: String, place: Place, mode: &str, name: &str) -> CopyInfo {
    let zip = fs::metadata(file(root, &id, "zip"));
    let data = fs::read_to_string(file(root, &id, "json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Data>(&t).ok());
    let size = zip.as_ref().map_or(0, fs::Metadata::len);
    let (mode, name) = (mode.to_string(), name.to_string());
    match data {
        Some(d) => CopyInfo {
            damaged: zip.is_err() || size != d.bytes,
            id,
            place,
            mode,
            name,
            made: d.made,
            changed: d.changed,
            bytes: size,
            game: d.game,
            mods: d.mods,
            pinned: d.pinned,
        },
        None => CopyInfo {
            damaged: true,
            id,
            place,
            mode,
            name,
            made: zip.as_ref().map_or(0, seconds),
            changed: 0,
            bytes: size,
            game: None,
            mods: None,
            pinned: false,
        },
    }
}

pub fn list(root: &Path) -> Vec<CopyInfo> {
    let mut out = Vec::new();
    for (place_name, dir) in folders(root) {
        let Some(place) = Place::of(&place_name) else {
            continue;
        };
        for (mode, dir) in folders(&dir) {
            for (name, dir) in folders(&dir) {
                out.extend(read_copies(root, &dir, &place, &mode, &name));
            }
        }
    }
    newest_first(&mut out);
    out
}

fn newest_first(v: &mut [CopyInfo]) {
    v.sort_by(|a, b| b.made.cmp(&a.made).then_with(|| b.id.cmp(&a.id)));
}

fn read_copies(root: &Path, dir: &Path, place: &Place, mode: &str, name: &str) -> Vec<CopyInfo> {
    let mut ids: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "zip" || x == "json"))
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().to_string()))
        .collect();
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .map(|stem| {
            let id = format!("{}/{stem}", key(place, mode, name));
            read_copy(root, id, place.clone(), mode, name)
        })
        .collect()
}

pub fn copies_of(root: &Path, save: &str) -> Vec<CopyInfo> {
    let Some((place, mode, name)) = split_key(save) else {
        return Vec::new();
    };
    let dir = root.join(place.folder()).join(&mode).join(&name);
    let mut out = read_copies(root, &dir, &place, &mode, &name);
    newest_first(&mut out);
    out
}

pub fn find(root: &Path, id: &str) -> CoreResult<CopyInfo> {
    let save = id.rsplit_once('/').map_or("", |(save, _)| save);
    copies_of(root, save)
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| Error::NotFound(format!("la copia {id}")))
}

pub fn thumb(root: &Path, id: &str) -> Option<Vec<u8>> {
    let c = find(root, id).ok()?;
    fs::read(file(root, &c.id, "png")).ok()
}

pub fn pin(root: &Path, id: &str, on: bool) -> CoreResult<()> {
    let c = find(root, id)?;
    let path = file(root, &c.id, "json");
    let text = fs::read_to_string(&path).map_err(Error::io(&path))?;
    let json = |source| Error::Json {
        path: path.clone(),
        source,
    };
    let mut d: Data = serde_json::from_str(&text).map_err(json)?;
    d.pinned = on;
    write_atomic(&path, &serde_json::to_string_pretty(&d).map_err(json)?)
}

pub fn extra(copies: &[CopyInfo], keep: usize) -> Vec<String> {
    let mut v: Vec<&CopyInfo> = copies.iter().filter(|c| !c.pinned && !c.damaged).collect();
    v.sort_by(|a, b| b.made.cmp(&a.made).then_with(|| b.id.cmp(&a.id)));
    v.into_iter().skip(keep).map(|c| c.id.clone()).collect()
}

pub fn files_of(root: &Path, id: &str) -> CoreResult<Vec<PathBuf>> {
    let c = find(root, id)?;
    Ok(["zip", "json", "png"]
        .map(|x| file(root, &c.id, x))
        .into_iter()
        .filter(|p| p.is_file())
        .collect())
}

pub fn restored_size(root: &Path, id: &str) -> CoreResult<u64> {
    let c = find(root, id)?;
    let size = open_zip(&file(root, &c.id, "zip"))?.decompressed_size();
    Ok(size.map_or(c.bytes, |n| u64::try_from(n).unwrap_or(u64::MAX)))
}

pub fn clean_leftovers(root: &Path) {
    for e in walkdir::WalkDir::new(root).into_iter().flatten() {
        if e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "tmp") {
            let _ = fs::remove_file(e.path());
        }
    }
}

pub fn clean_half_restored(cache: &Path) {
    let half = cache.join(HALF);
    if half.is_dir() {
        let _ = fs::remove_dir_all(long(&half));
    }
}

fn zip_error(path: &Path) -> impl Fn(zip::result::ZipError) -> Error + '_ {
    move |source| Error::Zip {
        path: path.to_path_buf(),
        source,
    }
}

fn walk_error(e: walkdir::Error) -> Error {
    let path = e.path().map(Path::to_path_buf).unwrap_or_default();
    Error::Io {
        path,
        source: e.into(),
    }
}

pub fn create(
    root: &Path,
    save: &Save,
    game: Option<String>,
    mods: Option<Vec<CopyMod>>,
    on: &mut dyn FnMut(u64) -> bool,
) -> CoreResult<Option<CopyInfo>> {
    let made = now();
    let folder = file(root, &format!("{}/x", save.key()), "tmp");
    let folder = folder.parent().unwrap_or(root).to_path_buf();
    fs::create_dir_all(&folder).map_err(Error::io(&folder))?;
    let date = timestamp(made);
    let id = (1..)
        .map(|n| match n {
            1 => format!("{}/{date}", save.key()),
            n => format!("{}/{date}-{n}", save.key()),
        })
        .find(|id| !file(root, id, "zip").exists() && !file(root, id, "json").exists())
        .expect("some number is free");
    let tmp = file(root, &id, "tmp");
    let whole = write_zip(&save.dir, &tmp, on);
    if !matches!(whole, Ok(true)) {
        let _ = fs::remove_file(&tmp);
        return whole.map(|_| None);
    }
    let bytes = fs::metadata(&tmp).map_err(Error::io(&tmp))?.len();
    let data = Data {
        made,
        changed: save.changed,
        bytes,
        game,
        mods,
        pinned: false,
    };
    let _ = fs::copy(save.dir.join(THUMB), file(root, &id, "png"));
    let zip = file(root, &id, "zip");
    fs::rename(&tmp, &zip).map_err(Error::io(&zip))?;
    let json = serde_json::to_string_pretty(&data).expect("the data of a copy serializes");
    write_atomic(&file(root, &id, "json"), &json)?;
    find(root, &id).map(Some)
}

fn write_zip(dir: &Path, target: &Path, on: &mut dyn FnMut(u64) -> bool) -> CoreResult<bool> {
    let bad = zip_error(target);
    let out = fs::File::create(long(target)).map_err(Error::io(target))?;
    let mut z = zip::ZipWriter::new(io::BufWriter::new(out));
    let options = zip::write::SimpleFileOptions::default().compression_level(Some(1));
    let (mut done, mut entries) = (0, 0);
    let dir = long(dir);
    for e in walkdir::WalkDir::new(&dir).min_depth(1).sort_by_file_name() {
        let e = e.map_err(walk_error)?;
        let rel = e
            .path()
            .strip_prefix(&dir)
            .expect("inside the walked folder");
        let rel = rel.to_string_lossy().replace('\\', "/");
        if e.file_type().is_dir() {
            z.add_directory(rel, options).map_err(&bad)?;
        } else if e.file_type().is_file() {
            let mut f = fs::File::open(e.path()).map_err(Error::io(e.path()))?;
            let size = f.metadata().map_err(Error::io(e.path()))?.len();
            z.start_file(rel, options.large_file(size >= u64::from(u32::MAX)))
                .map_err(&bad)?;
            done += io::copy(&mut f, &mut z).map_err(Error::io(e.path()))?;
            drop(f);
            if !on(done) {
                return Ok(false);
            }
        } else {
            continue;
        }
        entries += 1;
    }
    let out = z.finish().map_err(&bad)?;
    let out = out.into_inner().map_err(|e| Error::Io {
        path: target.to_path_buf(),
        source: e.into_error(),
    })?;
    out.sync_all().map_err(Error::io(target))?;
    drop(out);

    let mut back = open_zip(target)?;
    if back.len() != entries {
        return Err(Error::Backup(
            "la copia de la partida quedó incompleta".into(),
        ));
    }
    for k in 0..back.len() {
        let mut f = back.by_index(k).map_err(&bad)?;
        io::copy(&mut f, &mut io::sink()).map_err(Error::io(target))?;
        if !on(done) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn open_zip(path: &Path) -> CoreResult<zip::ZipArchive<io::BufReader<fs::File>>> {
    let f = fs::File::open(long(path)).map_err(Error::io(path))?;
    zip::ZipArchive::new(io::BufReader::new(f)).map_err(zip_error(path))
}

fn original_name(name: &str) -> &str {
    match name.split_once(MARK) {
        Some((first, rest))
            if !first.is_empty()
                && rest.chars().all(|c| c.is_ascii_digit() || "-_".contains(c)) =>
        {
            first
        }
        _ => name,
    }
}

pub fn restore(
    root: &Path,
    id: &str,
    cache: &Path,
    label: &str,
    on: &mut dyn FnMut(u64) -> bool,
) -> CoreResult<Option<PathBuf>> {
    let copy = find(root, id)?;
    if copy.damaged {
        return Err(Error::Backup("la copia de la partida está dañada".into()));
    }
    if label.is_empty()
        || !label
            .chars()
            .all(|c| c.is_ascii_digit() || "-_".contains(c))
    {
        return Err(Error::Backup("fecha de la copia no válida".into()));
    }
    let tmp = cache.join(HALF);
    let whole = extract(&file(root, &copy.id, "zip"), &tmp, on);
    let moved = whole.and_then(|whole| {
        if !whole {
            return Ok(None);
        }
        let mode = cache.join("Saves").join(&copy.mode);
        fs::create_dir_all(&mode).map_err(Error::io(&mode))?;
        let base = format!("{}{MARK}{label}", original_name(&copy.name));
        let target = (1..)
            .map(|n| match n {
                1 => mode.join(&base),
                n => mode.join(format!("{base}_{n}")),
            })
            .find(|p| !p.exists())
            .expect("some number is free");
        fs::rename(&tmp, &target).map_err(Error::io(&target))?;
        Ok(Some(target))
    });
    if !matches!(moved, Ok(Some(_))) {
        let _ = fs::remove_dir_all(long(&tmp));
    }
    moved
}

fn extract(zip: &Path, to: &Path, on: &mut dyn FnMut(u64) -> bool) -> CoreResult<bool> {
    let bad = zip_error(zip);
    let mut z = open_zip(zip)?;
    let _ = fs::remove_dir_all(long(to));
    fs::create_dir_all(long(to)).map_err(Error::io(to))?;
    let mut done = 0;
    for k in 0..z.len() {
        let mut f = z.by_index(k).map_err(&bad)?;
        let Some(rel) = f.enclosed_name() else {
            return Err(Error::Backup("la copia de la partida está dañada".into()));
        };
        let target = long(&to.join(rel));
        if f.is_dir() {
            fs::create_dir_all(&target).map_err(Error::io(&target))?;
            continue;
        }
        if let Some(d) = target.parent() {
            fs::create_dir_all(d).map_err(Error::io(d))?;
        }
        let mut out = fs::File::create(&target).map_err(Error::io(&target))?;
        done += io::copy(&mut f, &mut out).map_err(Error::io(&target))?;
        if !on(done) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ModChanges {
    pub updated: Vec<String>,
    pub missing: Vec<String>,
}

pub fn mod_changes(copy: &CopyInfo, now: &BTreeMap<String, u64>) -> ModChanges {
    let mut out = ModChanges::default();
    for m in copy.mods.iter().flatten() {
        let Some(before) = m.stamp else { continue };
        match now.get(&m.id) {
            None => out.missing.push(m.id.clone()),
            Some(s) if *s != before => out.updated.push(m.id.clone()),
            Some(_) => {}
        }
    }
    out
}
