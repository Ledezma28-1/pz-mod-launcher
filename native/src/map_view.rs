use std::collections::{BTreeSet, HashMap};

use pzmm_app::maps_view::PyramidDto;

use crate::names::fold;

pub const CELL: f64 = 256.0;
pub type Cell = (i32, i32);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

pub const MIN_SCALE: f64 = 1.0 / 512.0;
const MAX_SCALE: f64 = 4.0;

pub fn fit([x0, y0, x1, y1]: [i32; 4], w: f64, h: f64) -> View {
    let (ww, wh) = (f64::from(x1 - x0 + 1) * CELL, f64::from(y1 - y0 + 1) * CELL);
    let scale = (w / ww).min(h / wh);
    View {
        x: f64::from(x0) * CELL - (w / scale - ww) / 2.0,
        y: f64::from(y0) * CELL - (h / scale - wh) / 2.0,
        scale,
    }
}

pub fn level_for(scale: f64, levels: u8) -> u8 {
    (-scale.log2())
        .floor()
        .clamp(0.0, f64::from(levels.max(1) - 1)) as u8
}

#[derive(Debug, PartialEq)]
pub struct Tile {
    pub x: i32,
    pub y: i32,
    pub left: f64,
    pub top: f64,
    pub size: f64,
}

pub fn visible_tiles(v: View, w: f64, h: f64, p: &PyramidDto, level: u8) -> Vec<Tile> {
    let [bx0, by0, bx1, by1] = p.bounds.map(f64::from);
    let span = CELL * f64::from(1u32 << level);
    let first = |from: f64, origin: f64| ((from - origin) / span).floor().max(0.0) as i32;
    let last = |to: f64, origin: f64, end: f64| {
        (((to - origin) / span)
            .ceil()
            .min(((end - origin) / span).ceil())
            - 1.0) as i32
    };
    let mut out = Vec::new();
    for y in first(v.y, by0)..=last(v.y + h / v.scale, by0, by1) {
        for x in first(v.x, bx0)..=last(v.x + w / v.scale, bx0, bx1) {
            out.push(Tile {
                x,
                y,
                left: (bx0 + f64::from(x) * span - v.x) * v.scale,
                top: (by0 + f64::from(y) * span - v.y) * v.scale,
                size: span * v.scale,
            });
        }
    }
    out
}

pub fn cell_at(v: View, px: f64, py: f64) -> Cell {
    (
        ((v.x + px / v.scale) / CELL).floor() as i32,
        ((v.y + py / v.scale) / CELL).floor() as i32,
    )
}

pub fn cell_rect(v: View, (x, y): Cell) -> (f64, f64, f64) {
    (
        (f64::from(x) * CELL - v.x) * v.scale,
        (f64::from(y) * CELL - v.y) * v.scale,
        CELL * v.scale,
    )
}

pub fn move_focus((x, y): Cell, (dx, dy): Cell, [x0, y0, x1, y1]: [i32; 4]) -> Cell {
    ((x + dx).clamp(x0, x1), (y + dy).clamp(y0, y1))
}

pub fn zoom_at(v: View, factor: f64, px: f64, py: f64) -> View {
    let scale = (v.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
    View {
        x: v.x + px / v.scale - px / scale,
        y: v.y + py / v.scale - py / scale,
        scale,
    }
}

pub fn fit_squares([x0, y0, x1, y1]: [f64; 4], w: f64, h: f64) -> View {
    let pad = (x1 - x0).max(y1 - y0).max(CELL) * 0.25;
    let scale = (w / (x1 - x0 + 2.0 * pad))
        .min(h / (y1 - y0 + 2.0 * pad))
        .clamp(MIN_SCALE, 1.0);
    View {
        x: (x0 + x1) / 2.0 - w / 2.0 / scale,
        y: (y0 + y1) / 2.0 - h / 2.0 / scale,
        scale,
    }
}

pub fn span(cells: &[Cell]) -> [i32; 4] {
    cells.iter().fold(
        [i32::MAX, i32::MAX, i32::MIN, i32::MIN],
        |[a, b, c, d], (x, y)| [a.min(*x), b.min(*y), c.max(*x), d.max(*y)],
    )
}

pub fn cells_box(cells: &[Cell]) -> [f64; 4] {
    let [x0, y0, x1, y1] = span(cells).map(f64::from);
    [x0 * CELL, y0 * CELL, (x1 + 1.0) * CELL, (y1 + 1.0) * CELL]
}

pub fn find_target<'a, T>(all: &'a [T], name: impl Fn(&T) -> &str, q: &str) -> Option<&'a T> {
    let q = fold(q.trim());
    if q.is_empty() {
        return None;
    }
    all.iter()
        .find(|t| fold(name(t)).starts_with(&q))
        .or_else(|| all.iter().find(|t| fold(name(t)).contains(&q)))
}

pub const COLORS: usize = 6;

pub fn mod_slots<'a>(enabled_mods: impl Iterator<Item = &'a str>) -> HashMap<String, usize> {
    let keys: BTreeSet<&str> = enabled_mods.collect();
    let mut taken = [false; COLORS];
    let mut out = HashMap::new();
    for k in keys.into_iter().take(COLORS) {
        let mut s = k
            .encode_utf16()
            .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(u32::from(c)))
            as usize
            % COLORS;
        while taken[s] {
            s = (s + 1) % COLORS;
        }
        taken[s] = true;
        out.insert(k.to_string(), s);
    }
    out
}

pub fn compatible_batch(all: &[(&str, &[Cell], bool)]) -> Vec<usize> {
    let mut by_mod: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, (k, ..)) in all.iter().enumerate() {
        match by_mod.iter_mut().find(|m| m.0 == *k) {
            Some(m) => m.1.push(i),
            None => by_mod.push((k, vec![i])),
        }
    }
    let mut taken: BTreeSet<Cell> = BTreeSet::new();
    let mut out = Vec::new();
    for (_, maps) in by_mod {
        let cells: Vec<Cell> = maps
            .iter()
            .flat_map(|i| all[*i].1.iter().copied())
            .collect();
        if !cells.is_empty()
            && maps.iter().all(|i| all[*i].2)
            && !cells.iter().any(|c| taken.contains(c))
        {
            taken.extend(cells);
            out.extend(maps);
        }
    }
    out
}
