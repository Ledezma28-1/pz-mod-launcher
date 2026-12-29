use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use pzmm_app::{R, WorkshopCollection, WorkshopDetails, WorkshopItem};
use pzmm_core::steamworks::{LocalState, Order, Query};
use slint::{ComponentHandle, Model, SharedString, StyledText};

use crate::bbcode::{self, Block, What};
use crate::order::{list, renew};
use crate::state::{State, attempt, job, open_outside, state};
use crate::steam::{self, Card, Page, STEAM};
use crate::subscribe::{self, To};
use crate::{
    BbBlock, BbCell, BbLine, BbPiece, BbRow, Screen, Shell, Theme, Ws, WsCard, WsChild, WsItem,
    WsReq, images, names, shell, texts, when,
};

const BY_PAGE: u32 = 50;
const ORDERS: [Order; 4] = [
    Order::Trend,
    Order::MostSubscribed,
    Order::Recent,
    Order::Votes,
];

#[derive(Clone)]
struct Tab {
    text: String,
    searched: String,
    order: usize,
    tags: Vec<String>,
    page: u32,
    open: Option<u64>,
}

impl Tab {
    fn new(collections: bool) -> Tab {
        Tab {
            text: String::new(),
            searched: String::new(),
            order: 0,
            tags: if collections {
                Vec::new()
            } else {
                vec!["Build 42".into()]
            },
            page: 1,
            open: None,
        }
    }

    fn query(&self, collections: bool) -> Query {
        Query {
            text: self.searched.clone(),
            order: ORDERS[self.order],
            tags: self.tags.clone(),
            page: self.page,
            collections,
        }
    }
}

struct Desk {
    collections: bool,
    tabs: [Tab; 2],
    page: Option<Rc<Page>>,
    loading: bool,
    error: Option<String>,
    turn: u32,
    preloaded: bool,
    card: Option<Rc<Card>>,
    collection: Option<Rc<WorkshopCollection>>,
    waiting: bool,
    loading_card: bool,
    error_card: Option<String>,
    chosen: HashSet<u64>,
    states: HashMap<u64, LocalState>,
    working: HashSet<u64>,
    target: Option<String>,
    into_new: bool,
    seen: HashSet<usize>,
    follows: Vec<(Vec<u64>, u32)>,
}

impl Desk {
    fn new(collections: bool) -> Desk {
        Desk {
            collections,
            tabs: [Tab::new(false), Tab::new(true)],
            page: None,
            loading: false,
            error: None,
            turn: 0,
            preloaded: false,
            card: None,
            collection: None,
            waiting: false,
            loading_card: false,
            error_card: None,
            chosen: HashSet::new(),
            states: HashMap::new(),
            working: HashSet::new(),
            target: None,
            into_new: true,
            seen: HashSet::new(),
            follows: Vec::new(),
        }
    }

    fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[usize::from(self.collections)]
    }

    fn open(&self) -> Option<u64> {
        self.tabs[usize::from(self.collections)].open
    }

    fn state<'a>(&'a self, i: &'a WorkshopItem) -> &'a LocalState {
        self.states.get(&i.id).unwrap_or(&i.state)
    }

    fn subscribed(&self, id: u64) -> bool {
        if let Some(x) = self.states.get(&id) {
            return x.subscribed;
        }
        let card = self.card.iter().flat_map(|c| {
            let needs = c.requirements.iter().map(|r| &r.item);
            needs.chain([&c.card.item])
        });
        let col = self.collection.iter().flat_map(|c| &c.items);
        card.chain(col)
            .find(|i| i.id == id)
            .is_some_and(|i| i.state.subscribed)
    }

    fn needs(&self) -> Vec<u64> {
        let all = self.card.iter().flat_map(|c| &c.requirements);
        let mods = all.filter(|r| !r.item.collection);
        mods.map(|r| r.item.id).collect()
    }

    fn picked(&self) -> Vec<u64> {
        let all = self.collection.iter().flat_map(|c| &c.items);
        all.map(|h| h.id)
            .filter(|id| self.chosen.contains(id))
            .collect()
    }
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::new(Desk::new(false));
    static WANTED: Cell<Option<(Option<u64>, bool)>> = const { Cell::new(None) };
    static FOLLOWING: slint::Timer = slint::Timer::default();
}

pub fn go(s: &Rc<State>, id: Option<u64>, collection: bool) {
    WANTED.set(Some((id, collection)));
    let shell = s.ui.global::<Shell>();
    if shell.get_screen() == Screen::Workshop {
        enter(s);
    } else {
        shell.set_screen(Screen::Workshop);
    }
}

#[cfg(feature = "demo")]
pub fn go_to(s: &Rc<State>, id: &str) {
    if let Ok(id) = id.parse() {
        open(s, id, false, false);
    }
}

fn enter(s: &Rc<State>) {
    let wanted = WANTED.take();
    let collections = wanted.is_some_and(|w| w.1);
    DESK.with_borrow_mut(|d| {
        let turn = d.turn + 1;
        *d = Desk {
            turn,
            ..Desk::new(collections)
        };
        if collections {
            d.tabs[1].tags.clear();
        }
    });
    let ui = s.ui.global::<Ws>();
    ui.set_link("".into());
    ui.set_top(0.0);
    ui.set_card_top(0.0);
    if ui.get_all_tags().row_count() == 0 {
        attempt(
            |x| x.workshop_tags(),
            |s, t| {
                s.ui.global::<Ws>()
                    .set_all_tags(list(t.into_iter().map(Into::into).collect()));
                show(s);
            },
        );
    }
    if let Some((Some(id), collection)) = wanted {
        open(s, id, collection, false);
    }
    load(s);
}

fn leave() {
    DESK.with_borrow_mut(|d| {
        d.turn += 1;
        d.follows.clear();
        (d.page, d.card, d.collection) = (None, None, None);
    });
    if let Some(s) = state() {
        let ui = s.ui.global::<Ws>();
        ui.set_items(list(Vec::new()));
        ui.set_children(list(Vec::new()));
        ui.set_text_blocks(list(Vec::new()));
        ui.set_card(WsCard::default());
    }
}

