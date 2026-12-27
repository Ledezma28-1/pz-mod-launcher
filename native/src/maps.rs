use std::cell::{Cell as Var, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

use pzmm_app::ProfileView;
use pzmm_app::maps_view::{MapDto, MapsView, PyramidDto};
use pzmm_core::maps::{CellInfo, CellState, TownZone};
use serde::{Deserialize, Serialize};
use slint::{Color, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::map_view::{
    CELL, COLORS, Cell, View, cell_at, cell_rect, cells_box, compatible_batch, find_target, fit,
    fit_squares, level_for, mod_slots, move_focus, span, visible_tiles, zoom_at,
};
use crate::order::{list, renew};
use crate::profile::{self, Did};
use crate::source::Source;
use crate::state::{State, job, state};
use crate::{
    Colors, MapCell, MapHint, MapMark, MapName, MapRow, MapShape, MapSide, MapTile, Maps, Tab,
    Theme, World, clipboard, names, texts, workshop,
};

const BASE: &str = "Muldraugh, KY";

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
struct Layers {
    game: bool,
    spawns: bool,
    towns: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Layers {
            game: true,
            spawns: false,
            towns: true,
        }
    }
}

#[derive(Default)]
struct Desk {
    data: Option<Arc<MapsView>>,
    error: Option<String>,
    of: Option<(Rc<ProfileView>, String)>,
    selected: Option<String>,
    focus: Option<Cell>,
    filter: Option<Cell>,
    previews: HashSet<String>,
    hover: Option<String>,
    pointed: Option<(Cell, f64, f64)>,
    view: View,
    fitted: bool,
    touched: bool,
    size: (f64, f64),
    shown: Option<String>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Drag {
    x: f64,
    y: f64,
    from: View,
    moved: bool,
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::default();
    static TILES: RefCell<Tiles> = RefCell::default();
    static WIDTHS: RefCell<HashMap<(String, bool, bool), f64>> = RefCell::default();
    static ASKED: Var<u32> = const { Var::new(0) };
    static DRAWING: Var<bool> = const { Var::new(false) };
}

fn by_key<'a>(d: &'a MapsView, key: &str) -> Option<&'a MapDto> {
    d.maps.iter().find(|m| m.key == key)
}

fn info(d: &MapsView, c: Option<Cell>) -> Option<&CellInfo> {
    d.cells.iter().find(|i| Some(i.cell) == c)
}

fn has(m: &MapDto, c: Option<Cell>) -> bool {
    c.is_none_or(|c| m.cells.contains(&c))
}

fn title<'a>(d: &'a MapsView, key: &'a str) -> &'a str {
    by_key(d, key).map_or(key, |m| &m.title)
}

fn town(name: &str) -> &str {
    name.strip_suffix(", KY").unwrap_or(name)
}

pub fn load(s: &Rc<State>, fresh: bool) {
    let Some(v) = s.view() else { return };
    let (id, lang) = (v.id.clone(), s.language());
    let same = DESK.with_borrow(|k| {
        k.of.as_ref()
            .is_some_and(|(w, l)| Rc::ptr_eq(w, &v) && *l == lang)
    });
    if fresh || DESK.with_borrow(|k| k.of.as_ref().is_none_or(|(w, _)| w.id != id)) {
        DESK.with_borrow_mut(|k| {
            *k = Desk {
                size: k.size,
                ..Default::default()
            }
        });
        let ui = s.ui.global::<Maps>();
        ui.set_only_compatible(false);
        ui.set_query("".into());
        ui.set_top(0.0);
        ui.set_state(0);
    } else if same {
        return show(s);
    }
    DESK.with_borrow_mut(|k| k.of = Some((v, lang.clone())));
    let n = ASKED.get() + 1;
    ASKED.set(n);
    job(
        move |x| x.maps_view(id, lang),
        move |s, r| {
            if ASKED.get() != n {
                return;
            }
            DESK.with_borrow_mut(|k| match r {
                Ok(d) => (k.data, k.error) = (Some(d), None),
                Err(e) => k.error = Some(e),
            });
            WIDTHS.with_borrow_mut(HashMap::clear);
            towns(s);
            place(s);
            show(s);
        },
    );
}

fn place(s: &Rc<State>) {
    DESK.with_borrow_mut(|k| {
        let (Some(d), (w, h)) = (&k.data, k.size) else {
            return;
        };
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if !k.touched {
            k.view = fit(d.bounds, w, h);
            k.fitted = true;
        }
        let Some(m) = k
            .selected
            .as_ref()
            .and_then(|x| by_key(d, x))
            .filter(|m| !m.cells.is_empty() && k.shown.as_ref() != Some(&m.key))
        else {
            return;
        };
        k.shown = Some(m.key.clone());
        if m.cells
            .iter()
            .any(|c| visible(cell_rect(k.view, *c), k.size))
        {
            return;
        }
        let [x0, y0, x1, y1] = cells_box(&m.cells);
        k.view = View {
            x: (x0 + x1) / 2.0 - w / 2.0 / k.view.scale,
            y: (y0 + y1) / 2.0 - h / 2.0 / k.view.scale,
            ..k.view
        };
    });
    redraw(s);
}

fn visible((l, t, z): (f64, f64, f64), (w, h): (f64, f64)) -> bool {
    l + z >= 0.0 && t + z >= 0.0 && l <= w && t <= h
}

fn redraw(_: &Rc<State>) {
    if !DRAWING.replace(true) {
        slint::Timer::single_shot(Duration::ZERO, || {
            DRAWING.set(false);
            if let Some(s) = state() {
                draw(&s);
            }
        });
    }
}

fn folders(d: &MapsView) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in d.maps.iter().filter(|m| m.active) {
        if !out.contains(&m.folder) {
            out.push(m.folder.clone());
        }
    }
    out
}

fn current(d: &MapsView) -> (Vec<String>, Vec<String>) {
    let mut out: Vec<String> = Vec::new();
    for m in d.maps.iter().filter(|m| m.active && !m.server) {
        if !out.contains(&m.folder) {
            out.push(m.folder.clone());
        }
    }
    if d.base_excluded {
        out.push(BASE.into());
    }
    (
        if d.saved_order {
            folders(d)
        } else {
            Vec::new()
        },
        out,
    )
}

