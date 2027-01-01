use std::cell::RefCell;
use std::rc::Rc;

use pzmm_app::{MoveDto, ProfileView, ReasonDto};
use pzmm_core::conflicts::{Fix, Kind, Severity};
use pzmm_core::order::Effect;
use slint::ComponentHandle;

use crate::groups::{self, Cluster};
use crate::order::list;
use crate::profile::{self, Did};
use crate::state::{State, attempt, job};
use crate::subscribe::subscribe;
use crate::{
    BlockLine, Notices, Profile, ProposalRow, Rich, SaveRow, Tab, Word, texts, when, words,
};

pub const PLAIN: i32 = 0;
pub const STRONG: i32 = 1;
pub const MONO: i32 = 2;
pub const DIM: i32 = 3;

pub fn flow(parts: &[(&str, i32)]) -> Rich {
    let mut words: Vec<Word> = Vec::new();
    for (text, style) in parts {
        let mono = matches!(*style, MONO | 6);
        let from = words.len();
        words.extend(text.split_whitespace().map(|w| Word {
            text: w.into(),
            style: *style,
            space: if mono { 2 } else { 1 },
        }));
        if let Some(last) = words.get_mut(from..).and_then(<[Word]>::last_mut) {
            last.space = 1;
        }
    }
    let plain = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    Rich {
        words: list(words),
        plain: plain.into(),
    }
}

#[derive(Default, Debug, PartialEq)]
struct Plan {
    ids: Vec<u64>,
    bytes: u64,
    at_least: bool,
    gone: usize,
}

fn plan(ids: &[u64], details: &[(u64, i32)]) -> Plan {
    let found: Vec<_> = details.iter().filter(|(id, _)| ids.contains(id)).collect();
    Plan {
        ids: found.iter().map(|(id, _)| *id).collect(),
        bytes: found
            .iter()
            .map(|(_, size)| u64::try_from(*size).unwrap_or(0))
            .sum(),
        at_least: found.iter().any(|(_, size)| *size <= 0),
        gone: ids.len().saturating_sub(found.len()),
    }
}

thread_local! {
    static FIXES: RefCell<Vec<LineFix>> = RefCell::default();
    static PLAN: RefCell<Plan> = RefCell::default();
}

enum LineFix {
    One(Fix),
    Disable(Vec<String>),
    None,
}

pub fn show(s: &Rc<State>) {
    let Some(v) = s.view() else { return };
    game_list(s);
    server(s);
    saves(s);
    blocks(s, &v);
    proposal(s, &v);
}

fn game_list(s: &State) {
    let ui = s.ui.global::<Notices>();
    let o = s.open.borrow();
    let Some(c) = o.game_list.as_ref().filter(|_| !o.playing()) else {
        return ui.set_game(false);
    };
    let mut parts = Vec::new();
    if !c.enabled.is_empty() {
        parts.push(s.count("gamelist.enabled", c.enabled.len()));
    }
    if !c.disabled.is_empty() {
        parts.push(s.count("gamelist.disabled", c.disabled.len()));
    }
    if c.reordered {
        parts.push(s.t("gamelist.reordered"));
    }
    if c.maps {
        parts.push(s.t("gamelist.maps"));
    }
    let said = format!("{}.", parts.join(" · "));
    ui.set_game_text(if c.emptied {
        flow(&[(&s.t("gamelist.emptied"), STRONG)])
    } else {
        flow(&[(&s.t("gamelist.title"), STRONG), (&said, PLAIN)])
    });
    let ids: Vec<String> = c
        .enabled
        .iter()
        .map(|m| format!("+{}", s.mod_name(m)))
        .chain(c.disabled.iter().map(|m| format!("−{}", s.mod_name(m))))
        .collect();
    let short = ids.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
        + if ids.len() > 4 { "…" } else { "" };
    ui.set_game_ids(if c.emptied {
        Default::default()
    } else {
        short.into()
    });
    ui.set_game_tip(ids.join("\n").into());
    ui.set_game_emptied(c.emptied);
    ui.set_game(true);
}

