use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use pzmm_app::ZbWorkshopCopy;
use pzmm_core::steamworks::LocalState;
use pzmm_core::zb::compare;
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;

use crate::order::list;
use crate::state::{State, attempt, job, state};
use crate::{Buddy, BuddyRef, Channel, Screen, Shell, clipboard, home, shell, subscribe, texts};

const CHANNELS: [(&str, u64); 2] = [("estable", 3_619_862_853), ("beta", 3_812_624_292)];

#[derive(Debug, PartialEq)]
enum Action {
    Subscribe,
    Downloading(u64),
    Install(String),
    Switch {
        v: String,
        from: String,
        from_v: String,
    },
    Update(String),
    Current,
}

pub fn channel_of(
    in_game: Option<&str>,
    copies: &[ZbWorkshopCopy],
    remembered: Option<&str>,
) -> Option<String> {
    let in_game = in_game?;
    let with: Vec<_> = copies
        .iter()
        .filter_map(|c| Some((c.channel.as_str(), c.version.as_deref()?)))
        .collect();
    let same: Vec<_> = with
        .iter()
        .filter(|(_, v)| compare(v, in_game) == Ordering::Equal)
        .collect();
    if let Some((c, _)) = same
        .iter()
        .find(|(c, _)| Some(*c) == remembered)
        .or(same.first())
    {
        return Some(c.to_string());
    }
    if let Some((c, _)) = with.iter().find(|(c, _)| Some(*c) == remembered) {
        return Some(c.to_string());
    }
    (with.len() == 1).then(|| with[0].0.to_string())
}

pub fn update_to_notify(
    in_game: Option<&str>,
    channel: Option<&str>,
    copies: &[ZbWorkshopCopy],
    notified: Option<&str>,
) -> Option<String> {
    let v = copies
        .iter()
        .find(|c| Some(c.channel.as_str()) == channel)?
        .version
        .as_deref()?;
    (compare(v, in_game?) == Ordering::Greater && Some(v) != notified).then(|| v.to_string())
}