struct Paint {
    c: Colors,
    slots: HashMap<String, usize>,
}

impl Paint {
    fn new(s: &State, d: &MapsView) -> Paint {
        Paint {
            c: s.ui.global::<Theme>().get_c(),
            slots: mod_slots(
                d.maps
                    .iter()
                    .filter(|m| m.active)
                    .map(|m| m.mod_key.as_str()),
            ),
        }
    }

    fn of(&self, m: Option<&MapDto>) -> Color {
        let c = &self.c;
        let all: [Color; COLORS] = [c.map_1, c.map_2, c.map_3, c.map_4, c.map_5, c.map_6];
        m.and_then(|m| self.slots.get(&m.mod_key))
            .map_or(c.ink_3, |i| all[*i])
    }
}

fn state_text(s: &State, c: &CellInfo) -> String {
    match c.state {
        CellState::Shared { squares: None } => s.t("maps.cell_unknown"),
        CellState::Shared { squares: Some(n) } => s.count("maps.cell_shared", n as usize),
        CellState::Touching => s.t("maps.cell_touching"),
        _ => String::new(),
    }
}

fn cell_name(s: &State, (x, y): Cell) -> String {
    s.fill(
        "maps.filter_cell",
        &[("x", &x.to_string()), ("y", &y.to_string())],
    )
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Maps>();
    DESK.with_borrow(|k| {
        if let Some(e) = &k.error {
            ui.set_error(texts::error(e, &s.language()).into());
            return ui.set_state(2);
        }
        let Some(d) = &k.data else {
            return ui.set_state(1);
        };
        let paint = Paint::new(s, d);
        let clashing: HashSet<&String> = d
            .cells
            .iter()
            .filter(|c| matches!(c.state, CellState::Shared { .. }))
            .flat_map(|c| &c.maps)
            .collect();
        let order = folders(d);
        let row = |m: &MapDto| {
            let at = order.iter().position(|f| *f == m.folder);
            let siblings = d
                .maps
                .iter()
                .filter(|a| a.active && a.mod_key == m.mod_key)
                .count();
            MapRow {
                key: m.key.as_str().into(),
                title: m.title.as_str().into(),
                mod_name: m.mod_name.as_str().into(),
                color: paint.of(Some(m)),
                cells: if m.cells.is_empty() {
                    s.t("maps.spawn_only")
                } else {
                    s.count("maps.cells", m.cells.len())
                }
                .into(),
                clash: if m.active {
                    clashing.contains(&m.key)
                } else {
                    !m.compatible
                },
                server: m.server,
                previewed: k.previews.contains(&m.key),
                chosen: k.selected.as_ref() == Some(&m.key),
                goes_up: at.is_some_and(|i| i > 0),
                goes_down: at.is_some_and(|i| i + 1 < order.len()),
                can_disable: m.mod_id.is_some(),
                disable: if siblings > 1 {
                    s.fill(
                        "maps.disable_many",
                        &[("mod", &m.mod_name), ("n", &siblings.to_string())],
                    )
                } else {
                    s.fill("maps.disable_title", &[("m", &m.title)])
                }
                .into(),
            }
        };
        renew(
            ui.get_enabled(),
            d.maps
                .iter()
                .filter(|m| m.active && has(m, k.filter))
                .map(row)
                .collect(),
            |m| ui.set_enabled(m),
        );
        ui.set_none(!d.maps.iter().any(|m| m.active));
        let only = ui.get_only_compatible();
        renew(
            ui.get_others(),
            d.maps
                .iter()
                .filter(|m| !m.active && has(m, k.filter) && (!only || m.compatible))
                .map(row)
                .collect(),
            |m| ui.set_others(m),
        );
        ui.set_no_others(!d.maps.iter().any(|m| !m.active));
        ui.set_batch(!batch(d).is_empty());
        ui.set_filter(k.filter.map(|c| cell_name(s, c)).unwrap_or_default().into());
        ui.set_saved_order(d.saved_order);
        ui.set_base_in(d.server_line.iter().any(|f| f == BASE));
        ui.set_base_alone(d.server_line.iter().all(|f| f == BASE));
        ui.set_line(format!("Map={}", d.server_line.join(";")).into());
        ui.set_demo(if s.is_demo() && d.vanilla.is_none() {
            s.t("maps.demo").into()
        } else {
            Default::default()
        });
        side(s, k, d);
        ui.set_announce(announce(s, k, d).into());
        hot(s, k);
        ui.set_state(3);
    });
    redraw(s);
}

fn hot(s: &State, k: &Desk) {
    let maps = k
        .data
        .as_ref()
        .and_then(|d| info(d, k.pointed.map(|p| p.0)))
        .map(|c| c.maps.as_slice())
        .unwrap_or_default();
    let ui = s.ui.global::<Maps>();
    use slint::Model;
    renew(
        ui.get_hot(),
        ui.get_enabled()
            .iter()
            .map(|r| maps.iter().any(|m| m == r.key.as_str()))
            .collect(),
        |m| ui.set_hot(m),
    );
}

fn announce(s: &State, k: &Desk, d: &MapsView) -> String {
    let Some((x, y)) = k.focus else {
        return String::new();
    };
    let (x, y) = (x.to_string(), y.to_string());
    let Some(c) = info(d, k.focus) else {
        return s.fill("maps.cell_base", &[("x", &x), ("y", &y)]);
    };
    let titles = c
        .maps
        .iter()
        .map(|m| title(d, m))
        .collect::<Vec<_>>()
        .join(" > ");
    let all: Vec<String> = [
        titles,
        state_text(s, c),
        if c.urban {
            s.t("maps.cell_urban")
        } else {
            String::new()
        },
    ]
    .into_iter()
    .filter(|t| !t.is_empty())
    .collect();
    s.fill(
        "maps.cell_maps",
        &[("x", &x), ("y", &y), ("m", &all.join("; "))],
    )
}

