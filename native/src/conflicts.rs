use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use pzmm_app::{ProbeReport, ProfileView};
use pzmm_core::conflicts::{Finding, Fix, Kind, Severity};
use slint::ComponentHandle;

use crate::groups::{self, Cluster, Entry};
use crate::order::list;
use crate::profile;
use crate::state::{State, job};
use crate::{ConflictLine, ConflictRow, Conflicts, FixButton, Keep, words};

const GROUPS: [&str; 8] = [
    "load", "java", "order", "broken", "memory", "lua", "files", "game",
];

fn group_of(h: &Finding) -> &'static str {
    match h.kind {
        Kind::ZbNotInstalled
        | Kind::ZbVersion { .. }
        | Kind::ZbJarInvalid { .. }
        | Kind::ZbJarMissing { .. }
        | Kind::ZbRepeatedPackage { .. }
        | Kind::ZbIncompatibleGame { .. }
        | Kind::ZbApproval { .. }
        | Kind::ZbModNotEnabled
        | Kind::JavaPatchOverlap { .. }
        | Kind::JavaLinkBroken { .. }
        | Kind::JavaCan { .. } => "java",
        Kind::Cycle { .. } | Kind::Incompatible { .. } | Kind::DuplicatedId { .. } => "order",
        Kind::OverriddenFiles { .. }
        | Kind::OverridesGame { .. }
        | Kind::ScriptRedefined { .. }
        | Kind::TiledefRepeated { .. }
        | Kind::MapCellsShared { .. }
        | Kind::MapOverTown { .. } => "files",
        Kind::ModifiedInstall { .. } => "game",
        Kind::MemoryShort { .. } => "memory",
        Kind::LuaGlobalReplaced { .. } => "lua",
        Kind::LuaBroken { .. } => "broken",
        _ => "load",
    }
}

#[derive(Clone)]
enum Act {
    Fix(Fix),
    Disable(Vec<String>),
}

#[derive(Default)]
struct Tab {
    open: HashSet<String>,
    acts: Vec<Act>,
    blocked: Vec<String>,
    probe: Option<(String, Option<ProbeReport>)>,
}

thread_local!(static TAB: RefCell<Tab> = RefCell::default());

fn rank(s: Severity) -> i32 {
    match s {
        Severity::Blocks => 4,
        Severity::Warning => 3,
        Severity::Info => 2,
        Severity::Detail => 1,
    }
}

pub fn show(s: &Rc<State>) {
    let Some(v) = s.view() else { return };
    let ui = s.ui.global::<Conflicts>();
    ask_probe(s, &v);
    let l = s.language();
    let selected = s.open.borrow().selection.clone().unwrap_or_default();
    let notices = v
        .findings
        .iter()
        .filter(|h| h.severity != Severity::Detail)
        .count();
    let filter = ui.get_filter();
    let shown: Vec<&Finding> = v
        .findings
        .iter()
        .filter(|h| match filter {
            0 => h.severity != Severity::Detail,
            n => rank(h.severity) == 5 - n,
        })
        .collect();
    let mut acts = Vec::new();
    let mut rows = Vec::new();
    for g in GROUPS {
        let hs: Vec<Finding> = shown
            .iter()
            .filter(|h| group_of(h) == g)
            .map(|h| (*h).clone())
            .collect();
        let Some(first) = hs.first() else { continue };
        let one = hs.iter().all(|h| h.severity == first.severity);
        rows.push(ConflictRow {
            kind: 0,
            severity: if one { rank(first.severity) } else { 0 },
            title: s.t(&format!("conflict.group.{g}")).into(),
            count: hs.len().to_string().into(),
            ..Default::default()
        });
        if g == "load" {
            for c in groups::clusters(&hs) {
                cluster(s, &c, !one, &selected, &l, &mut rows, &mut acts);
            }
        } else {
            rows.extend(
                hs.iter()
                    .map(|h| finding(s, h, !one, &selected, &l, &mut acts)),
            );
        }
        if hs.iter().any(overlap) {
            rows.push(ConflictRow {
                kind: 4,
                text: s.t("conflict.patch_note").into(),
                ..Default::default()
            });
        }
    }
    let blocked = groups::blocked_mods(&v.findings);
    ui.set_counts(list(
        [
            notices,
            v.counts.blocks,
            v.counts.warning,
            v.counts.info,
            v.counts.detail,
        ]
        .map(|n| n as i32)
        .to_vec(),
    ));
    ui.set_summary(if blocked.is_empty() {
        Default::default()
    } else {
        s.count("conflict.summary", blocked.len()).into()
    });
    ui.set_summary_ask(
        s.count("conflict.disable_all_confirm", blocked.len())
            .into(),
    );
    ui.set_empty(notices == 0 && v.counts.detail == 0);
    ui.set_only_detail(if notices == 0 && filter == 0 && v.counts.detail > 0 {
        s.count("conflict.only_detail", v.counts.detail).into()
    } else {
        Default::default()
    });
    ui.set_rows(list(rows));
    TAB.with_borrow_mut(|t| (t.acts, t.blocked) = (acts, blocked));
    probe(s, &v);
}