fn apply(s: &Rc<State>, p: Rc<Page>) {
    let first = DESK.with_borrow_mut(|d| {
        for i in &p.p.items {
            d.states.insert(i.id, i.state.clone());
        }
        d.page = Some(p.clone());
        d.open()
            .is_none()
            .then(|| p.p.items.first().map(|i| (i.id, i.collection)))
            .flatten()
    });
    if let Some((id, collection)) = first {
        open(s, id, collection, false);
    }
}

fn load(s: &Rc<State>) {
    let (q, turn) = DESK.with_borrow_mut(|d| {
        d.turn += 1;
        d.error = None;
        (
            d.tabs[usize::from(d.collections)].query(d.collections),
            d.turn,
        )
    });
    let mine = move || DESK.with_borrow(|d| d.turn == turn);
    let saved = STEAM.with_borrow(|x| x.pages.get(&steam::key(&q)).cloned());
    s.ui.global::<Ws>().set_top(0.0);
    if let Some(p) = saved {
        let old = steam::is_old(s, p.when);
        apply(s, p);
        DESK.with_borrow_mut(|d| d.loading = false);
        show(s);
        if old {
            steam::fetch(s, q, move |s, r| {
                if let (true, Ok(p)) = (mine(), r) {
                    apply(s, p);
                    show(s);
                }
            });
        }
        return;
    }
    DESK.with_borrow_mut(|d| d.loading = true);
    show(s);
    steam::fetch(s, q, move |s, r| {
        if !mine() {
            return;
        }
        DESK.with_borrow_mut(|d| d.loading = false);
        match r {
            Ok(p) => {
                apply(s, p);
                let other = DESK.with_borrow_mut(|d| {
                    (!std::mem::replace(&mut d.preloaded, true))
                        .then(|| d.tabs[usize::from(!d.collections)].query(!d.collections))
                });
                if let Some(q) = other {
                    steam::fetch(s, q, |_, _| ());
                }
            }
            Err(e) => DESK.with_borrow_mut(|d| d.error = Some(e)),
        }
        show(s);
    });
}

fn open(s: &Rc<State>, id: u64, collection: bool, force: bool) {
    let same = DESK.with_borrow(|d| {
        d.open() == Some(id)
            && d.error_card.is_none()
            && (d.loading_card
                || d.card.as_ref().is_some_and(|c| c.card.item.id == id)
                || d.collection
                    .as_ref()
                    .is_some_and(|c| c.collection.item.id == id))
    });
    if same && !force {
        return;
    }
    let (card, col) = STEAM.with_borrow(|x| {
        if collection {
            (None, x.collections.get(&id).cloned())
        } else {
            (x.cards.get(&id).cloned(), None)
        }
    });
    let saved = card.is_some() || col.is_some();
    if !force {
        s.ui.global::<Ws>().set_card_top(0.0);
    }
    DESK.with_borrow_mut(|d| {
        d.tab().open = Some(id);
        d.error_card = None;
        if saved || !force {
            d.seen.clear();
            d.into_new = true;
            s.ui.global::<Ws>().set_with_needs(true);
            (d.card, d.collection) = (card.clone(), col.clone());
            (d.waiting, d.loading_card) = (false, !saved);
        }
        if let Some(c) = &col {
            d.chosen = c.items.iter().map(|h| h.id).collect();
        }
    });
    show(s);
    if saved {
        steam::touch(id);
        let ids = col
            .map(|c| c.items.iter().map(|h| h.id).collect())
            .or(card.map(|c| {
                std::iter::once(id)
                    .chain(c.requirements.iter().map(|r| r.item.id))
                    .collect::<Vec<_>>()
            }));
        refresh(s, ids.unwrap_or_default(), |_| ());
        steam::revalidate(s, id, move |s| {
            if is_open(id) {
                open(s, id, collection, true);
            }
        });
        return;
    }
    slint::Timer::single_shot(
        Duration::from_millis(if force { 0 } else { 150 }),
        move || {
            if let Some(s) = state().filter(|_| is_open(id)) {
                ask(&s, id, collection);
            }
        },
    );
}

fn is_open(id: u64) -> bool {
    DESK.with_borrow(|d| d.open() == Some(id))
}

fn ask(_: &Rc<State>, id: u64, collection: bool) {
    let failed = move |s: &Rc<State>, e: String| {
        if is_open(id) {
            DESK.with_borrow_mut(|d| (d.error_card, d.loading_card) = (Some(e), false));
            show(s);
        }
    };
    if collection {
        return job(
            move |x| x.workshop_collection(id),
            move |s, r| match r {
                Err(e) => failed(s, e),
                Ok(c) => {
                    let c = Rc::new(c);
                    steam::keep(s, id, None, Some(c.clone()));
                    if is_open(id) {
                        DESK.with_borrow_mut(|d| {
                            for h in &c.items {
                                d.states.insert(h.id, h.state.clone());
                            }
                            d.chosen = c.items.iter().map(|h| h.id).collect();
                            (d.collection, d.card, d.loading_card) = (Some(c), None, false);
                        });
                        show(s);
                    }
                }
            },
        );
    }
    job(
        move |x| {
            x.workshop_details(vec![id], true).map(|mut v| {
                if v.is_empty() {
                    None
                } else {
                    Some(v.remove(0))
                }
            })
        },
        move |s, r| match r {
            Err(e) => failed(s, e),
            Ok(None) => {
                DESK.with_borrow_mut(|d| {
                    if d.open() == Some(id) {
                        d.loading_card = false
                    }
                });
                show(s);
            }
            Ok(Some(card)) => details(s, id, card),
        },
    );
}