fn side(s: &Rc<State>, k: &Desk, d: &MapsView) {
    let ui = s.ui.global::<Maps>();
    let map = k.selected.as_ref().and_then(|x| by_key(d, x));
    let old = ui.get_side();
    ui.set_has_map(map.is_some());
    if let Some(m) = map {
        let mut clashes: Vec<&str> = Vec::new();
        for c in d
            .cells
            .iter()
            .filter(|c| matches!(c.state, CellState::Shared { .. }) && c.maps.contains(&m.key))
        {
            for x in c.maps.iter().filter(|x| **x != m.key).map(|x| title(d, x)) {
                if !clashes.contains(&x) {
                    clashes.push(x);
                }
            }
        }
        let same = old.key == m.key.as_str();
        ui.set_side(MapSide {
            key: m.key.as_str().into(),
            title: m.title.as_str().into(),
            mod_name: m.mod_name.as_str().into(),
            thumb: if same { old.thumb } else { Default::default() },
            folder: m.folder.as_str().into(),
            cells: m.cells.len() as i32,
            spawns: m.spawns.len() as i32,
            requires: m.requires.join(", ").into(),
            clashes: clashes.join(", ").into(),
            active: m.active,
            can_disable: m.mod_id.is_some(),
            workshop: m.workshop_id.is_some(),
        });
        if let Some(t) = m.thumb.as_ref().filter(|_| !same) {
            let key = m.key.clone();
            picture(s, format!("/{t}"), move |s, p| {
                let ui = s.ui.global::<Maps>();
                let now = ui.get_side();
                if now.key == key.as_str() {
                    ui.set_side(MapSide { thumb: p, ..now });
                }
            });
        }
    }
    let cell = info(d, k.filter);
    ui.set_has_cell(cell.is_some());
    if let Some(c) = cell {
        ui.set_cell(MapCell {
            title: cell_name(s, c.cell).into(),
            urban: c.urban,
            state: state_text(s, c).into(),
            clash: matches!(c.state, CellState::Shared { .. }),
            maps: list(
                c.maps
                    .iter()
                    .map(|m| MapMark {
                        key: m.as_str().into(),
                        title: title(d, m).into(),
                        color: Default::default(),
                    })
                    .collect(),
            ),
        });
    }
}

