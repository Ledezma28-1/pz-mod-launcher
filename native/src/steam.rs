use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use pzmm_app::{Featured, R, WorkshopCollection, WorkshopDetails, WorkshopPage};
use pzmm_core::steamworks::Query;
use serde::{Deserialize, Serialize};

use crate::home;
use crate::state::{State, job, state};

const FRESH: i64 = 600;
const MAX_PAGES: usize = 40;
const MAX_CARDS: usize = 300;
const MAX_COLLECTIONS: usize = 60;

pub struct Kept<K, V>(Vec<(K, V)>);

impl<K, V> Default for Kept<K, V> {
    fn default() -> Self {
        Kept(Vec::new())
    }
}

impl<K: PartialEq, V> Kept<K, V> {
    pub fn get(&self, k: &K) -> Option<&V> {
        self.0.iter().find(|x| x.0 == *k).map(|x| &x.1)
    }

    fn put(&mut self, k: K, v: V) {
        self.0.retain(|x| x.0 != k);
        self.0.push((k, v));
    }

    fn touch(&mut self, k: &K) {
        if let Some(i) = self.0.iter().position(|x| x.0 == *k) {
            let x = self.0.remove(i);
            self.0.push(x);
        }
    }

    fn forget(&mut self, k: &K) {
        self.0.retain(|x| x.0 != *k);
    }

    fn trim(&mut self, most: usize) {
        self.0.drain(..self.0.len().saturating_sub(most));
    }

    fn older(&mut self, mut read: Vec<(K, V)>) {
        read.retain(|x| self.get(&x.0).is_none());
        read.append(&mut self.0);
        self.0 = read;
    }
}

#[derive(Serialize, Deserialize)]
pub struct Page {
    pub p: WorkshopPage,
    pub when: i64,
}

#[derive(Serialize, Deserialize)]
pub struct Card {
    pub card: WorkshopDetails,
    #[serde(default)]
    pub requirements: Vec<WorkshopDetails>,
}

type Asker = Box<dyn FnOnce(&Rc<State>, Result<Rc<Page>, String>)>;

#[derive(Default)]
pub struct Steam {
    pub featured: Option<Featured>,
    pub unread: bool,
    pub updating: bool,
    pub error: Option<String>,
    pub pages: Kept<String, Rc<Page>>,
    pub cards: Kept<u64, Rc<Card>>,
    pub collections: Kept<u64, Rc<WorkshopCollection>>,
    checked: Kept<u64, i64>,
    waiting: HashMap<String, Vec<Asker>>,
    saving: slint::Timer,
}

#[derive(Deserialize)]
struct Saved {
    version: u32,
    pages: Vec<(String, Page)>,
    cards: Vec<(u64, Card)>,
    collections: Vec<(u64, WorkshopCollection)>,
    checked: Vec<(u64, i64)>,
}

thread_local!(pub static STEAM: RefCell<Steam> = RefCell::new(Steam { unread: true, ..Default::default() }));

pub fn key(q: &Query) -> String {
    serde_json::to_string(q).unwrap_or_default()
}

pub fn preload(_: &Rc<State>) {
    job(
        |x| {
            let saved = x
                .workshop_cache()
                .ok()
                .flatten()
                .and_then(|t| serde_json::from_str::<Saved>(&t).ok());
            (
                x.featured().ok().flatten(),
                saved.filter(|s| s.version == 2),
            )
        },
        |s, (featured, saved)| {
            STEAM.with_borrow_mut(|x| {
                x.unread = false;
                x.featured = x.featured.take().or(featured);
                if let Some(d) = saved {
                    x.pages
                        .older(d.pages.into_iter().map(|(k, v)| (k, Rc::new(v))).collect());
                    x.cards
                        .older(d.cards.into_iter().map(|(k, v)| (k, Rc::new(v))).collect());
                    x.collections.older(
                        d.collections
                            .into_iter()
                            .map(|(k, v)| (k, Rc::new(v)))
                            .collect(),
                    );
                    x.checked.older(d.checked);
                }
            });
            home::follow(s);
        },
    );
}

