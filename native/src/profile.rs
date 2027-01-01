use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use pzmm_app::{
    Event, ModDetails, OrderProposal, ProfileView, R, Row, SaveCopy, SaveCopyPhase, ServerItems,
    SessionState, Trial, TrialPhase, ViewProgress, WindowAction,
};
use pzmm_core::conflicts::Fix;
use pzmm_core::diagnosis::EndKind;
use pzmm_core::meter::MeterView;
use pzmm_core::modinfo::normalize_id;
use pzmm_core::profiles::GameListChange;
use pzmm_core::saves::SaveGap;
use pzmm_core::sections::Layout;
use slint::ComponentHandle;

use crate::source::Source;
use crate::state::{State, attempt, job, state};
use crate::{
    Copying, Profile, Run, Screen, Shell, Tab, bisect, conflicts, console, details, export, groups,
    home, library, maps, meter, notices, order, profile_settings, sandbox, saves, shell, subscribe,
    texts, updates, workshop,
};

pub type Undo = Box<dyn FnOnce(&Source) -> R<()> + Send>;

#[derive(Default)]
pub struct Open {
    pub id: Option<String>,
    pub view: Option<Rc<ProfileView>>,
    names: HashMap<String, String>,
    pub selection: Option<String>,
    pub marked: HashSet<String>,
    pub game_list: Option<GameListChange>,
    pub gaps: Vec<SaveGap>,
    pub skipped: HashSet<String>,
    pub server: Option<ServerItems>,
    pub proposal: Option<OrderProposal>,
    pub proposal_section: Option<String>,
    pub session: Option<SessionState>,
    pub starting: bool,
    pub trial: Option<Trial>,
    trial_opened: bool,
    pub meters: HashMap<String, MeterView>,
    pub meters_asked: HashSet<String>,
    pub details: Option<R<ModDetails>>,
    pub items: Vec<groups::Item>,
    pub dragging: Option<String>,
    pub by_hand: bool,
    pub anchor: Option<String>,
    asked: u64,
    shown: u64,
}

impl Open {
    fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    pub fn playing(&self) -> bool {
        self.session.as_ref().is_some_and(|x| !x.finished)
    }
}

#[derive(Default)]
pub struct Did {
    pub view: Option<ProfileView>,
    pub undo: Option<Undo>,
}

impl State {
    pub fn view(&self) -> Option<Rc<ProfileView>> {
        self.open.borrow().view.clone()
    }

    pub fn mod_name<'a>(&self, id: &'a str) -> Cow<'a, str> {
        match self.open.borrow().names.get(id) {
            Some(n) => n.clone().into(),
            None => id.into(),
        }
    }

    pub fn named(&self, text: &str) -> String {
        quotes(text, &self.open.borrow().names)
    }

    pub fn taken(&self) -> bool {
        self.ui.global::<Profile>().get_taken()
    }
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Profile>();
    on!(ui, on_reload, |s| load(&s));
    on!(ui, on_entered, |s| if s.view().is_some() {
        tab(&s, true);
    });
    on!(ui, on_sort, |s| propose(&s, None));
    on!(ui, on_play, |s| play(&s));
    on!(ui, on_stop, |s| {
        s.ui.global::<Profile>().set_stopping(true);
        job(
            |x| x.stop(),
            |s, r| {
                s.ui.global::<Profile>().set_stopping(false);
                if let Err(e) = r {
                    s.fail(&e);
                }
            },
        );
    });
    ui.on_cancel_trial(|| job(|x| x.trial_cancel(), |_, _| ()));
    on!(ui, on_first, |s, import| {
        let name = s.t(if import {
            "empty.profiles.imported_name"
        } else {
            "empty.profiles.name_empty"
        });
        attempt(
            move |x| x.create(name, import),
            move |s, p| shell::created(s, p, import),
        );
    });
    let shell = s.ui.global::<Shell>();
    shell.on_undo(|| {
        let Some(s) = state() else { return };
        let undo = s.undo.borrow_mut().take();
        if let Some(undo) = undo {
            s.clear_notice();
            run(
                &s,
                None,
                move |x, _| undo(x).map(|()| Did::default()),
                |_, _| (),
            );
        } else if s.action.borrow().is_some() {
            s.ui.global::<Shell>().invoke_act();
        }
    });
    shell.on_act(|| {
        let Some(s) = state() else { return };
        let act = s.action.borrow_mut().take();
        if let Some(act) = act {
            s.clear_notice();
            act(&s);
        }
    });
    shell.on_cancel_copy(|| job(|x| x.save_copy_cancel(), |_, _| ()));
}

