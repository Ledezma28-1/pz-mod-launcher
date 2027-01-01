use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use pzmm_app::{Diagnosis, ModDetails, ProfileView, Row};
use pzmm_core::conflicts::{Finding, Severity};
use pzmm_core::diagnosis::EndKind;
use slint::{ComponentHandle, Image, Model};

use crate::notices::{DIM, MONO, PLAIN, flow};
use crate::order::list;
use crate::profile::{self, Did};
use crate::state::{State, attempt, job, open_outside, state};
use crate::{
    Dep, Details, Fact, FindingRow, PatchLine as Line, Rich, Word, conflicts, shell, subscribe,
    texts, when, words,
};

const PATCHES_SHOWN: usize = 6;

#[derive(Default)]
struct Asked {
    details: Option<(String, String)>,
    last: Option<(String, bool)>,
    last_read: Option<Option<Diagnosis>>,
}

thread_local!(static ASKED: RefCell<Asked> = RefCell::default());

pub fn end_name(e: &EndKind) -> &'static str {
    match e {
        EndKind::Normal => "normal",
        EndKind::StoppedByUser => "stopped_by_user",
        EndKind::JavaCrash => "java_crash",
        EndKind::OutOfMemory => "out_of_memory",
        EndKind::HungWhileLoading => "hung_while_loading",
        EndKind::Exited => "exited",
    }
}

pub fn show(s: &Rc<State>) {
    let Some(v) = s.view() else { return };
    let ui = s.ui.global::<Details>();
    let chosen = s.open.borrow().selection.clone();
    let Some(r) = chosen.and_then(|id| v.rows.iter().find(|r| r.id == id)) else {
        ui.set_shown(false);
        ASKED.with_borrow_mut(|a| a.details = None);
        s.open.borrow_mut().details = None;
        return summary(s, &v);
    };
    ask(s, &v, r);
    ui.set_name(r.name.as_str().into());
    ui.set_id(r.id.as_str().into());
    ui.set_enabled(r.enabled);
    ui.set_pinned(r.pinned);
    findings(s, &v, r);
    detail(s, &v, r);
    ui.set_shown(true);
}

fn ask(s: &Rc<State>, v: &ProfileView, r: &Row) {
    let wanted = (r.key.clone(), v.id.clone());
    if ASKED.with_borrow(|a| a.details.as_ref() == Some(&wanted)) {
        return;
    }
    ASKED.with_borrow_mut(|a| a.details = Some(wanted.clone()));
    s.open.borrow_mut().details = None;
    let ui = s.ui.global::<Details>();
    ui.set_expanded(false);
    ui.set_all_patches(false);
    ui.set_poster(Image::default());
    ui.set_loading(!r.key.is_empty());
    ui.set_changes(ui.get_changes() + 1);
    if r.key.is_empty() {
        return;
    }
    let (key, id) = wanted.clone();
    job(
        move |x| x.details(key, Some(id)),
        move |s, r| {
            if ASKED.with_borrow(|a| a.details.as_ref() == Some(&wanted)) {
                let ui = s.ui.global::<Details>();
                ui.set_loading(false);
                let poster = r
                    .as_ref()
                    .ok()
                    .and_then(|d| d.poster.as_deref())
                    .and_then(shell::picture);
                ui.set_poster(poster.unwrap_or_default());
                s.open.borrow_mut().details = Some(r);
                show(s);
            }
        },
    );
    ask_meter(s, v);
}

fn ask_meter(s: &State, v: &ProfileView) {
    let new = v.settings.meter.is_some()
        && !s.open.borrow().meters.contains_key(&v.id)
        && s.open.borrow_mut().meters_asked.insert(v.id.clone());
    if new {
        let id = v.id.clone();
        job(
            move |x| (x.meter(id.clone()), id),
            |s, (r, id)| {
                if let Some(view) = r.ok().and_then(|m| m.view) {
                    s.open.borrow_mut().meters.insert(id, view);
                    show(s);
                }
            },
        );
    }
}

