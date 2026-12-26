use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use pzmm_app::{Count, FeaturedItem, ProfileSummary, Unreadable};
use slint::{ComponentHandle, Model};

use crate::order::list;
use crate::state::{State, attempt, job, open_outside};
use crate::steam::{self, STEAM};
use crate::zb::{channel_of, update_to_notify};
use crate::{
    Broken, Cover, Home, HomeTab, Profile, Screen, Settings, Shell, Tab, bisect, images, names,
    profile, shell, texts, updates, when, workshop,
};

#[derive(Default)]
struct Desk {
    counts: HashMap<String, Count>,
    picked: Option<String>,
    waiting: Vec<String>,
    counting: bool,
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::default();
    pub static UNREADABLE: RefCell<Vec<Unreadable>> = const { RefCell::new(Vec::new()) };
}

fn recent(s: &State) -> Vec<ProfileSummary> {
    let mut all = s.profiles.borrow().to_vec();
    all.sort_by_cached_key(|p| {
        (
            std::cmp::Reverse(p.last_use.unwrap_or(0)),
            names::key(&p.name),
        )
    });
    all
}

fn here(s: &State) -> bool {
    s.ui.global::<Shell>().get_screen() == Screen::Home
}

fn enter(s: &Rc<State>) {
    show(s);
    refresh(s);
    steam::revalidate_featured(s);
}

pub fn follow(s: &Rc<State>) {
    if here(s) {
        show(s);
        refresh(s);
        steam::revalidate_featured(s);
    }
}

fn refresh(s: &Rc<State>) {
    job(
        |x| x.library_count(),
        |s, n| {
            if let Ok(n) = n {
                s.ui.global::<Home>()
                    .set_mods(s.count("home.n_installed", n).into());
            }
        },
    );
    DESK.with_borrow_mut(|d| {
        d.waiting = recent(s).into_iter().take(8).rev().map(|p| p.id).collect()
    });
    count_next(s);
}

fn count_next(s: &Rc<State>) {
    let next = DESK.with_borrow_mut(|d| {
        if d.counting {
            return None;
        }
        while let Some(id) = d.waiting.pop() {
            let o = s.open.borrow();
            if o.id.as_ref() != Some(&id) {
                d.counting = true;
                return Some(id);
            }
            if let Some(v) = o.view.as_ref().filter(|v| v.id == id) {
                d.counts.insert(id, v.counts.clone());
            }
        }
        None
    });
    let Some(id) = next else { return tabs(s) };
    let asked = id.clone();
    job(
        move |x| x.counts(asked),
        move |s, r| {
            DESK.with_borrow_mut(|d| {
                d.counting = false;
                if let Ok(c) = r {
                    d.counts.insert(id, c);
                }
            });
            tabs(s);
            count_next(s);
        },
    );
}