fn hint(s: &State, k: &Desk) {
    let ui = s.ui.global::<Maps>();
    let (Some(d), Some((c, x, y))) = (&k.data, k.pointed) else {
        return ui.set_hint(MapHint::default());
    };
    let paint = Paint::new(s, d);
    let i = info(d, Some(c));
    ui.set_hint(MapHint {
        shown: true,
        x: x as f32,
        y: y as f32,
        title: cell_name(s, c).into(),
        base: i.is_none(),
        urban: i.is_some_and(|i| i.urban),
        state: i.map(|i| state_text(s, i)).unwrap_or_default().into(),
        clash: i.is_some_and(|i| matches!(i.state, CellState::Shared { .. })),
        maps: list(
            i.map(|i| {
                i.maps
                    .iter()
                    .map(|m| MapMark {
                        key: m.as_str().into(),
                        title: title(d, m).into(),
                        color: paint.of(by_key(d, m)),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        ),
    });
}

fn point(s: &Rc<State>, k: &mut Desk, at: Option<(Cell, f64, f64)>) {
    let same = k.pointed.map(|p| p.0) == at.map(|p| p.0);
    k.pointed = at;
    if same {
        let ui = s.ui.global::<Maps>();
        if let Some((_, x, y)) = at {
            ui.set_hint(MapHint {
                x: x as f32,
                y: y as f32,
                ..ui.get_hint()
            });
        }
    } else {
        hint(s, k);
        hot(s, k);
    }
}

fn rect(d: &mut String, l: f64, t: f64, w: f64, h: f64) {
    let _ = write!(d, "M{l:.3} {t:.3}H{:.3}V{:.3}H{l:.3}Z", l + w, t + h);
}

fn outline(cells: &[Cell], v: View, size: (f64, f64)) -> String {
    let all: HashSet<&Cell> = cells.iter().collect();
    let mut d = String::new();
    for &(x, y) in cells {
        let (l, t, z) = cell_rect(v, (x, y));
        if !visible((l, t, z), size) {
            continue;
        }
        let (r, b) = (l + z, t + z);
        for (near, x0, y0, x1, y1) in [
            ((x, y - 1), l, t, r, t),
            ((x, y + 1), l, b, r, b),
            ((x - 1, y), l, t, l, b),
            ((x + 1, y), r, t, r, b),
        ] {
            if !all.contains(&near) {
                let _ = write!(d, "M{x0:.3} {y0:.3}L{x1:.3} {y1:.3}");
            }
        }
    }
    d
}

fn dashes(d: &mut String, l: f64, t: f64, w: f64, h: f64) {
    let at = |p: f64| {
        if p <= w {
            (l + p, t)
        } else if p <= w + h {
            (l + w, t + p - w)
        } else if p <= 2.0 * w + h {
            (l + w - (p - w - h), t + h)
        } else {
            (l, t + h - (p - 2.0 * w - h))
        }
    };
    let whole = 2.0 * (w + h);
    let mut p = 0.0;
    while p < whole {
        let end = (p + 4.0).min(whole);
        let (x, y) = at(p);
        let _ = write!(d, "M{x:.3} {y:.3}");
        for corner in [w, w + h, 2.0 * w + h]
            .into_iter()
            .filter(|c| *c > p && *c < end)
        {
            let (x, y) = at(corner);
            let _ = write!(d, "L{x:.3} {y:.3}");
        }
        let (x, y) = at(end);
        let _ = write!(d, "L{x:.3} {y:.3}");
        p += 7.0;
    }
}

fn towns(s: &Rc<State>) {
    let path = DESK
        .with_borrow(|k| k.data.as_ref().map(|d| town_path(&d.town_zones)))
        .unwrap_or_default();
    s.ui.global::<World>().set_towns(path.into());
}

fn town_path(zones: &[TownZone]) -> String {
    let mut d = String::new();
    for z in zones {
        let Some(p) = z.points.as_ref().filter(|p| p.len() >= 6) else {
            rect(&mut d, z.x.into(), z.y.into(), z.w.into(), z.h.into());
            continue;
        };
        let p: Vec<(i64, i64)> = p
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| (c[0].into(), c[1].into()))
            .collect();
        let area: i64 = (0..p.len())
            .map(|i| (p[i], p[(i + 1) % p.len()]))
            .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
            .sum();
        for k in 0..p.len() {
            let (x, y) = p[if area >= 0 { k } else { p.len() - 1 - k }];
            let _ = write!(d, "{}{x} {y}", if k == 0 { 'M' } else { 'L' });
        }
        d.push('Z');
    }
    d
}

fn faded(c: Color, alpha: f64) -> Color {
    c.with_alpha(alpha as f32)
}

const NONE: Color = Color::from_argb_encoded(0);

#[derive(Default)]
struct Shapes(Vec<MapShape>);

impl Shapes {
    fn fill(&mut self, d: String, color: Color) {
        self.put(d, color, NONE, 0.0);
    }

    fn line(&mut self, d: String, color: Color, width: f64) {
        self.put(d, NONE, color, width);
    }

    fn put(&mut self, d: String, fill: Color, stroke: Color, width: f64) {
        if !d.is_empty() {
            self.0.push(MapShape {
                d: d.into(),
                fill,
                stroke,
                width: width as f32,
            });
        }
    }
}

fn draw(s: &Rc<State>) {
    let (ui, layers, fill) = (
        s.ui.global::<World>(),
        layers(s),
        f64::from(s.ui.global::<Maps>().get_fill()) / 100.0,
    );
    DESK.with_borrow(|k| {
        let (Some(d), (w, h), v) = (&k.data, k.size, k.view) else {
            return;
        };
        if !k.fitted {
            return;
        }
        let paint = Paint::new(s, d);
        let c = &paint.c;
        let previews: Vec<&MapDto> = d
            .maps
            .iter()
            .filter(|m| !m.active && k.previews.contains(&m.key))
            .collect();

        let [wx0, wy0, wx1, wy1] = d.world.map(f64::from);
        let (wl, wt) = ((wx0 * CELL - v.x) * v.scale, (wy0 * CELL - v.y) * v.scale);
        let (ww, wh) = (
            (wx1 - wx0 + 1.0) * CELL * v.scale,
            (wy1 - wy0 + 1.0) * CELL * v.scale,
        );
        let pictures = layers.game;
        let mut tiles = Vec::new();
        if pictures {
            for p in d.vanilla.iter().chain(
                d.maps
                    .iter()
                    .filter(|m| m.active)
                    .chain(previews.iter().copied())
                    .filter_map(|m| m.pyramid.as_ref()),
            ) {
                pyramid(s, &mut tiles, p, v, (w, h));
            }
        }
        TILES.with_borrow_mut(|t| t.trim(tiles.len()));
        renew(ui.get_tiles(), tiles, |m| ui.set_tiles(m));
        ui.set_rough(v.scale >= 1.0);
        let mut below = String::new();
        if !(pictures && d.vanilla.is_some()) {
            rect(&mut below, wl, wt, ww, wh);
        }
        ui.set_below(below.into());

        let mut all = Shapes::default();
        let mut path = String::new();
        rect(
            &mut path,
            (wl + 0.5).floor() + 0.5,
            (wt + 0.5).floor() + 0.5,
            (ww + 0.5).floor(),
            (wh + 0.5).floor(),
        );
        ui.set_edge(path.into());
        ui.set_show_towns(layers.towns);
        ui.set_x(v.x as f32);
        ui.set_y(v.y as f32);
        ui.set_across((w / v.scale) as f32);
        ui.set_down_y((h / v.scale) as f32);

        let size = CELL * v.scale;
        if size >= 10.0 {
            let [x0, y0, x1, y1] = d.bounds;
            let mut g = String::new();
            let (px, py) = (
                |x: i32| (f64::from(x) * CELL - v.x) * v.scale,
                |y: i32| (f64::from(y) * CELL - v.y) * v.scale,
            );
            let line = |p: f64| (p + 0.5).floor() + 0.5;
            for x in (x0..=x1 + 1)
                .map(|x| line(px(x)))
                .filter(|x| (0.0..=w).contains(x))
            {
                let _ = write!(g, "M{x} {:.3}V{:.3}", py(y0).max(0.0), py(y1 + 1).min(h));
            }
            for y in (y0..=y1 + 1)
                .map(|y| line(py(y)))
                .filter(|y| (0.0..=h).contains(y))
            {
                let _ = write!(g, "M{:.3} {y}H{:.3}", px(x0).max(0.0), px(x1 + 1).min(w));
            }
            all.line(g, faded(c.line_strong, 0.25), 1.0);
        }

        cells(&mut all, d, &paint, k, size, fill);

        for m in d.maps.iter().filter(|m| m.active) {
            all.line(
                outline(&m.cells, v, (w, h)),
                paint.of(Some(m)),
                if size >= 6.0 { 2.0 } else { 1.5 },
            );
        }
        for m in &previews {
            let mut p = String::new();
            for r in m
                .cells
                .iter()
                .map(|x| cell_rect(v, *x))
                .filter(|r| visible(*r, (w, h)))
            {
                let z = (r.2 - 2.0).max(1.0);
                dashes(&mut p, r.0 + 1.0, r.1 + 1.0, z, z);
            }
            all.line(p, if m.compatible { c.accent } else { c.warn }, 1.5);
        }
        if let Some(m) = k.selected.as_ref().and_then(|x| by_key(d, x)) {
            let mut p = String::new();
            for r in m
                .cells
                .iter()
                .map(|x| cell_rect(v, *x))
                .filter(|r| visible(*r, (w, h)))
            {
                let inset = if size >= 12.0 { 1.0 } else { 0.0 };
                rect(
                    &mut p,
                    r.0 + inset,
                    r.1 + inset,
                    r.2 - 2.0 * inset,
                    r.2 - 2.0 * inset,
                );
            }
            if size >= 12.0 {
                all.line(p, c.ink, 2.0);
            } else {
                all.fill(p, faded(c.ink, 0.4));
            }
        }
        if let Some(m) = k.hover.as_ref().and_then(|x| by_key(d, x)) {
            let p = outline(&m.cells, v, (w, h));
            all.line(p.clone(), c.surface, 5.0);
            all.line(p, c.ink, 2.5);
        }
        if layers.spawns {
            let mut dots = |points: &[(i32, i32)], color: Color, z: f64| {
                for (x, y) in points {
                    let (x, y) = (
                        (f64::from(*x) - v.x) * v.scale,
                        (f64::from(*y) - v.y) * v.scale,
                    );
                    if x >= -z && y >= -z && x <= w + z && y <= h + z {
                        let (mut halo, mut dot) = (String::new(), String::new());
                        rect(
                            &mut halo,
                            x - z / 2.0 - 1.0,
                            y - z / 2.0 - 1.0,
                            z + 2.0,
                            z + 2.0,
                        );
                        rect(&mut dot, x - z / 2.0, y - z / 2.0, z, z);
                        all.fill(halo, c.surface);
                        all.fill(dot, color);
                    }
                }
            };
            d.towns.iter().for_each(|t| dots(&t.spawns, c.ink, 3.0));
            d.maps
                .iter()
                .filter(|m| m.active)
                .for_each(|m| dots(&m.spawns, paint.of(Some(m)), 5.0));
        }
        renew(ui.get_shapes(), all.0, |m| ui.set_shapes(m));
        renew(
            ui.get_names(),
            labels(s, k, d, &paint, &previews, size),
            |m| ui.set_names(m),
        );

        let mut focus = String::new();
        if let Some((l, t, z)) = k.focus.map(|f| cell_rect(v, f)) {
            rect(&mut focus, l - 1.0, t - 1.0, z + 2.0, z + 2.0);
        }
        ui.set_focus(focus.into());
    });
}

fn cells(all: &mut Shapes, d: &MapsView, paint: &Paint, k: &Desk, size: f64, fill: f64) {
    let (v, c) = (k.view, &paint.c);
    let mut tints: Vec<((Color, bool, i32), String)> = Vec::new();
    let mut tint = |key: (Color, bool, i32), (l, t, z): (f64, f64, f64)| {
        let i = tints.iter().position(|x| x.0 == key).unwrap_or_else(|| {
            tints.push((key, String::new()));
            tints.len() - 1
        });
        rect(&mut tints[i].1, l, t, z, z);
    };
    let (mut runs, mut clash, mut touch) =
        ([String::new(), String::new()], String::new(), String::new());
    for i in &d.cells {
        let r = cell_rect(v, i.cell);
        if !visible(r, k.size) {
            continue;
        }
        let shared = matches!(i.state, CellState::Shared { .. });
        let exact = shared && size >= 48.0 && !i.clash.is_empty();
        let color = if shared {
            c.warn
        } else {
            paint.of(i.maps.first().and_then(|m| by_key(d, m)))
        };
        tint(
            (
                faded(
                    color,
                    if exact {
                        0.2
                    } else if shared {
                        0.6
                    } else {
                        0.45
                    } * fill,
                ),
                shared,
                (i.cell.0 + i.cell.1).rem_euclid(2),
            ),
            r,
        );
        if exact {
            for [y, x, n] in &i.clash {
                rect(
                    &mut runs[usize::from(*y % 2)],
                    r.0 + f64::from(*x) * v.scale,
                    r.1 + f64::from(*y) * v.scale,
                    (f64::from(*n) * v.scale).max(1.0),
                    v.scale.max(1.0),
                );
            }
        }
        if size >= 6.0 {
            if shared {
                rect(&mut clash, r.0 + 0.75, r.1 + 0.75, r.2 - 1.5, r.2 - 1.5);
            } else if matches!(i.state, CellState::Touching | CellState::SameMod) {
                rect(&mut touch, r.0 + 0.5, r.1 + 0.5, r.2 - 1.0, r.2 - 1.0);
            }
        }
    }
    for ((color, ..), p) in tints {
        if fill > 0.0 {
            all.fill(p, color);
        }
    }
    runs.into_iter()
        .for_each(|p| all.fill(p, faded(c.warn, 0.9)));
    all.line(clash, c.warn, 1.5);
    all.line(touch, faded(c.ink, 0.6), 1.0);
}

fn labels(
    s: &State,
    k: &Desk,
    d: &MapsView,
    paint: &Paint,
    previews: &[&MapDto],
    size: f64,
) -> Vec<MapName> {
    let (v, (w, h), c, big) = (k.view, k.size, &paint.c, size >= 6.0);
    let mut out: Vec<MapName> = Vec::new();
    let mut taken: Vec<[f64; 4]> = Vec::new();
    let mut label = |text: &str, x: f64, y: f64, below: f64, tone: Color, mark: Option<Color>| {
        let (px, py) = ((x - v.x) * v.scale, (y - v.y) * v.scale + below);
        if px < 0.0 || py < 0.0 || px > w || py > h {
            return;
        }
        let aside = if mark.is_some() { 12.0 } else { 0.0 };
        let strong = mark.is_some();
        let wide = aside
            + WIDTHS.with_borrow_mut(|m| {
                *m.entry((text.to_string(), big, strong)).or_insert_with(|| {
                    f64::from(s.ui.invoke_text_width(
                        text.into(),
                        if big { 12.0 } else { 11.0 },
                        if strong { 600 } else { 500 },
                    ))
                })
            });
        let left = px - wide / 2.0;
        let area = [left - 3.0, py - 9.0, left + wide + 3.0, py + 9.0];
        if taken
            .iter()
            .any(|b| b[0] < area[2] && area[0] < b[2] && b[1] < area[3] && area[1] < b[3])
        {
            return;
        }
        taken.push(area);
        out.push(MapName {
            x: left as f32,
            y: py as f32,
            text: text.into(),
            tone,
            marked: strong,
            mark: mark.unwrap_or_default(),
            big,
        });
    };
    let mut named: Vec<&MapDto> = d
        .maps
        .iter()
        .filter(|m| m.active)
        .chain(previews.iter().copied())
        .filter(|m| !m.cells.is_empty())
        .collect();
    named.sort_by_key(|m| k.selected.as_ref() != Some(&m.key));
    for m in named {
        let [_, y0, _, y1] = span(&m.cells);
        let n = m.cells.len() as f64;
        let middle = |f: fn(&Cell) -> i32| {
            (m.cells.iter().map(|c| f64::from(f(c))).sum::<f64>() / n + 0.5) * CELL
        };
        let mark = if m.active {
            paint.of(Some(m))
        } else if m.compatible {
            c.accent
        } else {
            c.warn
        };
        if f64::from(y1 + 1 - y0) * size < 24.0 {
            label(
                &m.title,
                middle(|c| c.0),
                f64::from(y1 + 1) * CELL,
                10.0,
                c.ink,
                Some(mark),
            );
        } else {
            label(
                &m.title,
                middle(|c| c.0),
                middle(|c| c.1),
                0.0,
                c.ink,
                Some(mark),
            );
        }
    }
    for t in d.towns.iter().filter(|t| !t.spawns.is_empty()) {
        let n = t.spawns.len() as f64;
        let (x, y) = t.spawns.iter().fold((0.0, 0.0), |(x, y), p| {
            (x + f64::from(p.0), y + f64::from(p.1))
        });
        label(town(&t.name), x / n, y / n, 0.0, c.ink_2, None);
    }
    out
}

#[derive(Default)]
struct Tiles {
    ready: Vec<(String, Image)>,
    waiting: HashSet<String>,
}

impl Tiles {
    fn trim(&mut self, drawn: usize) {
        let most = (drawn * 2).max(48);
        if self.ready.len() > most {
            self.ready.drain(..self.ready.len() - most);
        }
    }

    fn get(&mut self, path: &str) -> Option<Image> {
        let i = self.ready.iter().rposition(|t| t.0 == path)?;
        let t = self.ready.remove(i);
        self.ready.push(t.clone());
        Some(t.1)
    }
}

fn pyramid(s: &Rc<State>, out: &mut Vec<MapTile>, p: &PyramidDto, v: View, (w, h): (f64, f64)) {
    let (coarse, level) = (p.levels.max(1) - 1, level_for(v.scale, p.levels));
    for l in if level == coarse {
        vec![coarse]
    } else {
        vec![coarse, level]
    } {
        for t in visible_tiles(v, w, h, p, l) {
            let path = format!("/{}/{l}/{}x{}.png", p.source, t.x, t.y);
            if let Some(image) = TILES.with_borrow_mut(|x| x.get(&path)) {
                let z = image.size();
                out.push(MapTile {
                    x: t.left as f32,
                    y: t.top as f32,
                    w: (f64::from(z.width) / 256.0 * t.size) as f32,
                    h: (f64::from(z.height) / 256.0 * t.size) as f32,
                    image,
                });
            } else if TILES.with_borrow_mut(|x| x.waiting.insert(path.clone())) {
                picture(s, path.clone(), move |s, image| {
                    TILES.with_borrow_mut(|x| {
                        x.waiting.remove(&path);
                        x.ready.push((path, image));
                    });
                    redraw(s);
                });
            }
        }
    }
}

type Wanted = (String, Box<dyn FnOnce(&Rc<State>, Image) + Send>);

fn picture(s: &Rc<State>, path: String, then: impl FnOnce(&Rc<State>, Image) + Send + 'static) {
    static WORKERS: OnceLock<mpsc::Sender<Wanted>> = OnceLock::new();
    let app = s.source.app().cloned();
    let tx = WORKERS.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Wanted>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..2 {
            let (rx, app) = (rx.clone(), app.clone());
            std::thread::spawn(move || {
                loop {
                    let next = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok((path, then)) = next else { return };
                    let bytes = match &app {
                        Some(app) => app.map_picture(&path),
                        #[cfg(feature = "demo")]
                        None => crate::demo::map_picture(&path),
                        #[cfg(not(feature = "demo"))]
                        None => None,
                    };
                    let pixels: Option<SharedPixelBuffer<Rgba8Pixel>> =
                        bytes.and_then(|b| Image::load_from_data(&b, None).ok()?.to_rgba8());
                    if let Some(p) = pixels {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(s) = state() {
                                then(&s, Image::from_rgba8(p));
                            }
                        });
                    }
                }
            });
        }
        tx
    });
    let _ = tx.send((path, Box::new(then)));
}

