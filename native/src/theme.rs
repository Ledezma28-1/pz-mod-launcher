use std::collections::HashMap;

use slint::{Color, ComponentHandle};

use crate::texts::CSS;
use crate::{App as Window, Colors, Theme};

pub const PALETTES: [&str; 5] = ["launcher", "knox", "military", "blackout", "contrast"];

fn tokens(palette: &str, dark: bool) -> HashMap<&'static str, Color> {
    let mut found = HashMap::new();
    let applies = [
        ":root {".to_string(),
        ":root[data-mode='dark'] {".to_string(),
        format!(":root[data-palette='{palette}'] {{"),
        format!(":root[data-palette='{palette}'][data-mode='dark'] {{"),
    ];
    for (i, selector) in applies.iter().enumerate() {
        if i % 2 == 1 && !dark {
            continue;
        }
        let Some(start) = CSS.find(&format!("\n{selector}")) else {
            continue;
        };
        let rule = &CSS[start + selector.len()..];
        for line in rule[..rule.find("\n}").unwrap()].lines() {
            let Some((name, value)) = line
                .trim()
                .strip_prefix("--")
                .and_then(|l| l.split_once(": "))
            else {
                continue;
            };
            if let Some(c) = hex(value.trim_end_matches(';')) {
                found.insert(name, c);
            }
        }
    }
    found
}

fn hex(s: &str) -> Option<Color> {
    let n = u32::from_str_radix(s.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some(Color::from_argb_encoded(0xff00_0000 | n))
}

macro_rules! colors {
    ($t:ident: $($field:ident $name:literal),* $(,)?) => { Colors { $($field: $t[$name],)* } };
}

pub fn colors(palette: &str, dark: bool) -> Colors {
    let t = tokens(palette, dark);
    colors!(t: shell "shell", shell_2 "shell-2", shell_3 "shell-3", shell_ink "shell-ink", shell_ink_2 "shell-ink-2",
        shell_line "shell-line", shell_ok "shell-ok", shell_danger "shell-danger", shell_warn "shell-warn", shell_accent "shell-accent",
        ground "ground", surface "surface", surface_2 "surface-2", surface_3 "surface-3", line "line", line_strong "line-strong",
        ink "ink", ink_2 "ink-2", ink_3 "ink-3", accent "accent", accent_fill "accent-fill", accent_fill_hover "accent-fill-hover",
        accent_ink "accent-ink", accent_soft "accent-soft", accent_soft_2 "accent-soft-2", danger "danger", danger_soft "danger-soft",
        warn "warn", warn_soft "warn-soft", ok "ok", thread "thread", thread_dependent "thread-dependent", data "data", data_rest "data-rest",
        map_1 "map-1", map_2 "map-2", map_3 "map-3", map_4 "map-4", map_5 "map-5", map_6 "map-6")
}

pub fn apply(ui: &Window, palette: &str, dark: bool) {
    let theme = ui.global::<Theme>();
    theme.set_dark(dark);
    let c = colors(palette, dark);
    slint::StyledText::page_colors(c.accent_soft_2, c.ink);
    theme.set_c(c);
}
