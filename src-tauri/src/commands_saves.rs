use std::collections::BTreeMap;

use base64::Engine;
use pzmm_core::save_copies::{self, CopyInfo, CopyMod, Place, Save, Seen};

use super::*;

const BUSY: &str = "ya se está copiando o recuperando una partida";
const GAME_OPEN: &str = "cierra el juego para copiar o recuperar partidas";
const OPENED: &str = "se canceló la copia porque se abrió el juego";
const WATCH: Duration = Duration::from_secs(5);

static JOB: Mutex<Option<Job>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(true);
static SEEN: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, PartialEq)]
enum Job {
    Copying,
    Restoring,
}

struct Working;
impl Drop for Working {
    fn drop(&mut self) {
        *lock(&JOB) = None;
    }
}

fn begin(job: Job) -> R<Working> {
    let mut j = lock(&JOB);
    if j.is_some() {
        return Err(BUSY.into());
    }
    CANCEL.store(false, Ordering::SeqCst);
    *j = Some(job);
    Ok(Working)
}

pub(crate) fn make_way() -> R<()> {
    let start = Instant::now();
    loop {
        match *lock(&JOB) {
            None => return Ok(()),
            Some(Job::Restoring) => {
                return Err("espera a que termine de recuperarse la partida".into());
            }
            Some(Job::Copying) => {}
        }
        if start.elapsed() > Duration::from_secs(30) {
            return Err("la copia de la partida tarda en pararse: inténtalo otra vez".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Clone, serde::Serialize)]
struct Progress {
    key: String,
    phase: Phase,
}

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Phase {
    Copying { done: u64, total: u64 },
    Restoring { done: u64, total: u64 },
    Ended { error: Option<String> },
}

fn tell(app: &AppHandle, key: &str, phase: Phase) {
    let _ = app.emit(
        "save-copy",
        Progress {
            key: key.into(),
            phase,
        },
    );
}

fn root() -> R<PathBuf> {
    let r = store()?.root.with_file_name("copias-partidas");
    std::fs::create_dir_all(&r).map_err(err)?;
    Ok(r)
}

struct Folder {
    place: Place,
    name: Option<String>,
    cache: PathBuf,
}

fn folders(e: &AppState) -> R<Vec<Folder>> {
    let mut out: Vec<Folder> = game::user_folder_of(game(e).ok().as_ref())
        .map(|cache| Folder {
            place: Place::Game,
            name: None,
            cache,
        })
        .into_iter()
        .collect();
    let a = store()?;
    out.extend(a.list().into_iter().filter_map(|p| folder_with(&a, p)));
    Ok(out)
}

fn folder_with(a: &ProfileStore, p: Profile) -> Option<Folder> {
    let dir = a.folder(&p.id);
    if dir.join(WITHOUT_FILE).exists() || dir.join(BISECT_FILE).exists() {
        return None;
    }
    Some(Folder {
        cache: a.cache(&p.id),
        place: Place::Profile(p.id),
        name: Some(p.name),
    })
}

fn all_saves(e: &AppState) -> R<Vec<Save>> {
    Ok(folders(e)?
        .into_iter()
        .flat_map(|f| save_copies::saves(&f.cache, f.place))
        .collect())
}

fn folder_of(e: &AppState, place: &Place) -> R<Option<Folder>> {
    match place {
        Place::Game => Ok(
            game::user_folder_of(game(e).ok().as_ref()).map(|cache| Folder {
                place: Place::Game,
                name: None,
                cache,
            }),
        ),
        Place::Profile(id) => {
            let a = store()?;
            Ok(a.load(id).ok().and_then(|p| folder_with(&a, p)))
        }
    }
}

fn save_of(e: &AppState, key: &str) -> R<Save> {
    save_copies::split_key(key)
        .and_then(|(place, mode, name)| {
            let f = folder_of(e, &place).ok()??;
            save_copies::save_at(&f.cache, place, &mode, &name)
        })
        .ok_or_else(|| "la partida ya no está".to_string())
}

fn installed(e: &AppState, place: &Place) -> Option<BTreeMap<String, u64>> {
    let j = game(e).ok()?;
    let mods = match place {
        Place::Game => visible_mods(e, false),
        Place::Profile(id) => profile_mods(e, id),
    }
    .ok()?;
    let workshop = j
        .library
        .as_ref()
        .and_then(|b| steam::read_workshop_state(b, PZ_APP_ID).ok());
    let mut out = BTreeMap::new();
    for m in mods.iter() {
        if let (Some(id), Some(stamp)) = (m.id(), mod_stamp(m, workshop.as_ref())) {
            out.entry(pzmm_core::modinfo::normalize_id(id))
                .or_insert(stamp);
        }
    }
    Some(out)
}

enum Outcome {
    Done,
    Failed,
    Stopped,
}

fn mark(root: &std::path::Path, save: &Save) -> R<()> {
    let _g = lock(&SEEN);
    if let Some(mut seen) = Seen::read(root) {
        seen.mark(save);
        seen.write(root).map_err(err)?;
    }
    Ok(())
}

fn run_pending(
    root: &std::path::Path,
    all: &[Save],
    auto: bool,
    copy: &mut dyn FnMut(&Save) -> Outcome,
) -> R<()> {
    let played = {
        let _g = lock(&SEEN);
        match Seen::read(root) {
            Some(seen) => seen.changed(all),
            None => {
                Seen::baseline(all).write(root).map_err(err)?;
                return Ok(());
            }
        }
    };
    for s in &played {
        if auto && matches!(copy(s), Outcome::Stopped) {
            break;
        }
        mark(root, s)?;
    }
    Ok(())
}

pub(crate) fn watch_saves(app: &AppHandle) {
    if let Ok(r) = root() {
        save_copies::clean_leftovers(&r);
    }
    loop {
        std::thread::sleep(WATCH);
        let e = app.state::<AppState>();
        if game_open(&e) {
            PENDING.store(true, Ordering::SeqCst);
            continue;
        }
        if !PENDING.swap(false, Ordering::SeqCst) {
            continue;
        }
        let auto = lock(&e.settings).save_copies;
        let r = all_saves(&e).and_then(|all| {
            run_pending(&root()?, &all, auto, &mut |s| match copy(app, s) {
                Ok(true) => Outcome::Done,
                Ok(false) => Outcome::Failed,
                Err(x) if [BUSY, GAME_OPEN, OPENED].contains(&x.as_str()) => {
                    PENDING.store(true, Ordering::SeqCst);
                    Outcome::Stopped
                }
                Err(x) => {
                    logging::error(&format!("save copy of {}: {x}", s.key()));
                    tell(app, &s.key(), Phase::Ended { error: Some(x) });
                    Outcome::Failed
                }
            })
        });
        if let Err(x) = r {
            logging::error(&format!("save copies: {x}"));
        }
    }
}

fn copy(app: &AppHandle, save: &Save) -> R<bool> {
    let e = app.state::<AppState>();
    let _working = begin(Job::Copying)?;
    if game_open(&e) {
        return Err(GAME_OPEN.into());
    }
    let root = root()?;
    let total = pzmm_core::trial::folder_size(&save.dir);
    if !enough_space(&root, total) {
        return Err("no hay sitio en el disco para copiar la partida".into());
    }
    let key = save.key();
    tell(app, &key, Phase::Copying { done: 0, total });
    let made = copy_now(app, &e, &root, save, total);
    tell(app, &key, Phase::Ended { error: None });
    let made = made?;
    if made {
        let keep = usize::from(lock(&e.settings).save_copies_keep);
        delete_extra(&root, &key, keep);
    }
    Ok(made)
}

fn copy_now(
    app: &AppHandle,
    e: &AppState,
    root: &std::path::Path,
    save: &Save,
    total: u64,
) -> R<bool> {
    let list = pzmm_core::mod_list::ModList::read_file(&save.dir.join("mods.txt")).ok();
    let mods = list.map(|l| {
        let now = installed(e, &save.place).unwrap_or_default();
        l.mods
            .iter()
            .map(|m| pzmm_core::modinfo::normalize_id(m))
            .map(|id| CopyMod {
                stamp: now.get(&id).copied(),
                id,
            })
            .collect()
    });
    let version = game(e).ok().and_then(|j| Some(j.version?.text()));
    let (mut told, mut looked, mut opened) = (Instant::now(), Instant::now(), false);
    let made = save_copies::create(root, save, version, mods, &mut |done| {
        if told.elapsed() >= Duration::from_millis(100) {
            told = Instant::now();
            tell(app, &save.key(), Phase::Copying { done, total });
        }
        if looked.elapsed() >= Duration::from_secs(1) {
            looked = Instant::now();
            opened = game_open(e);
        }
        opened |= starting_profile().is_some();
        !opened && !CANCEL.load(Ordering::SeqCst)
    })
    .map_err(err)?;
    if made.is_none() && opened {
        return Err(OPENED.into());
    }
    Ok(made.is_some())
}

fn delete_extra(root: &std::path::Path, key: &str, keep: usize) {
    let mut of_save = save_copies::list(root);
    of_save.retain(|c| c.key() == key);
    for id in save_copies::extra(&of_save, keep) {
        for f in save_copies::files_of(root, &id).unwrap_or_default() {
            if let Err(e) = std::fs::remove_file(&f) {
                logging::error(&format!("old save copy {}: {e}", f.display()));
            }
        }
    }
}

#[derive(serde::Serialize)]
pub(crate) struct PlaceView {
    place: String,
    name: Option<String>,
    gone: bool,
    saves: Vec<SaveView>,
}

#[derive(serde::Serialize)]
struct SaveView {
    key: String,
    mode: String,
    name: String,
    changed: Option<u64>,
    copies: Vec<CopyView>,
}

#[derive(serde::Serialize)]
struct CopyView {
    id: String,
    made: u64,
    bytes: u64,
    game: Option<String>,
    mods: Option<usize>,
    pinned: bool,
    damaged: bool,
}

fn view(folders: Vec<Folder>, copies: Vec<CopyInfo>) -> Vec<PlaceView> {
    let mut by_save: BTreeMap<String, Vec<CopyInfo>> = BTreeMap::new();
    for c in copies {
        by_save.entry(c.key()).or_default().push(c);
    }
    let shown = |v: Vec<CopyInfo>| -> Vec<CopyView> {
        v.into_iter()
            .map(|c| CopyView {
                id: c.id,
                made: c.made,
                bytes: c.bytes,
                game: c.game,
                mods: c.mods.map(|m| m.len()),
                pinned: c.pinned,
                damaged: c.damaged,
            })
            .collect()
    };
    let mut out: Vec<PlaceView> = folders
        .into_iter()
        .map(|f| PlaceView {
            place: f.place.folder(),
            name: f.name,
            gone: false,
            saves: save_copies::saves(&f.cache, f.place)
                .into_iter()
                .map(|s| SaveView {
                    copies: shown(by_save.remove(&s.key()).unwrap_or_default()),
                    key: s.key(),
                    mode: s.mode,
                    name: s.name,
                    changed: Some(s.changed),
                })
                .collect(),
        })
        .collect();
    for (key, copies) in by_save {
        let (place, mode, name) = (
            copies[0].place.clone(),
            copies[0].mode.clone(),
            copies[0].name.clone(),
        );
        let folder = place.folder();
        let k = out.iter().position(|p| p.place == folder);
        let k = k.unwrap_or_else(|| {
            out.push(PlaceView {
                place: folder,
                name: match place {
                    Place::Profile(id) => Some(id),
                    Place::Game => None,
                },
                gone: true,
                saves: Vec::new(),
            });
            out.len() - 1
        });
        out[k].saves.push(SaveView {
            key,
            mode,
            name,
            changed: None,
            copies: shown(copies),
        });
    }
    out
}

#[tauri::command]
pub(crate) async fn save_copies_view(app: AppHandle) -> R<Vec<PlaceView>> {
    in_thread(move || {
        let e = app.state::<AppState>();
        Ok(view(folders(&e)?, save_copies::list(&root()?)))
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_copy_now(app: AppHandle, key: String) -> R<bool> {
    in_thread(move || {
        let save = save_of(&app.state::<AppState>(), &key)?;
        let made = copy(&app, &save)?;
        if made {
            mark(&root()?, &save)?;
        }
        Ok(made)
    })
    .await
}

#[tauri::command]
pub(crate) fn save_copy_cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

#[tauri::command(async)]
pub(crate) fn save_copy_pin(id: String, on: bool) -> R<()> {
    save_copies::pin(&root()?, &id, on).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn save_copy_delete(id: String) -> R<()> {
    trash::delete_all(save_copies::files_of(&root()?, &id).map_err(err)?).map_err(err)
}

#[derive(serde::Serialize)]
pub(crate) struct RestoreInfo {
    folder: Option<String>,
    writes_game_folder: bool,
    enough_space: bool,
    updated: Vec<String>,
    missing: Vec<String>,
}

fn target_of(e: &AppState, copy: &CopyInfo, target: Option<&str>) -> R<Option<Folder>> {
    let place = match target {
        Some(t) => Place::of(t).ok_or("no existe ese perfil")?,
        None => copy.place.clone(),
    };
    folder_of(e, &place)
}

#[tauri::command]
pub(crate) async fn save_copy_check(
    app: AppHandle,
    id: String,
    target: Option<String>,
) -> R<RestoreInfo> {
    in_thread(move || {
        let e = app.state::<AppState>();
        let root = root()?;
        let copy = save_copies::find(&root, &id).map_err(err)?;
        let folder = target_of(&e, &copy, target.as_deref())?;
        let size = save_copies::restored_size(&root, &id).map_err(err)?;
        let place = folder.as_ref().map_or(&Place::Game, |f| &f.place);
        let mods = installed(&e, place)
            .map(|now| save_copies::mod_changes(&copy, &now))
            .unwrap_or_default();
        Ok(RestoreInfo {
            writes_game_folder: folder.as_ref().is_some_and(|f| f.place == Place::Game),
            enough_space: folder.as_ref().is_none_or(|f| enough_space(&f.cache, size)),
            folder: folder.map(|f| {
                let dir = f.cache.join("Saves").join(&copy.mode);
                dir.display().to_string()
            }),
            updated: mods.updated,
            missing: mods.missing,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_copy_restore(
    app: AppHandle,
    id: String,
    target: Option<String>,
    label: String,
) -> R<Option<String>> {
    in_thread(move || {
        let e = app.state::<AppState>();
        let _working = begin(Job::Restoring)?;
        if game_open(&e) {
            return Err(GAME_OPEN.into());
        }
        let root = root()?;
        let copy = save_copies::find(&root, &id).map_err(err)?;
        let to = target_of(&e, &copy, target.as_deref())?
            .ok_or("elige dónde recuperar la partida: su perfil ya no existe")?;
        let total = save_copies::restored_size(&root, &id).map_err(err)?;
        if !enough_space(&to.cache, total) {
            return Err("no hay sitio en el disco para recuperar la partida".into());
        }
        let key = copy.key();
        tell(&app, &key, Phase::Restoring { done: 0, total });
        let mut told = Instant::now();
        let r = save_copies::restore(&root, &id, &to.cache, &label, &mut |done| {
            if told.elapsed() >= Duration::from_millis(100) {
                told = Instant::now();
                tell(&app, &key, Phase::Restoring { done, total });
            }
            !CANCEL.load(Ordering::SeqCst)
        });
        tell(&app, &key, Phase::Ended { error: None });
        let Some(dir) = r.map_err(err)? else {
            return Ok(None);
        };
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        if let Some(s) = save_copies::save_at(&to.cache, to.place, &copy.mode, &name)
            && let Err(x) = mark(&root, &s)
        {
            logging::error(&format!("restored save not noted: {x}"));
        }
        Ok(Some(name.into_owned()))
    })
    .await
}

fn picture(bytes: Vec<u8>) -> String {
    let b = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:image/png;base64,{b}")
}

#[tauri::command]
pub(crate) async fn save_thumb(app: AppHandle, key: String) -> R<Option<String>> {
    in_thread(move || {
        if let Ok(s) = save_of(&app.state::<AppState>(), &key) {
            return Ok(std::fs::read(s.dir.join(save_copies::THUMB))
                .ok()
                .map(picture));
        }
        let root = root()?;
        let copy = save_copies::copies_of(&root, &key).into_iter().next();
        Ok(copy
            .and_then(|c| save_copies::thumb(&root, &c.id))
            .map(picture))
    })
    .await
}