fn server(s: &State) {
    let ui = s.ui.global::<Notices>();
    let o = s.open.borrow();
    let items = o
        .server
        .as_ref()
        .filter(|i| !o.playing() && i.missing.len() + i.downloading > 0);
    let Some(i) = items else {
        return ui.set_server(false);
    };
    let missing = if i.missing.is_empty() {
        String::new()
    } else {
        s.count("srvitems.missing", i.missing.len())
    };
    let coming = if i.downloading > 0 {
        s.count("srvitems.downloading", i.downloading)
    } else {
        String::new()
    };
    ui.set_server_text(flow(&[(&missing, STRONG), (&coming, PLAIN)]));
    ui.set_server_missing(!i.missing.is_empty());
    ui.set_server(true);
}

fn saves(s: &State) {
    let ui = s.ui.global::<Notices>();
    let o = s.open.borrow();
    if o.gaps.is_empty() || o.playing() {
        return ui.set_saves(false);
    }
    let mut missing: Vec<&String> = o.gaps.iter().flat_map(|g| &g.missing).collect();
    missing.sort();
    missing.dedup();
    let mods = if missing.len() == 1 {
        s.t("saves.mods_one")
    } else {
        s.count("saves.mods", missing.len())
    };
    let summary = if let [g] = &o.gaps[..] {
        s.fill("saves.summary_one", &[("p", &g.name), ("m", &mods)])
    } else {
        s.fill(
            "saves.summary",
            &[("s", &s.count("saves.n", o.gaps.len())), ("m", &mods)],
        )
    };
    ui.set_saves_text(flow(&[(&s.t("saves.title"), STRONG), (&summary, PLAIN)]));
    let l = s.language();
    let rows = o
        .gaps
        .iter()
        .map(|g| {
            let names: Vec<_> = g.missing.iter().map(|m| s.mod_name(m)).collect();
            let short = names[..names.len().min(4)].join(", ")
                + if g.missing.len() > 4 { "…" } else { "" };
            SaveRow {
                dir: g.dir.as_str().into(),
                name: g.name.as_str().into(),
                meta: format!(
                    "{} · {}",
                    g.mode,
                    when::ago(Some(g.modified as i64), s.source.now(), &l)
                )
                .into(),
                missing: s.fill("saves.missing", &[("m", &short)]).into(),
                tip: names.join("\n").into(),
                on: !o.skipped.contains(&g.dir),
            }
        })
        .collect();
    ui.set_save_rows(list(rows));
    let picked: Vec<_> = o
        .gaps
        .iter()
        .filter(|g| !o.skipped.contains(&g.dir))
        .collect();
    let mut maps = Vec::new();
    for m in picked.iter().flat_map(|g| &g.with_map) {
        let name = s.mod_name(m);
        if !maps.contains(&name) {
            maps.push(name);
        }
    }
    ui.set_saves_picked(picked.len() as i32);
    ui.set_saves_note(if maps.is_empty() {
        Default::default()
    } else {
        s.fill("saves.map_note", &[("m", &maps.join(", "))]).into()
    });
    ui.set_saves(true);
}

fn blocks(s: &State, v: &ProfileView) {
    let ui = s.ui.global::<Notices>();
    let blocking: Vec<_> = v
        .findings
        .iter()
        .filter(|h| h.severity == Severity::Blocks)
        .cloned()
        .collect();
    let lines = groups::clusters(&blocking);
    ui.set_blocks_title(s.count("profile.block", v.counts.blocks).into());
    let names: Vec<_> = groups::names(&lines)
        .iter()
        .map(|m| s.mod_name(m).into_owned())
        .collect();
    ui.set_names(names.join(", ").into());
    let l = s.language();
    let mut fixes = Vec::new();
    let rows = lines.iter().map(|c| {
        let (row, fix) = block_line(s, c, &l);
        fixes.push(fix);
        row
    });
    ui.set_lines(list(rows.collect()));
    FIXES.set(fixes);
    if s.open.borrow().id.as_deref() != Some(ui.get_open_in().as_str()) {
        ui.set_open_in("".into());
    }
}

