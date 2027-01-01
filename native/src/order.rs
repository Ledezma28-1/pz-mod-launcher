use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use pzmm_app::{LibraryMod, ProfileView, Row};
use pzmm_core::conflicts::{Finding, Severity};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::groups::{self, HEAD, Item, ROW, Tone};
use crate::names::bare;
use crate::profile::{self, Did};
use crate::state::{State, job, state};
use crate::{
    Add, AddRow, Dot, Order, OrderRow, Shell, Stroke, Theme, names, texts, words, workshop,
};

const MOVE: u64 = 320;

pub fn list<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn renew<T: Clone + PartialEq + 'static>(
    old: ModelRc<T>,
    new: Vec<T>,
    set: impl FnOnce(ModelRc<T>),
) {
    use slint::Model;
    if old.row_count() != new.len() {
        return set(list(new));
    }
    for (i, x) in new.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&x) {
            old.set_row_data(i, x);
        }
    }
}

fn strings(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    list(v.into_iter().map(SharedString::from).collect())
}

fn folded_key(id: &str) -> String {
    format!("secciones-plegadas:{id}")
}

fn folded(s: &State, id: &str) -> HashSet<String> {
    s.pref(&folded_key(id))
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn manual(s: &State) -> bool {
    s.pref("orden-manual").as_deref() == Some("1")
}

fn searching(s: &State) -> bool {
    !s.ui.global::<Order>().get_search().trim().is_empty()
}

fn place(v: &ProfileView, section: Option<&str>) -> usize {
    section
        .and_then(|x| v.sections.iter().position(|y| y == x))
        .map_or(0, |i| i + 1)
}

fn section_at(v: &ProfileView, place: usize) -> Option<String> {
    place
        .checked_sub(1)
        .and_then(|i| v.sections.get(i).cloned())
}

fn severity(name: Option<&str>) -> i32 {
    match name {
        Some("blocks") => 4,
        Some("warning") => 3,
        Some("info") => 2,
        Some(_) => 1,
        None => 0,
    }
}

fn key(v: &ProfileView, it: &Item) -> String {
    match it {
        Item::Header { name, .. } => format!("#{}", name.as_deref().unwrap_or_default()),
        Item::Mod(i) => v.rows[*i].id.clone(),
    }
}

pub fn show(s: &Rc<State>) {
    let Some(v) = s.view() else { return };
    let ui = s.ui.global::<Order>();
    let search = ui.get_search().to_string();
    let filtering = !search.trim().is_empty();
    let (selection, dragging, marked) = {
        let o = s.open.borrow();
        (o.selection.clone(), o.dragging.clone(), o.marked.clone())
    };
    let mut closed = folded(s, &v.id);
    closed.extend(dragging.clone());
    let chosen = selection.as_deref().filter(|_| dragging.is_none());
    let items = groups::items(&v.rows, &v.sections, &closed, &search, &v.findings, chosen);

    let l = s.language();
    let mut worst: HashMap<&str, &Finding> = HashMap::new();
    for h in v.findings.iter().filter(|h| h.severity != Severity::Detail) {
        for m in &h.mods {
            worst.entry(bare(m)).or_insert(h);
        }
    }
    let mut unmet: HashMap<&str, String> = HashMap::new();
    for e in v.edges.iter().filter(|e| e.broken) {
        let names = (s.mod_name(&e.before), s.mod_name(&e.after));
        let rule = s.fill("order.unmet", &[("a", &names.0), ("b", &names.1)]);
        for id in [&e.before, &e.after] {
            unmet.entry(id).or_insert_with(|| rule.clone());
        }
    }
    let rows: Vec<OrderRow> = items
        .iter()
        .map(|it| match it {
            Item::Header {
                name,
                active,
                total,
                folded,
                blocks,
                warnings,
            } => {
                let shown = name.clone().unwrap_or_else(|| s.t("sections.none"));
                let problems = blocks + warnings;
                OrderRow {
                    head: true,
                    named: name.is_some(),
                    key: name.clone().unwrap_or_default().into(),
                    name: shown.as_str().into(),
                    count: format!("{active}/{total}").into(),
                    check: if *active == 0 {
                        0
                    } else {
                        1 + i32::from(active < total)
                    },
                    total: *total as i32,
                    folded: *folded,
                    problems: problems as i32,
                    blocked: *blocks > 0,
                    tip: s
                        .fill(
                            "sections.problems",
                            &[("n", &problems.to_string()), ("s", &shown)],
                        )
                        .into(),
                    toggle_tip: s.fill("sections.toggle", &[("s", &shown)]).into(),
                    place: name.as_ref().map_or(-1, |n| place(&v, Some(n)) as i32 - 1),
                    ..Default::default()
                }
            }
            Item::Mod(i) => mod_row(
                s,
                &v,
                &v.rows[*i],
                worst.get(bare(&v.rows[*i].id)).copied(),
                &unmet,
                &marked,
                &l,
            ),
        })
        .collect();

    ui.set_manual(manual(s));
    ui.set_filtering(filtering);
    ui.set_nothing(if items.is_empty() {
        s.fill("table.without_results", &[("q", &search)]).into()
    } else {
        Default::default()
    });
    ui.set_sections(strings(v.sections.clone()));
    let mut to: Vec<String> = vec![
        format!("{}…", s.t("sections.move_to")),
        s.t("sections.none"),
    ];
    to.extend(v.sections.clone());
    ui.set_move_options(strings(to));
    ui.set_selected(selection.as_deref().unwrap_or_default().into());
    let name = v
        .rows
        .iter()
        .find(|r| Some(&r.id) == selection.as_ref())
        .map(|r| r.name.as_str())
        .filter(|_| marked.is_empty());
    ui.set_move_one(
        name.map(|n| s.fill("order.move_mod", &[("m", n)]))
            .unwrap_or_default()
            .into(),
    );
    ui.set_marked(marked.len() as i32);
    ui.set_marked_text(s.count("batch.n", marked.len()).into());
    let visible = visible(&v, &items);
    ui.set_categories(list(
        (0..6)
            .map(|c| visible.iter().filter(|r| in_category(r, c)).count() as i32)
            .collect(),
    ));
    ui.set_filter_note(if filtering {
        s.count("select.filter", visible.len()).into()
    } else {
        Default::default()
    });

    move_rows(s, &v, &items, rows);
    s.open.borrow_mut().items = items;
    threads(s, &v);
}

fn mod_row(
    s: &State,
    v: &ProfileView,
    r: &Row,
    worst: Option<&Finding>,
    unmet: &HashMap<&str, String>,
    marked: &HashSet<String>,
    l: &str,
) -> OrderRow {
    let (level, state, tip) = if !r.found {
        (4, s.t("table.not_found"), String::new())
    } else if let Some(sev) = &r.severity {
        let cause = worst.map_or_else(
            || s.t(&format!("sev.{sev}")),
            |h| words::cause(h, bare(&r.id), l),
        );
        (
            severity(Some(sev)),
            cause,
            worst
                .map(|h| s.named(&words::finding(h, l)))
                .unwrap_or_default(),
        )
    } else {
        (0, String::new(), String::new())
    };
    let alone = v.sections.is_empty();
    let k = place(v, r.section.as_deref());
    OrderRow {
        key: r.id.as_str().into(),
        slot: r.index as i32,
        n: (r.index + 1).to_string().into(),
        name: r.name.as_str().into(),
        id: if r.name == r.id {
            Default::default()
        } else {
            r.id.as_str().into()
        },
        kind: s.t(&format!("kind.{}", r.kind)).into(),
        java: r.kind == "java",
        version: r.version_mod.as_deref().unwrap_or_default().into(),
        source: s.t(&format!("source.{}", r.source)).into(),
        severity: level,
        state: state.into(),
        tip: tip.into(),
        enabled: r.enabled,
        pinned: r.pinned,
        rule: unmet.get(r.id.as_str()).cloned().unwrap_or_default().into(),
        marked: marked.contains(&r.id),
        first: r.index == 0 && (alone || k == 0),
        last: r.index + 1 == v.rows.len() && (alone || k == v.sections.len()),
        ..Default::default()
    }
}

thread_local! {
    static WAS: RefCell<(String, Vec<String>)> = RefCell::default();
    static FLIGHT: Cell<u32> = const { Cell::new(0) };
    static UNFOLD: Cell<u32> = const { Cell::new(0) };
}

fn move_rows(s: &Rc<State>, v: &ProfileView, items: &[Item], mut rows: Vec<OrderRow>) {
    let ui = s.ui.global::<Order>();
    let keys: Vec<String> = items.iter().map(|it| key(v, it)).collect();
    let (id, was) = WAS.with(|w| w.replace((v.id.clone(), keys.clone())));
    let same = |a: &[String], b: &[String]| {
        a.len() == b.len() && a.iter().collect::<HashSet<_>>() == b.iter().collect::<HashSet<_>>()
    };
    let new_order = id == v.id && was != keys;
    let by_hand = std::mem::take(&mut s.open.borrow_mut().by_hand);
    if id != v.id || was != keys {
        ui.set_still(true);
        slint::Timer::single_shot(Duration::from_millis(80), || {
            if let Some(s) = state()
                && !s.ui.global::<Order>().get_flying()
            {
                s.ui.global::<Order>().set_still(false);
            }
        });
    }
    let (up, tall) = (-ui.get_top(), ui.get_tall());
    if new_order
        && !by_hand
        && s.ui.global::<Theme>().get_moves()
        && tall > 0.0
        && (same(&was, &keys) || !searching(s))
    {
        let left = if ui.get_flying() {
            ui.get_travel()
        } else {
            0.0
        };
        let old: HashMap<&str, usize> = was
            .iter()
            .enumerate()
            .map(|(k, x)| (x.as_str(), k))
            .collect();
        let before: HashMap<String, f32> = if left > 0.0 {
            use slint::Model;
            ui.get_rows()
                .iter()
                .map(|r| {
                    (
                        if r.head {
                            format!("#{}", r.key)
                        } else {
                            r.key.to_string()
                        },
                        r.from * left,
                    )
                })
                .collect()
        } else {
            HashMap::new()
        };
        let mut moving = false;
        for (k, r) in rows.iter_mut().enumerate() {
            if let Some(from) = old.get(keys[k].as_str()) {
                let from = *from as f32 * ROW + before.get(&keys[k]).copied().unwrap_or(0.0);
                r.from = groups::travel(from, k as f32 * ROW, up, tall);
                moving |= r.from != 0.0;
            }
        }
        if moving {
            ui.set_flight(list(over(
                &rows.iter().map(|r| r.from).collect::<Vec<_>>(),
                up,
                tall,
            )));
            ui.set_rows(list(rows));
            ui.invoke_fly();
            unfold(s, MOVE);
            let n = FLIGHT.get().wrapping_add(1);
            FLIGHT.set(n);
            slint::Timer::single_shot(Duration::from_millis(MOVE + 20), move || {
                if let Some(s) = state().filter(|_| FLIGHT.get() == n) {
                    let ui = s.ui.global::<Order>();
                    ui.set_flying(false);
                    slint::Timer::single_shot(Duration::from_millis(80), move || {
                        if let Some(s) = state().filter(|_| FLIGHT.get() == n) {
                            s.ui.global::<Order>().set_still(false);
                        }
                    });
                }
            });
            return;
        }
    }
    ui.set_rows(list(rows));
}

fn over(from: &[f32], up: f32, tall: f32) -> Vec<i32> {
    let first = (up / ROW).floor().max(0.0) as usize;
    let mut order: Vec<usize> =
        (first..from.len().min(first + (tall / ROW).ceil() as usize + 2)).collect();
    order.sort_by(|a, b| from[*a].abs().total_cmp(&from[*b].abs()));
    order.into_iter().map(|k| k as i32).collect()
}

fn unfold(s: &State, after: u64) {
    if !s.ui.global::<Theme>().get_moves() {
        return;
    }
    let n = UNFOLD.get().wrapping_add(1);
    UNFOLD.set(n);
    s.ui.global::<Order>().invoke_unfold(after as i64);
    slint::Timer::single_shot(Duration::from_millis(after + 270), move || {
        if let Some(s) = state().filter(|_| UNFOLD.get() == n) {
            s.ui.global::<Order>().set_unfolding(false);
        }
    });
}

fn threads(s: &State, v: &ProfileView) {
    let ui = s.ui.global::<Order>();
    let o = s.open.borrow();
    let at: HashMap<&str, usize> = o
        .items
        .iter()
        .enumerate()
        .filter_map(|(k, it)| {
            if let Item::Mod(i) = it {
                Some((v.rows[*i].id.as_str(), k))
            } else {
                None
            }
        })
        .collect();
    let chosen = o
        .selection
        .as_deref()
        .filter(|_| !searching(s))
        .and_then(|m| Some((m, *at.get(m)?)));
    let drawn = chosen.map(|(m, i)| {
        let others: Vec<_> = v
            .edges
            .iter()
            .filter(|e| (e.after == m || e.before == m) && e.rule != "UserPinned")
            .filter_map(|e| {
                let other = if e.after == m { &e.before } else { &e.after };
                let tone = if e.broken {
                    Tone::Broken
                } else if e.before == m {
                    Tone::Dependent
                } else {
                    Tone::Requires
                };
                Some((*at.get(other.as_str())?, tone))
            })
            .collect();
        (i, groups::threads(i, &others))
    });
    let tone = |t: Tone| t as i32;
    let (row, strokes, dots) = drawn.map_or((-1, Vec::new(), Vec::new()), |(i, t)| {
        let strokes = t
            .strokes
            .into_iter()
            .map(|(d, t, at)| Stroke {
                path: d.into(),
                tone: tone(t),
                phase: at,
            })
            .collect();
        (
            i as i32,
            strokes,
            t.dots
                .into_iter()
                .map(|(y, t)| Dot { y, tone: tone(t) })
                .collect(),
        )
    });
    ui.set_selected_row(row);
    ui.set_strokes(list(strokes));
    ui.set_dots(list(dots));
}

fn selected(s: &State) -> Option<usize> {
    let o = s.open.borrow();
    let (v, id) = (o.view.as_ref()?, o.selection.as_ref()?);
    o.items
        .iter()
        .position(|it| matches!(it, Item::Mod(i) if v.rows[*i].id == *id))
}

pub fn reveal_selection(s: &State) {
    let ui = s.ui.global::<Order>();
    if let Some(k) = selected(s) {
        let y = HEAD + k as f32 * ROW + ui.get_top();
        if y + ROW <= HEAD || y >= ui.get_tall() {
            reveal(s, k);
        }
    }
}

fn reveal(s: &State, k: usize) {
    let ui = s.ui.global::<Order>();
    let tall = ui.get_tall();
    if tall > 0.0 {
        ui.set_top(-groups::reveal_top(k, -ui.get_top(), tall));
    }
}

fn reveal_key(s: &State, wanted: &str) {
    let k = s.view().and_then(|v| {
        s.open
            .borrow()
            .items
            .iter()
            .position(|it| key(&v, it) == wanted)
    });
    if let Some(k) = k {
        reveal(s, k);
    }
}

fn visible<'a>(v: &'a ProfileView, items: &[Item]) -> Vec<&'a Row> {
    items
        .iter()
        .filter_map(|it| {
            if let Item::Mod(i) = it {
                v.rows.get(*i)
            } else {
                None
            }
        })
        .collect()
}