pub fn close(s: &Rc<State>) {
    *s.open.borrow_mut() = Open::default();
    s.ui.global::<Profile>().set_ready(false);
}

pub fn choose(s: &Rc<State>, id: &str) {
    s.ui.global::<Shell>().set_screen(Screen::Profile);
    mark_used(s, id);
    select(s, id);
}

pub fn select(s: &Rc<State>, id: &str) {
    {
        let mut o = s.open.borrow_mut();
        if o.id.as_deref() == Some(id) && o.view.is_some() {
            return;
        }
        o.id = Some(id.into());
        o.selection = None;
        o.marked.clear();
        o.proposal = None;
        o.skipped.clear();
        (o.game_list, o.server) = (None, None);
        o.gaps.clear();
    }
    s.ui.global::<Shell>().set_profile(id.into());
    s.ui.global::<Profile>().set_show_detail(false);
    load(s);
}

fn mark_used(s: &Rc<State>, id: &str) {
    if let Some(p) = s.profiles.borrow_mut().iter_mut().find(|p| p.id == id) {
        p.last_use = Some(s.source.now() as u64);
    }
    let id = id.to_string();
    job(move |x| x.touch(id), |_, _| ());
}

pub fn load(s: &Rc<State>) {
    let Some(id) = s.open.borrow().id.clone() else {
        return;
    };
    let ui = s.ui.global::<Profile>();
    let same = s.view().is_some_and(|v| v.id == id);
    if !same {
        ui.set_ready(false);
        ui.set_stage("".into());
    }
    ui.set_error("".into());
    let turn = s.open.borrow_mut().ask();
    load_extras(s);
    let asked = id.clone();
    job(
        move |x| x.view(asked),
        move |s, r| {
            if s.open.borrow().id.as_deref() != Some(&id) {
                return;
            }
            match r {
                Ok(v) => receive_view(s, v, turn),
                Err(e) => {
                    s.ui.global::<Profile>()
                        .set_error(texts::error(&e, &s.language()).into())
                }
            }
        },
    );
}

fn names_of(rows: &[Row]) -> HashMap<String, String> {
    let mut times: HashMap<&str, usize> = HashMap::new();
    for r in rows {
        *times.entry(&r.name).or_default() += 1;
    }
    rows.iter()
        .filter(|r| r.name != r.id && times[r.name.as_str()] == 1)
        .map(|r| (r.id.clone(), r.name.clone()))
        .collect()
}

fn quotes(text: &str, names: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(['«', '“']) {
        let (before, quoted) = rest.split_at(i);
        out.push_str(before);
        let open = quoted.chars().next().unwrap_or_default();
        let inside = &quoted[open.len_utf8()..];
        out.push(open);
        rest = inside;
        if let Some(end) = inside.find(['»', '”'])
            && let Some(name) = names.get(&inside[..end])
        {
            out.push_str(name);
            rest = &inside[end..];
        }
    }
    out.push_str(rest);
    out
}