fn block_line(s: &State, c: &Cluster, l: &str) -> (BlockLine, LineFix) {
    let e = &c.entries[0];
    if c.entries.len() > 1 {
        let names = c
            .entries
            .iter()
            .map(|x| s.mod_name(&x.mod_id))
            .collect::<Vec<_>>()
            .join(" · ");
        let many = c.disable.len() > 1;
        let row = BlockLine {
            words: flow(&[
                (&s.named(&words::cluster_title(c, l)), STRONG),
                (&names, DIM),
            ]),
            to_conflicts: true,
            fix: if many {
                s.count("conflict.disable_n", c.disable.len()).into()
            } else {
                Default::default()
            },
            ..Default::default()
        };
        return (
            row,
            if many {
                LineFix::Disable(c.disable.clone())
            } else {
                LineFix::None
            },
        );
    }
    let h = &e.findings[0];
    let all = |f: fn(&pzmm_core::conflicts::Finding, &str) -> String, by: &str| {
        e.findings
            .iter()
            .map(|h| s.named(&f(h, l)))
            .collect::<Vec<_>>()
            .join(by)
    };
    let words = if !c.key.is_empty() {
        flow(&[
            (&s.mod_name(&e.mod_id), STRONG),
            (&all(words::why, " · "), PLAIN),
        ])
    } else if matches!(h.kind, Kind::Incompatible { .. }) && h.mods.len() > 2 {
        flow(&[(&s.count("conflict.incompat_many", h.mods.len()), PLAIN)])
    } else {
        flow(&[(&s.named(&words::finding(h, l)), PLAIN)])
    };
    let choosing = e.fixes.len() > 2 && e.fixes.iter().all(|f| matches!(f, Fix::Keep(..)));
    let fix = e.fixes.first().filter(|_| !choosing).cloned();
    let row = BlockLine {
        words,
        tip: all(words::finding, "\n").into(),
        select: h.mods.first().map_or("", String::as_str).into(),
        fix: fix
            .as_ref()
            .map(|f| words::fix(f, l, |id| s.mod_name(id).into()))
            .unwrap_or_default()
            .into(),
        fix_tip: fix
            .as_ref()
            .and_then(|f| words::fix_help(f, l))
            .map(|t| s.named(&t))
            .unwrap_or_default()
            .into(),
        to_conflicts: false,
    };
    (row, fix.map_or(LineFix::None, LineFix::One))
}

fn proposal(s: &State, v: &ProfileView) {
    let ui = s.ui.global::<Notices>();
    let o = s.open.borrow();
    let Some(p) = &o.proposal else {
        return ui.set_proposal(false);
    };
    ui.set_moves(p.moves.len() as i32);
    ui.set_proposal_title(
        if p.moves.is_empty() {
            s.t("order.already_fine")
        } else {
            s.count("order.proposal", p.moves.len())
        }
        .into(),
    );
    let rules = if p.rules_file > 0 {
        format!(" {}", s.count("order.rules_file", p.rules_file))
    } else {
        String::new()
    };
    ui.set_proposal_help((s.t("order.help") + &rules).into());
    let mut rows = Vec::new();
    for c in &p.cycles {
        rows.push(ProposalRow {
            kind: if c.hard { 1 } else { 0 },
            name: s
                .fill(
                    "order.cycle",
                    &[(
                        "m",
                        &c.mods
                            .iter()
                            .map(|m| s.mod_name(m))
                            .collect::<Vec<_>>()
                            .join(" → "),
                    )],
                )
                .into(),
            ..Default::default()
        });
    }
    ui.set_cycles(list(std::mem::take(&mut rows)));
    for (effect, key) in [
        (Effect::Rule, "rule"),
        (Effect::Winner, "winner"),
        (Effect::Category, "category"),
    ] {
        let moves: Vec<&MoveDto> = p.moves.iter().filter(|m| m.effect == effect).collect();
        if moves.is_empty() {
            continue;
        }
        rows.push(ProposalRow {
            kind: 0,
            name: s.count(&format!("order.group_{key}"), moves.len()).into(),
            ..Default::default()
        });
        if effect == Effect::Category {
            rows.push(ProposalRow {
                kind: 1,
                name: s.t("order.group_category_note").into(),
                ..Default::default()
            });
        }
        for (i, m) in moves.iter().enumerate() {
            rows.push(ProposalRow {
                kind: 2,
                name: v
                    .rows
                    .iter()
                    .find(|r| r.id == m.id)
                    .map_or(&m.id, |r| &r.name)
                    .as_str()
                    .into(),
                places: format!("{} → {}", m.from + 1, m.to + 1).into(),
                reason: because(s, m).into(),
                down: m.to > m.from,
                first: i == 0,
                last: i + 1 == moves.len(),
            });
        }
    }
    ui.set_proposal_rows(list(rows));
    ui.set_proposal(true);
}