fn in_category(r: &Row, c: i32) -> bool {
    match c {
        0 => r.severity.as_deref() == Some("blocks") || !r.found,
        1 => r.severity.as_deref() == Some("warning"),
        c => r.kind == ["java", "lua", "map", "vehicle"][c as usize - 2],
    }
}

fn item(s: &State, k: i32) -> Option<(Rc<ProfileView>, Item)> {
    let it = s.open.borrow().items.get(k as usize).cloned()?;
    Some((s.view()?, it))
}

fn mod_at(s: &State, k: i32) -> Option<(Rc<ProfileView>, usize)> {
    match item(s, k)? {
        (v, Item::Mod(i)) if i < v.rows.len() => Some((v, i)),
        _ => None,
    }
}

fn section_name(s: &State, k: i32) -> Option<String> {
    match item(s, k)?.1 {
        Item::Header { name, .. } => name,
        Item::Mod(_) => None,
    }
}

fn click(s: &Rc<State>, k: i32, ctrl: bool, shift: bool) {
    let Some((v, i)) = mod_at(s, k) else { return };
    let id = v.rows[i].id.clone();
    {
        let mut o = s.open.borrow_mut();
        let from = o.anchor.clone().or_else(|| o.selection.clone());
        if ctrl {
            if o.marked.is_empty()
                && let Some(x) = o.selection.clone().filter(|x| *x != id)
            {
                o.marked.insert(x);
            }
            if !o.marked.remove(&id) {
                o.marked.insert(id.clone());
            }
            o.anchor = Some(id.clone());
        } else if let Some(from) = from.filter(|_| shift) {
            let shown: Vec<String> = visible(&v, &o.items).iter().map(|r| r.id.clone()).collect();
            let a = shown.iter().position(|x| *x == from).unwrap_or(0);
            let b = shown.iter().position(|x| *x == id).unwrap_or(0);
            o.marked = shown[a.min(b)..=a.max(b)].iter().cloned().collect();
        } else {
            o.marked.clear();
            o.anchor = Some(id.clone());
        }
    }
    choose(s, id);
}

