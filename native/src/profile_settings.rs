use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use pzmm_app::ProfileSettings;
use pzmm_core::meter::{MeterKind, Unavailable};
use slint::ComponentHandle;

use crate::order::list;
use crate::profile::{self, Did};
use crate::settings::{POLICIES, ZB_USES};
use crate::state::{State, attempt, state};
use crate::{ProfileDraft, ProfileForm, shell, words};

thread_local! {
    static OF: RefCell<Option<String>> = const { RefCell::new(None) };
    static DRAFTS: RefCell<HashMap<String, (ProfileDraft, ProfileDraft)>> = RefCell::default();
    static METERS: RefCell<Vec<(MeterKind, bool)>> = const { RefCell::new(Vec::new()) };
}

pub fn meter_name(k: MeterKind) -> &'static str {
    match k {
        MeterKind::Lua => "lua",
        MeterKind::ZbStable => "zb-estable",
        MeterKind::ZbBeta => "zb-beta",
    }
}

fn keep(s: &State) {
    let ui = s.ui.global::<ProfileForm>();
    let Some(id) = OF.with_borrow(Clone::clone) else {
        return;
    };
    let (draft, stored) = (ui.get_draft(), ui.get_stored());
    DRAFTS.with_borrow_mut(|d| {
        if draft == stored {
            d.remove(&id);
        } else {
            d.insert(id, (draft, stored));
        }
    });
}

fn over(draft: ProfileDraft, before: &ProfileDraft, now: &ProfileDraft) -> ProfileDraft {
    macro_rules! each {
        ($($f:ident),*) => {
            ProfileDraft { $($f: if draft.$f == before.$f { now.$f.clone() } else { draft.$f }),* }
        };
    }
    each!(name, xmx, extra, zb, policy, meter, memory, probe)
}

pub fn save_first(s: &Rc<State>, then: impl FnOnce(&Rc<State>) + Send + 'static) {
    if s.view().is_some() {
        show(s, true);
    }
    keep(s);
    let Some(id) = s.open.borrow().id.clone() else {
        return;
    };
    match DRAFTS.with_borrow(|d| d.get(&id).cloned()) {
        Some((d, _)) => save(s, d, move |s| {
            if s.open.borrow().id.as_ref() == Some(&id) {
                then(s);
            }
        }),
        None => then(s),
    }
}

pub fn show(s: &Rc<State>, entered: bool) {
    let Some(v) = s.view() else { return };
    if !entered && OF.with_borrow(|o| o.as_ref() == Some(&v.id)) {
        return;
    }
    keep(s);
    OF.set(Some(v.id.clone()));
    let ui = s.ui.global::<ProfileForm>();
    let x = &v.settings;
    let mut names = vec![s.t("settings.meter_off")];
    let mut meters = Vec::new();
    for o in &x.meter_options {
        let mut name = s.t(&format!("settings.meter.{}", meter_name(o.kind)));
        if let Some(why) = &o.unavailable {
            let (key, installed) = match why {
                Unavailable::NoZombieBuddy => ("no_zombie_buddy", ""),
                Unavailable::OtherChannel { installed } => ("other_channel", installed.as_str()),
                Unavailable::PolicyDenyNew => ("policy_deny_new", ""),
            };
            name += &format!(
                " · {}",
                s.fill(&format!("settings.meter_why.{key}"), &[("v", installed)])
            );
        }
        names.push(name);
        meters.push((o.kind, o.unavailable.is_none()));
    }
    let advice = x.memory.as_ref().map(|a| {
        let l = s.language();
        let gb = |gb: f64| words::gb(gb * 1024.0, &l);
        let n = gb(a.gb.into());
        let why = match a.measured_mb {
            Some(mb) => s.fill(
                "settings.memory_measured",
                &[
                    ("u", &words::gb(mb, &l)),
                    ("n", &n),
                    ("r", &gb(a.ram_gb.saturating_sub(a.gb).into())),
                ],
            ),
            None => s.fill("settings.memory_estimate", &[("k", &a.mods.to_string())]),
        };
        let xmx = format!("{}g", a.gb);
        (
            s.fill("settings.memory_advice", &[("n", &n)]),
            why,
            s.fill("settings.memory_use", &[("x", &n)]),
            xmx,
        )
    });
    let (advice, why, using, xmx) = advice.unwrap_or_default();
    ui.set_advice(advice.into());
    ui.set_advice_why(why.into());
    ui.set_advice_use(using.into());
    ui.set_advice_xmx(xmx.into());
    let at = |all: &[&str], x: &str| all.iter().position(|y| *y == x).unwrap_or(0) as i32;
    ui.set_meters(list(names.into_iter().map(Into::into).collect()));
    let meter = x
        .meter
        .and_then(|k| meters.iter().position(|(m, _)| *m == k))
        .map_or(0, |i| i + 1);
    let stored = ProfileDraft {
        name: v.name.as_str().into(),
        xmx: x.xmx.as_str().into(),
        extra: x.game_extra.as_str().into(),
        zb: at(&ZB_USES, &x.use_zb),
        policy: at(&POLICIES, &x.policy),
        meter: meter as i32,
        memory: x.meter_memory,
        probe: x.probe,
    };
    let draft = DRAFTS
        .with_borrow(|d| d.get(&v.id).cloned())
        .map_or_else(|| stored.clone(), |(d, before)| over(d, &before, &stored));
    let chosen = (draft.meter as usize)
        .checked_sub(1)
        .and_then(|i| meters.get(i));
    ui.set_java_meter(chosen.is_some_and(|(k, _)| k.is_java()));
    ui.set_draft(draft);
    ui.set_stored(stored);
    METERS.set(meters);
    ui.set_delete_ask(s.fill("profile.delete_confirm", &[("n", &v.name)]).into());
}