fn receive_view(s: &Rc<State>, v: ProfileView, turn: u64) {
    {
        let mut o = s.open.borrow_mut();
        if o.id.as_deref() != Some(&v.id) || turn < o.shown {
            return;
        }
        o.shown = turn;
        let there: HashSet<&str> = v.rows.iter().map(|r| r.id.as_str()).collect();
        o.marked.retain(|m| there.contains(m.as_str()));
        if let Some(p) = s.profiles.borrow_mut().iter_mut().find(|p| p.id == v.id) {
            p.active = v.counts.active;
            p.total = v.rows.len();
            p.sections.clone_from(&v.sections);
        }
        o.names = names_of(&v.rows);
        o.view = Some(Rc::new(v));
    }
    s.ui.global::<Profile>().set_ready(true);
    s.ui.global::<Profile>().set_error("".into());
    shell::show_profiles(s);
    show(s);
}

pub fn show(s: &Rc<State>) {
    header(s);
    order::show(s);
    notices::show(s);
    details::show(s);
    tab(s, false);
    if s.ui.global::<Shell>().get_screen() == Screen::Library {
        library::follow(s);
    }
}

pub fn tab(s: &Rc<State>, entered: bool) {
    match s.ui.global::<Profile>().get_tab() {
        Tab::Conflicts => conflicts::show(s),
        Tab::Export => export::show(s),
        Tab::Settings => profile_settings::show(s, entered),
        Tab::Console => console::load(s),
        Tab::Maps => maps::load(s, entered),
        Tab::Sandbox if entered || !sandbox::is_loaded(s) => sandbox::load(s, entered),
        Tab::Performance if entered || !meter::is_loaded(s) => meter::load(s),
        Tab::Performance => meter::show(s),
        Tab::Order | Tab::Sandbox => {}
    }
    console::follow(s);
}

fn load_extras(s: &Rc<State>) {
    let Some(id) = s.open.borrow().id.clone() else {
        return;
    };
    load_gaps(s);
    job(
        move |x| {
            (
                x.game_list(id.clone()).ok().flatten(),
                x.server_items(id.clone()).ok(),
                id,
            )
        },
        |s, (list, items, id)| {
            if s.open.borrow().id.as_deref() == Some(&id) {
                let mut o = s.open.borrow_mut();
                (o.game_list, o.server) = (list, items);
                drop(o);
                notices::show(s);
            }
        },
    );
}

pub fn load_gaps(s: &Rc<State>) {
    let Some(id) = s.open.borrow().id.clone() else {
        return;
    };
    job(
        move |x| (x.saves_gaps(id.clone()).unwrap_or_default(), id),
        |s, (gaps, id)| {
            if s.open.borrow().id.as_deref() == Some(&id) {
                s.open.borrow_mut().gaps = gaps;
                notices::show(s);
            }
        },
    );
}

pub fn run(
    s: &Rc<State>,
    success: Option<String>,
    work: impl FnOnce(&Source, &str) -> R<Did> + Send + 'static,
    then: impl FnOnce(&Rc<State>, bool) + Send + 'static,
) {
    let Some(id) = s.open.borrow().id.clone() else {
        return;
    };
    s.ui.global::<Profile>().set_taken(true);
    let turn = s.open.borrow_mut().ask();
    job(
        move |x| {
            let did = work(x, &id)?;
            let view = did.view.map_or_else(|| x.view(id), Ok);
            Ok((did.undo, view))
        },
        move |s, r: R<_>| {
            s.ui.global::<Profile>().set_taken(false);
            match r {
                Ok((undo, view)) => {
                    if let Some(t) = success {
                        s.tell(t, false, undo, None);
                    }
                    match view {
                        Ok(v) => receive_view(s, v, turn),
                        Err(e) => {
                            s.ui.global::<Profile>()
                                .set_error(texts::error(&e, &s.language()).into())
                        }
                    }
                    load_gaps(s);
                    then(s, true);
                }
                Err(e) => {
                    s.fail(&e);
                    order::show(s);
                    then(s, false);
                }
            }
        },
    );
}