fn details(s: &Rc<State>, id: u64, card: WorkshopDetails) {
    let (nameless, needs) = (card.item.author.is_none(), card.item.children.clone());
    let mut ids = needs.clone();
    if nameless {
        ids.insert(0, id);
    }
    if is_open(id) {
        DESK.with_borrow_mut(|d| {
            d.states.insert(id, card.item.state.clone());
            (d.collection, d.loading_card, d.waiting) = (None, false, !ids.is_empty());
        });
    }
    let done = move |s: &Rc<State>, c: Card| {
        let c = Rc::new(c);
        steam::keep(s, id, Some(c.clone()), None);
        if is_open(id) {
            DESK.with_borrow_mut(|d| {
                for r in &c.requirements {
                    d.states.insert(r.item.id, r.item.state.clone());
                }
                (d.card, d.waiting) = (Some(c), false);
            });
            show(s);
        }
    };
    if ids.is_empty() {
        return done(
            s,
            Card {
                card,
                requirements: Vec::new(),
            },
        );
    }
    if is_open(id) {
        let copy = card.clone();
        DESK.with_borrow_mut(|d| {
            d.card = Some(Rc::new(Card {
                card: copy,
                requirements: Vec::new(),
            }))
        });
        show(s);
    }
    job(
        move |x| x.workshop_details(ids, false),
        move |s, r| match r {
            Err(e) => {
                if is_open(id) {
                    DESK.with_borrow_mut(|d| d.error_card = Some(e));
                    show(s);
                }
            }
            Ok(back) => {
                let mut card = card;
                if nameless && let Some(own) = back.iter().find(|r| r.item.id == id) {
                    card.item.author.clone_from(&own.item.author);
                }
                done(
                    s,
                    Card {
                        card,
                        requirements: back
                            .into_iter()
                            .filter(|r| needs.contains(&r.item.id))
                            .collect(),
                    },
                );
            }
        },
    );
}

fn refresh(_: &Rc<State>, ids: Vec<u64>, then: impl FnOnce(&Rc<State>) + Send + 'static) {
    job(
        move |x| x.workshop_states(ids),
        move |s, r| {
            if let Ok(all) = r {
                DESK.with_borrow_mut(|d| d.states.extend(all.into_iter().map(|x| (x.id, x))));
                show(s);
            }
            then(s);
        },
    );
}

fn follow(ids: Vec<u64>) {
    if state().is_none_or(|s| s.ui.global::<Shell>().get_screen() != Screen::Workshop) {
        return;
    }
    DESK.with_borrow_mut(|d| d.follows.push((ids, 0)));
    FOLLOWING.with(|t| {
        if t.running() {
            return;
        }
        t.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(1500),
            || {
                let Some(s) = state() else { return };
                let ids = DESK.with_borrow_mut(|d| {
                    let states = &d.states;
                    d.follows.retain_mut(|(ids, turns)| {
                        *turns += 1;
                        let ready = *turns > 1
                            && ids.iter().all(|i| {
                                states
                                    .get(i)
                                    .is_some_and(|x| x.installed && !x.downloading && !x.update)
                            });
                        !ready && *turns <= 120
                    });
                    d.follows
                        .iter()
                        .flat_map(|f| f.0.clone())
                        .collect::<Vec<_>>()
                });
                if ids.is_empty() {
                    return FOLLOWING.with(slint::Timer::stop);
                }
                refresh(&s, ids, |_| ());
            },
        );
    });
}

fn subscribe_to(s: &Rc<State>, ids: Vec<u64>, to: Option<To>) {
    DESK.with_borrow_mut(|d| d.working.extend(&ids));
    show(s);
    let all = ids.clone();
    subscribe::subscribe(
        s,
        ids,
        to,
        |s, id| {
            DESK.with_borrow_mut(|d| {
                if let Some(x) = d.states.get_mut(&id) {
                    x.subscribed = true;
                }
                d.working.remove(&id);
            });
            show(s);
        },
        move |s, done| {
            refresh(s, all.clone(), move |s| {
                DESK.with_borrow_mut(|d| d.working.retain(|i| !all.contains(i)));
                show(s);
                if !done.is_empty() {
                    follow(done);
                }
            });
        },
    );
}

fn bring(s: &Rc<State>, ids: Vec<u64>, to: To) {
    let (have, fresh): (Vec<_>, Vec<_>) =
        DESK.with_borrow(|d| ids.into_iter().partition(|id| d.subscribed(*id)));
    subscribe::wait(s, &have, &to);
    if fresh.is_empty() {
        subscribe::add_downloaded(s, Some((to.profile, have)));
    } else {
        subscribe_to(s, fresh, Some(to));
    }
}

fn bring_to_new(s: &Rc<State>, ids: Vec<u64>, name: String) {
    DESK.with_borrow_mut(|d| d.working.extend(&ids));
    show(s);
    let from = DESK.with_borrow(|d| d.open());
    let asked = ids.clone();
    job(
        move |x| {
            let states = x.workshop_states(asked)?;
            Ok((states, x.create(name, false)?))
        },
        move |s, r: R<_>| {
            DESK.with_borrow_mut(|d| {
                d.working.retain(|i| !ids.contains(i));
                if let Ok((states, p)) = &r {
                    d.states.extend(states.iter().map(|x| (x.id, x.clone())));
                    if d.open() == from {
                        (d.target, d.into_new) = (Some(p.id.clone()), false);
                    }
                }
            });
            match r {
                Ok((_, p)) => {
                    shell::load_profiles(s, None);
                    let to = To {
                        profile: p.id,
                        main: None,
                    };
                    bring(s, ids, to);
                }
                Err(e) => s.fail(&e),
            }
            show(s);
        },
    );
}

fn unsubscribe(s: &Rc<State>, id: u64) {
    DESK.with_borrow_mut(|d| d.working.insert(id));
    show(s);
    job(
        move |x| x.workshop_unsubscribe(id),
        move |s, r| {
            let end = move |s: &Rc<State>| {
                DESK.with_borrow_mut(|d| d.working.remove(&id));
                show(s);
            };
            match r {
                Ok(()) => {
                    subscribe::forget(s, id);
                    s.notify(s.t("ws.unsubscribed_ok"));
                    refresh(s, vec![id], end);
                }
                Err(e) => {
                    s.fail(&e);
                    end(s);
                }
            }
        },
    );
}