fn choose(s: &Rc<State>, id: String) {
    let new = s.open.borrow().selection.as_ref() != Some(&id);
    s.open.borrow_mut().selection = Some(id);
    show(s);
    if new {
        unfold(s, 0);
        crate::details::show(s);
    }
}

fn step(s: &Rc<State>, i: usize, dir: isize) {
    let Some(v) = s.view() else { return };
    let r = &v.rows[i];
    let (k, id) = (place(&v, r.section.as_deref()), r.id.clone());
    let next = i.checked_add_signed(dir).and_then(|j| v.rows.get(j));
    let then = move |s: &Rc<State>, _| reveal_key(s, &id);
    if !v.sections.is_empty() && next.is_none_or(|n| place(&v, n.section.as_deref()) != k) {
        let Some(to) = k.checked_add_signed(dir).filter(|t| *t <= v.sections.len()) else {
            return;
        };
        profile::move_mod(s, i, i, section_at(&v, to), None, then);
    } else if let Some(n) = next {
        profile::move_mod(s, i, n.index, n.section.clone(), None, then);
    }
}

fn jump_to(s: &Rc<State>, k: i32, text: &str) {
    let Some((v, i)) = mod_at(s, k) else { return };
    let to = text
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite());
    let to = to.map(|n| (n.round() - 1.0).clamp(0.0, v.rows.len() as f64 - 1.0) as usize);
    let Some(to) = to.filter(|t| *t != i) else {
        return show(s);
    };
    let r = &v.rows[i];
    let success = s.fill(
        "table.moved",
        &[("n", &r.name), ("p", &(to + 1).to_string())],
    );
    let id = r.id.clone();
    choose(s, id.clone());
    profile::move_mod(
        s,
        i,
        to,
        v.rows[to].section.clone(),
        Some(success),
        move |s, _| reveal_key(s, &id),
    );
}