fn ask_probe(_: &Rc<State>, v: &ProfileView) {
    if !v.settings.probe {
        TAB.with_borrow_mut(|t| t.probe = None);
        return;
    }
    if TAB.with_borrow(|t| t.probe.as_ref().is_some_and(|(id, _)| *id == v.id)) {
        return;
    }
    TAB.with_borrow_mut(|t| t.probe = Some((v.id.clone(), None)));
    let id = v.id.clone();
    job(
        move |x| (x.probe_report(id.clone()).ok().flatten(), id),
        |s, (r, id)| {
            TAB.with_borrow_mut(|t| t.probe = Some((id, r)));
            if let Some(v) = s.view() {
                probe(s, &v);
            }
        },
    );
}

fn probe(s: &State, v: &ProfileView) {
    let ui = s.ui.global::<Conflicts>();
    let (text, bad) = TAB.with_borrow(|t| match &t.probe {
        Some((id, Some(p))) if *id == v.id => match p.mismatches.first() {
            Some(m) => (
                s.fill(
                    "conflict.probe_bad",
                    &[
                        ("b", &p.mismatches.len().to_string()),
                        ("n", &p.total.to_string()),
                        ("f", &m.name),
                    ],
                ),
                true,
            ),
            None => (s.count("conflict.probe_ok", p.total), false),
        },
        _ => (String::new(), false),
    });
    ui.set_probe(text.into());
    ui.set_probe_bad(bad);
}

fn buttons(s: &State, fixes: &[Fix], l: &str, acts: &mut Vec<Act>) -> slint::ModelRc<FixButton> {
    let all = fixes
        .iter()
        .map(|f| {
            acts.push(Act::Fix(f.clone()));
            let ask = if let Fix::RemoveCopy(d) = f {
                s.fill("conflict.fix.RemoveCopy_confirm", &[("d", d)])
            } else {
                String::new()
            };
            FixButton {
                text: words::fix(f, l, |id| s.mod_name(id).into()).into(),
                tip: s.named(&words::fix_help(f, l).unwrap_or_default()).into(),
                ask: ask.into(),
                act: acts.len() as i32 - 1,
            }
        })
        .collect();
    list(all)
}

fn entry(
    s: &State,
    e: &Entry,
    icon: bool,
    sub: bool,
    selected: &str,
    l: &str,
    acts: &mut Vec<Act>,
) -> ConflictRow {
    let all = |f: fn(&Finding, &str) -> String, by: &str| {
        e.findings
            .iter()
            .map(|h| s.named(&f(h, l)))
            .collect::<Vec<_>>()
            .join(by)
    };
    ConflictRow {
        kind: 1,
        severity: if icon { rank(e.severity) } else { 0 },
        name: s.mod_name(&e.mod_id).as_ref().into(),
        text: all(words::why, " · ").into(),
        tip: all(words::finding, "\n").into(),
        target: e.mod_id.as_str().into(),
        selected: selected == e.mod_id,
        fixes: buttons(s, &e.fixes, l, acts),
        sub,
        ..Default::default()
    }
}