fn percent(i: &WorkshopItem) -> Option<u32> {
    let n = i.votes_up + i.votes_down;
    (n > 0).then(|| (f64::from(i.votes_up) / f64::from(n) * 100.0).round() as u32)
}

fn downloading(s: &State, x: &LocalState) -> Option<String> {
    (x.downloading || x.subscribed && x.update).then(|| {
        if x.total > 0 {
            s.fill(
                "ws.downloading_pct",
                &[(
                    "p",
                    &(x.downloaded as f64 / x.total as f64 * 100.0)
                        .round()
                        .to_string(),
                )],
            )
        } else {
            s.t("ws.downloading")
        }
    })
}

fn standing(s: &State, d: &Desk, i: &WorkshopItem) -> (i32, String) {
    let x = d.state(i);
    if i.collection {
        (1, s.t("ws.show"))
    } else if d.working.contains(&i.id) {
        (1, s.t("ws.working"))
    } else if let Some(t) = downloading(s, x) {
        (2, t)
    } else if x.subscribed {
        (
            3,
            s.t(if x.installed {
                "ws.subscribed_installed"
            } else {
                "ws.subscribed"
            }),
        )
    } else {
        (0, String::new())
    }
}

fn item(s: &State, d: &Desk, i: &WorkshopItem, l: &str, grid: bool) -> WsItem {
    let (standing, words) = standing(s, d, i);
    let mods = s.count("ws.n_mods", i.children.len());
    let builds: Vec<String> = i
        .tags
        .iter()
        .filter_map(|t| {
            t.strip_prefix("Build ")
                .filter(|n| matches!(*n, "40" | "41" | "42"))
                .map(|n| format!("B{n}"))
        })
        .collect();
    WsItem {
        id: i.id.to_string().into(),
        title: i.title.as_str().into(),
        author: i.author.clone().unwrap_or_default().into(),
        summary: if i.collection {
            format!("{mods} · {}", i.summary)
        } else {
            i.summary.clone()
        }
        .into(),
        collection: i.collection,
        chosen: d.open() == Some(i.id),
        standing,
        words: words.into(),
        people: if i.collection {
            if grid { mods } else { String::new() }
        } else {
            when::compact(i.subscribers, l)
        }
        .into(),
        rating: percent(i)
            .map(|p| texts::percent(p, l))
            .unwrap_or_default()
            .into(),
        builds: builds.join(" ").into(),
        date: when::day(i.updated.into(), l).into(),
        initials: names::initials(&i.title).into(),
        url: cover(i, if grid { 512 } else { 128 }),
        pic: Default::default(),
        pictured: false,
    }
}

fn cover(i: &WorkshopItem, width: u32) -> SharedString {
    if i.preview_view.is_empty() {
        return Default::default();
    }
    let url = images::address(&i.preview_view, i.updated, width);
    if images::failed(&url) {
        return Default::default();
    }
    url.into()
}

pub fn show(s: &Rc<State>) {
    DESK.with_borrow_mut(|d| {
        if d.target.is_none() {
            d.target = s.open.borrow().id.clone().or_else(|| {
                s.profiles
                    .borrow()
                    .iter()
                    .max_by_key(|p| p.last_use)
                    .map(|p| p.id.clone())
            });
        }
    });
    let ui = s.ui.global::<Ws>();
    let l = s.language();
    let grid = s.pref("ws-vista").as_deref() == Some("cuadricula");
    DESK.with_borrow_mut(|d| {
        let t = d.tabs[usize::from(d.collections)].clone();
        ui.set_collections(d.collections);
        if ui.get_text() != t.text.as_str() {
            ui.set_text(t.text.as_str().into());
        }
        ui.set_order(t.order as i32);
        ui.set_searched(!t.searched.is_empty());
        ui.set_grid(grid);
        renew(
            ui.get_tags(),
            t.tags.iter().map(|x| x.as_str().into()).collect(),
            |m| ui.set_tags(m),
        );
        renew(
            ui.get_tags_on(),
            ui.get_all_tags()
                .iter()
                .map(|x| t.tags.iter().any(|y| *y == x.as_str()))
                .collect(),
            |m| ui.set_tags_on(m),
        );
        ui.set_loading(d.loading);
        let page = d.page.clone();
        let items = page
            .as_ref()
            .map(|p| p.p.items.as_slice())
            .unwrap_or_default();
        ui.set_state(if let Some(e) = &d.error {
            ui.set_error(texts::error(e, &l).into());
            1
        } else if page.is_none() || d.loading && items.is_empty() {
            2
        } else if items.is_empty() {
            ui.set_nothing(
                if t.searched.is_empty() {
                    s.t(if t.tags.is_empty() {
                        "home.shelf_empty"
                    } else {
                        "ws.empty"
                    })
                } else {
                    s.fill("ws.without_results", &[("q", &t.searched)])
                }
                .into(),
            );
            3
        } else {
            0
        });
        let total = page.as_ref().map_or(0, |p| p.p.total);
        let pages = total.div_ceil(BY_PAGE).clamp(1, 1000);
        ui.set_page_text(
            s.fill(
                if total == 1 { "ws.page_one" } else { "ws.page" },
                &[
                    ("p", &t.page.to_string()),
                    ("n", &pages.to_string()),
                    ("t", &when::compact(total.into(), &l)),
                ],
            )
            .into(),
        );
        ui.set_before(t.page > 1 && !d.loading);
        ui.set_after(t.page < pages && !d.loading);
        let old = ui.get_items();
        let rows = items
            .iter()
            .enumerate()
            .map(|(k, i)| {
                let mut r = item(s, d, i, &l, grid);
                if let Some(was) = old.row_data(k).filter(|w| w.url == r.url) {
                    (r.pic, r.pictured) = (was.pic, was.pictured);
                }
                r
            })
            .collect();
        renew(old, rows, |m| ui.set_items(m));
        card(s, d, &l);
    });
}