fn keyboard(s: &Rc<State>, name: &str, alt: bool) -> bool {
    let Some(v) = s.view() else { return false };
    let shown: Vec<(usize, String)> = visible(&v, &s.open.borrow().items)
        .iter()
        .map(|r| (r.index, r.id.clone()))
        .collect();
    if shown.is_empty() || (alt && searching(s) && matches!(name, "up" | "down")) {
        return false;
    }
    let current = s
        .open
        .borrow()
        .selection
        .as_ref()
        .and_then(|x| shown.iter().position(|(_, id)| id == x));
    let go = |k: usize| {
        let id = shown[k.min(shown.len() - 1)].1.clone();
        s.open.borrow_mut().anchor = Some(id.clone());
        choose(s, id);
        if let Some(k) = selected(s) {
            reveal(s, k);
        }
    };
    match name {
        "up" | "down" => {
            let dir = if name == "down" { 1 } else { -1 };
            match current {
                Some(k) if alt => {
                    if !s.taken() {
                        step(s, shown[k].0, dir);
                    }
                }
                Some(k) => go(k.saturating_add_signed(dir)),
                None => go(0),
            }
        }
        "home" => go(0),
        "end" => go(shown.len() - 1),
        "space" => match current {
            Some(k) => toggle(s, shown[k].0),
            None => return false,
        },
        "delete" => {
            let marked: Vec<String> = s.open.borrow().marked.iter().cloned().collect();
            let one = current.map(|k| shown[k].1.clone());
            profile::remove(
                s,
                if marked.is_empty() {
                    one.into_iter().collect()
                } else {
                    marked
                },
            );
        }
        "escape" if !s.open.borrow().marked.is_empty() => clear_marks(s),
        _ => return false,
    }
    true
}