fn layers(s: &State) -> Layers {
    let ui = s.ui.global::<Maps>();
    Layers {
        game: ui.get_layer_game(),
        spawns: ui.get_layer_spawns(),
        towns: ui.get_layer_towns(),
    }
}

fn save(s: &Rc<State>, order: Vec<String>, out: Vec<String>, said: String) {
    let Some(before) = DESK.with_borrow(|k| k.data.as_deref().map(current)) else {
        return;
    };
    profile::run(
        s,
        Some(said),
        move |x, id| {
            x.save_maps(id.into(), order, out)?;
            let id = id.to_string();
            Ok(Did {
                view: None,
                undo: Some(Box::new(move |x| x.save_maps(id, before.0, before.1))),
            })
        },
        |_, _| (),
    );
}

fn batch(d: &MapsView) -> Vec<String> {
    let others: Vec<&MapDto> = d.maps.iter().filter(|m| !m.active).collect();
    let all: Vec<_> = others
        .iter()
        .map(|m| (m.mod_key.as_str(), m.cells.as_slice(), m.compatible))
        .collect();
    compatible_batch(&all)
        .into_iter()
        .map(|i| others[i].key.clone())
        .collect()
}

fn enable(s: &Rc<State>, maps: Vec<String>) {
    let Some(v) = s.view() else { return };
    let Some((keys, ids, said)) = DESK.with_borrow(|k| {
        let d = k.data.as_ref()?;
        let all: Vec<&MapDto> = maps.iter().filter_map(|m| by_key(d, m)).collect();
        let (mut keys, mut ids): (Vec<String>, Vec<String>) = Default::default();
        for m in &all {
            for x in std::iter::once(&m.mod_key)
                .chain(&m.require_keys)
                .filter(|x| !x.is_empty())
            {
                if !keys.contains(x) {
                    keys.push(x.clone());
                }
            }
            for x in m
                .mod_id
                .iter()
                .chain(&m.require_ids)
                .filter(|x| !x.is_empty())
            {
                if !ids.contains(x) {
                    ids.push(x.clone());
                }
            }
        }
        let said = if let [m] = all[..] {
            s.fill("maps.enabled_one", &[("m", &m.title)])
        } else {
            s.count("maps.enabled_many", all.len())
        };
        (!all.is_empty()).then_some((keys, ids, said))
    }) else {
        return;
    };
    let were_off: Vec<String> = v
        .rows
        .iter()
        .filter(|r| ids.contains(&r.id) && !r.enabled)
        .map(|r| r.id.clone())
        .collect();
    let added: Vec<String> = ids
        .into_iter()
        .filter(|i| !v.rows.iter().any(|r| r.id == *i))
        .collect();
    profile::run(
        s,
        Some(said),
        move |x, id| {
            x.add(id.into(), keys, Some(true), None)?;
            let id = id.to_string();
            let undo = move |x: &Source| {
                if !added.is_empty() {
                    x.remove_many(id.clone(), added)?;
                }
                if !were_off.is_empty() {
                    x.set_enabled_many(id, were_off, false)?;
                }
                Ok(())
            };
            Ok(Did {
                view: None,
                undo: Some(Box::new(undo)),
            })
        },
        move |_, ok| {
            if ok {
                DESK.with_borrow_mut(|k| k.previews.retain(|p| !maps.contains(p)));
            }
        },
    );
}