fn tabs(s: &State) {
    let ui = s.ui.global::<Home>();
    let l = s.language();
    let all = recent(s);
    DESK.with_borrow_mut(|d| {
        if let Some(v) = &s.open.borrow().view {
            d.counts.insert(v.id.clone(), v.counts.clone());
        }
        let on = all
            .iter()
            .position(|p| Some(&p.id) == d.picked.as_ref())
            .unwrap_or(0);
        let rows = all.iter().map(|p| {
            let c = d.counts.get(&p.id);
            let (kind, text, link) = match c {
                None => (0, String::new(), String::new()),
                Some(c) if c.blocks > 0 => (
                    1,
                    s.count("home.n_blockers", c.blocks),
                    s.count("home.not_will_load", c.blocks),
                ),
                Some(c) if c.warning > 0 => {
                    (2, s.count("home.n_warnings", c.warning), String::new())
                }
                Some(_) => (3, s.t("home.without_conflicts"), String::new()),
            };
            HomeTab {
                id: p.id.as_str().into(),
                name: p.name.as_str().into(),
                line: s
                    .fill(
                        "home.enabled_of",
                        &[("a", &p.active.to_string()), ("n", &p.total.to_string())],
                    )
                    .into(),
                used: s
                    .fill(
                        "home.used",
                        &[(
                            "c",
                            &when::ago(p.last_use.map(|t| t as i64), s.source.now(), &l),
                        )],
                    )
                    .into(),
                play: s.fill("home.play_with", &[("p", &p.name)]).into(),
                kind,
                state: text.into(),
                link: link.into(),
            }
        });
        ui.set_tabs(list(rows.collect()));
        ui.set_on(on as i32);
    });
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Home>();
    let l = s.language();
    if let Some(e) = &*s.environment.borrow() {
        ui.set_game(e.game.version.as_str().into());
        ui.set_zb(e.zb.in_game.as_deref().unwrap_or_default().into());
        let from = channel_of(
            e.zb.in_game.as_deref(),
            &e.zb.workshop,
            s.pref("zb-channel").as_deref(),
        );
        let new = update_to_notify(
            e.zb.in_game.as_deref(),
            from.as_deref(),
            &e.zb.workshop,
            None,
        );
        ui.set_zb_new(
            new.map(|v| s.fill("home.zb_available", &[("v", &v)]))
                .unwrap_or_default()
                .into(),
        );
        ui.set_known(true);
    }
    ui.set_loaded(s.loaded.get());
    tabs(s);
    let broken = UNREADABLE.with_borrow(|u| {
        u.iter()
            .map(|(folder, path, reason)| Broken {
                text: s.fill("home.unreadable", &[("c", folder)]).into(),
                reason: texts::error(reason, &l).into(),
                path: path.as_str().into(),
            })
            .collect()
    });
    ui.set_broken(list(broken));
    playing(s);
    let search = bisect::profiles().map(|(_, origin)| {
        let name = s
            .profiles
            .borrow()
            .iter()
            .find(|p| p.id == origin)
            .map(|p| p.name.clone());
        s.fill("bisect.open_notice", &[("p", &name.unwrap_or(origin))])
    });
    ui.set_bisect(search.unwrap_or_default().into());
    STEAM.with_borrow(|x| {
        ui.set_updating(x.updating);
        let error = x
            .error
            .as_deref()
            .map(|e| texts::error(e, &l))
            .unwrap_or_default();
        ui.set_error(error.into());
        let Some(f) = &x.featured else {
            ui.set_shelf(if x.unread || x.updating {
                0
            } else if x.error.is_some() {
                1
            } else {
                2
            });
            ui.set_read("".into());
            ui.set_lead(list(Vec::new()));
            ui.set_collections(list(Vec::new()));
            ui.set_more(list(Vec::new()));
            return;
        };
        ui.set_read(
            if x.updating {
                s.t("home.connecting")
            } else {
                s.fill(
                    "home.parsed",
                    &[("c", &when::ago(Some(f.parsed as i64), s.source.now(), &l))],
                )
            }
            .into(),
        );
        ui.set_shelf(if f.mods.is_empty() { 4 } else { 3 });
        let (lead, more) = f.mods.split_at(f.mods.len().min(5));
        for (items, from) in [(lead, Some(1)), (more, Some(6)), (&f.collections[..], None)] {
            let rows = list(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, d)| cover(s, d, from.map(|n| n + i), &x.cards))
                    .collect(),
            );
            pictures(&rows, items);
            match from {
                Some(1) => ui.set_lead(rows),
                Some(_) => ui.set_more(rows),
                None => ui.set_collections(rows),
            }
        }
    });
}

fn pictures(rows: &slint::ModelRc<Cover>, items: &[FeaturedItem]) {
    for (i, d) in items
        .iter()
        .enumerate()
        .filter(|(_, d)| !d.preview_view.is_empty())
    {
        let Some(url) = rows.row_data(i).map(|c| c.url) else {
            continue;
        };
        let (rows, id) = (rows.clone(), d.id.to_string());
        images::get(&url, move |p| {
            if let Some(mut c) = rows.row_data(i).filter(|c| c.id == id.as_str()) {
                c.pic = p;
                c.pictured = true;
                rows.set_row_data(i, c);
            }
        });
    }
}

