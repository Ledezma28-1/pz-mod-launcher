use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use pzmm_app::{ConsoleLines, Diagnosis};
use pzmm_core::console::{Issue, Kind};
use pzmm_core::diagnosis::{CrashOrigin, EndKind, SuspectReason};
use pzmm_core::platform;
use slint::ComponentHandle;

use crate::names::bare;
use crate::order::list;
use crate::profile::{self, Did};
use crate::state::{State, attempt, job, open_outside};
use crate::{
    IssueGroup, IssueLine, LastGame, Log, LogLine, Profile, Screen, Shell, SuspectRow, Tab,
    TraceStep, bisect, clipboard, details, texts,
};

const KEPT: usize = 20_000;
const VISIBLE: usize = 2500;
const HEIGHT: i32 = 300;
const LEAST: i32 = 120;

struct File {
    name: String,
    lines: Vec<String>,
    issues: Vec<Issue>,
}

#[derive(Default)]
struct Read {
    asked: Option<String>,
    profile: Option<String>,
    lines: Vec<String>,
    dropped: usize,
    issues_of: Option<String>,
    issues: Vec<Issue>,
    file: Option<File>,
    open: HashSet<String>,
    shown: Vec<Issue>,
    rereading: slint::Timer,
    took: Duration,
    last: Option<(String, Option<Diagnosis>)>,
    filtered: Vec<usize>,
}

thread_local!(static READ: RefCell<Read> = RefCell::default());

pub fn is_problem(e: &Issue) -> bool {
    e.severity == "error" && !e.from_game && !e.noise
}

fn whose(s: &State) -> Option<String> {
    let o = s.open.borrow();
    o.session
        .as_ref()
        .filter(|x| !x.finished)
        .map(|x| x.profile.clone())
        .or_else(|| o.id.clone())
}

fn live(s: &State, profile: &str) -> bool {
    s.open
        .borrow()
        .session
        .as_ref()
        .is_some_and(|x| !x.finished && x.profile == profile)
}

fn visible(s: &State) -> bool {
    let tab = s.ui.global::<Shell>().get_screen() == Screen::Profile
        && s.ui.global::<Profile>().get_tab() == Tab::Console;
    tab || s.ui.global::<Log>().get_panel()
}

pub fn load(s: &Rc<State>) {
    bisect::show(s);
    let Some(id) = whose(s) else { return show(s) };
    READ.with_borrow_mut(|r| r.asked = Some(id.clone()));
    let known = READ.with_borrow(|r| {
        r.profile.as_ref() == Some(&id) && (live(s, &id) || r.issues_of.as_ref() == Some(&id))
    });
    last_game(s, &id);
    if known {
        return show(s);
    }
    attempt(
        move |x| Ok((x.console(id.clone())?, x.console_issues(id.clone())?, id)),
        |s, (lines, issues, id)| {
            READ.with_borrow_mut(|r| {
                (r.lines, r.dropped, r.issues) = (lines, 0, issues);
                (r.profile, r.issues_of) = (Some(id.clone()), Some(id));
            });
            show(s);
        },
    );
}

pub fn follow(s: &Rc<State>) {
    let id = whose(s);
    if id.is_some() && visible(s) && READ.with_borrow(|r| r.asked != id) {
        load(s);
    }
}

pub fn receive(s: &Rc<State>, c: ConsoleLines) {
    let errors = c.lines.iter().any(|l| {
        ["ERROR", "flushErrorMessage", "require("]
            .iter()
            .any(|t| l.contains(t))
    });
    READ.with_borrow_mut(|r| {
        if r.profile.as_ref() != Some(&c.profile) || c.reset {
            (r.lines, r.dropped, r.issues) = (Vec::new(), 0, Vec::new());
            (r.profile, r.issues_of) = (Some(c.profile.clone()), Some(c.profile.clone()));
        }
        r.lines.extend(c.lines);
        let cut = r.lines.len().saturating_sub(KEPT);
        r.lines.drain(..cut);
        r.dropped += cut;
    });
    if errors {
        reread(s, c.profile, Duration::from_millis(1500));
    }
    if visible(s) {
        show(s);
    }
}