pub fn edit(
    s: &Rc<State>,
    success: String,
    work: impl FnOnce(&Source, String) -> R<Layout> + Send + 'static,
    then: impl FnOnce(&Rc<State>, bool) + Send + 'static,
) {
    run(
        s,
        Some(success),
        move |x, id| {
            let before = work(x, id.into())?;
            let id = id.to_string();
            Ok(Did {
                undo: Some(Box::new(move |x| x.restore_layout(id, before))),
                view: None,
            })
        },
        then,
    );
}

pub fn move_mod(
    s: &Rc<State>,
    from: usize,
    to: usize,
    section: Option<String>,
    success: Option<String>,
    then: impl FnOnce(&Rc<State>, bool) + Send + 'static,
) {
    let success = success.unwrap_or_else(|| s.t("sections.done.move_mod"));
    edit(
        s,
        success,
        move |x, id| x.move_mod(id, from, to, section),
        then,
    );
}

pub fn set_enabled(s: &Rc<State>, mod_id: String, on: bool) {
    run(
        s,
        None,
        move |x, id| {
            x.set_enabled(id.into(), mod_id, on).map(|v| Did {
                view: Some(v),
                undo: None,
            })
        },
        |_, _| (),
    );
}

pub fn set_enabled_many(s: &Rc<State>, mods: Vec<String>, on: bool, success: Option<String>) {
    if mods.is_empty() {
        return;
    }
    let success = success.unwrap_or_else(|| {
        s.count(
            if on {
                "select.done_on"
            } else {
                "select.done_off"
            },
            mods.len(),
        )
    });
    run(
        s,
        Some(success),
        move |x, id| {
            x.set_enabled_many(id.into(), mods.clone(), on)?;
            let id = id.to_string();
            Ok(Did {
                undo: Some(Box::new(move |x| {
                    x.set_enabled_many(id, mods, !on).map(|_| ())
                })),
                view: None,
            })
        },
        |_, _| (),
    );
}

pub fn remove(s: &Rc<State>, mods: Vec<String>) {
    let Some(v) = s.view().filter(|_| !mods.is_empty()) else {
        return;
    };
    let success = if mods.len() == 1 {
        let name = v
            .rows
            .iter()
            .find(|r| r.id == mods[0])
            .map_or(&mods[0], |r| &r.name);
        s.fill("table.removed", &[("n", name)])
    } else {
        s.count("table.removed_many", mods.len())
    };
    let gone = mods.clone();
    run(
        s,
        Some(success),
        move |x, id| {
            let removed = x.remove_many(id.into(), mods)?;
            let id = id.to_string();
            Ok(Did {
                undo: Some(Box::new(move |x| x.put_back(id, removed))),
                view: None,
            })
        },
        move |s, ok| {
            if ok {
                s.open.borrow_mut().marked.clear();
                if s.open
                    .borrow()
                    .selection
                    .as_ref()
                    .is_some_and(|x| gone.contains(x))
                {
                    pick(s, None);
                } else {
                    order::show(s);
                }
            }
        },
    );
}

pub fn pick(s: &Rc<State>, id: Option<String>) {
    s.open.borrow_mut().selection = id;
    order::show(s);
    order::reveal_selection(s);
    details::show(s);
    if s.ui.global::<Profile>().get_tab() == Tab::Conflicts {
        conflicts::show(s);
    }
}

pub fn propose(s: &Rc<State>, section: Option<String>) {
    let Some(id) = s.open.borrow().id.clone() else {
        return;
    };
    attempt(
        move |x| Ok((x.sort(id, section.clone())?, section)),
        |s, (proposal, section)| {
            let mut o = s.open.borrow_mut();
            (o.proposal, o.proposal_section) = (Some(proposal), section);
            drop(o);
            s.ui.global::<Profile>().set_tab(Tab::Order);
            notices::show(s);
        },
    );
}