fn findings(s: &State, v: &ProfileView, r: &Row) {
    let l = s.language();
    let own: Vec<&Finding> = v
        .findings
        .iter()
        .filter(|h| h.mods.contains(&r.id))
        .collect();
    let rows = own
        .iter()
        .map(|h| {
            let text = if conflicts::overlap(h) {
                let others: Vec<_> = h
                    .mods
                    .iter()
                    .filter(|m| **m != r.id)
                    .map(|m| {
                        if l == "en" {
                            format!("“{m}”")
                        } else {
                            format!("«{m}»")
                        }
                    })
                    .collect();
                s.fill("detail.patch_overlap", &[("m", &others.join(", "))])
            } else {
                words::finding(h, &l) + &words::risks(h, &l)
            };
            let text = s.named(&text);
            let (severity, name) = match h.severity {
                Severity::Blocks => (4, "blocks"),
                Severity::Warning => (3, "warning"),
                Severity::Info => (2, "info"),
                Severity::Detail => (1, "detail"),
            };
            FindingRow {
                severity,
                said: format!("{}: {text}", s.t(&format!("sev.{name}"))).into(),
                text: text.into(),
            }
        })
        .collect();
    let ui = s.ui.global::<Details>();
    ui.set_findings(list(rows));
    ui.set_patch_note(own.iter().any(|h| conflicts::overlap(h)));
}

fn detail(s: &State, v: &ProfileView, r: &Row) {
    let ui = s.ui.global::<Details>();
    let o = s.open.borrow();
    let l = s.language();
    let d = match &o.details {
        Some(Ok(d)) => d,
        other => {
            ui.set_ready(false);
            let error = other.as_ref().and_then(|r| r.as_ref().err());
            return ui.set_error(
                error
                    .map(|e| texts::error(e, &l))
                    .unwrap_or_default()
                    .into(),
            );
        }
    };
    ui.set_error("".into());
    let description = d.description.as_deref().unwrap_or_default();
    ui.set_description(description.into());
    ui.set_long(description.encode_utf16().count() > 220);
    let mut facts = facts(s, v, d);
    let meter = o.meters.get(&v.id);
    let cost = meter.and_then(|m| {
        Some((
            m,
            m.mods
                .iter()
                .find(|c| c.id.as_deref() == Some(&r.id) && c.key.is_some())?,
        ))
    });
    if let Some((m, c)) = cost {
        let ms = when::decimal(c.ns as f64 / 1e6 / m.played_s.max(1.0) * 60.0, 1, &l);
        let share = texts::percent(when::decimal(c.share * 100.0, 0, &l), &l);
        let playing = o.starting || o.trial.is_some() || o.playing();
        let text = s.fill("detail.cost_value", &[("ms", &ms), ("p", &share)]);
        facts.push(Fact {
            label: s.t("detail.cost").into(),
            rich: flow(&[(&text, PLAIN)]),
            text: text.into(),
            try_it: v.settings.meter.is_some() && !playing,
            ..Default::default()
        });
    }
    ui.set_facts(list(facts));
    ui.set_java(d.java.is_some());
    ui.set_java_facts(list(java_facts(s, d, ui.get_all_patches(), ui.get_room())));
    let ws = d.workshop_id.is_some();
    ui.set_workshop(ws);
    ui.set_uninstall_ask(
        s.fill(
            if ws {
                "detail.unsubscribe_confirm"
            } else {
                "detail.trash_confirm"
            },
            &[("n", &r.name)],
        )
        .into(),
    );
    ui.set_ready(true);
}

