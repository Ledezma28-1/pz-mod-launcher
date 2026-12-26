use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::profile;
use crate::state::{Action, State, attempt, job, state};
use crate::texts;

const PENDING: &str = "ws-pending-add";

type Each = Box<dyn Fn(&Rc<State>, u64)>;
type Then = Box<dyn FnOnce(&Rc<State>, Vec<u64>)>;

struct Run {
    left: Vec<u64>,
    total: usize,
    done: Vec<u64>,
    failures: Vec<String>,
    profile: Option<String>,
    each: Each,
    then: Then,
}

thread_local! {
    static RUNS: RefCell<(u32, BTreeMap<u32, Run>)> = const { RefCell::new((0, BTreeMap::new())) };
    static ADDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn subscribe(
    s: &Rc<State>,
    mut ids: Vec<u64>,
    profile: Option<String>,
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
                profile,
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
                            return Some(r2.profile.clone());
                        }
                    },
                    Err(e) => {
                        r2.failures.push(texts::error(&e, &l));
                        r2.left.clear();
                    }
                }
                None
            });
            if let Some(profile) = done {
                let run = RUNS.with_borrow_mut(|(_, all)| all.remove(&n));
                if let Some(run) = run {
                    (run.each)(s, id);
                    RUNS.with_borrow_mut(|(_, all)| all.insert(n, run));
                }
                if let Some(p) = profile {
                    let mut all = pending(s);
                    all.retain(|x| x.0 != id);
                    all.push((id, p));
                    remember(s, &all);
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
    add_downloaded(s);
    if r.done.len() == r.total {
        s.notify(if r.total == 1 {
            s.t("ws.subscribed_ok")
        } else {
            s.count(
                if r.profile.is_some() {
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

fn pending(s: &State) -> Vec<(u64, String)> {
    s.pref(PENDING)
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn remember(s: &State, all: &[(u64, String)]) {
    s.remember(PENDING, serde_json::to_string(all).ok().as_deref());
}

pub fn add_downloaded(s: &Rc<State>) {
    if pending(s).is_empty() || ADDING.replace(true) {
        return;
    }
    job(
        |x| x.library(),
        |s, r| {
            ADDING.set(false);
            let mods = match r {
                Ok(m) => m,
                Err(e) => return s.fail(&e),
            };
            for (ws, profile) in pending(s) {
                let of: Vec<_> = mods
                    .iter()
                    .filter(|m| m.workshop_id == Some(ws) && m.id.is_some())
                    .collect();
                if of.is_empty() || of.iter().any(|m| m.pending) {
                    continue;
                }
                let (keys, name, to) = (
                    of.iter().map(|m| m.key.clone()).collect(),
                    of[0].name.clone(),
                    profile.clone(),
                );
                job(
                    move |x| {
                        x.add(to.clone(), keys, None, None).map_err(|e| {
                            (
                                e,
                                x.profiles().is_ok_and(|p| p.0.iter().any(|p| p.id == to)),
                            )
                        })
                    },
                    move |s, r| {
                        match &r {
                            Ok(()) => {
                                let of = s
                                    .profiles
                                    .borrow()
                                    .iter()
                                    .find(|p| p.id == profile)
                                    .map(|p| p.name.clone())
                                    .unwrap_or_default();
                                s.notify(s.fill("ws.added_auto", &[("m", &name), ("p", &of)]));
                                if s.open.borrow().id.as_ref() == Some(&profile) {
                                    profile::load(s);
                                }
                            }
                            Err((e, true)) => return s.fail(e),
                            Err(_) => {}
                        }
                        let mut all = pending(s);
                        all.retain(|x| x.0 != ws);
                        remember(s, &all);
                    },
                );
            }
        },
    );
}

pub fn add_to(_: &Rc<State>, id: u64, profile: String, name: String) {
    let to = profile.clone();
    attempt(
        move |x| {
            let keys: Vec<String> = x
                .library()?
                .into_iter()
                .filter(|m| m.workshop_id == Some(id) && m.id.is_some())
                .map(|m| m.key)
                .collect();
            let n = keys.len();
            if n > 0 {
                x.add(to, keys, None, None)?;
            }
            Ok(n)
        },
        move |s, n| {
            if n == 0 {
                return s.tell(s.t("ws.no_mods"), true, None, None);
            }
            s.notify(s.fill("ws.added_a", &[("n", &n.to_string()), ("p", &name)]));
            if state().is_some_and(|s| s.open.borrow().id.as_ref() == Some(&profile)) {
                profile::load(s);
            }
        },
    );
}