pub fn fix(s: &Rc<State>, fix: Fix) {
    let Some(v) = s.view() else { return };
    let done = |key: &str, d: &str| s.fill(&format!("conflict.done.{key}"), &[("d", d)]);
    let named = |key: &str, d: &str| s.named(&done(key, d));
    match fix {
        Fix::Enable(m) => {
            let listed = v.rows.iter().any(|r| normalize_id(&r.id) == m);
            one(s, Some(named("Enable", &m)), m, true, listed);
        }
        Fix::Disable(m) => one(s, Some(named("Disable", &m)), m, false, true),
        Fix::OpenWorkshop(id) => workshop::go(s, Some(id), false),
        Fix::UpdateZb => s.ui.global::<Shell>().set_screen(Screen::Zb),
        Fix::ProfileSettings => s.ui.global::<Profile>().set_tab(Tab::Settings),
        Fix::Fine(f, on) => run(
            s,
            Some(s.t(if on {
                "conflict.done.Fine"
            } else {
                "conflict.done.FineOff"
            })),
            move |x, _| {
                let before = x.fine(f.clone(), on)?;
                let undo: Undo = Box::new(move |x| {
                    match before {
                        Some(f) => x.fine(f, true),
                        None => x.fine(f, !on),
                    }
                    .map(|_| ())
                });
                Ok(Did {
                    view: None,
                    undo: Some(undo),
                })
            },
            |_, _| (),
        ),
        Fix::Win(m, rivals) => edit(
            s,
            named("Win", &m),
            move |x, id| x.win(id, m, rivals),
            |_, _| (),
        ),
        Fix::Accept(pairs) => edit(
            s,
            done("Accept", ""),
            move |x, id| x.accept(id, pairs),
            |_, _| (),
        ),
        Fix::RemoveCopy(key) => remove_copy(s, key),
        Fix::Keep(m, others) => {
            let names: Vec<_> = others.iter().map(|x| format!("«{x}»")).collect();
            let success = s.fill("conflict.done.Keep", &[("d", &m), ("r", &names.join(", "))]);
            let success = s.named(&success);
            let rivals = v
                .rows
                .iter()
                .filter(|r| r.enabled && others.contains(&normalize_id(&r.id)))
                .map(|r| r.id.clone())
                .collect();
            set_enabled_many(s, rivals, false, Some(success));
        }
        Fix::MoveToSection(m, section) => {
            assign(s, vec![m], Some(section).filter(|x| !x.is_empty()), true)
        }
        Fix::UseId(old, now) => {
            let success = Some(done("UseId", &now));
            run(
                s,
                success,
                move |x, id| x.change_id(id.into(), old, now).map(|()| Did::default()),
                |_, _| (),
            );
        }
    }
}

fn one(s: &Rc<State>, success: Option<String>, m: String, on: bool, listed: bool) {
    run(
        s,
        success,
        move |x, id| {
            let view = x.set_enabled(id.into(), m.clone(), on)?;
            let id = id.to_string();
            let undo: Undo = Box::new(move |x| {
                if listed {
                    x.set_enabled(id, m, !on).map(|_| ())
                } else {
                    x.remove_many(id, vec![m]).map(|_| ())
                }
            });
            Ok(Did {
                view: Some(view),
                undo: Some(undo),
            })
        },
        |_, _| (),
    );
}

fn remove_copy(s: &Rc<State>, key: String) {
    let item = key
        .strip_prefix("ws:")
        .and_then(|k| k.split('/').next()?.parse::<u64>().ok());
    run(
        s,
        None,
        move |x, _| {
            match item {
                Some(id) => x.workshop_unsubscribe(id)?,
                None => x.trash(key)?,
            }
            Ok(Did::default())
        },
        move |s, done| {
            if let Some(id) = item.filter(|_| done) {
                subscribe::forget(s, id);
            }
        },
    );
}

