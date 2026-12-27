use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use pzmm_app::ProfileView;
use pzmm_core::measurements::{CompareWarning, Comparison, Header};
use pzmm_core::meter::{MeterKind, MeterView, ModCost, SlowFrameView, Unavailable};
use slint::ComponentHandle;

use crate::order::list;
use crate::profile::{self, Did};
use crate::state::{State, job, state};
use crate::when::{fixed, stamp_short};
use crate::{
    Cell, Chart, Col, Cost, Figure, MeterOption, Perf, PerfBlock, Profile, SpikeBar, Tab, TableRow,
    clipboard, console, texts,
};

pub const VIEWS: [&str; 9] = [
    "summary", "mods", "calls", "spikes", "errors", "load", "memory", "system", "history",
];
const MB: f64 = 1_048_576.0;

#[derive(Default)]
struct Kept {
    of: Option<String>,
    history: Vec<Header>,
    error: Option<String>,
    before: Option<u64>,
    after: Option<u64>,
    comparison: Option<Comparison>,
    asked: Option<(String, u64, u64)>,
    chosen: Option<(f64, f64)>,
    picked: Option<MeterKind>,
}

thread_local!(static KEPT: RefCell<Kept> = RefCell::default());

pub fn compare_next(profile: String, before: Option<u64>, after: u64) {
    KEPT.with_borrow_mut(|k| k.asked = Some((profile, before.unwrap_or(after), after)));
}

fn live(s: &State, id: &str) -> bool {
    s.open
        .borrow()
        .session
        .as_ref()
        .is_some_and(|x| !x.finished && x.profile == id)
}

fn here(s: &State) -> bool {
    s.ui.global::<Profile>().get_tab() == Tab::Performance
}

pub fn load(s: &Rc<State>) {
    let Some(id) = s.view().map(|v| v.id.clone()) else {
        return;
    };
    KEPT.with_borrow_mut(|k| {
        if k.of.as_ref() != Some(&id) {
            *k = Kept {
                of: Some(id.clone()),
                asked: k.asked.take(),
                ..Default::default()
            };
        }
        k.error = None;
    });
    let playing = live(s, &id);
    let asked = id.clone();
    job(
        move |x| {
            (
                (!playing).then(|| x.meter(asked.clone())),
                x.measurements(asked.clone()),
            )
        },
        move |s, (meter, history)| {
            KEPT.with_borrow_mut(|k| {
                if k.of.as_ref() != Some(&id) {
                    return;
                }
                match meter {
                    Some(Ok(m)) => {
                        k.error = m.unreadable;
                        if let Some(v) = m.view {
                            s.open.borrow_mut().meters.insert(id.clone(), v);
                        }
                    }
                    Some(Err(e)) => k.error = Some(e),
                    None => {}
                }
                k.history = history.unwrap_or_default();
                if let Some((_, a, b)) = k.asked.take_if(|(p, ..)| *p == id) {
                    (k.before, k.after) = (Some(a), Some(b));
                    s.ui.global::<Perf>().set_view(8);
                } else if k.before.is_none() && k.history.len() >= 2 {
                    (k.before, k.after) = (Some(k.history[1].at), Some(k.history[0].at));
                }
            });
            compare(s);
            show(s);
        },
    );
}

pub fn is_loaded(s: &Rc<State>) -> bool {
    let id = s.view().map(|v| v.id.clone());
    KEPT.with_borrow(|k| k.of == id)
}

fn compare(s: &Rc<State>) {
    let pair = KEPT.with_borrow_mut(|k| {
        k.comparison = None;
        Some((k.of.clone()?, k.before?, k.after?)).filter(|(_, a, b)| a != b)
    });
    let Some((id, a, b)) = pair else {
        return show(s);
    };
    job(
        move |x| (x.compare(id, a, b), a, b),
        |s, (r, a, b)| {
            KEPT.with_borrow_mut(|k| {
                if (k.before, k.after) == (Some(a), Some(b)) {
                    match r {
                        Ok(c) => k.comparison = Some(c),
                        Err(e) => k.error = Some(e),
                    }
                }
            });
            show(s);
        },
    );
}

struct Pen<'a> {
    s: &'a State,
    l: String,
}

impl Pen<'_> {
    fn n(&self, v: f64, digits: usize) -> String {
        fixed(v, digits, &self.l)
    }
    fn ms(&self, ns: u64) -> String {
        self.n(ns as f64 / 1e6, usize::from(ns < 10_000_000))
    }
    fn pct(&self, x: f64) -> String {
        texts::percent(self.n(x * 100.0, usize::from(x < 0.1)), &self.l)
    }
    fn mb(&self, b: f64) -> String {
        format!("{} MB", self.n(b / MB, usize::from(b < 10.0 * MB)))
    }
    fn change(&self, a: f64, b: f64, digits: usize) -> String {
        format!(
            "{}{}",
            if b >= a { '+' } else { '−' },
            self.n((b - a).abs(), digits)
        )
    }
    fn length(&self, seconds: f64) -> String {
        let s = seconds as u64;
        if s >= 60 {
            self.s.fill(
                "perf.minutes",
                &[("m", &(s / 60).to_string()), ("s", &(s % 60).to_string())],
            )
        } else {
            self.s.fill("perf.seconds", &[("s", &s.to_string())])
        }
    }
    fn mod_name(&self, id: Option<&str>) -> String {
        match id {
            Some("game") => self.s.t("perf.game"),
            Some(id) => id.into(),
            None => self.s.t("perf.unknown"),
        }
    }
}