fn clear_marks(s: &Rc<State>) {
    s.open.borrow_mut().marked.clear();
    show(s);
}

fn toggle(s: &Rc<State>, i: usize) {
    if let Some(r) = s
        .view()
        .and_then(|v| v.rows.get(i).map(|r| (r.id.clone(), r.enabled)))
    {
        profile::set_enabled(s, r.0, !r.1);
    }
}

fn set_folded(s: &Rc<State>, all: &HashSet<String>) {
    if let Some(v) = s.view() {
        let names: Vec<&String> = v.sections.iter().filter(|x| all.contains(*x)).collect();
        s.remember(
            &folded_key(&v.id),
            serde_json::to_string(&names).ok().as_deref(),
        );
        show(s);
    }
}

fn fold(s: &Rc<State>, k: i32, all: bool) {
    let (Some(v), Some(name)) = (s.view(), section_name(s, k)) else {
        return;
    };
    let mut now = folded(s, &v.id);
    if all {
        now = if now.contains(&name) {
            HashSet::new()
        } else {
            v.sections.iter().cloned().collect()
        };
    } else if !now.remove(&name) {
        now.insert(name);
    }
    set_folded(s, &now);
}

fn new_section(s: &Rc<State>) {
    let Some(v) = s.view() else { return };
    let base = s.t("sections.new_name");
    let mut name = base.clone();
    let mut n = 2;
    while v
        .sections
        .iter()
        .any(|x| x.to_lowercase() == name.to_lowercase())
    {
        name = format!("{base} {n}");
        n += 1;
    }
    let at = s.open.borrow().selection.clone();
    let success = s.fill("sections.done.create", &[("s", &name)]);
    let made = name.clone();
    profile::edit(
        s,
        success,
        move |x, id| x.section_create(id, name, at),
        move |s, ok| {
            if ok {
                reveal_key(s, &format!("#{made}"));
                edit_name(s, &made);
            }
        },
    );
}

fn edit_name(s: &State, name: &str) {
    let ui = s.ui.global::<Order>();
    ui.set_name_error("".into());
    ui.set_editing(name.into());
}

fn save_name(s: &Rc<State>, text: &str) {
    let ui = s.ui.global::<Order>();
    let old = ui.get_editing().to_string();
    let new = text.trim().to_string();
    if old.is_empty() || s.taken() {
        return;
    }
    if new == old {
        return edit_name(s, "");
    }
    profile::edit(
        s,
        s.t("sections.done.rename"),
        move |x, id| x.section_rename(id, old, new),
        |s, ok| {
            if ok {
                edit_name(s, "");
            } else {
                let why = s.ui.global::<Shell>().get_notice().text;
                s.ui.global::<Order>().set_name_error(why);
            }
        },
    );
}

fn move_section(
    s: &Rc<State>,
    name: String,
    to: usize,
    then: impl FnOnce(&Rc<State>, bool) + Send + 'static,
) {
    profile::edit(
        s,
        s.t("sections.done.move"),
        move |x, id| x.section_move(id, name, to),
        then,
    );
}