pub fn assign(s: &Rc<State>, mods: Vec<String>, section: Option<String>, first: bool) {
    let Some(v) = s.view().filter(|_| !mods.is_empty()) else {
        return;
    };
    let to = section.clone().unwrap_or_else(|| s.t("sections.none"));
    let success = if mods.len() == 1 {
        let name = v
            .rows
            .iter()
            .find(|r| r.id == mods[0])
            .map_or(&mods[0], |r| &r.name);
        s.fill("sections.done.assign_one", &[("d", name), ("s", &to)])
    } else {
        s.fill(
            "sections.done.assign",
            &[("n", &mods.len().to_string()), ("s", &to)],
        )
    };
    edit(
        s,
        success,
        move |x, id| x.section_assign(id, mods, section, Some(first)),
        |_, _| (),
    );
}

pub fn play(s: &Rc<State>) {
    profile_settings::save_first(s, start);
}

fn start(s: &Rc<State>) {
    let Some(id) = s.open.borrow().id.clone() else {
        return;
    };
    mark_used(s, &id);
    {
        let mut o = s.open.borrow_mut();
        (o.starting, o.session) = (true, None);
    }
    header(s);
    job(
        move |x| x.launch(id),
        |s, r| {
            if let Err(e) = r {
                s.open.borrow_mut().starting = false;
                s.fail(&e);
                header(s);
            }
        },
    );
}

pub fn try_without(s: &Rc<State>, mod_id: String) {
    profile_settings::save_first(s, move |s| try_copy(s, mod_id));
}

fn try_copy(s: &Rc<State>, mod_id: String) {
    let Some(v) = s.view().filter(|_| s.open.borrow().trial.is_none()) else {
        return;
    };
    {
        let mut o = s.open.borrow_mut();
        o.trial_opened = false;
        o.trial = Some(Trial {
            origin: v.id.clone(),
            mod_id: mod_id.clone(),
            phase: TrialPhase::Copying { done: 0, total: 0 },
        });
    }
    header(s);
    let name = s.fill(
        "perf.without_name",
        &[("p", &v.name), ("m", &s.mod_name(&mod_id))],
    );
    let id = v.id.clone();
    job(
        move |x| x.launch_without(id, mod_id, name),
        |s, r| {
            {
                let mut o = s.open.borrow_mut();
                match &r {
                    Ok(Some(_)) => o.trial_opened = true,
                    _ => o.trial = None,
                }
                if r.is_err() {
                    o.starting = false;
                }
            }
            if let Err(e) = r {
                s.fail(&e);
            }
            header(s);
        },
    );
}

pub fn receive(s: &Rc<State>, event: Event) {
    match event {
        Event::ModsChanged => {
            shell::load_environment(s);
            load(s);
            library::load(s);
            home::follow(s);
            subscribe::add_downloaded(s, None);
        }
        Event::ViewProgress(p) => progress(s, &p),
        Event::Session(x) => session(s, *x),
        Event::Meter(m) => {
            s.open.borrow_mut().meters.insert(m.profile.clone(), m.view);
            details::show(s);
            meter::show(s);
        }
        Event::Trial(t) => trial(s, t),
        Event::SaveCopy(c) => save_copy(s, c),
        Event::Window(WindowAction::Minimize) => s.ui.window().set_minimized(true),
        Event::Window(WindowAction::Restore) => {
            s.ui.window().set_minimized(false);
            use slint::winit_030::WinitWindowAccessor;
            s.ui.window().with_winit_window(|w| w.focus_window());
        }
        Event::Console(c) => console::receive(s, c),
        Event::Measurement(_) => meter::load(s),
        Event::SandboxProgress(p) => sandbox::progress(s, Some(p)),
    }
}

fn progress(s: &Rc<State>, p: &ViewProgress) {
    let ui = s.ui.global::<Profile>();
    if ui.get_ready() || s.open.borrow().id.as_deref() != Some(&p.profile) {
        return;
    }
    let (a, b) = match p.stage {
        "mods" => (0.0, 5.0),
        "game" => (5.0, 10.0),
        "files" => (10.0, 45.0),
        "scripts" => (45.0, 60.0),
        "lua" => (60.0, 75.0),
        _ => (75.0, 100.0),
    };
    let mut text = s.t(&format!("profile.stage.{}", p.stage));
    let mut at = a;
    if p.total > 0 {
        at += (b - a) * p.done as f32 / p.total as f32;
        let key = if p.stage == "conflicts" {
            "profile.stage_files"
        } else {
            "profile.stage_count"
        };
        text += &format!(
            " · {}",
            s.fill(
                key,
                &[("h", &p.done.to_string()), ("n", &p.total.to_string())]
            )
        );
    }
    ui.set_stage(text.into());
    ui.set_progress(at / 100.0);
}