fn cluster(
    s: &State,
    c: &Cluster,
    icon: bool,
    selected: &str,
    l: &str,
    rows: &mut Vec<ConflictRow>,
    acts: &mut Vec<Act>,
) {
    if c.entries.len() == 1 {
        rows.push(entry(s, &c.entries[0], icon, false, selected, l, acts));
        return;
    }
    let key = format!("{}{:?}", c.key, c.severity);
    let open = TAB.with_borrow(|t| t.open.contains(&key));
    let mut fixes = Vec::new();
    if c.disable.len() > 1 {
        acts.push(Act::Disable(c.disable.clone()));
        fixes.push(FixButton {
            text: s.count("conflict.disable_n", c.disable.len()).into(),
            act: acts.len() as i32 - 1,
            ..Default::default()
        });
    }
    rows.push(ConflictRow {
        kind: 2,
        severity: if icon { rank(c.severity) } else { 0 },
        title: s.named(&words::cluster_title(c, l)).into(),
        text: if open {
            Default::default()
        } else {
            c.entries
                .iter()
                .map(|e| s.mod_name(&e.mod_id))
                .collect::<Vec<_>>()
                .join(" · ")
                .into()
        },
        target: key.into(),
        selected: c.entries.iter().any(|e| e.mod_id == selected),
        fixes: list(fixes),
        open,
        ..Default::default()
    });
    if open {
        rows.extend(
            c.entries
                .iter()
                .map(|e| entry(s, e, false, true, selected, l, acts)),
        );
        if let Some(last) = rows.last_mut() {
            last.last = true;
        }
    }
}

pub fn overlap(h: &Finding) -> bool {
    matches!(&h.kind, Kind::JavaPatchOverlap { replaced, .. } if replaced.is_empty())
}

fn many(h: &Finding) -> bool {
    matches!(h.kind, Kind::Incompatible { .. }) && h.mods.len() > 2
}