fn toggle_section(s: &Rc<State>, k: i32) {
    let Some((v, Item::Header { name, .. })) = item(s, k) else {
        return;
    };
    let at = place(&v, name.as_deref());
    let rows: Vec<&Row> = v
        .rows
        .iter()
        .filter(|r| place(&v, r.section.as_deref()) == at)
        .collect();
    let on = !rows.iter().all(|r| r.enabled);
    let changed: Vec<String> = rows
        .iter()
        .filter(|r| r.enabled != on)
        .map(|r| r.id.clone())
        .collect();
    let name = name.unwrap_or_else(|| s.t("sections.none"));
    let success = s.fill(
        if on {
            "sections.done.toggle_on"
        } else {
            "sections.done.toggle_off"
        },
        &[("n", &changed.len().to_string()), ("s", &name)],
    );
    profile::set_enabled_many(s, changed, on, Some(success));
}

fn first_problem(s: &Rc<State>, k: i32) {
    let Some((v, Item::Header { name, .. })) = item(s, k) else {
        return;
    };
    let at = place(&v, name.as_deref());
    let ids: HashSet<&str> = v
        .rows
        .iter()
        .filter(|r| place(&v, r.section.as_deref()) == at)
        .map(|r| r.id.as_str())
        .collect();
    let found = v
        .findings
        .iter()
        .filter(|h| matches!(h.severity, Severity::Blocks | Severity::Warning))
        .find_map(|h| h.mods.iter().find(|m| ids.contains(m.as_str())));
    if let Some(id) = found {
        let mut now = folded(s, &v.id);
        if name.is_some_and(|n| now.remove(&n)) {
            set_folded(s, &now);
        }
        profile::pick(s, Some(id.clone()));
    }
}

fn assign(s: &Rc<State>, place: i32) {
    let Some(v) = s.view() else { return };
    let ids: Vec<String> = {
        let o = s.open.borrow();
        if o.marked.is_empty() {
            o.selection.iter().cloned().collect()
        } else {
            v.rows
                .iter()
                .filter(|r| o.marked.contains(&r.id))
                .map(|r| r.id.clone())
                .collect()
        }
    };
    profile::assign(s, ids, section_at(&v, place as usize), false);
}

fn drop(s: &Rc<State>, from: i32, to: i32) {
    let dragged = s.open.borrow_mut().dragging.take();
    let target = if from == to { None } else { item(s, to) };
    let done = |s: &Rc<State>, ok: bool| {
        if !ok {
            s.open.borrow_mut().by_hand = false;
        }
    };
    let Some((v, target)) = target else {
        return show(s);
    };
    if let Some(name) = dragged {
        let at = match &target {
            Item::Header { name, .. } => place(&v, name.as_deref()),
            Item::Mod(i) => place(&v, v.rows[*i].section.as_deref()),
        };
        s.open.borrow_mut().by_hand = true;
        return move_section(s, name, at.saturating_sub(1), done);
    }
    let Some((_, i)) = mod_at(s, from) else {
        return;
    };
    let (slot, section) = landing(&v, i, &target, to > from);
    if slot == i && section == v.rows[i].section {
        return;
    }
    s.open.borrow_mut().by_hand = true;
    profile::move_mod(s, i, slot, section, None, done);
}

fn landing(v: &ProfileView, dragged: usize, target: &Item, after: bool) -> (usize, Option<String>) {
    match target {
        Item::Mod(j) => {
            let at = j - usize::from(*j > dragged);
            (at + usize::from(after), v.rows[*j].section.clone())
        }
        Item::Header { name, .. } => {
            let k = place(v, name.as_deref());
            let section = if after {
                name.clone()
            } else {
                section_at(v, k.saturating_sub(1))
            };
            let before = v
                .rows
                .iter()
                .filter(|r| r.index != dragged && place(v, r.section.as_deref()) < k)
                .count();
            (before, section)
        }
    }
}