fn facts(s: &State, v: &ProfileView, d: &ModDetails) -> Vec<Fact> {
    let plain = |key: &str, text: &str| Fact {
        label: s.t(key).into(),
        text: text.into(),
        ..Default::default()
    };
    let mono = |key: &str, text: &str| Fact {
        mono: true,
        ..plain(key, text)
    };
    let mut out = Vec::new();
    if let Some(a) = d.author.as_deref().filter(|a| !a.is_empty()) {
        out.push(plain("detail.author", a));
    }
    out.push(mono(
        "detail.folder",
        d.folder_version.as_deref().unwrap_or("common"),
    ));
    let category = s.t(&format!("cat.{}", d.category));
    out.push(if d.guessed_category {
        Fact {
            label: s.t("detail.category").into(),
            rich: flow(&[
                (&category, PLAIN),
                (&format!("· {}", s.t("detail.guessed")), DIM),
            ]),
            ..Default::default()
        }
    } else {
        plain("detail.category", &category)
    });
    if d.versions.len() > 1 {
        out.push(mono("detail.versions", &d.versions.join(", ")));
    }
    if d.version_min.is_some() || d.version_max.is_some() {
        out.push(mono(
            "detail.game",
            &words::range(
                d.version_min.as_deref(),
                d.version_max.as_deref(),
                &s.language(),
            ),
        ));
    }
    if !d.requires.is_empty() {
        let active: HashSet<&str> = v
            .rows
            .iter()
            .filter(|r| r.enabled)
            .map(|r| r.id.as_str())
            .collect();
        let installed: HashSet<&str> = v.rows.iter().map(|r| r.id.as_str()).collect();
        let deps = d
            .requires
            .iter()
            .map(|r| {
                let (icon, note) = if active.contains(r.as_str()) {
                    (0, String::new())
                } else if installed.contains(r.as_str()) {
                    (1, format!("· {}", s.t("detail.inactive")))
                } else {
                    (2, format!("· {}", s.t("detail.missing")))
                };
                Dep {
                    icon,
                    text: flow(&[(r, PLAIN), (&note, DIM)]),
                }
            })
            .collect();
        out.push(Fact {
            label: s.t("detail.requires").into(),
            deps: list(deps),
            ..Default::default()
        });
    }
    if !d.incompatible.is_empty() {
        let names: Vec<_> = d.incompatible.iter().map(|m| s.mod_name(m)).collect();
        out.push(plain("detail.incompatible", &names.join(", ")));
    }
    out
}

const MONO_LETTER: f32 = 11.5 * 1200.0 / 2048.0;

fn patch(method: &str, note: &str, room: f32) -> Rich {
    let fit = ((room / MONO_LETTER + 0.001) as usize).max(8);
    let letters: Vec<char> = method.chars().collect();
    let mut words: Vec<Word> = letters
        .chunks(fit)
        .map(|c| Word {
            text: c.iter().collect::<String>().into(),
            style: MONO,
            space: 0,
        })
        .collect();
    let rest = flow(&[(note, DIM)]);
    words.extend(rest.words.iter());
    Rich {
        words: list(words),
        plain: format!("{method} {note}").trim().into(),
    }
}