pub fn reread(_: &Rc<State>, profile: String, wait: Duration) {
    READ.with_borrow(|r| {
        if r.rereading.running() && !wait.is_zero() {
            return;
        }
        let wait = if wait.is_zero() {
            wait
        } else {
            wait.max(r.took * 10)
        };
        r.rereading
            .start(slint::TimerMode::SingleShot, wait, move || {
                let id = profile.clone();
                job(
                    move |x| {
                        let start = Instant::now();
                        (x.console_issues(id.clone()), id, start.elapsed())
                    },
                    |s, (issues, id, took)| {
                        let Ok(issues) = issues else { return };
                        let key = |e: &Issue| {
                            (
                                e.kind,
                                e.mod_name.clone(),
                                e.message.clone(),
                                e.file.clone(),
                                e.line_file,
                            )
                        };
                        let fresh: Vec<Issue> = READ.with_borrow_mut(|r| {
                            r.took = took;
                            let same = r.issues_of.as_ref() == Some(&id);
                            let seen: HashSet<_> =
                                r.issues.iter().filter(|_| same).map(key).collect();
                            let fresh = issues
                                .iter()
                                .filter(|e| is_problem(e) && !seen.contains(&key(e)))
                                .cloned()
                                .collect();
                            (r.issues, r.issues_of) = (issues, Some(id));
                            fresh
                        });
                        if let Some(e) = fresh.last().filter(|_| s.open.borrow().playing()) {
                            let who = e.mod_name.clone().unwrap_or_else(|| s.t("console.no_mod"));
                            let text = if fresh.len() == 1 {
                                s.fill(
                                    "console.new_error",
                                    &[
                                        ("m", &who),
                                        ("e", &texts::error_inside(&e.message, &s.language())),
                                    ],
                                )
                            } else {
                                s.fill(
                                    "console.new_errors",
                                    &[("n", &fresh.len().to_string()), ("m", &who)],
                                )
                            };
                            s.tell(text, true, None, None);
                        }
                        show(s);
                        crate::meter::show(s);
                    },
                );
            });
    });
}

