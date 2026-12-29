use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use pzmm_app::LibraryMod;
use slint::ComponentHandle;

use crate::order::list;
use crate::profile;
use crate::state::{State, attempt, job, open_outside};
use crate::{
    Library, LibraryRow, WaitingItem, names, steam::STEAM, subscribe, texts, when, workshop,
};

const SORTS: [&str; 3] = ["name", "newest", "oldest"];
const KINDS: [&str; 5] = ["", "java", "lua", "map", "vehicle"];
const SOURCES: [&str; 3] = ["", "workshop", "local"];

#[derive(Default)]
struct Shelf {
    mods: Vec<LibraryMod>,
    shown: Vec<usize>,
    chosen: HashSet<String>,
    anchor: Option<usize>,
    waiting: Vec<u64>,
    target: Option<String>,
}

thread_local!(static SHELF: RefCell<Shelf> = RefCell::default());

pub fn load(_: &Rc<State>) {
    job(
        |x| (x.library(), x.workshop_waiting().unwrap_or_default()),
        |s, (mods, waiting)| {
            let ui = s.ui.global::<Library>();
            ui.set_reading(false);
            match mods {
                Ok(mut mods) => {
                    mods.sort_by_cached_key(|m| names::key(&m.name));
                    ui.set_error("".into());
                    SHELF.with_borrow_mut(|x| x.mods = mods);
                }
                Err(e) => ui.set_error(texts::error(&e, &s.language()).into()),
            }
            if waiting.is_empty() {
                ui.set_asked(false);
            }
            SHELF.with_borrow_mut(|x| x.waiting = waiting);
            show(s);
        },
    );
}

fn enter(s: &Rc<State>) {
    let ui = s.ui.global::<Library>();
    let sort = s
        .pref("biblioteca-orden")
        .and_then(|x| SORTS.iter().position(|y| *y == x))
        .unwrap_or(0);
    ui.set_sort(sort as i32);
    if SHELF.with_borrow(|x| x.mods.is_empty()) {
        ui.set_reading(true);
    }
    SHELF.with_borrow_mut(|x| x.target = s.open.borrow().id.clone());
    follow(s);
    load(s);
}

pub fn follow(s: &Rc<State>) {
    target(s);
    show(s);
}

pub fn target(s: &State) {
    let ui = s.ui.global::<Library>();
    let profiles = s.profiles.borrow();
    let to = SHELF.with_borrow_mut(|x| {
        if !profiles.iter().any(|p| Some(&p.id) == x.target.as_ref()) {
            x.target = s
                .open
                .borrow()
                .id
                .clone()
                .or_else(|| profiles.first().map(|p| p.id.clone()));
        }
        x.target.clone()
    });
    let at = profiles.iter().position(|p| Some(&p.id) == to.as_ref());
    ui.set_targets(list(
        profiles.iter().map(|p| p.name.as_str().into()).collect(),
    ));
    ui.set_target(at.unwrap_or(0) as i32);
    let sections = at.map(|i| profiles[i].sections.clone()).unwrap_or_default();
    let o = s.open.borrow();
    let picked = o
        .view
        .as_ref()
        .filter(|v| Some(&v.id) == to.as_ref())
        .and_then(|v| v.rows.iter().find(|r| Some(&r.id) == o.selection.as_ref()));
    let section = match picked {
        Some(r) => r
            .section
            .as_ref()
            .and_then(|x| sections.iter().position(|y| y == x))
            .map_or(0, |i| i + 1),
        None => sections.len(),
    };
    ui.set_with_sections(!sections.is_empty());
    let mut all = vec![s.t("sections.none").into()];
    all.extend(sections.iter().map(|x| x.as_str().into()));
    ui.set_sections(list(all));
    ui.set_section(section as i32);
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Library>();
    let l = s.language();
    let q = ui.get_search().trim().to_lowercase();
    let (kind, source, sort) = (
        KINDS[ui.get_kind() as usize],
        SOURCES[ui.get_source() as usize],
        ui.get_sort(),
    );
    let pending = ui.get_only_pending();
    let inside: HashMap<String, bool> = s
        .view()
        .iter()
        .flat_map(|v| {
            v.rows
                .iter()
                .map(|r| (r.key.clone(), r.enabled))
                .collect::<Vec<_>>()
        })
        .collect();
    SHELF.with_borrow_mut(|x| {
        let has = |t: &str| t.to_lowercase().contains(&q);
        let fits = |m: &LibraryMod| {
            (kind.is_empty() || m.kind == kind)
                && (source.is_empty() || m.source == source)
                && (!pending || m.pending)
                && (q.is_empty()
                    || has(&m.name)
                    || m.id.as_deref().is_some_and(has)
                    || m.author.as_deref().is_some_and(has))
        };
        x.shown = (0..x.mods.len()).filter(|i| fits(&x.mods[*i])).collect();
        let mods = &x.mods;
        match sort {
            1 => x
                .shown
                .sort_by_key(|i| (mods[*i].added.is_none(), std::cmp::Reverse(mods[*i].added))),
            2 => x
                .shown
                .sort_by_key(|i| (mods[*i].added.is_none(), mods[*i].added)),
            _ => {}
        }
        let rows = x
            .shown
            .iter()
            .map(|i| {
                row(
                    s,
                    &x.mods[*i],
                    &inside,
                    x.chosen.contains(&x.mods[*i].key),
                    &l,
                )
            })
            .collect();
        ui.set_rows(list(rows));
        ui.set_count(format!("{} / {}", x.shown.len(), x.mods.len()).into());
        ui.set_total(x.mods.len() as i32);
        let eligible: Vec<&str> = x
            .shown
            .iter()
            .map(|i| &x.mods[*i])
            .filter(|m| m.id.is_some())
            .map(|m| m.key.as_str())
            .collect();
        let on = eligible.iter().filter(|k| x.chosen.contains(**k)).count();
        ui.set_all(if on == 0 {
            0
        } else {
            1 + i32::from(on < eligible.len())
        });
        ui.set_chosen(x.chosen.len() as i32);
        ui.set_chosen_text(s.count("batch.n", x.chosen.len()).into());
        ui.set_add_text(
            if x.chosen.is_empty() {
                s.t("lib.add_nothing")
            } else {
                s.count("lib.add_enable", x.chosen.len())
            }
            .into(),
        );
        let news = x.mods.iter().filter(|m| m.pending).count();
        ui.set_news(if news > 0 {
            s.count("lib.ws_pending", news).into()
        } else {
            Default::default()
        });
        let asked = ui.get_asked();
        ui.set_waiting(if x.waiting.is_empty() {
            Default::default()
        } else {
            s.count(
                if asked {
                    "lib.waiting_asked"
                } else {
                    "lib.waiting"
                },
                x.waiting.len(),
            )
            .into()
        });
        ui.set_waiting_items(list(
            x.waiting
                .iter()
                .map(|id| WaitingItem {
                    id: id.to_string().into(),
                    title: STEAM
                        .with_borrow(|k| k.cards.get(id).map(|c| c.card.item.title.clone()))
                        .unwrap_or_else(|| s.t("lib.waiting_item"))
                        .into(),
                })
                .collect(),
        ));
    });
}