fn disable(s: &Rc<State>, key: &str) {
    let Some((id, said, chosen)) = DESK.with_borrow(|k| {
        let d = k.data.as_ref()?;
        let m = by_key(d, key)?;
        let same: Vec<&MapDto> = d
            .maps
            .iter()
            .filter(|a| a.active && a.mod_key == m.mod_key)
            .collect();
        let name = if same.len() > 1 {
            &m.mod_name
        } else {
            &m.title
        };
        Some((
            m.mod_id.clone()?,
            s.fill("maps.disabled_one", &[("m", name)]),
            same.iter().any(|a| k.selected.as_ref() == Some(&a.key)),
        ))
    }) else {
        return;
    };
    profile::run(
        s,
        Some(said),
        move |x, p| {
            let view = x.set_enabled(p.into(), id.clone(), false)?;
            let p = p.to_string();
            Ok(Did {
                view: Some(view),
                undo: Some(Box::new(move |x| x.set_enabled(p, id, true).map(|_| ()))),
            })
        },
        move |s, ok| {
            if ok && chosen {
                DESK.with_borrow_mut(|k| k.selected = None);
                show(s);
            }
        },
    );
}

fn targets(d: &MapsView) -> Vec<(String, [f64; 4], Option<String>)> {
    let towns = d.towns.iter().filter(|t| !t.spawns.is_empty()).map(|t| {
        (
            town(&t.name).to_string(),
            span(&t.spawns).map(f64::from),
            None,
        )
    });
    let maps = d
        .maps
        .iter()
        .filter(|m| !m.cells.is_empty())
        .map(|m| (m.title.clone(), cells_box(&m.cells), Some(m.key.clone())));
    towns.chain(maps).collect()
}