fn java_facts(s: &State, d: &ModDetails, all: bool, room: f32) -> Vec<Fact> {
    let Some(j) = &d.java else { return Vec::new() };
    let fact = |key: &str, text: String, mono: bool| Fact {
        label: s.t(key).into(),
        text: text.into(),
        mono,
        ..Default::default()
    };
    let mut out = Vec::new();
    out.push(match &j.chosen {
        Some(jar) => fact(
            "detail.jar",
            jar.rsplit('/').next().unwrap_or_default().into(),
            true,
        ),
        None => Fact {
            bad: true,
            ..fact("detail.jar", s.t("detail.jar_none"), false)
        },
    });
    let ranges: Vec<_> = j
        .candidates
        .iter()
        .map(|c| words::range(c.min.as_deref(), c.max.as_deref(), &s.language()))
        .collect();
    out.push(fact("detail.range", ranges.join(" · "), true));
    if let Some(p) = j.pkg.as_deref().filter(|p| !p.is_empty()) {
        out.push(fact("detail.package", p.into(), true));
    }
    if j.chosen.is_some() {
        if j.patches.is_empty() {
            out.push(Fact {
                label: s.t("detail.patches").into(),
                rich: flow(&[(&s.t("detail.patches_none"), DIM)]),
                ..Default::default()
            });
        } else {
            let shown = if all { j.patches.len() } else { PATCHES_SHOWN };
            let lines = j
                .patches
                .iter()
                .take(shown)
                .map(|p| {
                    let full = if p.method_name.is_empty() {
                        p.class_name.clone()
                    } else {
                        format!("{}.{}", p.class_name, p.method_name)
                    };
                    let short = &full[p.class_name.rfind('.').map_or(0, |i| i + 1)..];
                    let note = if p.replaces {
                        format!("· {}", s.t("detail.patches_replaces"))
                    } else {
                        String::new()
                    };
                    Line {
                        text: patch(short, &note, room),
                        tip: full.as_str().into(),
                    }
                })
                .collect();
            let more = if j.patches.len() > shown {
                s.count("detail.patches_more", j.patches.len())
            } else {
                String::new()
            };
            out.push(Fact {
                label: s.t("detail.patches").into(),
                lines: list(lines),
                more: more.into(),
                ..Default::default()
            });
        }
    }
    out
}

fn summary(s: &Rc<State>, v: &ProfileView) {
    let ui = s.ui.global::<Details>();
    let on: Vec<&Row> = v.rows.iter().filter(|r| r.enabled).collect();
    let of = |k: &str| on.iter().filter(|r| r.kind == k).count() as i32;
    ui.set_mods_java(of("java"));
    ui.set_mods_map(of("map"));
    ui.set_mods_vehicle(of("vehicle"));
    ui.set_mods_local(on.iter().filter(|r| r.source == "local").count() as i32);
    ui.set_mods_missing(on.iter().filter(|r| !r.found).count() as i32);
    let zb = s
        .environment
        .borrow()
        .as_ref()
        .and_then(|e| e.zb.in_game.clone());
    ui.set_zb(zb.unwrap_or_default().into());
    ui.set_infos_text(s.count("summary.infos", v.counts.info).into());

    let wanted = (
        v.id.clone(),
        s.open.borrow().session.as_ref().is_some_and(|x| x.finished),
    );
    if ASKED.with_borrow(|a| a.last.as_ref() != Some(&wanted)) {
        ASKED.with_borrow_mut(|a| (a.last, a.last_read) = (Some(wanted.clone()), None));
        let id = v.id.clone();
        job(
            move |x| x.last_diagnosis(id).ok().flatten(),
            move |s, d| {
                if ASKED.with_borrow(|a| a.last.as_ref() == Some(&wanted)) {
                    ASKED.with_borrow_mut(|a| a.last_read = Some(d));
                    show(s);
                }
            },
        );
    }
    let l = s.language();
    ASKED.with_borrow(|a| match &a.last_read {
        None => ui.set_last(0),
        Some(None) => ui.set_last(1),
        Some(Some(d)) => {
            let fine = matches!(d.end, EndKind::Normal | EndKind::StoppedByUser)
                && d.not_loaded.is_empty();
            let code = d.code.map_or("?".into(), |c| c.to_string());
            ui.set_last_text(
                s.fill(
                    &format!("summary.end.{}", end_name(&d.end)),
                    &[("c", &code)],
                )
                .into(),
            );
            ui.set_last_when(
                format!("· {}", when::ago(Some(d.when as i64), s.source.now(), &l)).into(),
            );
            ui.set_last(if fine { 2 } else { 3 });
        }
    });
}