fn apply(s: &Rc<State>, on: bool, which: impl Fn(&Row) -> bool) {
    let Some(v) = s.view() else { return };
    let ids: Vec<String> = visible(&v, &s.open.borrow().items)
        .into_iter()
        .filter(|r| r.enabled != on && which(r))
        .map(|r| r.id.clone())
        .collect();
    if ids.is_empty() {
        s.notify(s.t("select.nothing"));
    } else {
        profile::set_enabled_many(s, ids, on, None);
    }
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Order>();
    on!(ui, on_click, |s, k, ctrl, shift| click(&s, k, ctrl, shift));
    on!(ui, on_toggle, |s, k| if let Some((_, i)) = mod_at(&s, k) {
        toggle(&s, i);
    });
    on!(ui, on_remove, |s, k| if let Some((v, i)) = mod_at(&s, k) {
        let marked = s.open.borrow().marked.clone();
        let id = v.rows[i].id.clone();
        profile::remove(
            &s,
            if marked.contains(&id) {
                marked.into_iter().collect()
            } else {
                vec![id]
            },
        );
    });
    on!(
        ui,
        on_step,
        |s, k, dir| if let Some((v, i)) = mod_at(&s, k) {
            choose(&s, v.rows[i].id.clone());
            step(&s, i, dir as isize);
        }
    );
    on!(ui, on_jump_to, |s, k, text| jump_to(&s, k, &text));
    ui.on_eased(groups::eased);
    ui.on_key(|name, alt| state().is_some_and(|s| keyboard(&s, &name, alt)));
    on!(ui, on_searched, |s| show(&s));
    on!(ui, on_fold, |s, k, all| fold(&s, k, all));
    on!(ui, on_toggle_section, |s, k| toggle_section(&s, k));
    on!(ui, on_first_problem, |s, k| first_problem(&s, k));
    on!(
        ui,
        on_rename,
        |s, k| if let Some(name) = section_name(&s, k) {
            edit_name(&s, &name);
        }
    );
    on!(ui, on_save_name, |s, text| save_name(&s, &text));
    on!(ui, on_cancel_name, |s| edit_name(&s, ""));
    on!(
        ui,
        on_move_section,
        |s, k, dir| if let (Some(v), Some(name)) = (s.view(), section_name(&s, k)) {
            let to = (place(&v, Some(&name)) - 1).checked_add_signed(dir as isize);
            if let Some(to) = to.filter(|t| *t < v.sections.len() && !s.taken()) {
                move_section(&s, name, to, |_, _| ());
            }
        }
    );
    on!(
        ui,
        on_delete_section,
        |s, k| if let Some(name) = section_name(&s, k) {
            profile::edit(
                &s,
                s.fill("sections.done.delete", &[("s", &name)]),
                move |x, id| x.section_delete(id, name),
                |_, _| (),
            );
        }
    );
    on!(ui, on_sort_section, |s, k| profile::propose(
        &s,
        section_name(&s, k)
    ));
    on!(ui, on_start_drag, |s, k| match section_name(&s, k) {
        Some(name) => {
            s.open.borrow_mut().dragging = Some(name);
            show(&s);
        }
        None =>
            if let Some((v, i)) = mod_at(&s, k) {
                choose(&s, v.rows[i].id.clone());
            },
    });
    on!(ui, on_drop, |s, from, to| drop(&s, from, to));
    on!(ui, on_cancel_drag, |s| {
        s.open.borrow_mut().dragging = None;
        show(&s);
    });
    on!(ui, on_toggle_manual, |s| {
        s.remember("orden-manual", Some(if manual(&s) { "0" } else { "1" }));
        show(&s);
    });
    on!(ui, on_new_section, |s| new_section(&s));
    on!(ui, on_from_categories, |s| {
        let keys = [
            "coreRequirement",
            "tweaks",
            "resource",
            "map",
            "vehicle",
            "code",
            "clothes",
            "ui",
            "other",
            "translation",
            "undefined",
        ];
        let names: BTreeMap<String, String> = keys
            .iter()
            .map(|k| (k.to_string(), s.t(&format!("cat.{k}"))))
            .collect();
        profile::edit(
            &s,
            s.t("sections.done.categories"),
            move |x, id| x.sections_from_categories(id, names),
            |_, _| (),
        );
    });
    on!(ui, on_assign, |s, place| assign(&s, place));
    on!(ui, on_batch, |s, on| {
        let marked = s.open.borrow().marked.clone();
        apply(&s, on, |r| marked.contains(&r.id));
    });
    on!(ui, on_remove_marked, |s| {
        let marked = s.open.borrow().marked.iter().cloned().collect();
        profile::remove(&s, marked);
    });
    on!(ui, on_clear_marks, |s| clear_marks(&s));
    on!(ui, on_bulk, |s, category, on| apply(&s, on, |r| category
        < 0
        || in_category(r, category)));
    on!(ui, on_scrolled, |s| {
        use slint::Model;
        let ui = s.ui.global::<Order>();
        if ui.get_flying() {
            let from: Vec<f32> = ui.get_rows().iter().map(|r| r.from).collect();
            ui.set_flight(list(over(&from, -ui.get_top(), ui.get_tall())));
        }
    });
    connect_add(s);
}

#[derive(Default)]
struct Adding {
    mods: Vec<LibraryMod>,
    shown: Vec<usize>,
    chosen: HashSet<String>,
    anchor: Option<usize>,
}

thread_local!(static ADDING: RefCell<Adding> = RefCell::default());

fn connect_add(s: &Rc<State>) {
    let ui = s.ui.global::<Add>();
    on!(ui, on_opened, |s| open_add(&s));
    on!(ui, on_searched, |s| show_add(&s));
    on!(ui, on_mark, |s, k, shift| {
        mark_add(k as usize, shift);
        show_add(&s);
    });
    on!(ui, on_all, |s| {
        ADDING.with_borrow_mut(|a| {
            let keys: Vec<String> = a.shown.iter().map(|i| a.mods[*i].key.clone()).collect();
            if keys.iter().all(|k| a.chosen.contains(k)) {
                a.chosen.retain(|k| !keys.contains(k));
            } else {
                a.chosen.extend(keys);
            }
        });
        show_add(&s);
    });
    on!(ui, on_workshop, |s| {
        s.ui.global::<Add>().set_open(false);
        workshop::go(&s, None, false);
    });
    on!(ui, on_add, |s| add(&s));
}