fn go(s: &Rc<State>) {
    let q = String::from(s.ui.global::<Maps>().get_query());
    if q.trim().is_empty() {
        return;
    }
    let found = DESK.with_borrow_mut(|k| {
        let all = targets(k.data.as_ref()?);
        let (_, squares, key) = find_target(&all, |t| &t.0, &q)?;
        if k.size.0 > 0.0 && k.size.1 > 0.0 {
            k.view = fit_squares(*squares, k.size.0, k.size.1);
            (k.fitted, k.touched) = (true, true);
        }
        if key.is_some() {
            k.selected.clone_from(key);
        }
        Some(())
    });
    if found.is_none() {
        return s.tell(
            s.fill("maps.goto_none", &[("q", q.trim())]),
            true,
            None,
            None,
        );
    }
    place(s);
    show(s);
}

fn pick(s: &Rc<State>, c: Cell) {
    DESK.with_borrow_mut(|k| {
        k.touched = true;
        let maps = k
            .data
            .as_ref()
            .and_then(|d| info(d, Some(c)))
            .map(|i| i.maps.clone());
        k.filter = maps.as_ref().map(|_| c);
        k.selected = maps.and_then(|m| m.first().cloned());
    });
    place(s);
    show(s);
}

fn choose(s: &Rc<State>, key: String) {
    DESK.with_borrow_mut(|k| (k.selected, k.touched) = (Some(key), true));
    place(s);
    show(s);
}

fn zoom(s: &Rc<State>, by: i32) {
    DESK.with_borrow_mut(|k| {
        let Some(d) = k.data.as_ref().filter(|_| k.fitted) else {
            return;
        };
        let (w, h) = k.size;
        k.view = match by {
            0 => fit(d.bounds, w, h),
            n => zoom_at(k.view, if n > 0 { 1.25 } else { 0.8 }, w / 2.0, h / 2.0),
        };
        k.touched = by != 0;
    });
    redraw(s);
}