fn clock(seconds: f64) -> String {
    format!("{}:{:02}", (seconds / 60.0) as u64, (seconds % 60.0) as u64)
}

fn text(t: impl Into<slint::SharedString>) -> Cell {
    Cell {
        text: t.into(),
        ..Default::default()
    }
}
fn num(t: impl Into<slint::SharedString>) -> Cell {
    Cell {
        text: t.into(),
        num: true,
        ..Default::default()
    }
}
fn mono(t: impl Into<slint::SharedString>) -> Cell {
    Cell {
        text: t.into(),
        mono: 2,
        ..Default::default()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Wide {
    Fit,
    Rest,
    Mod,
    Bar,
    Least,
}

struct Table {
    cols: Vec<(String, i32, Wide)>,
    rows: Vec<TableRow>,
}

impl Table {
    fn new(cols: Vec<(String, i32, Wide)>) -> Table {
        Table {
            cols,
            rows: Vec::new(),
        }
    }
    fn row(&mut self, cells: Vec<Cell>) {
        self.rows.push(TableRow {
            cells: list(cells),
            ..Default::default()
        });
    }
    fn block(self) -> PerfBlock {
        use slint::Model;
        let cols = self
            .cols
            .iter()
            .enumerate()
            .map(|(i, (title, align, wide))| {
                let mut all: Vec<Cell> = if *wide == Wide::Fit {
                    self.rows
                        .iter()
                        .filter_map(|r| r.cells.row_data(i))
                        .filter(|c| !c.text.is_empty())
                        .collect()
                } else {
                    Vec::new()
                };
                all.sort_by_key(|c| std::cmp::Reverse(c.text.chars().count()));
                all.truncate(4);
                Col {
                    title: title.as_str().into(),
                    align: *align,
                    wide: *wide as i32,
                    probes: list(all),
                }
            });
        PerfBlock {
            kind: 0,
            cols: list(cols.collect()),
            rows: list(self.rows),
            ..Default::default()
        }
    }
}

fn said(kind: i32, text: impl Into<slint::SharedString>) -> PerfBlock {
    PerfBlock {
        kind,
        text: text.into(),
        ..Default::default()
    }
}
fn figures(kind: i32, all: Vec<(String, String)>) -> PerfBlock {
    PerfBlock {
        kind,
        figures: list(
            all.into_iter()
                .map(|(label, value)| Figure {
                    label: label.into(),
                    value: value.into(),
                })
                .collect(),
        ),
        ..Default::default()
    }
}

struct Report<'a> {
    pen: Pen<'a>,
    v: &'a ProfileView,
    m: &'a MeterView,
    last: Option<&'a Header>,
    tight: bool,
    selected: Option<String>,
}

impl Report<'_> {
    fn t(&self, key: &str) -> String {
        self.pen.s.t(key)
    }
    fn frames(&self) -> f64 {
        self.m.summary.frames.max(1) as f64
    }
    fn per_min(&self, ns: f64) -> f64 {
        ns / self.m.played_s.max(1.0) * 60.0
    }

    fn mods(&self, all: &[&ModCost], once: bool, bars: bool) -> PerfBlock {
        let t = |k: &str| self.t(&format!("perf.col.{k}"));
        let errors = all.iter().any(|c| c.errors > 0);
        let most = all.iter().map(|c| c.ns).max().unwrap_or(1).max(1) as f64;
        let mut cols = vec![(t("mod"), 0, Wide::Rest)];
        cols.push(if bars {
            (String::new(), 0, Wide::Bar)
        } else {
            (t(if once { "ms_total" } else { "ms_min" }), 1, Wide::Fit)
        });
        if !once {
            cols.push((t("ms_frame"), 1, Wide::Fit));
        }
        cols.push((t("share"), 1, Wide::Fit));
        let calls = !bars && !self.tight;
        if calls {
            cols.push((t(if once { "files" } else { "calls" }), 1, Wide::Fit));
        }
        cols.push((t("peak"), 1, Wide::Fit));
        if errors {
            cols.push((t("errors"), 1, Wide::Fit));
        }
        let own: HashSet<&str> = self.v.rows.iter().map(|r| r.id.as_str()).collect();
        let mut table = Table::new(cols);
        for c in all {
            let p = &self.pen;
            let name = Cell {
                mono: i32::from(c.key.is_some()),
                faint: if c.few_data && !once {
                    self.t("perf.few")
                } else {
                    String::new()
                }
                .into(),
                tip: if c.few_data && !once {
                    self.t("perf.few_help")
                } else {
                    String::new()
                }
                .into(),
                ..text(p.mod_name(c.id.as_deref()))
            };
            let mut cells = vec![name];
            cells.push(if bars {
                Cell {
                    bar: (c.ns as f64 / most) as f32,
                    ..Default::default()
                }
            } else {
                num(if once {
                    p.ms(c.ns)
                } else {
                    p.n(self.per_min(c.ns as f64) / 1e6, 1)
                })
            });
            if !once {
                cells.push(num(p.n(c.ns as f64 / 1e6 / self.frames(), 2)));
            }
            cells.push(num(p.pct(c.share)));
            if calls {
                cells.push(num(p.n(c.calls as f64, 0)));
            }
            cells.push(num(format!("{} ms", p.ms(c.max_ns))));
            if errors {
                cells.push(num(if c.errors > 0 {
                    c.errors.to_string()
                } else {
                    String::new()
                }));
            }
            let id =
                c.id.as_deref()
                    .filter(|id| own.contains(id))
                    .unwrap_or_default();
            table.rows.push(TableRow {
                cells: list(cells),
                id: id.into(),
                chosen: !id.is_empty() && self.selected.as_deref() == Some(id),
                dim: c.key.is_none(),
            });
        }
        PerfBlock {
            bars,
            ..table.block()
        }
    }

    fn blocks(&self, view: &str) -> Vec<PerfBlock> {
        let (p, m) = (&self.pen, self.m);
        let col = |k: &str| self.t(&format!("perf.col.{k}"));
        let slow = m.summary.slow_from_ms.to_string();
        let mut out = Vec::new();
        match view {
            "summary" => {
                let x = &m.summary;
                out.push(figures(
                    9,
                    vec![
                        (self.t("perf.fps"), p.n(x.fps, 0)),
                        (
                            self.t("perf.frame_avg"),
                            format!("{} ms", p.n(x.frame_ms_avg, 1)),
                        ),
                        (
                            self.t("perf.frame_p99"),
                            format!("{} ms", p.n(x.frame_ms_p99, 0)),
                        ),
                        (
                            p.s.fill("perf.slow_frames", &[("ms", &slow)]),
                            p.n(x.slow_frames as f64, 0),
                        ),
                    ],
                ));
                if x.frames == 0 {
                    out.push(said(2, self.t("perf.no_frames")));
                }
                if !m.spikes.is_empty() {
                    out.push(said(5, ""));
                } else if x.frames > 0 {
                    out.push(said(2, p.s.fill("perf.spikes_none", &[("ms", &slow)])));
                }
                let top: Vec<_> = m.mods.iter().filter(|c| c.key.is_some()).take(5).collect();
                if !top.is_empty() {
                    out.push(said(6, self.t("perf.cost.title")));
                    out.push(self.mods(&top, false, true));
                }
                if !m.precise {
                    out.push(said(2, self.t("perf.lua_limits")));
                }
            }
            "mods" => {
                out.push(self.mods(&m.mods.iter().collect::<Vec<_>>(), false, false));
                if let Some(j) = self
                    .last
                    .and_then(|h| h.jfr.as_ref())
                    .filter(|j| j.samples > 0 && !j.java_mods.is_empty())
                {
                    out.push(said(3, self.t("perf.java")));
                    let mut t = Table::new(vec![
                        (col("mod"), 0, Wide::Rest),
                        (col("java"), 1, Wide::Fit),
                    ]);
                    j.java_mods.iter().for_each(|x| {
                        t.row(vec![
                            mono(x.id.as_str()),
                            num(p.pct(x.samples as f64 / j.samples as f64)),
                        ])
                    });
                    out.push(t.block());
                    out.push(said(2, self.t("perf.java_help")));
                }
            }
            "calls" => {
                let mut cols = vec![
                    (col("mod"), 0, Wide::Mod),
                    (col("function"), 0, Wide::Rest),
                    (col("event"), 0, Wide::Fit),
                    (col("ms_min"), 1, Wide::Fit),
                ];
                if !self.tight {
                    cols.extend([(col("calls"), 1, Wide::Fit), (col("peak"), 1, Wide::Fit)]);
                }
                let mut t = Table::new(cols);
                for c in m.calls.iter().take(200) {
                    let (id, c) = (p.mod_name(c.id.as_deref()), &c.call);
                    let place = format!(
                        "{}:{}",
                        c.file.rsplit('/').next().unwrap_or_default(),
                        c.line.map_or("?".into(), |n| n.to_string())
                    );
                    let what = c
                        .function
                        .as_ref()
                        .filter(|f| !f.is_empty())
                        .map_or_else(|| place.clone(), |f| format!("{f} · {place}"));
                    let mut cells = vec![
                        Cell {
                            tip: id.as_str().into(),
                            ..mono(id.as_str())
                        },
                        Cell {
                            tip: c.file.as_str().into(),
                            ..mono(what)
                        },
                        mono(c.event.as_deref().filter(|e| !e.is_empty()).unwrap_or("·")),
                        num(p.n(self.per_min(c.ns as f64) / 1e6, 1)),
                    ];
                    if !self.tight {
                        cells.extend([
                            num(p.n(c.calls as f64, 0)),
                            num(format!("{} ms", p.ms(c.max_ns))),
                        ]);
                    }
                    t.row(cells);
                }
                out.push(t.block());
            }
            "spikes" if m.spikes.is_empty() => {
                out.push(said(7, p.s.fill("perf.spikes_none", &[("ms", &slow)])))
            }
            "spikes" => {
                let mut t = Table::new(vec![
                    (col("at"), 1, Wide::Fit),
                    (col("frame"), 1, Wide::Fit),
                    (col("lua"), 1, Wide::Fit),
                    (col("top"), 0, Wide::Rest),
                ]);
                for x in &m.spikes {
                    let lua = x.lua_ms.map_or("·".into(), |v| format!("{} ms", p.n(v, 0)));
                    let costs: Vec<_> = x.costs.iter().map(|c| self.cost(c)).collect();
                    let all: Vec<_> = costs
                        .iter()
                        .map(|c| format!("{} {}", c.name, c.ms))
                        .collect();
                    t.row(vec![
                        num(clock(x.at_s)),
                        num(format!("{} ms", p.n(x.ms, 0))),
                        num(lua),
                        Cell {
                            costs: list(costs),
                            tip: all.join("\n").into(),
                            ..text(match (x.costs.is_empty(), x.lua_ms) {
                                (false, _) => String::new(),
                                (_, None) => "·".into(),
                                _ => self.t("perf.spikes_game"),
                            })
                        },
                    ]);
                }
                out.push(t.block());
                out.push(said(2, self.t("perf.spikes_help")));
            }
            "errors" => {
                let errors = console::by_mod(&self.v.id);
                if errors.is_empty() {
                    out.push(said(7, self.t("perf.errors_none")));
                } else {
                    let mut t = Table::new(vec![
                        (col("mod"), 0, Wide::Rest),
                        (col("errors"), 1, Wide::Fit),
                    ]);
                    errors.into_iter().for_each(|(id, n)| {
                        t.row(vec![
                            mono(if id.is_empty() {
                                self.t("perf.unknown")
                            } else {
                                id
                            }),
                            num(n.to_string()),
                        ])
                    });
                    out.push(t.block());
                    out.push(said(8, self.t("perf.errors_go")));
                }
            }
            "load" => {
                let seconds =
                    |v: Option<f64>| v.map_or("·".into(), |v| format!("{} s", p.n(v, 0)));
                out.push(figures(
                    1,
                    vec![
                        (
                            self.t("perf.load_mods"),
                            seconds(self.last.and_then(|h| h.mods_loaded_s)),
                        ),
                        (self.t("perf.load_game"), seconds(m.game_start_s)),
                    ],
                ));
                out.push(if m.load.is_empty() {
                    said(
                        2,
                        self.t(if m.precise {
                            "perf.load_empty"
                        } else {
                            "perf.load_lua"
                        }),
                    )
                } else {
                    self.mods(&m.load.iter().collect::<Vec<_>>(), true, false)
                });
            }
            "memory" => {
                let mut with: Vec<_> = m.mods.iter().filter(|c| c.bytes > 0).collect();
                with.sort_by_key(|c| std::cmp::Reverse(c.bytes));
                if !m.precise || with.is_empty() {
                    out.push(said(
                        7,
                        self.t(if m.precise {
                            "perf.memory_off"
                        } else {
                            "perf.memory_lua"
                        }),
                    ));
                } else {
                    let mut t = Table::new(vec![
                        (col("mod"), 0, Wide::Rest),
                        (col("bytes"), 1, Wide::Fit),
                        (col("bytes_min"), 1, Wide::Fit),
                    ]);
                    with.iter().for_each(|c| {
                        t.row(vec![
                            mono(p.mod_name(c.id.as_deref())),
                            num(p.mb(c.bytes as f64)),
                            num(p.mb(self.per_min(c.bytes as f64))),
                        ])
                    });
                    out.push(t.block());
                }
            }
            _ => self.system(&mut out),
        }
        if !m.before.is_empty() {
            out.push(said(2, p.s.count("perf.before_measured", m.before.len())));
        }
        out
    }

    fn cost(&self, c: &pzmm_core::meter::SpikeCost) -> Cost {
        let game = c.name == "game";
        Cost {
            name: if game {
                self.t("perf.game")
            } else {
                c.name.clone()
            }
            .into(),
            mono: !game,
            ms: format!("{} ms", self.pen.n(c.ms, usize::from(c.ms < 10.0))).into(),
        }
    }

    fn system(&self, out: &mut Vec<PerfBlock>) {
        let p = &self.pen;
        type Of = fn(&pzmm_core::meter::SystemPoint) -> Option<f64>;
        let all: [(&str, Of, usize, &str); 5] = [
            ("heap", |x| x.heap_mb, 0, " MB"),
            ("cpu", |x| x.cpu_process.map(|v| v * 100.0), 0, " %"),
            ("cpu_ms", |x| x.cpu_ms, 1, " ms"),
            ("gpu_ms", |x| x.gpu_ms, 1, " ms"),
            ("zombies", |x| x.zombies.map(|v| v as f64), 0, ""),
        ];
        let mut t = Table::new(vec![
            (self.t("perf.col.metric"), 0, Wide::Rest),
            (self.t("perf.col.now"), 1, Wide::Fit),
            (self.t("perf.col.avg"), 1, Wide::Fit),
            (self.t("perf.col.max"), 1, Wide::Fit),
        ]);
        let mut has = HashSet::new();
        for (key, of, digits, unit) in all {
            let xs: Vec<f64> = self
                .m
                .system
                .iter()
                .filter_map(of)
                .filter(|v| v.is_finite())
                .collect();
            let Some(now) = xs.last() else { continue };
            has.insert(key);
            let unit = if p.l == "en" && unit == " %" {
                "%"
            } else {
                unit
            };
            let write = |v: f64| num(format!("{}{unit}", p.n(v, digits)));
            t.row(vec![
                text(self.t(&format!("perf.sys.{key}"))),
                write(*now),
                write(xs.iter().sum::<f64>() / xs.len() as f64),
                write(xs.iter().copied().fold(f64::MIN, f64::max)),
            ]);
        }
        out.push(t.block());
        if let Some(j) = self.last.and_then(|h| h.jfr.as_ref()) {
            let most = |ms: f64| {
                p.s.fill(
                    "perf.sys.gc_max",
                    &[("m", &p.n(ms, usize::from(ms < 10.0)))],
                )
            };
            let stalls = if j.stall_count == 0 {
                "0".into()
            } else {
                [
                    p.n(j.stall_count as f64, 0),
                    most(j.stall_ms_max),
                    p.s.fill(
                        "perf.sys.stalls_game",
                        &[("n", &p.n(j.stall_game_count as f64, 0))],
                    ),
                ]
                .join(" · ")
            };
            out.push(said(3, self.t("perf.sys.jfr")));
            out.push(figures(
                1,
                vec![
                    (
                        self.t("perf.sys.heap_peak"),
                        format!("{} / {} MB", p.n(j.heap_peak_mb, 0), p.n(j.heap_max_mb, 0)),
                    ),
                    (self.t("perf.sys.gc"), p.n(j.gc_count as f64, 0)),
                    (self.t("perf.sys.stalls"), stalls),
                    (
                        self.t("perf.sys.gc_pause"),
                        format!(
                            "{} ms · {}",
                            p.n(j.gc_pause_ms_total, 0),
                            most(j.gc_pause_ms_max)
                        ),
                    ),
                ],
            ));
            if !j.has_cpu && !has.contains("cpu") {
                out.push(said(2, self.t("perf.sys.cpu_none")));
            }
        } else if !["heap", "cpu_ms", "zombies"]
            .iter()
            .any(|k| has.contains(k))
        {
            out.push(said(7, self.t("perf.sys.none")));
        }
    }
}