fn open_add(s: &Rc<State>) {
    let ui = s.ui.global::<Add>();
    ui.set_search("".into());
    ui.set_error("".into());
    ui.set_reading(true);
    ui.set_rows(list(Vec::new()));
    ADDING.take();
    if let Some(v) = s.view() {
        let o = s.open.borrow();
        let picked = o
            .selection
            .as_ref()
            .and_then(|x| v.rows.iter().find(|r| r.id == *x));
        ui.set_section(picked.map_or(v.sections.len(), |r| place(&v, r.section.as_deref())) as i32);
        let mut names = vec![s.t("sections.none")];
        names.extend(v.sections.clone());
        ui.set_sections(strings(names));
        ui.set_with_sections(!v.sections.is_empty());
    }
    job(
        |x| x.library(),
        |s, r| {
            let ui = s.ui.global::<Add>();
            ui.set_reading(false);
            match r {
                Ok(mut mods) => {
                    let clean = |id: &str| bare(id.trim()).to_string();
                    let inside: HashSet<String> = s
                        .view()
                        .iter()
                        .flat_map(|v| v.rows.iter().map(|r| clean(&r.id)).collect::<Vec<_>>())
                        .collect();
                    mods.retain(|m| {
                        m.id.as_deref()
                            .is_some_and(|id| !inside.contains(&clean(id)))
                    });
                    mods.sort_by_cached_key(|m| names::key(&m.name));
                    ADDING.with_borrow_mut(|a| a.mods = mods);
                    show_add(s);
                }
                Err(e) => ui.set_error(texts::error(&e, &s.language()).into()),
            }
        },
    );
}

fn show_add(s: &Rc<State>) {
    let ui = s.ui.global::<Add>();
    let q = ui.get_search().trim().to_lowercase();
    ADDING.with_borrow_mut(|a| {
        let has = |t: &str| t.to_lowercase().contains(&q);
        a.shown = (0..a.mods.len())
            .filter(|i| {
                let m = &a.mods[*i];
                q.is_empty()
                    || has(&m.name)
                    || m.id.as_deref().is_some_and(has)
                    || m.author.as_deref().is_some_and(has)
            })
            .collect();
        let rows = a
            .shown
            .iter()
            .map(|i| {
                let m = &a.mods[*i];
                let id = m.id.as_deref().filter(|x| *x != m.name).unwrap_or_default();
                AddRow {
                    name: m.name.as_str().into(),
                    id: id.into(),
                    kind: s.t(&format!("kind.{}", m.kind)).into(),
                    java: m.kind == "java",
                    chosen: a.chosen.contains(&m.key),
                }
            })
            .collect();
        ui.set_rows(list(rows));
        ui.set_none(if a.mods.is_empty() {
            s.t("add.all_inside").into()
        } else if a.shown.is_empty() {
            s.t("lib.without_results").into()
        } else {
            Default::default()
        });
        let all = !a.shown.is_empty() && a.shown.iter().all(|i| a.chosen.contains(&a.mods[*i].key));
        ui.set_all_text(
            if all {
                s.t("add.none")
            } else {
                s.count("add.all", a.shown.len())
            }
            .into(),
        );
        ui.set_chosen(a.chosen.len() as i32);
        ui.set_button(
            if a.chosen.is_empty() {
                s.t("add.button_nothing")
            } else {
                s.count("add.button", a.chosen.len())
            }
            .into(),
        );
    });
}

fn mark_add(k: usize, shift: bool) {
    ADDING.with_borrow_mut(|a| {
        let Some(i) = a.shown.get(k).copied() else {
            return;
        };
        let put = !a.chosen.contains(&a.mods[i].key);
        let from = a
            .anchor
            .filter(|x| shift && *x < a.shown.len())
            .unwrap_or(k);
        for j in from.min(k)..=from.max(k) {
            let key = a.mods[a.shown[j]].key.clone();
            if put {
                a.chosen.insert(key);
            } else {
                a.chosen.remove(&key);
            }
        }
        a.anchor = Some(k);
    });
}

fn add(s: &Rc<State>) {
    let ui = s.ui.global::<Add>();
    let keys: Vec<String> = ADDING.with_borrow(|a| {
        a.mods
            .iter()
            .map(|m| m.key.clone())
            .filter(|k| a.chosen.contains(k))
            .collect()
    });
    let Some(v) = s.view().filter(|_| !keys.is_empty()) else {
        return;
    };
    let on = ui.get_enable();
    let section = (!v.sections.is_empty())
        .then(|| section_at(&v, ui.get_section() as usize).unwrap_or_default());
    let success = s.count(if on { "add.done_on" } else { "add.done_off" }, keys.len());
    ui.set_open(false);
    profile::run(
        s,
        Some(success),
        move |x, id| {
            x.add(id.into(), keys, Some(on), section)
                .map(|()| Did::default())
        },
        |_, _| (),
    );
}