fn session(s: &Rc<State>, x: SessionState) {
    {
        let mut o = s.open.borrow_mut();
        let new = o
            .session
            .as_ref()
            .is_none_or(|old| old.finished || old.profile != x.profile);
        if !x.finished && new {
            o.meters.remove(&x.profile);
        }
        o.starting = false;
    }
    if !x.finished {
        bisect::played(&x.profile);
    }
    updates::refresh(s);
    if x.finished
        && x.diagnosis
            .as_ref()
            .is_some_and(|d| d.end == EndKind::Normal)
    {
        updates::good_session(s);
    }
    let ended = x.finished.then(|| (x.profile.clone(), x.diagnosis.clone()));
    if x.finished {
        shell::load_account(s);
        if s.open.borrow().id.as_deref() == Some(&x.profile) {
            load_extras(s);
        }
        if x.integrity_skipped {
            s.notify(s.t("session.integrity_off"));
        }
        if let Some(i) = &x.integrity {
            if i.total == 0 {
                s.notify(s.t("session.intact"));
            } else {
                let text = s.fill(
                    "session.changes",
                    &[
                        ("n", &i.total.to_string()),
                        ("e", i.examples.first().map_or("", String::as_str)),
                    ],
                );
                s.tell(text, true, None, None);
            }
        }
        if let Some(d) = x
            .diagnosis
            .as_ref()
            .filter(|d| !matches!(d.end, EndKind::Normal | EndKind::StoppedByUser))
        {
            let end = details::end_name(&d.end);
            let code = d.code.map_or("?".into(), |c| c.to_string());
            let profile = x.profile.clone();
            let show: crate::state::Action = Box::new(move |s| {
                choose(s, &profile);
                s.ui.global::<Profile>().set_tab(Tab::Console);
            });
            s.tell(
                s.fill(&format!("diag.end.{end}"), &[("c", &code)]),
                true,
                None,
                Some((s.t("diag.show"), show)),
            );
        }
    }
    s.open.borrow_mut().session = Some(x);
    header(s);
    notices::show(s);
    details::show(s);
    if let Some((profile, diagnosis)) = ended {
        console::ended(s, &profile, diagnosis);
    }
    bisect::show(s);
    meter::show(s);
}

fn trial(s: &Rc<State>, x: Trial) {
    let TrialPhase::Ended { at, baseline } = x.phase else {
        {
            let mut o = s.open.borrow_mut();
            if matches!(x.phase, TrialPhase::Playing) && !o.playing() {
                (o.starting, o.session) = (true, None);
            }
            o.trial = Some(x);
        }
        return header(s);
    };
    let opened = std::mem::take(&mut s.open.borrow_mut().trial_opened);
    s.open.borrow_mut().trial = None;
    header(s);
    if opened {
        if let Some(at) = at {
            meter::compare_next(x.origin.clone(), baseline, at);
            choose(s, &x.origin);
            s.ui.global::<Profile>().set_tab(Tab::Performance);
            meter::load(s);
        } else {
            s.tell(s.t("perf.trial_none"), true, None, None);
        }
    }
}