fn card(s: &Rc<State>, d: &Desk, l: &str) {
    let ui = s.ui.global::<Ws>();
    let profiles = s.profiles.borrow();
    let new = d.collection.is_some().then(|| s.t("ws.new_profile"));
    let names = profiles.iter().map(|p| p.name.as_str().into());
    renew(
        ui.get_profiles(),
        new.iter().map(|t| t.into()).chain(names).collect(),
        |m| ui.set_profiles(m),
    );
    let target = profiles
        .iter()
        .position(|p| Some(&p.id) == d.target.as_ref());
    ui.set_target(match (&new, target) {
        (Some(_), Some(i)) if !d.into_new => i as i32 + 1,
        (Some(_), _) => 0,
        (None, target) => target.map_or(-1, |i| i as i32),
    });
    ui.set_card_error(
        d.error_card
            .as_deref()
            .map(|e| texts::error(e, l))
            .unwrap_or_default()
            .into(),
    );
    let kind = if d.error_card.is_some() {
        1
    } else if d.loading_card {
        2
    } else if d.card.is_some() {
        3
    } else if d.collection.is_some() {
        4
    } else {
        0
    };
    ui.set_card_state(kind);
    let Some(x) = d
        .card
        .as_ref()
        .map(|c| &c.card)
        .or(d.collection.as_ref().map(|c| &c.collection))
        .filter(|_| kind > 2)
    else {
        return;
    };
    let i = &x.item;
    let author = i
        .author
        .as_ref()
        .map(|a| format!("{a} · "))
        .unwrap_or_default();
    let mut c = WsCard {
        id: i.id.to_string().into(),
        title: i.title.as_str().into(),
        url: cover(i, 1024),
        written: !x.bbcode.trim().is_empty(),
        ..Default::default()
    };
    if let Some(col) = &d.collection {
        let already = col.items.iter().filter(|h| d.state(h).subscribed).count();
        c.sub = format!(
            "{author}{} · {}",
            s.count("ws.n_mods", i.children.len()),
            s.count("ws.already_subscribed", already)
        )
        .into();
        c.missing = if col.missing.is_empty() {
            Default::default()
        } else {
            s.count("ws.missing_many", col.missing.len()).into()
        };
        let old = ui.get_children();
        let rows = col.items.iter().enumerate().map(|(k, h)| {
            let url = if h.preview_view.is_empty() {
                Default::default()
            } else {
                images::address(&h.preview_view, h.updated, 128)
            };
            let was = old.row_data(k).filter(|w: &WsChild| w.url == url.as_str());
            WsChild {
                title: h.title.as_str().into(),
                on: d.chosen.contains(&h.id),
                done: d.state(h).subscribed,
                pictured: was.as_ref().is_some_and(|w| w.pictured),
                pic: was.map(|w| w.pic).unwrap_or_default(),
                url: url.into(),
            }
        });
        let rows = rows.collect();
        renew(old, rows, |m| ui.set_children(m));
        let fresh = fresh(d);
        ui.set_fresh(if fresh.is_empty() {
            Default::default()
        } else {
            s.count("ws.only_subscribe_n", fresh.len()).into()
        });
        let picked = d.picked();
        ui.set_picked(!picked.is_empty());
        ui.set_taken(picked.iter().any(|i| d.working.contains(i)));
    } else if let Some(k) = &d.card {
        let st = d.state(i);
        c.sub = format!(
            "{author}{} · {}",
            s.fill("ws.updated", &[("f", &when::day(i.updated.into(), l))]),
            texts::size(i.size.max(0) as u64, l)
        )
        .into();
        c.people = format!(
            "{}{}",
            s.fill(
                "ws.n_subscribers",
                &[("n", &when::compact(i.subscribers, l))]
            ),
            percent(i)
                .map(|p| format!(" · {}", s.fill("ws.n_rating", &[("p", &p.to_string())])))
                .unwrap_or_default()
        )
        .into();
        let needs = d.needs();
        c.working = [i.id].iter().chain(&needs).any(|i| d.working.contains(i));
        c.subscribed = st.subscribed;
        let lacking = || {
            let all = k.requirements.iter().map(|r| &r.item);
            all.filter(|i| !d.state(i).subscribed)
        };
        ui.set_lacking(lacking().next().is_some());
        let offered = !needs.is_empty() && !d.waiting && (target.is_some() || !st.subscribed);
        ui.set_brings(if offered {
            s.count("ws.brings", needs.len()).into()
        } else {
            Default::default()
        });
        ui.set_brings_new(
            match lacking().count() {
                0 => s.count("ws.brings_have", needs.len()),
                n => {
                    let size = if lacking().all(|i| i.size > 0) {
                        let bytes = lacking().map(|i| i.size as u64).sum();
                        format!(" ({})", texts::size(bytes, l))
                    } else {
                        String::new()
                    };
                    let title = lacking().next().map_or("", |i| &i.title);
                    s.count("ws.brings_new", n)
                        .replace("{s}", &size)
                        .replace("{m}", title)
                }
            }
            .into(),
        );
        c.progress = downloading(s, st).unwrap_or_default().into();
        renew(
            ui.get_card_tags(),
            i.tags.iter().map(|t| t.as_str().into()).collect(),
            |m| ui.set_card_tags(m),
        );
        ui.set_reqs_state(if d.waiting {
            0
        } else if k.requirements.is_empty() {
            1
        } else {
            2
        });
        renew(
            ui.get_reqs(),
            k.requirements
                .iter()
                .map(|r| WsReq {
                    title: r.item.title.as_str().into(),
                    done: d.state(&r.item).subscribed,
                })
                .collect(),
            |m| ui.set_reqs(m),
        );
    }
    let was = ui.get_card();
    if was.url == c.url {
        (c.pic, c.pictured) = (was.pic, was.pictured);
    } else if !c.url.is_empty() {
        let url = c.url.clone();
        images::ask(&url.clone(), move |p| {
            let Some(s) = state() else { return };
            let ui = s.ui.global::<Ws>();
            let mut now = ui.get_card();
            if now.url == url {
                match p {
                    Some(p) => (now.pic, now.pictured) = (p, true),
                    None => now.url = Default::default(),
                }
                ui.set_card(now);
            }
        });
        let now = ui.get_card();
        if now.url == c.url {
            (c.pic, c.pictured) = (now.pic, now.pictured);
        }
    }
    let same = was.id == c.id && was.written == c.written;
    if ui.get_card() != c {
        ui.set_card(c);
    }
    let letter = letter(s);
    if !same || ui.get_letter() != letter || ui.get_text_of() != i.updated as i32 {
        ui.set_letter(letter);
        ui.set_text_of(i.updated as i32);
        description(s, d, &x.bbcode);
    }
}