fn save(s: &Rc<State>, d: ProfileDraft, then: impl FnOnce(&Rc<State>) + Send + 'static) {
    let Some(id) = s.open.borrow().id.clone() else {
        return;
    };
    let old = s
        .profiles
        .borrow()
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.name.clone());
    let meter = (d.meter as usize)
        .checked_sub(1)
        .and_then(|i| METERS.with_borrow(|m| m.get(i).map(|x| x.0)));
    let settings = ProfileSettings {
        xmx: d.xmx.into(),
        game_extra: d.extra.into(),
        policy: POLICIES[d.policy as usize].into(),
        use_zb: ZB_USES[d.zb as usize].into(),
        probe: d.probe,
        meter,
        meter_memory: d.memory,
        meter_options: Vec::new(),
        memory: None,
    };
    let name = d.name.trim().to_string();
    let new = (!name.is_empty() && Some(&name) != old.as_ref()).then_some(name);
    profile::run(
        s,
        None,
        move |x, id| {
            x.profile_settings(id.into(), settings)?;
            if let Some(name) = new {
                x.rename(id.into(), name)?;
            }
            Ok(Did::default())
        },
        move |s, ok| {
            if !ok {
                return;
            }
            DRAFTS.with_borrow_mut(|d| d.remove(&id));
            OF.set(None);
            if let Some(v) = s.view() {
                if let Some(p) = s.profiles.borrow_mut().iter_mut().find(|p| p.id == v.id) {
                    p.name.clone_from(&v.name);
                }
                shell::show_profiles(s);
            }
            show(s, true);
            s.ui.global::<ProfileForm>().set_saved(true);
            slint::Timer::single_shot(Duration::from_secs(2), || {
                if let Some(s) = state() {
                    s.ui.global::<ProfileForm>().set_saved(false);
                }
            });
            then(s);
        },
    );
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<ProfileForm>();
    ui.on_save(|| {
        if let Some(s) = state() {
            let d = s.ui.global::<ProfileForm>().get_draft();
            save(&s, d, |_| ());
        }
    });
    ui.on_pick_meter(|i| {
        let Some(s) = state() else { return };
        let ui = s.ui.global::<ProfileForm>();
        let picked = (i as usize)
            .checked_sub(1)
            .and_then(|i| METERS.with_borrow(|m| m.get(i).copied()));
        let mut d = ui.get_draft();
        if picked.is_none_or(|(_, can)| can) {
            d.meter = i;
            ui.set_draft(d);
            ui.set_java_meter(picked.is_some_and(|(k, _)| k.is_java()));
        }
    });
    ui.on_duplicate(|| {
        if let Some(s) = state()
            && let Some(v) = s.view()
        {
            let (id, name) = (v.id.clone(), s.fill("profile.copy_of", &[("n", &v.name)]));
            attempt(
                move |x| x.duplicate(id, name),
                |s, p| {
                    s.notify(s.fill("profile.duplicated", &[("n", &p.name)]));
                    shell::load_profiles(s, Some(p.id));
                },
            );
        }
    });
    ui.on_delete(|| {
        if let Some(s) = state()
            && let Some(v) = s.view()
        {
            let id = v.id.clone();
            let deleted = id.clone();
            attempt(
                move |x| x.delete(id),
                move |s, ()| {
                    DRAFTS.with_borrow_mut(|d| d.remove(&deleted));
                    OF.set(None);
                    profile::close(s);
                    shell::load_profiles(s, None);
                },
            );
        }
    });
}