fn rule(r: &ReasonDto, id: &str, before: &str, after: &str, l: &str) -> String {
    let side = match r.rule.as_str() {
        "Requires" | "LoadAfter" | "LoadBefore" | "FileRule" if r.before == id => ".first",
        _ => "",
    };
    texts::fill(
        &format!("rule.{}{side}", r.rule),
        l,
        &[("a", before), ("b", after)],
    )
}

fn because(s: &State, m: &MoveDto) -> String {
    let l = s.language();
    let mut parts: Vec<String> = m
        .reasons
        .iter()
        .take(2)
        .map(|r| rule(r, &m.id, &s.mod_name(&r.before), &s.mod_name(&r.after), &l))
        .collect();
    parts.extend(m.position.as_ref().map(|p| s.t(&format!("order.pos.{p}"))));
    if let Some(c) = &m.category {
        let key = if m.guessed {
            "order.guessed_category"
        } else {
            "order.category"
        };
        parts.push(s.fill(key, &[("c", &s.t(&format!("cat.{c}")))]));
    }
    parts.join("; ")
}

fn picked(s: &State) -> Vec<String> {
    let o = s.open.borrow();
    o.gaps
        .iter()
        .map(|g| g.dir.clone())
        .filter(|d| !o.skipped.contains(d))
        .collect()
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Notices>();
    fn done(s: &Rc<State>, went: bool) {
        if went {
            s.open.borrow_mut().game_list = None;
            show(s);
        }
    }
    on!(ui, on_take_game_list, |s| profile::run(
        &s,
        Some(s.t("gamelist.taken")),
        |x, id| x.take_game_list(id.into()).map(|()| Did::default()),
        done
    ));
    on!(ui, on_discard_game_list, |s| profile::run(
        &s,
        Some(s.t("gamelist.discarded")),
        |x, id| x.discard_game_list(id.into()).map(|()| Did::default()),
        done
    ));
    on!(ui, on_toggle_blocks, |s| {
        let id = s.open.borrow().id.clone().unwrap_or_default();
        let ui = s.ui.global::<Notices>();
        ui.set_open_in(if ui.get_open_in() == id.as_str() {
            "".into()
        } else {
            id.into()
        });
    });
    on!(ui, on_fix, |s, k| {
        let fix = FIXES.with_borrow_mut(|f| {
            f.get_mut(k as usize)
                .map(|f| std::mem::replace(f, LineFix::None))
        });
        match fix {
            Some(LineFix::One(f)) => profile::fix(&s, f),
            Some(LineFix::Disable(mods)) => profile::set_enabled_many(&s, mods, false, None),
            _ => {}
        }
        if let Some(v) = s.view() {
            blocks(&s, &v);
        }
    });
    on!(ui, on_choose, |s, id| if id.is_empty() {
        s.ui.global::<Profile>().set_tab(Tab::Conflicts);
    } else {
        profile::pick(&s, Some(id.into()));
    });
    on!(ui, on_toggle_save, |s, dir| {
        let dir = dir.to_string();
        if !s.open.borrow_mut().skipped.remove(&dir) {
            s.open.borrow_mut().skipped.insert(dir);
        }
        saves(&s);
    });
    on!(ui, on_add_to_saves, |s| {
        let (dirs, id) = (picked(&s), s.open.borrow().id.clone().unwrap_or_default());
        let (again, of) = (dirs.clone(), id.clone());
        job(
            move |x| x.saves_add(id, dirs),
            move |s, r| {
                match r {
                    Ok(n) => s.tell(
                        s.count("saves.done", n),
                        false,
                        Some(Box::new(move |x| x.saves_restore(of, again))),
                        None,
                    ),
                    Err(e) => s.fail(&e),
                }
                profile::load_gaps(s);
            },
        );
    });
    on!(ui, on_ignore_saves, |s| {
        let (dirs, id) = (picked(&s), s.open.borrow().id.clone().unwrap_or_default());
        attempt(
            move |x| x.saves_ignore(id, dirs),
            |s, ()| {
                s.notify(s.t("saves.ignored"));
                profile::load_gaps(s);
            },
        );
    });
    on!(ui, on_apply_order, |s| {
        let section = s.open.borrow().proposal_section.clone();
        s.open.borrow_mut().proposal = None;
        show(&s);
        profile::edit(
            &s,
            s.t("order.applied"),
            move |x, id| x.apply_order(id, section),
            |_, _| (),
        );
    });
    on!(ui, on_discard_order, |s| {
        s.open.borrow_mut().proposal = None;
        show(&s);
    });
    on!(ui, on_prepare_server, |s| prepare(&s));
    on!(ui, on_subscribe_server, |s| {
        let ids = PLAN.with_borrow(|p| p.ids.clone());
        s.ui.global::<Notices>().set_subscribing(true);
        subscribe(
            &s,
            ids,
            None,
            |_, _| (),
            |s, _| {
                s.ui.global::<Notices>().set_subscribing(false);
                profile::load(s);
            },
        );
    });
    on!(ui, on_forget_server, |s| {
        let id = s.open.borrow().id.clone().unwrap_or_default();
        attempt(
            move |x| x.server_items_forget(id),
            |s, ()| {
                s.open.borrow_mut().server = None;
                server(s);
            },
        );
    });
}