fn history(p: &Pen, k: &Kept) -> Vec<PerfBlock> {
    let t = |key: &str| p.s.t(key);
    if k.history.is_empty() {
        return vec![said(7, t("perf.history_none"))];
    }
    let mut table = Table::new(vec![
        (t("perf.before"), 2, Wide::Fit),
        (t("perf.after"), 2, Wide::Fit),
        (t("perf.col.when"), 0, Wide::Rest),
        (t("perf.col.meter"), 0, Wide::Fit),
        (t("perf.col.length"), 1, Wide::Fit),
        (t("perf.fps"), 1, Wide::Fit),
        (t("perf.col.note"), 0, Wide::Least),
    ]);
    for (i, h) in k.history.iter().enumerate() {
        let at = stamp_short(h.at as i64, &p.l);
        let pick = |which: &str, on: Option<u64>, act: i32| Cell {
            radio: 1 + i32::from(on == Some(h.at)),
            act: i as i32 * 2 + act,
            tip: p
                .s
                .fill("perf.pick", &[("w", &t(which)), ("d", &at)])
                .into(),
            ..Default::default()
        };
        table.row(vec![
            pick("perf.before", k.before, 0),
            pick("perf.after", k.after, 1),
            num(at.as_str()),
            text(t(if h.precise {
                "perf.meter_zb_short"
            } else {
                "perf.meter_lua_short"
            })),
            num(clock(h.played_s)),
            num(p.n(h.fps, 0)),
            text(
                h.without
                    .as_ref()
                    .map(|m| p.s.fill("perf.without_tag", &[("m", m)]))
                    .unwrap_or_default(),
            ),
        ]);
    }
    let mut out = vec![table.block()];
    let Some(c) = &k.comparison else {
        if k.history.len() < 2 {
            out.push(said(2, t("perf.compare_need_two")));
        }
        return out;
    };
    out.push(said(3, t("perf.compare")));
    for w in &c.warnings {
        out.push(said(
            4,
            t(match w {
                CompareWarning::DifferentMeters => "perf.warn.different_meters",
                CompareWarning::TooShort => "perf.warn.too_short",
                CompareWarning::SmallDifference => "perf.warn.small_difference",
            }),
        ));
    }
    let head = |title: &str| {
        vec![
            (t(title), 0, Wide::Rest),
            (t("perf.before"), 1, Wide::Fit),
            (t("perf.after"), 1, Wide::Fit),
            (t("perf.col.change"), 1, Wide::Fit),
        ]
    };
    if let (Some(x), Some(y)) = (&c.before, &c.after) {
        let mut table = Table::new(head("perf.col.metric"));
        for (label, a, b, d) in [
            ("perf.fps", x.fps, y.fps, 0),
            ("perf.frame_p99", x.frame_ms_p99, y.frame_ms_p99, 0),
            ("perf.slow_per_min", x.slow_per_min, y.slow_per_min, 1),
        ] {
            table.row(vec![
                text(t(label)),
                num(p.n(a, d)),
                num(p.n(b, d)),
                num(p.change(a, b, d)),
            ]);
        }
        out.push(table.block());
        out.push(said(10, ""));
    }
    let mut table = Table::new(head("perf.col.ms_mod"));
    for r in &c.rows {
        let write = |x: &Option<pzmm_core::measurements::Side>| {
            num(x.as_ref().map_or("·".into(), |x| p.n(x.ms_per_min, 1)))
        };
        let change = if let (Some(a), Some(b)) = (&r.before, &r.after) {
            p.change(a.ms_per_min, b.ms_per_min, 1)
        } else {
            String::new()
        };
        let name = if r.id == "game" {
            text(t("perf.game"))
        } else {
            mono(r.id.as_str())
        };
        table.row(vec![name, write(&r.before), write(&r.after), num(change)]);
    }
    out.push(table.block());
    out
}