fn save_copy(s: &Rc<State>, c: SaveCopy) {
    let shell = s.ui.global::<Shell>();
    let name = c.key.rsplit('/').next().unwrap_or_default();
    let (key, done, total) = match c.phase {
        SaveCopyPhase::Copying { done, total } => ("savecopy.copying", done, total),
        SaveCopyPhase::Restoring { done, total } => ("savecopy.restoring", done, total),
        SaveCopyPhase::Ended { error } => {
            shell.set_copying(Copying::default());
            saves::follow(s);
            if let Some(e) = error {
                let e = texts::error_inside(&e, &s.language());
                let text = s.fill("savecopy.failed", &[("n", name), ("e", &e)]);
                s.tell(text, true, None, None);
            }
            return;
        }
    };
    let percent = (done * 100).checked_div(total).unwrap_or(0).min(100);
    shell.set_copying(Copying {
        text: s.fill(key, &[("n", name)]).into(),
        percent: texts::percent(percent, &s.language()).into(),
    });
}

pub fn header(s: &Rc<State>) {
    let ui = s.ui.global::<Profile>();
    ui.set_any(!s.profiles.borrow().is_empty());
    let (title, lines) = match &s.open.borrow().session {
        Some(x) if x.finished && x.code != Some(0) && !x.recent_lines.is_empty() => {
            let code = x.code.map_or("?".into(), |c| c.to_string());
            let end = s.fill("session.end_error", &[("c", &code)]);
            (
                format!("{end} · {}", s.t("session.log")),
                x.recent_lines.join("\n"),
            )
        }
        _ => Default::default(),
    };
    ui.set_end_title(title.into());
    ui.set_end_lines(lines.into());
    let Some(v) = s.view() else { return };
    let c = &v.counts;
    ui.set_name(v.name.as_str().into());
    ui.set_active(s.count("profile.active", c.active).into());
    ui.set_of(s.count("profile.of", v.rows.len()).into());
    let wont = groups::blocked_mods(&v.findings).len();
    ui.set_blocked(match (c.blocks, wont) {
        (0, _) => Default::default(),
        (n, 0) => s.count("profile.block", n).into(),
        (_, n) => s.count("profile.wont_load", n).into(),
    });
    ui.set_warned(if c.warning > 0 {
        s.count("profile.warnings", c.warning).into()
    } else {
        Default::default()
    });
    ui.set_rows(v.rows.len() as i32);
    ui.set_blocks(c.blocks as i32);
    ui.set_warnings(c.warning as i32);
    ui.set_infos(c.info as i32);
    ui.set_problems_tip(
        s.fill(
            "profile.counter",
            &[
                ("b", &c.blocks.to_string()),
                ("w", &c.warning.to_string()),
                ("i", &c.info.to_string()),
            ],
        )
        .into(),
    );

    let o = s.open.borrow();
    let ours = o.trial.as_ref().filter(|t| t.origin == v.id);
    let session = o.session.as_ref().filter(|x| !x.finished);
    let (run, text) = if let Some(Trial {
        phase: TrialPhase::Copying { done, total },
        ..
    }) = ours
    {
        let n = if *total > 0 {
            (done * 100 / total) as usize
        } else {
            0
        };
        (Run::Copying, s.count("perf.trial_copying", n))
    } else if let Some(t) = ours {
        (
            Run::Playing,
            s.fill("perf.trial_playing", &[("m", &s.mod_name(&t.mod_id))]),
        )
    } else if session.is_some_and(|x| x.profile == v.id && !x.loading) && !o.starting {
        (Run::Playing, s.t("session.running"))
    } else if let Some(x) = session.filter(|x| x.profile == v.id && x.loaded > 0) {
        (
            Run::Starting,
            s.fill(
                "session.loading",
                &[
                    ("c", &x.loaded.to_string()),
                    ("p", &x.requested.to_string()),
                ],
            ),
        )
    } else if o.starting || session.is_some_and(|x| x.profile == v.id) {
        (Run::Starting, s.t("session.starting"))
    } else {
        (Run::Idle, String::new())
    };
    ui.set_run(run);
    ui.set_run_text(text.into());
    ui.set_in_game(session.is_some_and(|x| !x.loading) && !o.starting);
    ui.set_can_stop(session.is_some() || o.starting);
    ui.set_open_game(session.is_some());
}
