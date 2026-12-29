use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use pzmm_app::{AddedItems, R, WaitingItem};

use crate::profile;
use crate::shell;
use crate::state::{Action, State, job};
use crate::texts;

const PENDING: &str = "ws-pending-add";
const NEEDS: &str = "ws-pending-needs";

#[derive(Clone)]
pub struct To {
    pub profile: String,
    pub main: Option<u64>,
}

type Each = Box<dyn Fn(&Rc<State>, u64)>;
type Then = Box<dyn FnOnce(&Rc<State>, Vec<u64>)>;

struct Run {
    left: Vec<u64>,
    total: usize,
    done: Vec<u64>,
    failures: Vec<String>,
    to: Option<To>,
    each: Each,
    then: Then,
}

thread_local! {
    static RUNS: RefCell<(u32, BTreeMap<u32, Run>)> = const { RefCell::new((0, BTreeMap::new())) };
    static ADDING: Cell<bool> = const { Cell::new(false) };
    static AGAIN: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

pub fn subscribe(
    s: &Rc<State>,
    mut ids: Vec<u64>,
    to: Option<To>,
    each: impl Fn(&Rc<State>, u64) + 'static,
    then: impl FnOnce(&Rc<State>, Vec<u64>) + 'static,
) {
    ids.reverse();
    let n = RUNS.with_borrow_mut(|(last, all)| {
        *last += 1;
        all.insert(
            *last,
            Run {
                total: ids.len(),
                left: ids,
                done: Vec::new(),
                failures: Vec::new(),
                to,
                each: Box::new(each),
                then: Box::new(then),
            },
        );
        *last
    });
    next(s, n);
}

fn next(s: &Rc<State>, n: u32) {
    let now = RUNS.with_borrow_mut(|(_, all)| {
        let r = all.get_mut(&n)?;
        Some((r.left.pop(), r.done.len() + r.failures.len() + 1, r.total))
    });
    let Some((id, at, total)) = now else { return };
    let Some(id) = id else { return end(s, n) };
    if total > 1 {
        let stop: Action = Box::new(move |_| {
            RUNS.with_borrow_mut(|(_, all)| all.get_mut(&n).map(|r| r.left.clear()));
        });
        s.tell(
            s.fill(
                "ws.subscribing",
                &[("c", &at.to_string()), ("n", &total.to_string())],
            ),
            false,
            None,
            Some((s.t("ws.subscribe_stop"), stop)),
        );
    }
    job(
        move |x| x.workshop_subscribe(vec![id]),
        move |s, r| {
            let l = s.language();
            let done = RUNS.with_borrow_mut(|(_, all)| {
                let r2 = all.get_mut(&n)?;
                match r {
                    Ok(refused) => match refused.first() {
                        Some((_, why)) => r2.failures.push(texts::error(why, &l)),
                        None => {
                            r2.done.push(id);
                            return Some(r2.to.clone());
                        }
                    },
                    Err(e) => {
                        r2.failures.push(texts::error(&e, &l));
                        r2.left.clear();
                    }
                }
                None
            });
            if let Some(to) = done {
                let run = RUNS.with_borrow_mut(|(_, all)| all.remove(&n));
                if let Some(run) = run {
                    (run.each)(s, id);
                    RUNS.with_borrow_mut(|(_, all)| all.insert(n, run));
                }
                if let Some(to) = to {
                    wait(s, &[id], &to);
                }
            }
            next(s, n);
        },
    );
}

fn end(s: &Rc<State>, n: u32) {
    let Some(r) = RUNS.with_borrow_mut(|(_, all)| all.remove(&n)) else {
        return;
    };
    add_downloaded(s, None);
    if r.done.len() == r.total {
        s.notify(if r.total == 1 {
            s.t("ws.subscribed_ok")
        } else {
            s.count(
                if r.to.is_some() {
                    "share.subscribed"
                } else {
                    "ws.subscribed_many_ok"
                },
                r.total,
            )
        });
    } else {
        let mut said = Vec::new();
        if r.total > 1 {
            said.push(s.fill(
                "ws.subscribed_part",
                &[
                    ("c", &r.done.len().to_string()),
                    ("n", &r.total.to_string()),
                ],
            ));
        }
        said.extend(r.failures.first().cloned());
        s.tell(said.join(" "), !r.failures.is_empty(), None, None);
    }
    (r.then)(s, r.done);
}

type Pending = Vec<(u64, String)>;

fn pending(s: &State) -> Pending {
    read(s, PENDING)
}

type Needs = Vec<(u64, String, u64)>;

fn needs(s: &State) -> Needs {
    read(s, NEEDS)
}

pub fn forget(s: &State, id: u64) {
    let (all, needs) = without(pending(s), needs(s), id);
    remember(s, &all, &needs);
}

pub fn leave_needs(s: &State, id: u64, profile: &str) {
    let (mut all, mut needs) = (pending(s), needs(s));
    release(&mut all, &mut needs, id, |p| p == profile);
    remember(s, &all, &needs);
}

fn without(mut all: Pending, mut needs: Needs, id: u64) -> (Pending, Needs) {
    all.retain(|x| x.0 != id);
    needs.retain(|n| n.0 != id);
    release(&mut all, &mut needs, id, |_| true);
    (all, needs)
}

fn release(all: &mut Pending, needs: &mut Needs, id: u64, of: impl Fn(&str) -> bool) {
    all.retain(|x| {
        let mut why = needs.iter().filter(|n| n.0 == x.0 && n.1 == x.1).peekable();
        x.0 == id || !of(&x.1) || why.peek().is_none() || why.any(|n| n.2 != id)
    });
    needs.retain(|n| n.2 != id || !of(&n.1));
}

fn read<T: serde::de::DeserializeOwned>(s: &State, key: &str) -> Vec<T> {
    s.pref(key)
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn remember(s: &State, all: &[(u64, String)], needs: &[(u64, String, u64)]) {
    s.remember(PENDING, serde_json::to_string(all).ok().as_deref());
    s.remember(NEEDS, serde_json::to_string(needs).ok().as_deref());
}

pub fn wait(s: &State, ids: &[u64], to: &To) {
    let (all, needs) = with(pending(s), needs(s), ids, to);
    remember(s, &all, &needs);
}

fn with(mut all: Pending, mut needs: Needs, ids: &[u64], to: &To) -> (Pending, Needs) {
    for id in ids {
        let one = (*id, to.profile.clone());
        let same = |n: &(u64, String, u64)| n.0 == one.0 && n.1 == one.1;
        let waits = all.contains(&one);
        let because = needs.iter().any(|n| same(n) && n.2 != one.0);
        let chosen = to.main.is_none_or(|m| m == *id);
        if chosen {
            needs.retain(|n| !same(n));
        }
        if let Some(main) = to.main.filter(|_| chosen || !waits || because) {
            let need = (one.0, one.1.clone(), main);
            if !needs.contains(&need) {
                needs.push(need);
            }
        }
        if !waits {
            all.push(one);
        }
    }
    (all, needs)
}

type Asked = Option<(String, Vec<u64>)>;

pub fn add_downloaded(s: &Rc<State>, asked: Asked) {
    if asked.is_none() && RUNS.with_borrow(|(_, all)| !all.is_empty()) {
        return;
    }
    let (all, needs) = (pending(s), needs(s));
    if all.is_empty() {
        return;
    }
    if ADDING.replace(true) {
        return AGAIN.with_borrow_mut(|a| {
            let before = a.take().flatten();
            *a = Some(asked.or(before));
        });
    }
    let mut by: BTreeMap<String, Vec<WaitingItem>> = BTreeMap::new();
    for (id, profile) in all {
        let needed_by = needs.iter().find(|n| n.0 == id && n.1 == profile);
        let needed_by = needed_by.map(|n| n.2);
        by.entry(profile)
            .or_default()
            .push(WaitingItem { id, needed_by });
    }
    let of = asked.as_ref().map(|a| a.0.clone());
    job(
        move |x| {
            let add = |(profile, mut items): (String, Vec<WaitingItem>)| {
                items.sort_by_key(|i| i.needed_by.is_none_or(|main| main == i.id));
                let now = of.as_ref() == Some(&profile);
                let r = x.add_items(profile.clone(), items, now);
                let name = x.profiles().map(|(all, _)| {
                    let own = all.into_iter().find(|p| p.id == profile);
                    own.map(|p| p.name)
                });
                (profile, r, name)
            };
            by.into_iter().map(add).collect::<Vec<_>>()
        },
        move |s, all| {
            ADDING.set(false);
            for (profile, r, name) in all {
                let ids = asked.as_ref().filter(|a| a.0 == profile);
                added(s, &profile, r, name, ids.map(|a| a.1.as_slice()));
            }
            if let Some(asked) = AGAIN.take() {
                add_downloaded(s, asked);
            }
        },
    );
}

fn added(
    s: &Rc<State>,
    profile: &str,
    r: R<AddedItems>,
    name: R<Option<String>>,
    asked: Option<&[u64]>,
) {
    let done = match &r {
        Ok(a) => Some(&a.items),
        Err(_) if matches!(name, Ok(None)) => None,
        Err(e) => return s.fail(e),
    };
    let left =
        |id: u64, of: &str| of != profile || done.as_ref().is_some_and(|done| !done.contains(&id));
    let (mut all, mut needs) = (pending(s), needs(s));
    all.retain(|x| left(x.0, &x.1));
    needs.retain(|x| left(x.0, &x.1));
    remember(s, &all, &needs);

    let names = r.map(|a| a.names).unwrap_or_default();
    let of = |x: &&(u64, String)| x.1 == profile && asked.is_some_and(|ids| ids.contains(&x.0));
    let waiting = all.iter().filter(of).count();
    let mut said = match names.as_slice() {
        [] if asked.is_none() => return,
        [] if waiting == 0 => s.t("ws.added_already"),
        [] => String::new(),
        [one] => s.fill("ws.added_auto", &[("m", one)]),
        more => s.count("ws.added_many", more.len()),
    };
    if waiting > 0 {
        said = format!("{said} {}", s.count("ws.added_later", waiting));
    }
    s.notify(
        said.trim_start()
            .replace("{p}", &name.ok().flatten().unwrap_or_default()),
    );
    if !names.is_empty() {
        shell::load_profiles(s, None);
        if s.open.borrow().id.as_deref() == Some(profile) {
            profile::load(s);
        }
    }
}