fn fresh(d: &Desk) -> Vec<u64> {
    let mut ids = d.picked();
    ids.retain(|id| !d.subscribed(*id));
    ids
}

fn letter(s: &State) -> i32 {
    s.pref("ws-letra")
        .and_then(|t| t.parse().ok())
        .unwrap_or(13)
        .clamp(11, 20)
}

struct Writer {
    letter: f32,
    sans: f32,
    mono: f32,
}

impl Writer {
    fn line(&self, d: &Desk, b: &Block, l: &bbcode::Line) -> BbLine {
        let mono = b.boxed == 2;
        let size = b.size * self.letter;
        let height = ((size * 64.0).round() * b.height + 0.001).floor() / 64.0;
        let of = (height / size / if mono { self.mono } else { self.sans } * 100_000.0) as i32;
        let spoiler = l.spoiler.clone();
        BbLine {
            text: StyledText::from_spans(&l.text, &l.styles, &l.links),
            empty: l.text.is_empty(),
            size,
            height,
            code: -of - if b.title { 1_000_000 } else { 0 },
            mono,
            soft: b.boxed == 1,
            spoiler: spoiler.as_ref().map_or(-1, |x| x.0 as i32),
            covered: spoiler.as_ref().is_some_and(|x| !d.seen.contains(&x.0)),
            from: spoiler.as_ref().map_or(0, |x| x.1.start as i32),
            to: spoiler.map_or(0, |x| x.1.end as i32),
        }
    }

    fn gap(&self, g: bbcode::Gap) -> f32 {
        g.px + g.lines * 1.5 * self.letter
    }
}

fn marks(b: &Block) -> (i32, slint::SharedString) {
    match b.marker.as_deref() {
        None => (0, Default::default()),
        Some("•") => (1, Default::default()),
        Some("◦") => (2, Default::default()),
        Some("▪") => (3, Default::default()),
        Some(n) => (4, format!("{n} ").into()),
    }
}

fn description(s: &Rc<State>, d: &Desk, text: &str) {
    let theme = s.ui.global::<Theme>();
    let w = Writer {
        letter: letter(s) as f32,
        sans: theme.get_sans_up() + theme.get_sans_down(),
        mono: theme.get_mono_up() + theme.get_mono_down(),
    };
    let all = bbcode::blocks(text);
    let out = all.iter().map(|b| {
        let (marks, marker) = marks(b);
        let mut x = BbBlock {
            outside: w.gap(b.outside),
            above: w.gap(b.above),
            below: w.gap(b.below),
            left: b.left,
            boxed: b.boxed.into(),
            opens: b.opens,
            closes: b.closes,
            marks,
            marker,
            ..Default::default()
        };
        match &b.what {
            What::Line(l) => x.line = w.line(d, b, l),
            What::Rule => x.kind = 1,
            What::Image(src) => (x.kind, x.url) = (2, src.as_str().into()),
            What::Video(url) => {
                (x.kind, x.url) = (3, url.as_str().into());
                x.line = w.line(
                    d,
                    b,
                    &bbcode::Line {
                        text: s.t("bb.video"),
                        links: vec![(0..s.t("bb.video").len(), url.clone())],
                        ..Default::default()
                    },
                );
            }
            What::Table(rows) => {
                x.kind = 4;
                table(s, d, &w, rows, &mut x);
            }
        }
        x
    });
    s.ui.global::<Ws>().set_text_blocks(list(out.collect()));
}