fn step(s: &Rc<State>, by: Cell) {
    DESK.with_borrow_mut(|k| {
        let Some(d) = k.data.as_ref().filter(|_| k.fitted) else {
            return;
        };
        let (w, h) = k.size;
        let c = k.focus.map_or_else(
            || cell_at(k.view, w / 2.0, h / 2.0),
            |f| move_focus(f, by, d.bounds),
        );
        (k.focus, k.touched) = (Some(c), true);
        let (l, t, z) = cell_rect(k.view, c);
        if l < 0.0 || t < 0.0 || l + z > w || t + z > h {
            k.view = View {
                x: (f64::from(c.0) + 0.5) * CELL - w / 2.0 / k.view.scale,
                y: (f64::from(c.1) + 0.5) * CELL - h / 2.0 / k.view.scale,
                ..k.view
            };
        }
    });
    DESK.with_borrow(|k| {
        if let Some(d) = &k.data {
            s.ui.global::<Maps>().set_announce(announce(s, k, d).into());
        }
    });
    redraw(s);
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Maps>();
    let kept: Layers = s
        .pref("mapas-capas")
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    ui.set_layer_game(kept.game);
    ui.set_layer_spawns(kept.spawns);
    ui.set_layer_towns(kept.towns);
    ui.set_fill(
        s.pref("mapas-relleno")
            .and_then(|t| t.parse().ok())
            .unwrap_or(100)
            .clamp(0, 100),
    );
    on!(ui, on_changed, |s| show(&s));
    on!(ui, on_layers_changed, |s| {
        s.remember(
            "mapas-capas",
            serde_json::to_string(&layers(&s)).ok().as_deref(),
        );
        s.remember(
            "mapas-relleno",
            Some(&s.ui.global::<Maps>().get_fill().to_string()),
        );
        redraw(&s);
    });
    on!(ui, on_choose, |s, key| choose(&s, key.into()));
    on!(ui, on_clear_filter, |s| {
        DESK.with_borrow_mut(|k| k.filter = None);
        show(&s);
    });
    on!(ui, on_point_row, |s, key, on| {
        DESK.with_borrow_mut(|k| {
            if on {
                k.hover = Some(key.into());
            } else if k.hover.as_deref() == Some(key.as_str()) {
                k.hover = None;
            }
        });
        redraw(&s);
    });
    on!(ui, on_auto_order, |s| if let Some((_, out)) =
        DESK.with_borrow(|k| k.data.as_deref().map(current))
    {
        save(&s, Vec::new(), out, s.t("maps.order_auto_done"));
    });
    on!(ui, on_shift, |s, key, by| {
        let next = DESK.with_borrow(|k| {
            let d = k.data.as_ref()?;
            let mut order = folders(d);
            let i = order
                .iter()
                .position(|f| Some(f) == by_key(d, &key).map(|m| &m.folder))?;
            let j = usize::try_from(i as i32 + by)
                .ok()
                .filter(|j| *j < order.len())?;
            order.swap(i, j);
            Some((order, current(d).1))
        });
        if let Some((order, out)) = next {
            save(&s, order, out, s.t("maps.order_saved"));
        }
    });
    on!(ui, on_toggle_server, |s, key| {
        let next = DESK.with_borrow(|k| {
            let d = k.data.as_ref()?;
            let (order, mut out) = current(d);
            let (folder, title, inside) = if key.is_empty() {
                (
                    BASE.to_string(),
                    BASE.to_string(),
                    d.server_line.iter().any(|f| f == BASE),
                )
            } else {
                by_key(d, &key).map(|m| (m.folder.clone(), m.title.clone(), m.server))?
            };
            if inside {
                out.push(folder);
            } else {
                out.retain(|f| *f != folder);
            }
            Some((
                order,
                out,
                s.fill(
                    if inside {
                        "maps.server_out"
                    } else {
                        "maps.server_in"
                    },
                    &[("m", &title)],
                ),
            ))
        });
        if let Some((order, out, said)) = next {
            save(&s, order, out, said);
        }
    });
    on!(ui, on_preview, |s, key| {
        DESK.with_borrow_mut(|k| {
            if !k.previews.remove(key.as_str()) {
                k.previews.insert(key.into());
            }
        });
        show(&s);
    });
    on!(ui, on_enable, |s, key| enable(&s, vec![key.into()]));
    on!(ui, on_enable_batch, |s| {
        let all = DESK
            .with_borrow(|k| k.data.as_deref().map(batch))
            .unwrap_or_default();
        enable(&s, all);
    });
    on!(ui, on_disable, |s, key| disable(&s, &key));
    on!(ui, on_copy_line, |s| {
        clipboard::copy(&s.ui, &s.ui.global::<Maps>().get_line());
        s.notify(s.fill("export.copied", &[("q", "Map=")]));
    });
    on!(ui, on_to_export, |s| {
        s.ui.global::<crate::Profile>().set_tab(Tab::Export);
        profile::tab(&s, true);
    });
    on!(ui, on_open_workshop, |s| {
        let id = DESK.with_borrow(|k| by_key(k.data.as_ref()?, k.selected.as_ref()?)?.workshop_id);
        if id.is_some() {
            workshop::go(&s, id, false);
        }
    });
    on!(ui, on_go, |s| go(&s));
    on!(ui, on_look_for, |s, text| {
        let q = names::fold(text.trim());
        let found = DESK
            .with_borrow(|k| k.data.as_deref().map(targets))
            .unwrap_or_default();
        let ui = s.ui.global::<Maps>();
        ui.set_places(list(
            found
                .into_iter()
                .filter(|t| names::fold(&t.0).contains(&q))
                .map(|t| t.0.into())
                .collect(),
        ));
    });

    let world = s.ui.global::<World>();
    on!(world, on_resized, |s, w, h| {
        DESK.with_borrow_mut(|k| k.size = (w.into(), h.into()));
        place(&s);
    });
    on!(world, on_zoom, |s, by| zoom(&s, by));
    on!(world, on_step, |s, x, y| step(&s, (x, y)));
    on!(
        world,
        on_enter,
        |s| if let Some(c) = DESK.with_borrow(|k| k.focus) {
            pick(&s, c);
        }
    );
    on!(world, on_down, |_s, x, y| DESK.with_borrow_mut(|k| k
        .drag =
        Some(Drag {
            x: x.into(),
            y: y.into(),
            from: k.view,
            moved: false
        })));
    on!(world, on_moved, |s, x, y| {
        let (x, y) = (f64::from(x), f64::from(y));
        DESK.with_borrow_mut(|k| {
            if !k.fitted {
                return;
            }
            let Some(mut g) = k.drag else {
                let at = cell_at(k.view, x, y);
                return point(&s, k, Some((at, x, y)));
            };
            let (dx, dy) = (x - g.x, y - g.y);
            if dx.abs() + dy.abs() > 3.0 {
                g.moved = true;
                point(&s, k, None);
            }
            if g.moved {
                k.touched = true;
                k.view = View {
                    x: g.from.x - dx / g.from.scale,
                    y: g.from.y - dy / g.from.scale,
                    ..g.from
                };
                redraw(&s);
            }
            k.drag = Some(g);
        });
    });
    on!(world, on_up, |s, x, y| {
        let still = DESK.with_borrow_mut(|k| {
            let c = k
                .drag
                .take()
                .filter(|g| !g.moved)
                .map(|_| cell_at(k.view, x.into(), y.into()));
            if c.is_some() {
                k.focus = c;
            }
            c
        });
        if let Some(c) = still {
            pick(&s, c);
        }
    });
    on!(world, on_left, |s| DESK
        .with_borrow_mut(|k| point(&s, k, None)));
    on!(world, on_wheel, |s, up, x, y| {
        let (x, y) = (f64::from(x), f64::from(y));
        DESK.with_borrow_mut(|k| {
            if !k.fitted {
                return;
            }
            k.touched = true;
            k.view = zoom_at(k.view, if up { 1.25 } else { 0.8 }, x, y);
            let at = cell_at(k.view, x, y);
            point(&s, k, Some((at, x, y)));
        });
        redraw(&s);
    });
}
