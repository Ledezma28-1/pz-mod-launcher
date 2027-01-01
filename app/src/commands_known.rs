use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use pzmm_core::conflicts::Known;
use pzmm_core::fine::{self, Fine};
use pzmm_core::memory::{self, Advice};
use pzmm_core::workshop_status::{self, Status};
use serde::{Deserialize, Serialize};

use super::*;
use pzmm_core::conflicts::ProfileEntry;

const DAY: u64 = 24 * 3600;
const REST: Duration = Duration::from_secs(3600);

fn fine_file() -> R<PathBuf> {
    app_data("dados-por-buenos.json")
}

fn status_file() -> R<PathBuf> {
    app_data("estado-workshop.json")
}

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    items: BTreeMap<u64, (u64, Status)>,
}

fn seen() -> Seen {
    status_file()
        .ok()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub(crate) fn known(e: &AppState, j: &Game, p: &Profile, resolved: &[ProfileEntry]) -> Known {
    let asks = lock(&e.settings).workshop_status;
    Known {
        memory: memory_advice(p, resolved),
        xmx: p.launch.xmx.clone(),
        workshop: if asks {
            seen().items.into_iter().map(|(k, v)| (k, v.1)).collect()
        } else {
            BTreeMap::new()
        },
        updated: j
            .library
            .as_ref()
            .and_then(|b| steam::read_workshop_state(b, PZ_APP_ID).ok())
            .map(|w| w.items.iter().map(|(id, i)| (*id, i.updated)).collect())
            .unwrap_or_default(),
        fine: fine_file().map(|f| fine::read(&f)).unwrap_or_default(),
    }
}

fn memory_advice(p: &Profile, resolved: &[ProfileEntry]) -> Option<Advice> {
    let ram = pzmm_core::platform::total_memory()?;
    let active: Vec<&ScannedMod> = resolved
        .iter()
        .filter(|x| x.enabled)
        .filter_map(|x| x.found)
        .collect();
    let maps = active.iter().any(|m| !m.maps().is_empty());
    let measured = store()
        .ok()
        .and_then(|a| pzmm_core::measurements::heap_peak(&a.folder(&p.id), active.len()));
    memory::advise(ram, active.len(), maps, measured)
}

pub fn mod_fine(app: App, f: Fine, on: bool) -> R<Option<Fine>> {
    let before = fine::set(&fine_file()?, f, on).map_err(err)?;
    lock(&app.state().counts).clear();
    Ok(before)
}

pub(crate) fn ask_status(app: &App, resolved: &[ProfileEntry]) {
    static ASKING: AtomicBool = AtomicBool::new(false);
    static FAILED: Mutex<Option<Instant>> = Mutex::new(None);
    if !lock(&app.state().settings).workshop_status
        || lock(&FAILED).is_some_and(|t| t.elapsed() < REST)
    {
        return;
    }
    let (now, known) = (unix_now(), seen());
    let mut ids: Vec<u64> = resolved
        .iter()
        .filter(|x| x.enabled)
        .filter_map(|x| match x.found?.source {
            mods::Source::Workshop { id } => Some(id),
            _ => None,
        })
        .filter(|id| {
            known
                .items
                .get(id)
                .is_none_or(|(at, _)| *at > now || now - at > DAY)
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        match status_of(&ids) {
            Ok(got) => {
                let mut all = seen();
                let mut changed = false;
                for (id, s) in got {
                    let before = all.items.insert(id, (now, s.clone()));
                    changed |= before.map(|b| b.1).unwrap_or_default() != s;
                }
                let saved = status_file().and_then(|f| {
                    let json = serde_json::to_string(&all).map_err(err)?;
                    pzmm_core::profiles::write_atomic(&f, &json).map_err(err)
                });
                if let Err(e) = saved {
                    logging::error(&format!("workshop status: {e}"));
                    *lock(&FAILED) = Some(Instant::now());
                } else if changed {
                    lock(&app.state().counts).clear();
                    app.tell(Event::ModsChanged);
                }
            }
            Err(e) => {
                logging::info(&format!("workshop status: {e}"));
                *lock(&FAILED) = Some(Instant::now());
            }
        }
        ASKING.store(false, Ordering::SeqCst);
    });
}

fn status_of(ids: &[u64]) -> Result<BTreeMap<u64, Status>, String> {
    let mut out: BTreeMap<u64, Status> = BTreeMap::new();
    for some in ids.chunks(workshop_status::AT_ONCE) {
        let answer = pzmm_core::platform::https_post(
            workshop_status::URL,
            &workshop_status::form(some),
            workshop_status::MAX_ANSWER,
        )?;
        let got = workshop_status::read(&answer).ok_or("respuesta no reconocida")?;
        if some.len() > 3 && got.values().all(|s| s.gone) {
            return Err("Steam no da ninguno".into());
        }
        out.extend(some.iter().map(|id| (*id, Status::default())));
        out.extend(got);
    }
    Ok(out)
}