const STEPS: [f64; 14] = [
    30.0, 60.0, 90.0, 150.0, 300.0, 600.0, 900.0, 1500.0, 3000.0, 6000.0, 9000.0, 15000.0, 30000.0,
    60000.0,
];

fn ceiling(ms: f64) -> f64 {
    STEPS
        .into_iter()
        .find(|s| *s >= ms)
        .unwrap_or_else(|| (ms / 30000.0).ceil() * 30000.0)
}

fn minute_ticks(seconds: f64) -> Vec<u64> {
    let total = (seconds / 60.0) as u64;
    let step = [1, 2, 5, 10, 15, 30, 60]
        .into_iter()
        .find(|s| total as f64 / *s as f64 <= 8.0)
        .unwrap_or_else(|| total.div_ceil(8));
    (0..=total / step).map(|i| i * step).collect()
}

fn chart(r: &Report) {
    let (p, m) = (&r.pen, r.m);
    let ui = p.s.ui.global::<Chart>();
    if m.spikes.is_empty() {
        return;
    }
    let end = m
        .spikes
        .iter()
        .map(|x| x.at_s)
        .fold(m.elapsed_s.max(1.0), f64::max);
    let top = ceiling(m.spikes.iter().map(|x| x.ms).fold(0.0, f64::max));
    let mut all: Vec<&SlowFrameView> = m.spikes.iter().collect();
    all.sort_by(|a, b| a.at_s.total_cmp(&b.at_s));
    let bars: Vec<SpikeBar> = all
        .iter()
        .map(|x| SpikeBar {
            x: (x.at_s / end).clamp(0.0, 1.0) as f32,
            height: (x.ms / top).min(1.0) as f32,
            lua: x.lua_ms.map_or(0.0, |l| (l / x.ms.max(0.001)).min(1.0)) as f32,
        })
        .collect();
    let chosen = KEPT.with_borrow(|k| k.chosen);
    let reading = all
        .iter()
        .position(|x| Some((x.at_s, x.ms)) == chosen)
        .unwrap_or_else(|| {
            (0..all.len()).fold(0, |best, i| if all[i].ms > all[best].ms { i } else { best })
        });
    let x = all[reading];
    ui.set_bars(list(bars));
    ui.set_reading(reading as i32);
    ui.set_scale(list(
        (0..4)
            .map(|k| {
                format!(
                    "{}{}",
                    p.n(top * f64::from(k) / 3.0, 0),
                    if k == 3 { " ms" } else { "" }
                )
                .into()
            })
            .collect(),
    ));
    let minutes = minute_ticks(end);
    ui.set_minutes(list(
        minutes
            .iter()
            .map(|m| {
                p.s.fill("perf.spike.minute", &[("m", &m.to_string())])
                    .into()
            })
            .collect(),
    ));
    ui.set_minutes_at(list(
        minutes
            .iter()
            .map(|m| (*m as f64 * 60.0 / end) as f32)
            .collect(),
    ));
    ui.set_headline(
        p.s.fill(
            "perf.spike.head",
            &[("m", &clock(x.at_s)), ("f", &p.n(x.ms, 0))],
        )
        .into(),
    );
    let split = match x.lua_ms {
        None => r.t("perf.spike.unknown"),
        Some(l) if l < 0.5 => r.t("perf.spike.game"),
        Some(l) => {
            let who = x
                .costs
                .iter()
                .map(|c| {
                    format!(
                        "{} {} ms",
                        if c.name == "game" {
                            r.t("perf.game")
                        } else {
                            c.name.clone()
                        },
                        p.n(c.ms, usize::from(c.ms < 10.0))
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            p.s.fill(
                "perf.spike.split",
                &[
                    ("l", &p.n(l, 0)),
                    (
                        "w",
                        &if who.is_empty() {
                            String::new()
                        } else {
                            format!(" ({who})")
                        },
                    ),
                    ("g", &p.n((x.ms - l).max(0.0), 0)),
                ],
            )
        }
    };
    ui.set_split(split.into());
}

pub fn show(s: &Rc<State>) {
    let Some(v) = s.view().filter(|_| here(s)) else {
        return;
    };
    let ui = s.ui.global::<Perf>();
    let playing = live(s, &v.id);
    let pen = Pen { s, l: s.language() };
    let o = s.open.borrow();
    let m = o.meters.get(&v.id);
    KEPT.with_borrow(|k| {
        let error = k.error.as_deref().map(|e| texts::error(e, &pen.l));
        let state = match (m, k.history.is_empty()) {
            (None, true) if v.settings.meter.is_none() => 1,
            (None, true) if error.is_some() => 2,
            (None, true) => 3 + i32::from(playing),
            _ => 0,
        };
        ui.set_state(state);
        ui.set_error(error.clone().unwrap_or_default().into());
        if state == 1 {
            options(s, &v, k.picked);
        }
        ui.set_live(playing);
        ui.set_measured(m.is_some());
        let view = VIEWS[ui.get_view().clamp(0, 8) as usize];
        if view == "history" {
            ui.set_blocks(list(history(&pen, k)));
        }
        let Some(m) = m else {
            if view != "history" {
                let text = error.map_or_else(
                    || s.t("perf.none.text"),
                    |e| format!("{}: {e}", s.t("perf.unreadable")),
                );
                ui.set_blocks(list(vec![said(7, text)]));
            }
            return;
        };
        ui.set_length(
            s.fill(
                if playing { "perf.live" } else { "perf.done" },
                &[("t", &pen.length(m.elapsed_s))],
            )
            .into(),
        );
        ui.set_which(
            s.t(if m.precise {
                "perf.meter_zb"
            } else {
                "perf.meter_lua"
            })
            .into(),
        );
        ui.set_overhead(
            s.fill("perf.overhead", &[("ms", &pen.ms(m.overhead_ns))])
                .into(),
        );
        let mut notes = Vec::new();
        if let Some(e) = &error {
            notes.push(s.fill("perf.unreadable_old", &[("e", e)]).into());
        }
        if m.other_list {
            notes.push(s.t("perf.other_list").into());
        }
        ui.set_notes(list(notes));
        if view != "history" {
            let r = Report {
                pen,
                v: &v,
                m,
                last: k.history.first().filter(|_| !playing),
                tight: ui.get_tight(),
                selected: o.selection.clone(),
            };
            chart(&r);
            ui.set_blocks(list(r.blocks(view)));
        }
    });
}

fn options(s: &State, v: &ProfileView, picked: Option<MeterKind>) {
    let all = &v.settings.meter_options;
    let on = picked.or_else(|| all.iter().find(|o| o.unavailable.is_none()).map(|o| o.kind));
    let ui = s.ui.global::<Perf>();
    ui.set_options(list(
        all.iter()
            .map(|o| {
                let why = o.unavailable.as_ref().map(|w| match w {
                    Unavailable::NoZombieBuddy => s.t("settings.meter_why.no_zombie_buddy"),
                    Unavailable::OtherChannel { installed } => {
                        s.fill("settings.meter_why.other_channel", &[("v", installed)])
                    }
                    Unavailable::PolicyDenyNew => s.t("settings.meter_why.policy_deny_new"),
                });
                MeterOption {
                    name: s
                        .t(&format!(
                            "settings.meter.{}",
                            crate::profile_settings::meter_name(o.kind)
                        ))
                        .into(),
                    text: s
                        .t(if o.kind == MeterKind::Lua {
                            "perf.off.lua"
                        } else {
                            "perf.off.zb"
                        })
                        .into(),
                    why: why
                        .map(|w| s.fill("perf.off.cannot", &[("w", &w)]))
                        .unwrap_or_default()
                        .into(),
                    on: on == Some(o.kind),
                }
            })
            .collect(),
    ));
    ui.set_can_turn_on(on.is_some());
}

fn step(s: &Rc<State>, by: i32) {
    use slint::Model;
    let blocks = s.ui.global::<Perf>().get_blocks();
    let ids: Vec<String> = blocks
        .iter()
        .filter(|b| b.kind == 0)
        .flat_map(|b| b.rows.iter().map(|r| r.id.to_string()).collect::<Vec<_>>())
        .filter(|id| !id.is_empty())
        .collect();
    let now = s.open.borrow().selection.clone();
    let to = match ids.iter().position(|id| Some(id) == now.as_ref()) {
        Some(i) => (i as i32 + by).clamp(0, ids.len() as i32 - 1) as usize,
        None if by == 1000 => ids.len().saturating_sub(1),
        None => 0,
    };
    if let Some(id) = ids.get(to) {
        profile::pick(s, Some(id.clone()));
        show(s);
    }
}

fn copy(s: &Rc<State>) {
    let Some(v) = s.view() else { return };
    let pen = Pen { s, l: s.language() };
    let lines = {
        let o = s.open.borrow();
        let Some(m) = o.meters.get(&v.id) else { return };
        let x = &m.summary;
        let mut out = vec![
            s.fill(
                "perf.copy_head",
                &[
                    ("p", &v.name),
                    (
                        "m",
                        &s.t(if m.precise {
                            "perf.meter_zb_short"
                        } else {
                            "perf.meter_lua_short"
                        }),
                    ),
                    ("t", &pen.length(m.elapsed_s)),
                ],
            ),
            format!(
                "{}: {} · {}: {} ms · {}: {}",
                s.t("perf.fps"),
                pen.n(x.fps, 0),
                s.t("perf.frame_p99"),
                pen.n(x.frame_ms_p99, 0),
                s.fill("perf.slow_frames", &[("ms", &x.slow_from_ms.to_string())]),
                x.slow_frames
            ),
        ];
        for (i, c) in m
            .mods
            .iter()
            .filter(|c| c.key.is_some())
            .take(5)
            .enumerate()
        {
            out.push(format!(
                "{}. {}: {} {} ({})",
                i + 1,
                pen.mod_name(c.id.as_deref()),
                pen.n(c.ns as f64 / 1e6 / m.played_s.max(1.0) * 60.0, 1),
                s.t("perf.col.ms_min"),
                pen.pct(c.share)
            ));
        }
        out
    };
    clipboard::copy(&s.ui, &lines.join("\n"));
    s.notify(s.t("perf.copied"));
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Perf>();
    on!(ui, on_changed, |s| show(&s));
    on!(ui, on_copy, |s| copy(&s));
    on!(ui, on_to_console, |s| s
        .ui
        .global::<Profile>()
        .set_tab(Tab::Console));
    on!(ui, on_choose, |s, id| {
        profile::pick(&s, Some(id.into()));
        show(&s);
    });
    on!(ui, on_step, |s, by| step(&s, by));
    on!(ui, on_act, |s, i| {
        KEPT.with_borrow_mut(|k| {
            let at = k.history.get(i as usize / 2).map(|h| h.at);
            if i % 2 == 0 {
                k.before = at
            } else {
                k.after = at
            }
        });
        compare(&s);
    });
    on!(ui, on_pick_option, |s, i| {
        let kind = s.view().and_then(|v| {
            v.settings
                .meter_options
                .get(i as usize)
                .filter(|o| o.unavailable.is_none())
                .map(|o| o.kind)
        });
        if kind.is_some() {
            KEPT.with_borrow_mut(|k| k.picked = kind);
            show(&s);
        }
    });
    on!(ui, on_turn_on, |s| if let Some(v) = s.view() {
        let picked = KEPT.with_borrow(|k| k.picked);
        let Some(kind) = picked.or_else(|| {
            v.settings
                .meter_options
                .iter()
                .find(|o| o.unavailable.is_none())
                .map(|o| o.kind)
        }) else {
            return;
        };
        let mut settings = v.settings.clone();
        settings.meter = Some(kind);
        profile::run(
            &s,
            Some(s.t("perf.off.done")),
            move |x, id| {
                x.profile_settings(id.into(), settings)
                    .map(|()| Did::default())
            },
            |s, _| show(s),
        );
    });
    s.ui.global::<Chart>().on_near(|x| {
        use slint::Model;
        let Some(s) = state() else { return };
        let ui = s.ui.global::<Chart>();
        let nearest = ui
            .get_bars()
            .iter()
            .map(|b| (b.x - x).abs())
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = nearest.filter(|(i, _)| *i as i32 != ui.get_reading()) {
            ui.invoke_choose(i as i32);
        }
    });
    s.ui.global::<Chart>().on_choose(|i| {
        let Some(s) = state() else { return };
        let Some(v) = s.view() else { return };
        let found = s.open.borrow().meters.get(&v.id).and_then(|m| {
            let mut all: Vec<_> = m.spikes.iter().map(|x| (x.at_s, x.ms)).collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            all.get(i as usize).copied()
        });
        KEPT.with_borrow_mut(|k| k.chosen = found);
        let o = s.open.borrow();
        if let Some(m) = o.meters.get(&v.id) {
            chart(&Report {
                pen: Pen {
                    s: &s,
                    l: s.language(),
                },
                v: &v,
                m,
                last: None,
                tight: false,
                selected: None,
            });
        }
    });
}