fn row(
    s: &State,
    m: &LibraryMod,
    inside: &HashMap<String, bool>,
    chosen: bool,
    l: &str,
) -> LibraryRow {
    LibraryRow {
        name: m.name.as_str().into(),
        id: m
            .id
            .as_deref()
            .filter(|id| *id != m.name)
            .unwrap_or_default()
            .into(),
        can: m.id.is_some(),
        author: m.author.as_deref().unwrap_or_default().into(),
        source: s.t(&format!("source.{}", m.source)).into(),
        usual: m.source == "workshop",
        kind: s.t(&format!("kind.{}", m.kind)).into(),
        java: m.kind == "java",
        version: m.version_mod.as_deref().unwrap_or_default().into(),
        added: m
            .added
            .filter(|t| *t != 0)
            .map(|t| when::day(t, l))
            .unwrap_or_default()
            .into(),
        added_tip: m
            .added
            .filter(|t| *t != 0)
            .map(|t| when::moment(t, l))
            .unwrap_or_default()
            .into(),
        error: m
            .error
            .as_deref()
            .map(|e| texts::error(e, l))
            .unwrap_or_default()
            .into(),
        pending: m.pending,
        inside: match inside.get(&m.key) {
            Some(true) => s.t("lib.in_profile"),
            Some(false) => s.t("lib.in_profile_off"),
            None => String::new(),
        }
        .into(),
        workshop: m.workshop_id.is_some(),
        chosen,
        ask: s
            .fill(
                if m.workshop_id.is_some() {
                    "lib.unsubscribe_confirm"
                } else {
                    "detail.trash_confirm"
                },
                &[("n", &m.name)],
            )
            .into(),
    }
}

fn mark(k: usize, shift: bool) {
    SHELF.with_borrow_mut(|x| {
        let Some(i) = x.shown.get(k).copied() else {
            return;
        };
        let put = !x.chosen.contains(&x.mods[i].key);
        let from = x
            .anchor
            .filter(|a| shift && *a < x.shown.len())
            .unwrap_or(k);
        for j in from.min(k)..=from.max(k) {
            let m = &x.mods[x.shown[j]];
            if m.id.is_none() {
                continue;
            }
            if put {
                x.chosen.insert(m.key.clone());
            } else {
                x.chosen.remove(&m.key);
            }
        }
        x.anchor = Some(k);
    });
}