fn table(s: &Rc<State>, d: &Desk, w: &Writer, rows: &[(bool, Vec<Vec<Block>>)], x: &mut BbBlock) {
    const AROUND: f32 = 17.0;
    let columns = rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
    let (mut least, mut most) = (vec![AROUND; columns], vec![AROUND; columns]);
    let wide =
        |text: &str, size: f32, weight: i32| s.ui.invoke_text_width(text.into(), size, weight);
    for (_, cells) in rows {
        for (i, c) in cells.iter().enumerate() {
            for b in c {
                if let What::Line(l) = &b.what {
                    let weight = if b.title {
                        600
                    } else if l.styles.iter().any(|x| x.1 & bbcode::STRONG > 0) {
                        700
                    } else {
                        400
                    };
                    most[i] =
                        most[i].max(wide(&l.text, b.size * w.letter, weight) + b.left + AROUND);
                    let letters: std::collections::BTreeSet<char> = l.text.chars().collect();
                    for c in letters {
                        least[i] = least[i].max(
                            wide(c.encode_utf8(&mut [0; 4]), b.size * w.letter, weight)
                                + b.left
                                + AROUND,
                        );
                    }
                }
            }
        }
    }
    let piece = |b: &Block| {
        let (marks, marker) = marks(b);
        let line = match &b.what {
            What::Line(l) => w.line(d, b, l),
            What::Image(u) | What::Video(u) => w.line(
                d,
                b,
                &bbcode::Line {
                    text: u.clone(),
                    links: vec![(0..u.len(), u.clone())],
                    ..Default::default()
                },
            ),
            _ => BbLine::default(),
        };
        BbPiece {
            above: w.gap(b.above),
            left: b.left,
            marks,
            marker,
            line,
        }
    };
    x.least = least.iter().sum();
    x.most = most.iter().sum();
    x.rows = list(
        rows.iter()
            .map(|(head, cells)| BbRow {
                head: *head,
                cells: list(
                    most.iter()
                        .zip(&least)
                        .enumerate()
                        .map(|(i, (most, least))| BbCell {
                            least: *least,
                            most: *most,
                            pieces: list(
                                cells
                                    .get(i)
                                    .map(|c| c.iter().map(piece).collect())
                                    .unwrap_or_default(),
                            ),
                        })
                        .collect(),
                ),
            })
            .collect(),
    );
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Ws>();
    ui.set_grid(s.pref("ws-vista").as_deref() == Some("cuadricula"));
    ui.set_letter(letter(s));
    ui.set_wide(
        s.pref("ws-ancho-ficha")
            .and_then(|t| t.parse().ok())
            .filter(|v: &f32| *v > 0.0)
            .unwrap_or(380.0),
    );
    fn at(k: i32) -> Option<(u64, bool)> {
        DESK.with_borrow(|d| {
            d.page
                .as_ref()?
                .p
                .items
                .get(k as usize)
                .map(|i| (i.id, i.collection))
        })
    }
    fn edit(s: &Rc<State>, f: impl FnOnce(&mut Tab)) {
        DESK.with_borrow_mut(|d| {
            f(d.tab());
        });
        load(s);
    }
    on!(ui, on_entered, |s| enter(&s));
    ui.on_gone(leave);
    on!(ui, on_reload, |s| load(&s));
    on!(
        ui,
        on_open_item,
        |s, k| if let Some((id, collection)) = at(k) {
            open(&s, id, collection, false);
        }
    );
    on!(ui, on_subscribe_item, |s, k| if let Some((id, _)) = at(k) {
        subscribe_to(&s, vec![id], None);
    });
    on!(ui, on_written, |s| DESK.with_borrow_mut(
        |d| d.tab().text = s.ui.global::<Ws>().get_text().into()
    ));
    on!(ui, on_search, |s| edit(&s, |t| (t.page, t.searched) =
        (1, t.text.trim().to_string())));
    on!(ui, on_pick_order, |s, i| edit(&s, |t| (t.order, t.page) =
        (i as usize, 1)));
    on!(ui, on_toggle_tag, |s, tag| edit(&s, |t| {
        if t.tags.iter().any(|x| *x == tag.as_str()) {
            t.tags.retain(|x| *x != tag.as_str());
        } else {
            t.tags.push(tag.into());
        }
        t.page = 1;
    }));
    on!(ui, on_clear_tags, |s| edit(&s, |t| t.tags.clear()));
    on!(ui, on_turn, |s, by| edit(&s, |t| t.page =
        t.page.saturating_add_signed(by).max(1)));
    on!(ui, on_set_grid_view, |s, v| {
        s.remember("ws-vista", Some(if v { "cuadricula" } else { "lista" }));
        show(&s);
    });
    on!(ui, on_pick_tab, |s, collections| {
        let back = DESK.with_borrow_mut(|d| {
            if d.collections == collections {
                return None;
            }
            d.collections = collections;
            let k = steam::key(&d.tabs[usize::from(collections)].query(collections));
            if STEAM.with_borrow(|x| x.pages.get(&k).is_none()) {
                d.page = None;
            }
            (d.card, d.collection, d.error_card, d.loading_card) = (None, None, None, false);
            Some(d.tab().open.take())
        });
        if let Some(open_there) = back {
            if let Some(id) = open_there {
                open(&s, id, collections, false);
            }
            load(&s);
        }
    });
    on!(ui, on_open_link, |s| {
        let text = String::from(s.ui.global::<Ws>().get_link());
        match link_id(&text) {
            Some(id) => open(&s, id, true, false),
            None => {
                DESK.with_borrow_mut(|d| {
                    (d.error_card, d.loading_card) = (Some(s.t("ws.link_bad")), false)
                });
                show(&s);
            }
        }
    });
    on!(ui, on_open_steam, |s, own| {
        let id = DESK.with_borrow(|d| d.open()).filter(|_| own);
        let to = id.map_or_else(
            || "https://steamcommunity.com/app/108600/workshop/".to_string(),
            pzmm_core::zb::steam_workshop_url,
        );
        if let Err(e) = open_outside(&to) {
            s.fail(&e);
        }
    });
    on!(
        ui,
        on_open_url,
        |s, url| if let Err(e) = open_outside(&url) {
            s.fail(&e);
        }
    );
    on!(ui, on_subscribe, |s, add| {
        let (id, target, needs) = DESK.with_borrow(|d| (d.open(), d.target.clone(), d.needs()));
        let Some(id) = id else { return };
        let with_needs = s.ui.global::<Ws>().get_with_needs();
        let ids = if with_needs {
            [vec![id], needs].concat()
        } else {
            vec![id]
        };
        match target.filter(|_| add) {
            Some(profile) => {
                if !with_needs {
                    subscribe::leave_needs(&s, id, &profile);
                }
                let to = To {
                    profile,
                    main: with_needs.then_some(id),
                };
                bring(&s, ids, to);
            }
            None => {
                let mut fresh = ids;
                fresh.retain(|i| *i == id || DESK.with_borrow(|d| !d.subscribed(*i)));
                subscribe_to(&s, fresh, None);
            }
        }
    });
    on!(
        ui,
        on_unsubscribe,
        |s| if let Some(id) = DESK.with_borrow(|d| d.open()) {
            unsubscribe(&s, id);
        }
    );
    on!(ui, on_pick_target, |s, i| {
        DESK.with_borrow_mut(|d| {
            let new = usize::from(d.collection.is_some());
            d.into_new = (i as usize) < new;
            if !d.into_new {
                let all = s.profiles.borrow();
                d.target = all.get(i as usize - new).map(|p| p.id.clone());
            }
        });
        show(&s);
    });
    on!(ui, on_open_req, |s, i| {
        let id = DESK.with_borrow(|d| {
            d.card
                .as_ref()?
                .requirements
                .get(i as usize)
                .map(|r| (r.item.id, r.item.collection))
        });
        if let Some((id, collection)) = id {
            open(&s, id, collection, false);
        }
    });
    on!(ui, on_subscribe_reqs, |s| {
        let ids = DESK.with_borrow(|d| {
            d.card
                .iter()
                .flat_map(|c| &c.requirements)
                .filter(|r| !d.state(&r.item).subscribed)
                .map(|r| r.item.id)
                .collect()
        });
        subscribe_to(&s, ids, None);
    });
    on!(ui, on_choose_child, |s, i| {
        DESK.with_borrow_mut(|d| {
            let id = d
                .collection
                .as_ref()
                .and_then(|c| c.items.get(i as usize))
                .map(|h| h.id);
            if let Some(id) = id
                && !d.chosen.remove(&id)
            {
                d.chosen.insert(id);
            }
        });
        show(&s);
    });
    on!(ui, on_choose_all, |s, all| {
        DESK.with_borrow_mut(|d| {
            d.chosen = if all {
                d.collection
                    .iter()
                    .flat_map(|c| &c.items)
                    .map(|h| h.id)
                    .collect()
            } else {
                HashSet::new()
            }
        });
        show(&s);
    });
    on!(ui, on_subscribe_chosen, |s, add| {
        if !add {
            return subscribe_to(&s, DESK.with_borrow(fresh), None);
        }
        let (ids, to, title) = DESK.with_borrow(|d| {
            let title = d.collection.iter().map(|c| &c.collection.item.title);
            let to = d.target.clone().filter(|_| !d.into_new);
            (d.picked(), to, title.cloned().collect::<String>())
        });
        match to {
            Some(profile) => bring(
                &s,
                ids,
                To {
                    profile,
                    main: None,
                },
            ),
            None => bring_to_new(&s, ids, title),
        }
    });
    on!(ui, on_resize_letter, |s, by| {
        s.remember(
            "ws-letra",
            Some(&(letter(&s) + by).clamp(11, 20).to_string()),
        );
        show(&s);
    });
    on!(ui, on_widen, |s, w| s
        .remember("ws-ancho-ficha", Some(&w.round().to_string())));
    on!(ui, on_reveal, |s, n| {
        DESK.with_borrow_mut(|d| {
            d.seen.insert(n as usize);
        });
        DESK.with_borrow(|d| {
            if let Some(t) = d
                .card
                .as_ref()
                .map(|c| &c.card.bbcode)
                .or(d.collection.as_ref().map(|c| &c.collection.bbcode))
            {
                description(&s, d, t);
            }
        });
    });

    on!(ui, on_near, |s, i, near| {
        let ui = s.ui.global::<Ws>();
        let rows = ui.get_items();
        let Some(r) = rows
            .row_data(i as usize)
            .filter(|r| !r.url.is_empty() && r.pictured != near)
        else {
            return;
        };
        if !near {
            return rows.set_row_data(
                i as usize,
                WsItem {
                    pic: Default::default(),
                    pictured: false,
                    ..r
                },
            );
        }
        let url = r.url;
        images::ask(&url.clone(), move |p| {
            if let Some(mut r) = rows.row_data(i as usize).filter(|r| r.url == url) {
                match p {
                    Some(p) => (r.pic, r.pictured) = (p, true),
                    None => r.url = Default::default(),
                }
                rows.set_row_data(i as usize, r);
            }
        });
    });
    on!(ui, on_near_child, |s, i| {
        let rows = s.ui.global::<Ws>().get_children();
        let Some(url) = rows
            .row_data(i as usize)
            .filter(|r| !r.url.is_empty() && !r.pictured)
            .map(|r| r.url)
        else {
            return;
        };
        images::get(&url.clone(), move |p| {
            if let Some(r) = rows.row_data(i as usize).filter(|r| r.url == url) {
                rows.set_row_data(
                    i as usize,
                    WsChild {
                        pic: p,
                        pictured: true,
                        ..r
                    },
                );
            }
        });
    });
    on!(ui, on_near_picture, |s, i| {
        let rows = s.ui.global::<Ws>().get_text_blocks();
        let Some(url) = rows
            .row_data(i as usize)
            .filter(|r| r.kind == 2 && r.arrived == 0)
            .map(|r| r.url)
        else {
            return;
        };
        images::ask(&url.clone(), move |p| {
            if let Some(r) = rows.row_data(i as usize).filter(|r| r.url == url) {
                let link = || BbLine {
                    text: StyledText::from_spans(
                        &texts_of_image(),
                        &[],
                        &[(0..texts_of_image().len(), url.to_string())],
                    ),
                    ..r.line.clone()
                };
                rows.set_row_data(
                    i as usize,
                    match p {
                        Some(p) => BbBlock {
                            pic: p,
                            arrived: 1,
                            ..r
                        },
                        None => BbBlock {
                            arrived: 2,
                            line: link(),
                            ..r
                        },
                    },
                );
            }
        });
    });
}

fn texts_of_image() -> String {
    state().map(|s| s.t("bb.image")).unwrap_or_default()
}

fn link_id(text: &str) -> Option<u64> {
    let digits = |t: &str| {
        t.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()
    };
    let t = text.trim();
    if t.chars().all(|c| c.is_ascii_digit()) {
        return digits(t);
    }
    ["?id=", "&id="]
        .iter()
        .find_map(|k| t.find(k).and_then(|i| digits(&t[i + k.len()..])))
}