fn prepare(s: &Rc<State>) {
    let ids: Vec<u64> = s
        .open
        .borrow()
        .server
        .iter()
        .flat_map(|i| i.missing.clone())
        .collect();
    s.ui.global::<Notices>().set_preparing(true);
    job(
        move |x| {
            x.workshop_details(ids.clone(), false).map(|d| {
                plan(
                    &ids,
                    &d.iter()
                        .map(|d| (d.item.id, d.item.size))
                        .collect::<Vec<_>>(),
                )
            })
        },
        |s, r| {
            let ui = s.ui.global::<Notices>();
            ui.set_preparing(false);
            match r {
                Ok(p) => {
                    let gone = if p.gone > 0 {
                        s.count("srvitems.gone", p.gone)
                    } else {
                        String::new()
                    };
                    let ask = if p.ids.is_empty() {
                        gone
                    } else {
                        let key = if p.at_least {
                            "srvitems.ask_min"
                        } else {
                            "srvitems.ask"
                        };
                        let ask = s.fill(
                            key,
                            &[
                                ("n", &p.ids.len().to_string()),
                                ("s", &texts::size(p.bytes, &s.language())),
                            ],
                        );
                        if gone.is_empty() {
                            ask
                        } else {
                            format!("{ask}\n{gone}")
                        }
                    };
                    ui.set_ask(ask.into());
                    ui.set_ask_blocked(p.ids.is_empty());
                    PLAN.set(p);
                    ui.set_asks(ui.get_asks() + 1);
                }
                Err(e) => s.fail(&e),
            }
        },
    );
}