fn finding(
    s: &State,
    h: &Finding,
    icon: bool,
    selected: &str,
    l: &str,
    acts: &mut Vec<Act>,
) -> ConflictRow {
    let quote = |m: &str| {
        if l == "en" {
            format!("“{m}”")
        } else {
            format!("«{m}»")
        }
    };
    let declared: &[(String, String)] = if let Kind::Incompatible { declared } = &h.kind {
        declared
    } else {
        &[]
    };
    let all_declare = declared.iter().collect::<HashSet<_>>().len()
        == h.mods.len() * h.mods.len().saturating_sub(1);
    let text = if overlap(h) {
        s.t("conflict.patch_overlap")
    } else if many(h) {
        s.count("conflict.incompat_many", h.mods.len())
            + &if all_declare {
                format!(" {}", s.t("conflict.incompat_all"))
            } else {
                String::new()
            }
    } else {
        words::finding(h, l)
    };
    let named = many(h) || h.mods.iter().all(|m| text.contains(&quote(m)));
    let line = |kind: i32, text: String| ConflictLine {
        kind,
        text: s.named(&text).into(),
        tip: Default::default(),
    };
    let more =
        |v: &[String], all: usize| v.join(" · ") + if all > v.len() { " · …" } else { "" };
    let mut lines = Vec::new();
    let mut keeps = Vec::new();
    match &h.kind {
        Kind::OverriddenFiles { pairs } => {
            for p in pairs {
                lines.push(line(
                    i32::from(p.total == 0 || p.related || p.accepted),
                    words::pair(p, l),
                ));
                if !p.files.is_empty() {
                    lines.push(line(2, p.files.join(" · ")));
                }
                if !p.lost_objects.is_empty() {
                    lines.push(line(2, more(&p.lost_objects, p.total_lost)));
                }
            }
        }
        Kind::LuaGlobalReplaced {
            functions,
            wins,
            total,
            ..
        } => {
            let wins = wins.as_deref().map(|m| s.mod_name(m));
            lines.extend(functions.iter().map(|f| {
                let mut f = f.clone();
                for x in &mut f.lost {
                    x.mod_id = s.mod_name(&x.mod_id).into_owned();
                }
                line(0, words::lua(&f, wins.as_deref(), l))
            }));
            if *total > functions.len() {
                lines.push(line(
                    1,
                    s.count("conflict.lua_more", total - functions.len()),
                ));
            }
        }
        Kind::JavaLinkBroken { missing, total, .. } => {
            let class = if l == "en" { "(class)" } else { "(clase)" };
            let named: Vec<String> = missing
                .iter()
                .map(|m| m.replace("(clase)", class))
                .collect();
            lines.push(line(2, more(&named, *total)));
        }
        Kind::JavaPatchOverlap { methods, .. } => lines.push(ConflictLine {
            tip: methods.join("\n").into(),
            ..line(2, methods.join(" · "))
        }),
        Kind::OverridesGame { files, .. } if !files.is_empty() => {
            lines.push(line(2, files.join(" · ")))
        }
        Kind::LuaBroken { files, total } => {
            lines.extend(files.iter().map(|(f, b)| line(0, words::broken(f, b, l))));
            if *total > files.len() {
                lines.push(line(
                    1,
                    s.count("conflict.lua_broken_more", total - files.len()),
                ));
            }
        }
        Kind::JavaCan { risks, .. } => lines.extend(
            risks
                .iter()
                .map(|r| line(i32::from(!r.what.serious()), words::risk(r, l))),
        ),
        _ if many(h) => {
            for m in &h.mods {
                let others: Vec<_> = if all_declare {
                    Vec::new()
                } else {
                    declared
                        .iter()
                        .filter(|(a, _)| a == m)
                        .map(|(_, b)| quote(b))
                        .collect()
                };
                let keep = h
                    .fixes
                    .iter()
                    .find(|f| matches!(f, Fix::Keep(x, _) if x == m));
                if let Some(f) = keep {
                    acts.push(Act::Fix(f.clone()));
                }
                keeps.push(Keep {
                    name: s.mod_name(m).as_ref().into(),
                    declares: if others.is_empty() {
                        Default::default()
                    } else {
                        s.named(&s.fill("conflict.declares_many", &[("b", &others.join(", "))]))
                            .into()
                    },
                    act: if keep.is_some() {
                        acts.len() as i32 - 1
                    } else {
                        -1
                    },
                    tip: keep
                        .and_then(|f| words::fix_help(f, l))
                        .map(|t| s.named(&t))
                        .unwrap_or_default()
                        .into(),
                });
            }
        }
        _ => {}
    }
    ConflictRow {
        kind: 3,
        severity: if icon { rank(h.severity) } else { 0 },
        who: if named || h.mods.is_empty() {
            Default::default()
        } else {
            h.mods
                .iter()
                .map(|m| s.mod_name(m))
                .collect::<Vec<_>>()
                .join(" · ")
                .into()
        },
        text: s.named(&text).into(),
        target: h.mods.first().map_or("", String::as_str).into(),
        selected: h.mods.iter().any(|m| m == selected),
        lines: list(lines),
        keeps: list(keeps),
        fixes: if many(h) {
            list(Vec::new())
        } else {
            buttons(s, &h.fixes, l, acts)
        },
        ..Default::default()
    }
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Conflicts>();
    on!(ui, on_set_filter, |s, n| {
        s.ui.global::<Conflicts>().set_filter(n);
        show(&s);
    });
    on!(ui, on_unfold, |s, key| {
        let key = key.to_string();
        TAB.with_borrow_mut(|t| {
            if !t.open.remove(&key) {
                t.open.insert(key);
            }
        });
        show(&s);
    });
    on!(ui, on_choose, |s, id| if !id.is_empty() {
        profile::pick(&s, Some(id.into()));
    });
    on!(ui, on_act, |s, i| {
        let act = TAB.with_borrow(|t| t.acts.get(i as usize).cloned());
        match act {
            Some(Act::Fix(f)) => profile::fix(&s, f),
            Some(Act::Disable(mods)) => profile::set_enabled_many(&s, mods, false, None),
            None => {}
        }
    });
    on!(ui, on_disable_all, |s| {
        let mods = TAB.with_borrow(|t| t.blocked.clone());
        profile::set_enabled_many(&s, mods, false, None);
    });
}