fn chosen(s: &State) -> Option<(Rc<ProfileView>, usize)> {
    let v = s.view()?;
    let id = s.open.borrow().selection.clone()?;
    let i = v.rows.iter().position(|r| r.id == id)?;
    Some((v, i))
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Details>();
    macro_rules! on {
        ($name:ident, |$s:ident, $r:ident, $v:ident| $body:expr) => {
            ui.$name(move || {
                if let Some($s) = state()
                    && let Some(($v, i)) = chosen(&$s)
                {
                    let $r = &$v.rows[i];
                    $body;
                }
            })
        };
    }
    on!(on_toggle, |s, r, v| profile::set_enabled(
        &s,
        r.id.clone(),
        !r.enabled
    ));
    on!(on_pin, |s, r, v| {
        let (id, pinned) = (r.id.clone(), !r.pinned);
        profile::run(
            &s,
            None,
            move |x, p| x.pin(p.into(), id, pinned).map(|()| Did::default()),
            |_, _| (),
        );
    });
    on!(on_remove, |s, r, v| profile::remove(&s, vec![r.id.clone()]));
    on!(on_show_patches, |s, r, v| {
        s.ui.global::<Details>().set_all_patches(true);
        detail(&s, &v, r);
    });
    on!(on_uninstall, |s, r, v| uninstall(&s, &v, r));
    on!(on_try_without, |s, r, v| profile::try_without(
        &s,
        r.id.clone()
    ));
    on!(on_ask_try, |s, r, v| {
        let (id, name) = (v.id.clone(), r.name.clone());
        attempt(
            move |x| x.trial_info(id),
            move |s, t| {
                let size = texts::size(t.save_bytes, &s.language());
                let text = if !t.enough_space {
                    s.fill("perf.try_no_space", &[("s", &size)])
                } else {
                    let ask = if t.save_bytes > 0 {
                        s.fill("perf.try_ask", &[("s", &size), ("m", &name)])
                    } else {
                        s.fill("perf.try_ask_no_save", &[("m", &name)])
                    };
                    if t.baseline.is_none() {
                        format!("{ask} {}", s.t("perf.try_no_baseline"))
                    } else {
                        ask
                    }
                };
                let ui = s.ui.global::<Details>();
                ui.set_try_blocked(!t.enough_space);
                ui.set_try_ask(text.into());
                ui.set_tries(ui.get_tries() + 1);
            },
        );
    });
    ui.on_resized(|| {
        if let Some(s) = state()
            && let Some((v, i)) = chosen(&s)
        {
            detail(&s, &v, &v.rows[i]);
        }
    });
    ui.on_open_folder(|| {
        if let Some(s) = state()
            && let Some(Ok(d)) = &s.open.borrow().details
            && let Err(e) = open_outside(&d.folder)
        {
            s.fail(&e);
        }
    });
    ui.on_open_steam(|| {
        if let Some(s) = state()
            && let Some(Ok(d)) = &s.open.borrow().details
            && let Some(id) = d.workshop_id
            && let Err(e) = open_outside(&pzmm_core::zb::steam_workshop_url(id))
        {
            s.fail(&e);
        }
    });
}

fn uninstall(s: &Rc<State>, v: &ProfileView, r: &Row) {
    let Some((key, ws)) = s
        .open
        .borrow()
        .details
        .as_ref()
        .and_then(|d| d.as_ref().ok())
        .map(|d| (d.key.clone(), d.workshop_id))
    else {
        return;
    };
    let mods: Vec<String> = match ws {
        Some(_) => v
            .rows
            .iter()
            .filter(|x| x.workshop_id == ws)
            .map(|x| x.id.clone())
            .collect(),
        None => vec![r.id.clone()],
    };
    let success = s.t(if ws.is_some() {
        "ws.unsubscribed_ok"
    } else {
        "detail.trash_ok"
    });
    profile::run(
        s,
        Some(success),
        move |x, id| {
            match ws {
                Some(ws) => x.workshop_unsubscribe(ws)?,
                None => x.trash(key)?,
            }
            x.remove_many(id.into(), mods).map(|_| Did::default())
        },
        move |s, done| {
            if let Some(id) = ws.filter(|_| done) {
                subscribe::forget(s, id);
            }
        },
    );
}