pub fn fetch(
    _: &Rc<State>,
    q: Query,
    then: impl FnOnce(&Rc<State>, Result<Rc<Page>, String>) + 'static,
) {
    let k = key(&q);
    let first = STEAM.with_borrow_mut(|x| {
        let all = x.waiting.entry(k.clone()).or_default();
        all.push(Box::new(then));
        all.len() == 1
    });
    if !first {
        return;
    }
    job(
        move |x| x.workshop_search(q),
        move |s, r: R<WorkshopPage>| {
            let r = r.map(|p| {
                Rc::new(Page {
                    p,
                    when: s.source.now() * 1000,
                })
            });
            let asked = STEAM.with_borrow_mut(|x| {
                if let Ok(p) = &r {
                    for i in &p.p.items {
                        if x.cards
                            .get(&i.id)
                            .is_some_and(|c| c.card.item.updated != i.updated)
                        {
                            x.cards.forget(&i.id);
                        }
                        if x.collections
                            .get(&i.id)
                            .is_some_and(|c| c.collection.item.updated != i.updated)
                        {
                            x.collections.forget(&i.id);
                        }
                    }
                    x.pages.put(k.clone(), p.clone());
                }
                x.waiting.remove(&k).unwrap_or_default()
            });
            save_soon();
            asked.into_iter().for_each(|then| then(s, r.clone()));
        },
    );
}

pub fn is_old(s: &State, when: i64) -> bool {
    s.source.now() * 1000 - when > FRESH * 1000
}

pub fn keep(
    s: &State,
    id: u64,
    card: Option<Rc<Card>>,
    collection: Option<Rc<WorkshopCollection>>,
) {
    STEAM.with_borrow_mut(|x| {
        if let Some(c) = card {
            x.cards.put(id, c);
        }
        if let Some(c) = collection {
            x.collections.put(id, c);
        }
        x.checked.put(id, s.source.now() * 1000);
    });
    save_soon();
}

pub fn touch(id: u64) {
    STEAM.with_borrow_mut(|x| {
        x.cards.touch(&id);
        x.collections.touch(&id);
    });
}

pub fn revalidate(s: &Rc<State>, id: u64, then: impl FnOnce(&Rc<State>) + Send + 'static) {
    let Some(saved) = STEAM.with_borrow_mut(|x| {
        if !is_old(s, x.checked.get(&id).copied().unwrap_or(0)) {
            return None;
        }
        x.checked.put(id, s.source.now() * 1000);
        x.cards
            .get(&id)
            .map(|c| c.card.item.updated)
            .or(x.collections.get(&id).map(|c| c.collection.item.updated))
    }) else {
        return;
    };
    job(
        move |x| x.workshop_check(vec![id]),
        move |s, r| {
            if r.ok()
                .and_then(|v| v.first().map(|x| x.1))
                .is_some_and(|now| now != saved)
            {
                STEAM.with_borrow_mut(|x| {
                    x.cards.forget(&id);
                    x.collections.forget(&id);
                });
                save_soon();
                then(s);
            }
        },
    );
}

fn save_soon() {
    STEAM.with_borrow(|x| {
        x.saving
            .start(slint::TimerMode::SingleShot, Duration::from_secs(2), || {
                if state().is_none() {
                    return;
                }
                #[derive(Serialize)]
                struct Out<'a> {
                    version: u32,
                    pages: Vec<(&'a String, &'a Page)>,
                    cards: Vec<(u64, &'a Card)>,
                    collections: Vec<(u64, &'a WorkshopCollection)>,
                    checked: &'a [(u64, i64)],
                }
                let text = STEAM.with_borrow_mut(|x| {
                    x.pages.trim(MAX_PAGES);
                    x.cards.trim(MAX_CARDS);
                    x.collections.trim(MAX_COLLECTIONS);
                    x.checked.trim(MAX_CARDS + MAX_COLLECTIONS);
                    let out = Out {
                        version: 2,
                        pages: x.pages.0.iter().map(|(k, v)| (k, &**v)).collect(),
                        cards: x.cards.0.iter().map(|(k, v)| (*k, &**v)).collect(),
                        collections: x.collections.0.iter().map(|(k, v)| (*k, &**v)).collect(),
                        checked: &x.checked.0,
                    };
                    serde_json::to_string(&out)
                });
                if let Ok(t) = text {
                    job(move |x| x.workshop_cache_write(t), |_, _| ());
                }
            });
    });
}

pub fn forget() {
    STEAM.with_borrow_mut(|x| *x = Steam::default());
}

pub fn revalidate_featured(s: &Rc<State>) {
    let old = STEAM.with_borrow(|x| {
        !x.unread && s.source.now() - x.featured.as_ref().map_or(0, |f| f.parsed as i64) >= FRESH
    });
    if old {
        update_featured(s);
    }
}

pub fn update_featured(s: &Rc<State>) {
    if STEAM.with_borrow(|x| x.updating) {
        return;
    }
    STEAM.with_borrow_mut(|x| (x.updating, x.error) = (true, None));
    home::show(s);
    job(
        |x| x.featured_refresh(),
        |s, r| {
            STEAM.with_borrow_mut(|x| {
                x.updating = false;
                match r {
                    Ok(f) => x.featured = Some(f),
                    Err(e) => x.error = Some(e),
                }
            });
            home::show(s);
        },
    );
}