fn add(s: &Rc<State>, on: bool) {
    let ui = s.ui.global::<Library>();
    let (keys, to) = SHELF.with_borrow(|x| {
        (
            x.mods
                .iter()
                .map(|m| m.key.clone())
                .filter(|k| x.chosen.contains(k))
                .collect::<Vec<_>>(),
            x.target.clone(),
        )
    });
    let Some((id, name, sections)) = to.and_then(|id| {
        s.profiles
            .borrow()
            .iter()
            .find(|p| p.id == id)
            .map(|p| (p.id.clone(), p.name.clone(), p.sections.clone()))
    }) else {
        return;
    };
    let section = (!sections.is_empty()).then(|| {
        (ui.get_section() as usize)
            .checked_sub(1)
            .and_then(|i| sections.get(i).cloned())
            .unwrap_or_default()
    });
    let said = s.fill(
        if on { "lib.done_on" } else { "lib.done_off" },
        &[("n", &keys.len().to_string()), ("p", &name)],
    );
    ui.set_busy(true);
    let to = id.clone();
    job(
        move |x| x.add(to, keys, Some(on), section),
        move |s, r| {
            s.ui.global::<Library>().set_busy(false);
            match r {
                Ok(()) => {
                    s.notify(said);
                    SHELF.with_borrow_mut(|x| x.chosen.clear());
                    show(s);
                    if s.open.borrow().id.as_ref() == Some(&id) {
                        profile::load(s);
                    }
                }
                Err(e) => s.fail(&e),
            }
        },
    );
}

fn at(k: i32) -> Option<(String, Option<u64>)> {
    SHELF.with_borrow(|x| {
        x.shown
            .get(k as usize)
            .map(|i| (x.mods[*i].key.clone(), x.mods[*i].workshop_id))
    })
}

fn uninstall(_: &Rc<State>, k: i32) {
    let Some((key, ws)) = at(k) else { return };
    let gone = key.clone();
    attempt(
        move |x| {
            if let Some(id) = ws {
                x.workshop_unsubscribe(id)
            } else {
                x.trash(key)
            }
        },
        move |s, ()| {
            if let Some(id) = ws {
                subscribe::forget(s, id);
            }
            s.notify(s.t(if ws.is_some() {
                "ws.unsubscribed_ok"
            } else {
                "detail.trash_ok"
            }));
            SHELF.with_borrow_mut(|x| {
                x.mods.retain(|m| m.key != gone);
                x.chosen.remove(&gone);
            });
            show(s);
        },
    );
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Library>();
    on!(ui, on_entered, |s| enter(&s));
    on!(ui, on_changed, |s| show(&s));
    on!(ui, on_set_sort, |s, i| {
        s.ui.global::<Library>().set_sort(i);
        s.remember("biblioteca-orden", Some(SORTS[i as usize]));
        show(&s);
    });
    on!(ui, on_mark, |s, k, shift| {
        mark(k as usize, shift);
        show(&s);
    });
    on!(ui, on_mark_all, |s| {
        SHELF.with_borrow_mut(|x| {
            let keys: Vec<String> = x
                .shown
                .iter()
                .map(|i| &x.mods[*i])
                .filter(|m| m.id.is_some())
                .map(|m| m.key.clone())
                .collect();
            if keys.iter().all(|k| x.chosen.contains(k)) {
                x.chosen.retain(|k| !keys.contains(k));
            } else {
                x.chosen.extend(keys);
            }
        });
        show(&s);
    });
    on!(ui, on_clear, |s| {
        SHELF.with_borrow_mut(|x| x.chosen.clear());
        show(&s);
    });
    on!(ui, on_set_target, |s, i| {
        SHELF.with_borrow_mut(|x| {
            x.target = s.profiles.borrow().get(i as usize).map(|p| p.id.clone())
        });
        target(&s);
    });
    on!(ui, on_add, |s, on| add(&s, on));
    on!(ui, on_uninstall, |s, k| uninstall(&s, k));
    on!(ui, on_open_steam, |s, k| if let Some((_, Some(id))) = at(k)
        && let Err(e) = open_outside(&pzmm_core::zb::steam_workshop_url(id))
    {
        s.fail(&e);
    });
    on!(ui, on_open_waiting, |s, id| workshop::go(
        &s,
        id.parse().ok(),
        false
    ));
    on!(ui, on_download, |_s| {
        let ids = SHELF.with_borrow(|x| x.waiting.clone());
        job(
            move |x| x.workshop_download(ids),
            |s, r| {
                let ui = s.ui.global::<Library>();
                ui.set_download_error("".into());
                match r {
                    Ok(refused) if refused.is_empty() => ui.set_asked(true),
                    Ok(refused) => {
                        let ids = refused
                            .iter()
                            .map(u64::to_string)
                            .collect::<Vec<_>>()
                            .join(", ");
                        ui.set_download_error(
                            s.fill("lib.waiting_refused", &[("ids", &ids)]).into(),
                        );
                    }
                    Err(e) => ui.set_download_error(texts::error(&e, &s.language()).into()),
                }
                show(s);
            },
        );
    });
}