fn cover(
    s: &State,
    d: &FeaturedItem,
    rank: Option<usize>,
    cards: &steam::Kept<u64, Rc<steam::Card>>,
) -> Cover {
    let l = s.language();
    let about = if rank == Some(1) {
        cards.get(&d.id).map_or("", |c| &c.card.description)
    } else {
        ""
    };
    Cover {
        id: d.id.to_string().into(),
        title: d.title.as_str().into(),
        author: d
            .author
            .clone()
            .unwrap_or_else(|| s.t("common.author_unknown"))
            .into(),
        subs: when::compact(d.subscribers, &l).into(),
        rank: rank.map(|n| n.to_string()).unwrap_or_default().into(),
        tip: rank
            .map(|n| s.count("home.rank", n))
            .unwrap_or_default()
            .into(),
        kids: if d.collection {
            s.count("home.n_mods", d.children)
        } else {
            String::new()
        }
        .into(),
        collection: d.collection,
        initials: names::initials(&d.title).into(),
        excerpt: about
            .chars()
            .take(320)
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .into(),
        url: address(d, rank == Some(1)).into(),
        ..Default::default()
    }
}

fn address(d: &FeaturedItem, big: bool) -> String {
    images::address(&d.preview_view, 0, if big { 1024 } else { 512 })
}

pub fn playing(s: &State) {
    let ui = s.ui.global::<Home>();
    let o = s.open.borrow();
    ui.set_busy(o.starting || o.playing());
    s.ui.global::<Settings>()
        .set_playing(o.starting || o.playing());
    let name = o
        .session
        .as_ref()
        .and_then(|x| {
            s.profiles
                .borrow()
                .iter()
                .find(|p| p.id == x.profile)
                .map(|p| p.name.clone())
        })
        .unwrap_or_default();
    ui.set_running(
        if o.starting {
            s.t("home.starting")
        } else {
            s.fill("home.playing", &[("p", &name)])
        }
        .into(),
    );
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Home>();
    on!(ui, on_entered, |s| {
        enter(&s);
        updates::show(&s);
    });
    on!(ui, on_pick, |s, id| {
        DESK.with_borrow_mut(|d| d.picked = Some(id.into()));
        tabs(&s);
    });
    on!(ui, on_open, |s, id| profile::choose(&s, &id));
    on!(ui, on_play, |s, id| {
        profile::select(&s, &id);
        profile::play(&s);
    });
    on!(ui, on_conflicts, |s, id| {
        profile::choose(&s, &id);
        s.ui.global::<Profile>().set_tab(Tab::Conflicts);
    });
    on!(ui, on_console, |s| {
        let id = s.open.borrow().session.as_ref().map(|x| x.profile.clone());
        if let Some(id) = id {
            profile::choose(&s, &id);
            s.ui.global::<Profile>().set_tab(Tab::Console);
        }
    });
    on!(ui, on_open_create, |s| {
        let ui = s.ui.global::<Home>();
        ui.set_do_import(
            s.profiles.borrow().is_empty()
                || s.settings
                    .borrow()
                    .as_ref()
                    .is_some_and(|x| x.new_profile.import_game_mods),
        );
        ui.set_importing(false);
        ui.set_creating(true);
    });
    on!(ui, on_create, |s| {
        let ui = s.ui.global::<Home>();
        let import = ui.get_do_import();
        let written = ui.get_name().trim().to_string();
        let name = if written.is_empty() {
            s.t(if import {
                "empty.profiles.imported_name"
            } else {
                "empty.profiles.name_empty"
            })
        } else {
            written
        };
        attempt(
            move |x| x.create(name, import),
            |s, p| {
                let ui = s.ui.global::<Home>();
                ui.set_name("".into());
                ui.set_creating(false);
                shell::load_profiles(s, Some(p.id));
            },
        );
    });
    on!(
        ui,
        on_open_folder,
        |s, path| if let Err(e) = open_outside(&path) {
            s.fail(&e);
        }
    );
    on!(ui, on_update, |s| steam::update_featured(&s));
    on!(ui, on_open_item, |s, id, collection| workshop::go(
        &s,
        id.parse().ok(),
        collection
    ));
    on!(ui, on_workshop, |s, collections| workshop::go(
        &s,
        None,
        collections
    ));
    on!(ui, on_open_zb, |s| s
        .ui
        .global::<Shell>()
        .set_screen(Screen::Zb));
    on!(ui, on_resume, |s| {
        if let Some((id, _)) = bisect::profiles() {
            profile::choose(&s, &id);
            s.ui.global::<Profile>().set_tab(Tab::Console);
        }
    });
}