pub fn by_mod(profile: &str) -> Vec<(String, usize)> {
    READ.with_borrow(|r| {
        let mut out: Vec<(String, usize)> = Vec::new();
        if r.issues_of.as_deref() == Some(profile) {
            for e in r.issues.iter().filter(|e| is_problem(e)) {
                let id = e.mod_id.clone().unwrap_or_default();
                match out.iter_mut().find(|(m, _)| *m == id) {
                    Some((_, n)) => *n += e.times,
                    None => out.push((id, e.times)),
                }
            }
        }
        out.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        out
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Level {
    Error,
    Warn,
    Log,
}

fn level_of(line: &str) -> Option<Level> {
    let l = if line.starts_with('[') {
        line.split_once("] ").map_or(line, |(_, l)| l)
    } else {
        line
    };
    [
        ("ERROR", Level::Error),
        ("WARN", Level::Warn),
        ("LOG", Level::Log),
        ("DEBUG", Level::Log),
    ]
    .into_iter()
    .find(|(t, _)| l.starts_with(t))
    .map(|(_, v)| v)
}

fn rows_of(line: &str, most: usize) -> Vec<String> {
    let mut letters: Vec<char> = Vec::with_capacity(line.len());
    for c in line.chars() {
        if c == '\t' {
            letters.extend(std::iter::repeat_n(' ', 8 - letters.len() % 8));
        } else {
            letters.push(c);
        }
    }
    let mut out = Vec::new();
    let mut rest = &letters[..];
    while rest.len() > most {
        let end = (1..=most)
            .rev()
            .find(|i| matches!(rest[i - 1], ' ' | '-' | '/') && rest[*i] != ' ' || rest[*i] == ' ')
            .unwrap_or(most);
        let hang = rest[end..].iter().take_while(|c| **c == ' ').count();
        out.push(rest[..end].iter().collect::<String>());
        rest = &rest[end + hang..];
    }
    out.push(rest.iter().collect());
    out
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Log>();
    let profile = whose(s);
    READ.with_borrow(|r| {
        let open = s.open.borrow().id.clone();
        let count = |on: bool| {
            if on {
                r.issues.iter().filter(|e| is_problem(e)).count() as i32
            } else {
                0
            }
        };
        ui.set_problems(count(true));
        let n = count(r.issues_of.is_some() && r.issues_of == open);
        let tab = s.ui.global::<Profile>();
        tab.set_console_errors(n);
        tab.set_console_tip(s.count("console.n_errors", n as usize).into());
    });
    ui.set_has_profile(profile.is_some());
    if !visible(s) {
        return;
    }
    what(s);
    READ.with_borrow_mut(|r| {
        let ours = profile.is_some() && r.profile == profile;
        let (lines, dropped): (&[String], usize) = match &r.file {
            Some(f) => (&f.lines, 0),
            None if ours => (&r.lines, r.dropped),
            None => (&[], 0),
        };
        ui.set_live(r.file.is_none() && profile.as_ref().is_some_and(|p| live(s, p)));
        ui.set_file(
            r.file
                .as_ref()
                .map(|f| f.name.as_str())
                .unwrap_or_default()
                .into(),
        );
        ui.set_any(!lines.is_empty());
        let q = ui.get_search().trim().to_lowercase();
        let on = [ui.get_show_error(), ui.get_show_warn(), ui.get_show_log()];
        let mut last = Level::Log;
        let mut found: Vec<(usize, Level)> = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            last = level_of(l).unwrap_or(last);
            if on[last as usize] && (q.is_empty() || l.to_lowercase().contains(&q)) {
                found.push((i, last));
            }
        }
        let cut = found.len().saturating_sub(VISIBLE);
        let most = ui.get_letters().max(20) as usize;
        let rows = found[cut..].iter().flat_map(|&(i, level)| {
            rows_of(&lines[i], most)
                .into_iter()
                .enumerate()
                .map(move |(k, text)| LogLine {
                    n: if k == 0 {
                        (dropped + i + 1).to_string()
                    } else {
                        String::new()
                    }
                    .into(),
                    text: text.into(),
                    level: level as i32,
                })
        });
        ui.set_rows(list(rows.collect()));
        ui.set_cut(if found.len() >= VISIBLE {
            s.count("console.max", VISIBLE).into()
        } else {
            Default::default()
        });
        r.filtered = found[cut..].iter().map(|(i, _)| *i).collect();
        let issues: &[Issue] = match &r.file {
            Some(f) => &f.issues,
            None if profile.is_some() && r.issues_of == profile => &r.issues,
            None => &[],
        };
        let of = |severity: &str| {
            issues
                .iter()
                .filter(|e| e.severity == severity)
                .collect::<Vec<_>>()
        };
        let (errors, warnings) = (of("error"), of("warning"));
        ui.set_errors(errors.iter().filter(|e| is_problem(e)).count() as i32);
        ui.set_warnings_text(s.count("console.show_warnings", warnings.len()).into());
        let mut shown = Vec::new();
        ui.set_groups(list(groups(
            s,
            &errors,
            &r.open,
            r.file.is_some(),
            &mut shown,
        )));
        let with = ui.get_show_warnings() && !warnings.is_empty();
        ui.set_more_groups(list(if with {
            groups(s, &warnings, &r.open, r.file.is_some(), &mut shown)
        } else {
            Vec::new()
        }));
        r.shown = shown;
    });
}

fn mod_name(s: &State, id: &str) -> String {
    s.view()
        .and_then(|v| {
            v.rows
                .iter()
                .find(|r| bare(&r.id) == id)
                .map(|r| r.name.clone())
        })
        .unwrap_or_else(|| id.into())
}

fn key(e: &Issue) -> String {
    format!(
        "{:?}|{:?}|{}|{:?}|{:?}",
        e.kind, e.mod_name, e.key, e.file, e.line_file
    )
}

fn groups(
    s: &State,
    issues: &[&Issue],
    open: &HashSet<String>,
    from_file: bool,
    shown: &mut Vec<Issue>,
) -> Vec<IssueGroup> {
    let mut all: Vec<(String, Vec<&Issue>)> = Vec::new();
    for e in issues {
        let name = e
            .mod_name
            .clone()
            .or_else(|| e.mod_id.as_ref().map(|id| mod_name(s, id)))
            .unwrap_or_default();
        match all.iter_mut().find(|(n, _)| *n == name) {
            Some((_, l)) => l.push(e),
            None => all.push((name, vec![e])),
        }
    }
    all.sort_by_key(|(n, l)| (n.is_empty(), std::cmp::Reverse(l.len())));
    let l = s.language();
    let v = s.view();
    all.into_iter()
        .map(|(name, list_of)| IssueGroup {
            title: if name.is_empty() {
                s.t("console.no_mod")
            } else {
                name
            }
            .into(),
            count: list_of
                .iter()
                .map(|e| e.times)
                .sum::<usize>()
                .to_string()
                .into(),
            issues: list(
                list_of
                    .iter()
                    .map(|e| {
                        shown.push((*e).clone());
                        let here = !from_file
                            && e.mod_id.as_ref().is_some_and(|id| {
                                v.as_ref()
                                    .is_some_and(|v| v.rows.iter().any(|r| r.id == *id))
                            });
                        issue(
                            s,
                            e,
                            open.contains(&key(e)),
                            here,
                            shown.len() as i32 - 1,
                            &l,
                        )
                    })
                    .collect(),
            ),
        })
        .collect()
}

fn issue(s: &State, e: &Issue, open: bool, here: bool, at: i32, l: &str) -> IssueLine {
    let place = |file: &str, line: Option<u32>| {
        line.map_or_else(|| file.to_string(), |n| format!("{file}:{n}"))
    };
    let kind = match e.kind {
        Kind::Lua => "lua",
        Kind::Java => "java",
        Kind::General => "general",
        Kind::Script => "script",
        Kind::Require => "require",
        Kind::Zb => "zb",
    };
    let (noise, help) = match (e.from_game, e.noise) {
        (true, _) => (s.t("console.from_game"), s.t("console.from_game_help")),
        (_, true) => (s.t("console.noise"), s.t("console.noise_help")),
        _ => Default::default(),
    };
    let involved = e
        .mods_involved
        .iter()
        .map(|m| mod_name(s, m))
        .collect::<Vec<_>>()
        .join(", ");
    IssueLine {
        at,
        open,
        warning: e.severity != "error",
        text: texts::error_inside(&e.message, l).into(),
        kind: s.t(&format!("console.kind.{kind}")).into(),
        noise: noise.into(),
        noise_help: help.into(),
        times: if e.times > 1 {
            format!("×{}", e.times)
        } else {
            String::new()
        }
        .into(),
        hour: e.last_hour.as_deref().unwrap_or_default().into(),
        place: e
            .file
            .as_deref()
            .map(|f| place(f, e.line_file))
            .unwrap_or_default()
            .into(),
        trace: list(
            e.trace
                .iter()
                .map(|p| TraceStep {
                    name: p.func.as_str().into(),
                    place: place(&p.file, p.line).into(),
                    from: p
                        .from_mod
                        .clone()
                        .unwrap_or_else(|| s.t("console.game"))
                        .into(),
                })
                .collect(),
        ),
        java: e.java.join("\n").into(),
        java_lines: e.java.len() as i32,
        involved: if involved.is_empty() {
            String::new()
        } else {
            s.fill(
                if e.kind == Kind::Require {
                    "console.involved_require"
                } else {
                    "console.involved"
                },
                &[("m", &involved)],
            )
        }
        .into(),
        lines: s
            .fill(
                if e.first == e.last {
                    "console.line"
                } else {
                    "console.lines"
                },
                &[("a", &e.first.to_string()), ("b", &e.last.to_string())],
            )
            .into(),
        here,
    }
}

fn last_game(_: &Rc<State>, id: &str) {
    if READ.with_borrow(|r| r.last.as_ref().is_some_and(|(p, _)| p == id)) {
        return;
    }
    let id = id.to_string();
    job(
        move |x| (x.last_diagnosis(id.clone()).ok().flatten(), id),
        |s, (d, id)| {
            READ.with_borrow_mut(|r| r.last = Some((id, d)));
            s.ui.global::<LastGame>().set_open(true);
            show(s);
        },
    );
}

pub fn ended(s: &Rc<State>, profile: &str, diagnosis: Option<Diagnosis>) {
    READ.with_borrow_mut(|r| r.last = Some((profile.into(), diagnosis)));
    s.ui.global::<LastGame>().set_open(true);
    reread(s, profile.into(), Duration::ZERO);
    show(s);
}

fn what(s: &Rc<State>) {
    let ui = s.ui.global::<LastGame>();
    let profile = whose(s);
    READ.with_borrow(|r| {
        let d = r
            .last
            .as_ref()
            .filter(|(p, _)| r.file.is_none() && Some(p) == profile.as_ref() && !live(s, p))
            .and_then(|(_, d)| d.as_ref());
        let worth = |d: &&Diagnosis| {
            !matches!(d.end, EndKind::Normal | EndKind::StoppedByUser) || !d.not_loaded.is_empty()
        };
        let Some(d) = d.filter(worth) else {
            return ui.set_shown(false);
        };
        let code = d.code.map_or("?".into(), |c| c.to_string());
        let version = |v: &Option<String>| v.clone().unwrap_or_else(|| s.t("diag.version_none"));
        let row = |id: &str| {
            s.view()
                .filter(|v| Some(&v.id) == profile.as_ref())
                .and_then(|v| {
                    v.rows
                        .iter()
                        .find(|r| bare(&r.id) == bare(id))
                        .map(|r| (r.name.clone(), r.enabled, r.workshop_id))
                })
        };
        let name = |id: &str| row(id).map_or_else(|| id.to_string(), |r| r.0);
        ui.set_serious(matches!(d.end, EndKind::JavaCrash | EndKind::OutOfMemory));
        ui.set_verdict(
            s.fill(
                &format!("diag.end.{}", details::end_name(&d.end)),
                &[("c", &code)],
            )
            .into(),
        );
        ui.set_crash(
            d.crash
                .as_ref()
                .map(|c| s.fill("diag.crash", &[("k", &c.kind)]))
                .unwrap_or_default()
                .into(),
        );
        let origin = d.crash.as_ref().and_then(|c| {
            let key = match c.origin {
                CrashOrigin::GraphicsDriver => "diag.origin.graphics_driver",
                CrashOrigin::ZbNative => "diag.origin.zb_native",
                _ => return None,
            };
            Some(s.fill(key, &[("m", c.module.as_deref().unwrap_or_default())]))
        });
        ui.set_origin(origin.unwrap_or_default().into());
        let changes = [
            ("diag.game_changed", &d.game_changed),
            ("diag.zb_changed", &d.zb_changed),
        ];
        ui.set_changes(list(
            changes
                .iter()
                .filter_map(|(key, c)| {
                    c.as_ref().map(|(a, b)| {
                        s.fill(key, &[("a", &version(a)), ("b", &version(b))])
                            .into()
                    })
                })
                .collect(),
        ));
        ui.set_memory(d.end == EndKind::OutOfMemory);
        let suspects = d.suspects.iter().map(|x| {
            let why = match &x.reason {
                SuspectReason::CrashFrame(_) => s.t("diag.reason.crash_frame"),
                SuspectReason::PatchesCrashClass(_) => s.t("diag.reason.patches_crash_class"),
                SuspectReason::LuaErrors(n) => s.count("diag.reason.lua_errors", *n),
                SuspectReason::Changed => s.t("diag.reason.changed"),
                SuspectReason::NotLoaded => format!(
                    "{} · {}",
                    s.t("diag.reason.not_loaded"),
                    why_not(
                        s,
                        d.not_loaded
                            .iter()
                            .find(|n| n.id == x.id)
                            .and_then(|n| n.reason.as_deref())
                    )
                ),
            };
            let r = row(&x.id);
            SuspectRow {
                id: x.id.as_str().into(),
                name: name(&x.id).into(),
                why: why.into(),
                disable: r.as_ref().is_none_or(|r| r.1),
                workshop: r
                    .and_then(|r| r.2)
                    .map(|id| id.to_string())
                    .unwrap_or_default()
                    .into(),
            }
        });
        ui.set_suspects(list(suspects.collect()));
        let others: Vec<String> = d
            .changed
            .iter()
            .filter(|id| {
                !d.suspects
                    .iter()
                    .any(|x| x.id == **id && x.reason == SuspectReason::Changed)
            })
            .map(|id| name(id))
            .collect();
        let mut notes = Vec::new();
        if !others.is_empty() {
            notes.push(s.fill("diag.changed", &[("m", &others.join(", "))]));
        }
        if let Some(p) = &d.prediction {
            if !p.order_ok {
                notes.push(s.fill(
                    "diag.prediction_order",
                    &[
                        ("a", &p.not_loaded.len().to_string()),
                        ("b", &p.unexpected.len().to_string()),
                    ],
                ));
            }
            if p.overrides_missed + p.overrides_extra > 0 {
                notes.push(s.count(
                    "diag.prediction_files",
                    p.overrides_missed + p.overrides_extra,
                ));
            }
        }
        ui.set_notes(list(notes.into_iter().map(Into::into).collect()));
        ui.set_searching(bisect::open());
        ui.set_driver(
            d.crash
                .as_ref()
                .is_some_and(|c| c.origin == CrashOrigin::GraphicsDriver),
        );
        ui.set_shown(true);
    });
}

fn why_not(s: &State, reason: Option<&str>) -> String {
    const KNOWN: [&str; 12] = [
        "ModNotFound",
        "IdChanged",
        "InfoRejected",
        "RequireTypo",
        "MissingDependency",
        "WontLoad",
        "GameVersion",
        "OnlyB41",
        "NoValidFolder",
        "Incompatible",
        "DuplicatedId",
        "Cycle",
    ];
    s.t(&reason
        .filter(|r| KNOWN.contains(r))
        .map_or("diag.why.other".into(), |r| format!("diag.why.{r}")))
}

fn height(s: &State) -> i32 {
    s.pref("consola-alto")
        .and_then(|v| v.parse().ok())
        .filter(|v| *v >= LEAST)
        .unwrap_or(HEIGHT)
}

fn at(k: i32) -> Option<Issue> {
    READ.with_borrow(|r| r.shown.get(k as usize).cloned())
}

fn copy_text(s: &State, text: &str, said: String) {
    clipboard::copy(&s.ui, text);
    s.notify(said);
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Log>();
    ui.set_panel(s.pref("panel-consola").as_deref() == Some("1"));
    ui.set_tall(height(s));
    on!(ui, on_changed, |s| show(&s));
    on!(ui, on_toggle_panel, |s| {
        let ui = s.ui.global::<Log>();
        let on = !ui.get_panel();
        ui.set_panel(on);
        s.remember("panel-consola", Some(if on { "1" } else { "0" }));
        if on {
            load(&s);
        }
    });
    on!(ui, on_put_height, |s, tall| {
        let ui = s.ui.global::<Log>();
        ui.set_tall(if tall == 0 { HEIGHT } else { tall.max(LEAST) });
        s.remember("consola-alto", Some(&ui.get_tall().to_string()));
    });
    on!(ui, on_toggle, |s, k| if let Some(e) = at(k) {
        READ.with_borrow_mut(|r| {
            let k = key(&e);
            if !r.open.remove(&k) {
                r.open.insert(k);
            }
        });
        show(&s);
    });
    on!(ui, on_find, |s, k| if let Some(e) = at(k) {
        let ui = s.ui.global::<Log>();
        ui.set_errors_view(false);
        ui.set_follow(false);
        ui.set_search(e.message.chars().take(60).collect::<String>().into());
        show(&s);
    });
    on!(
        ui,
        on_go,
        |s, k| if let Some(id) = at(k).and_then(|e| e.mod_id) {
            s.ui.global::<Shell>().set_screen(Screen::Profile);
            s.ui.global::<Profile>().set_tab(Tab::Order);
            profile::pick(&s, Some(id));
        }
    );
    on!(ui, on_copy, |s| {
        let (text, n) = READ.with_borrow(|r| {
            let lines = r.file.as_ref().map_or(&r.lines, |f| &f.lines);
            (
                r.filtered
                    .iter()
                    .filter_map(|i| lines.get(*i))
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                r.filtered.len(),
            )
        });
        copy_text(&s, &text, s.count("console.copied", n));
    });
    on!(ui, on_copy_issue, |s, k| if let Some(e) = at(k) {
        let mut out = vec![texts::error_inside(&e.message, &s.language())];
        out.extend(e.trace.iter().map(|p| {
            format!(
                "{} -- {}:{} | {}",
                p.func,
                p.file,
                p.line.map(|n| n.to_string()).unwrap_or_default(),
                p.from_mod.as_deref().unwrap_or("Vanilla")
            )
        }));
        out.extend(e.java.iter().cloned());
        copy_text(&s, &out.join("\n"), s.t("console.issue_copied"));
    });
    on!(ui, on_display, |s| if let Some(id) = whose(&s) {
        attempt(
            move |x| x.console_path(id),
            |s, path| {
                if let Err(e) = open_outside(&path) {
                    s.fail(&e);
                }
            },
        );
    });
    on!(ui, on_close_file, |s| {
        READ.with_borrow_mut(|r| r.file = None);
        show(&s);
    });
    on!(ui, on_open_log, |s| {
        let title = s.t("console.open_log");
        job(
            move |x| {
                let title = title.trim_end_matches(['…', '.']);
                let path = match platform::pick_file(title, &["txt", "log"]).transpose()? {
                    Ok(path) => path,
                    Err(e) => return Some(Err(e)),
                };
                let read = std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| {
                        let text = String::from_utf8_lossy(&b).into_owned();
                        let issues = x.console_analyze(text.clone())?;
                        Ok(File {
                            name: path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into(),
                            lines: text.lines().map(str::to_string).collect(),
                            issues,
                        })
                    });
                Some(read)
            },
            |s, r| match r {
                None => {}
                Some(Ok(file)) => {
                    READ.with_borrow_mut(|r| r.file = Some(file));
                    s.ui.global::<Log>().set_follow(false);
                    show(s);
                }
                Some(Err(e)) => s.fail(&e),
            },
        );
    });
    let ui = s.ui.global::<LastGame>();
    on!(ui, on_disable, |s, id| if let Some(profile) = whose(&s) {
        let id = id.to_string();
        let name = mod_name(&s, bare(&id));
        let said = s.fill("diag.disabled", &[("m", &name)]);
        profile::run(
            &s,
            Some(said),
            move |x, _| x.set_enabled(profile, id, false).map(|_| Did::default()),
            |_, _| (),
        );
    });
    on!(ui, on_workshop, |s, id| if let Err(e) =
        open_outside(&pzmm_core::zb::steam_workshop_url(id.parse().unwrap_or(0)))
    {
        s.fail(&e);
    });
    on!(ui, on_search, |s, flaky| if let Some(id) = whose(&s) {
        bisect::start(&s, id, flaky);
    });
    on!(ui, on_copy, |s| if let Some(id) = whose(&s) {
        attempt(
            move |x| x.session_report(id),
            |s, text| copy_text(s, &text, s.t("diag.copied")),
        );
    });
}