fn action(
    channel: &str,
    copy: Option<&ZbWorkshopCopy>,
    local: Option<&LocalState>,
    in_game: Option<&str>,
    in_game_channel: Option<&str>,
) -> Action {
    if local.is_some_and(|l| !l.subscribed) {
        return Action::Subscribe;
    }
    let Some(v) = copy.and_then(|c| c.version.clone()) else {
        return local.map_or(Action::Subscribe, |l| {
            Action::Downloading(
                (l.downloaded * 200 + l.total)
                    .checked_div(l.total * 2)
                    .unwrap_or(0),
            )
        });
    };
    let Some(game) = in_game else {
        return Action::Install(v);
    };
    if let Some(from) = in_game_channel.filter(|c| *c != channel) {
        return Action::Switch {
            v,
            from: from.into(),
            from_v: game.into(),
        };
    }
    match compare(&v, game) {
        Ordering::Greater => Action::Update(v),
        Ordering::Equal => Action::Current,
        Ordering::Less => Action::Install(v),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pending {
    channel: String,
    since: i64,
    from: Option<String>,
}

fn should_install(p: &Pending, copies: &[ZbWorkshopCopy], local: Option<&LocalState>) -> bool {
    let Some(v) = copies
        .iter()
        .find(|c| c.channel == p.channel)
        .and_then(|c| c.version.as_ref())
    else {
        return false;
    };
    Some(v) != p.from.as_ref()
        || local.is_some_and(|l| l.subscribed && !l.downloading && l.installed && !l.update)
}

#[derive(Default)]
struct Flow {
    local: HashMap<u64, LocalState>,
    pending: Option<Pending>,
    error: Option<(String, String)>,
    ask: Option<String>,
    timer: slint::Timer,
}

thread_local!(static FLOW: RefCell<Flow> = RefCell::default());

fn id_of(channel: &str) -> u64 {
    CHANNELS
        .iter()
        .find(|(c, _)| *c == channel)
        .map_or(0, |(_, id)| *id)
}

fn set_error(s: &Rc<State>, error: Option<(String, String)>) {
    FLOW.with_borrow_mut(|f| f.error = error);
    show(s);
}

fn installed_channel(s: &State) -> Option<String> {
    let e = s.environment.borrow();
    let zb = &e.as_ref()?.zb;
    channel_of(
        zb.in_game.as_deref(),
        &zb.workshop,
        s.pref("zb-channel").as_deref(),
    )
}

fn states(_: &Rc<State>) {
    job(
        |x| x.workshop_states(CHANNELS.map(|(_, id)| id).to_vec()),
        |s, r| {
            if let Ok(all) = r {
                FLOW.with_borrow_mut(|f| f.local = all.into_iter().map(|l| (l.id, l)).collect());
                show(s);
            }
        },
    );
}

pub fn resume(s: &Rc<State>) {
    let Some(p) = s
        .pref("zb-pending")
        .and_then(|t| serde_json::from_str::<Pending>(&t).ok())
    else {
        return;
    };
    let now = s.source.now() * 1000;
    if now - p.since > 86_400_000 {
        return s.remember("zb-pending", Some(""));
    }
    wait(Pending { since: now, ..p });
}

fn wait(p: Pending) {
    FLOW.with_borrow_mut(|f| {
        f.pending = Some(p);
        f.timer
            .start(slint::TimerMode::Repeated, Duration::from_secs(2), || {
                if let Some(s) = state() {
                    shell::load_environment(&s);
                }
            });
    });
}

fn stop(s: &State) {
    FLOW.with_borrow_mut(|f| {
        f.timer.stop();
        f.pending = None;
    });
    s.remember("zb-pending", Some(""));
}

pub fn after_change(s: &Rc<State>) {
    let pending = FLOW.with_borrow(|f| f.pending.clone());
    if let Some(p) = &pending {
        let ready = {
            let e = s.environment.borrow();
            let Some(e) = &*e else { return };
            FLOW.with_borrow(|f| should_install(p, &e.zb.workshop, f.local.get(&id_of(&p.channel))))
        };
        if ready {
            stop(s);
            install(s, p.channel.clone());
        } else if s.source.now() * 1000 - p.since > 180_000 {
            stop(s);
            set_error(s, Some((p.channel.clone(), s.t("zb.timeout"))));
        } else {
            states(s);
        }
        return show(s);
    }
    show(s);
    let from = installed_channel(s);
    let new = {
        let e = s.environment.borrow();
        let Some(e) = &*e else { return };
        update_to_notify(
            e.zb.in_game.as_deref(),
            from.as_deref(),
            &e.zb.workshop,
            s.pref("zb-notified").as_deref(),
        )
    };
    if let (Some(v), Some(from)) = (new, from) {
        s.remember("zb-notified", Some(&v));
        let button = s.fill("zb.update", &[("v", &v)]);
        s.tell(
            s.fill("zb.update_available", &[("v", &v)]),
            false,
            None,
            Some((button, Box::new(move |s| install(s, from)))),
        );
    }
}

fn working(s: &State, on: bool) {
    s.ui.global::<Buddy>().set_working(on);
}

fn subscribe(s: &Rc<State>, channel: String) {
    set_error(s, None);
    working(s, true);
    let id = id_of(&channel);
    job(
        move |x| {
            x.workshop_subscribe(vec![id]).and_then(|refused| {
                refused
                    .into_iter()
                    .next()
                    .map_or(Ok(()), |(_, why)| Err(why))
            })
        },
        move |s, r| {
            working(s, false);
            if let Err(e) = r {
                return set_error(s, Some((channel, texts::error(&e, &s.language()))));
            }
            let from = s.environment.borrow().as_ref().and_then(|e| {
                e.zb.workshop
                    .iter()
                    .find(|c| c.channel == channel)?
                    .version
                    .clone()
            });
            let p = Pending {
                channel,
                since: s.source.now() * 1000,
                from,
            };
            s.remember("zb-pending", serde_json::to_string(&p).ok().as_deref());
            wait(p);
            shell::load_environment(s);
        },
    );
}

fn install(s: &Rc<State>, channel: String) {
    set_error(s, None);
    working(s, true);
    let asked = channel.clone();
    job(
        move |x| x.zb_install(asked),
        move |s, r| {
            working(s, false);
            match r {
                Ok(v) => {
                    s.remember("zb-channel", Some(&channel));
                    s.notify(s.fill("zb.installed_ok", &[("v", &v)]));
                    shell::load_environment(s);
                }
                Err(e) => set_error(s, Some((channel, texts::error(&e, &s.language())))),
            }
        },
    );
}

fn unsubscribe(s: &Rc<State>, channel: String) {
    set_error(s, None);
    let installed = installed_channel(s).as_deref() == Some(&channel);
    let id = id_of(&channel);
    job(
        move |x| x.workshop_unsubscribe(id),
        move |s, r| {
            if let Err(e) = r {
                return set_error(s, Some((channel, texts::error(&e, &s.language()))));
            }
            subscribe::forget(s, id);
            if FLOW.with_borrow(|f| f.pending.as_ref().is_some_and(|p| p.channel == channel)) {
                stop(s);
            }
            if installed {
                FLOW.with_borrow_mut(|f| f.ask = Some(channel));
            }
            states(s);
            show(s);
        },
    );
}

pub fn show(s: &Rc<State>) {
    if s.ui.global::<Shell>().get_screen() == Screen::Home {
        home::show(s);
    }
    let ui = s.ui.global::<Buddy>();
    let e = s.environment.borrow();
    let Some(e) = &*e else { return };
    let (zb, l) = (&e.zb, s.language());
    let from = channel_of(
        zb.in_game.as_deref(),
        &zb.workshop,
        s.pref("zb-channel").as_deref(),
    );
    let game = zb.in_game.as_deref();
    let name = |c: &str| s.t(&format!("zb.channel.{c}"));
    let rows = FLOW.with_borrow(|f| {
        CHANNELS.map(|(channel, id)| {
            let copy = zb.workshop.iter().find(|c| c.id == id);
            let a = action(channel, copy, f.local.get(&id), game, from.as_deref());
            let waiting = f.pending.as_ref().is_some_and(|p| p.channel == channel);
            let version = copy
                .and_then(|c| c.version.clone())
                .filter(|_| a != Action::Subscribe)
                .unwrap_or_default();
            let unsubscribe = a != Action::Subscribe;
            let (kind, text) = match a {
                Action::Subscribe => (i32::from(game.is_none()), s.t("zb.subscribe_install")),
                Action::Downloading(pct) => (2, s.count("zb.downloading", pct as usize)),
                Action::Current => (3, s.t("zb.on_day")),
                _ if waiting => (2, s.count("zb.downloading", 100)),
                Action::Install(v) => (1, s.fill("zb.install", &[("v", &v)])),
                Action::Update(v) => (1, s.fill("zb.update", &[("v", &v)])),
                Action::Switch { v, from, from_v } => (
                    0,
                    s.fill(
                        "zb.switch",
                        &[
                            ("c", &name(channel)),
                            ("v", &v),
                            ("f", &name(&from)),
                            ("w", &from_v),
                        ],
                    ),
                ),
            };
            Channel {
                channel: channel.into(),
                label: s.fill("zb.workshop", &[("c", &name(channel))]).into(),
                id: id.to_string().into(),
                version: version.into(),
                kind,
                text: text.into(),
                free: !(f.pending.is_some() && !unsubscribe),
                unsubscribe,
                error: f
                    .error
                    .as_ref()
                    .filter(|(c, _)| c == channel)
                    .map(|(_, t)| t.as_str())
                    .unwrap_or_default()
                    .into(),
                ask: f.ask.as_deref() == Some(channel) && game.is_some(),
            }
        })
    });
    ui.set_rows(list(rows.into()));
    ui.set_version(game.unwrap_or_default().into());
    ui.set_warning(
        zb.warning
            .as_deref()
            .map(|w| texts::error(w, &l))
            .unwrap_or_default()
            .into(),
    );
    let native = zb.agent.starts_with("-javaagent");
    let refs = [
        (zb.ref_json, "zb.json", true),
        (zb.ref_bat, "zb.bat", !native),
        (!zb.ref_steam.is_empty(), "zb.steam", true),
    ];
    ui.set_refs(list(
        refs.into_iter()
            .filter(|(.., there)| *there)
            .map(|(yes, key, _)| BuddyRef {
                yes,
                text: s.t(key).into(),
            })
            .collect(),
    ));
    let files = [
        (zb.ref_json, "ProjectZomboid64.json"),
        (zb.ref_bat, "ProjectZomboid64.bat"),
    ]
    .iter()
    .filter(|(yes, _)| *yes)
    .map(|(_, f)| *f)
    .collect::<Vec<_>>()
    .join(" · ");
    let agent = [("a", zb.agent.as_str())];
    ui.set_step_launch(
        if files.is_empty() {
            s.t("zb.remove.step_launch_nothing")
        } else {
            s.fill("zb.remove.step_launch", &[("f", &files), ("a", &zb.agent)])
        }
        .into(),
    );
    ui.set_steam_pending(!zb.ref_steam.is_empty());
    ui.set_steam_text(s.fill("zb.remove.steam_pending", &agent).into());
    ui.set_steam_how(s.fill("zb.remove.steam_how", &agent).into());
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Buddy>();
    on!(ui, on_entered, |s| {
        show(&s);
        states(&s);
    });
    on!(ui, on_act, |s, channel| {
        let channel = channel.to_string();
        let subscribed = {
            let e = s.environment.borrow();
            let copy = e
                .as_ref()
                .and_then(|e| e.zb.workshop.iter().find(|c| c.channel == channel));
            FLOW.with_borrow(|f| action(&channel, copy, f.local.get(&id_of(&channel)), None, None))
                != Action::Subscribe
        };
        if subscribed {
            install(&s, channel)
        } else {
            subscribe(&s, channel)
        }
    });
    on!(ui, on_unsubscribe, |s, channel| unsubscribe(
        &s,
        channel.into()
    ));
    on!(ui, on_keep, |s| {
        FLOW.with_borrow_mut(|f| f.ask = None);
        show(&s);
    });
    on!(ui, on_copy, |s| {
        let agent = s
            .environment
            .borrow()
            .as_ref()
            .map(|e| e.zb.agent.clone())
            .unwrap_or_default();
        clipboard::copy(&s.ui, &agent);
        s.notify(s.fill("zb.remove.copied", &[("a", &agent)]));
    });
    on!(ui, on_check, |s| {
        s.ui.global::<Buddy>().set_checking(true);
        attempt(
            |x| x.environment(),
            |s, e| {
                *s.environment.borrow_mut() = Some(e);
                shell::show(s);
                show(s);
            },
        );
        slint::Timer::single_shot(Duration::from_millis(600), || {
            if let Some(s) = state() {
                s.ui.global::<Buddy>().set_checking(false);
            }
        });
    });
    on!(ui, on_uninstall, |s| {
        working(&s, true);
        job(
            |x| x.zb_uninstall(),
            |s, r| {
                working(s, false);
                match r {
                    Ok(c) => {
                        s.notify(s.fill("zb.uninstalled", &[("c", &c)]));
                        s.ui.global::<Buddy>().set_confirm(false);
                        shell::load_environment(s);
                    }
                    Err(e) => s.fail(&e),
                }
            },
        );
    });
}
