use std::collections::HashMap;

use slint::{Color, ComponentHandle};

use crate::palettes::RULES;
use crate::{App as Window, Colors, Theme};

pub const PALETTES: [&str; 5] = ["launcher", "knox", "military", "blackout", "contrast"];

fn tokens(palette: &str, dark: bool) -> HashMap<&'static str, u32> {
    RULES
        .iter()
        .filter(|r| (r.palette == "launcher" || r.palette == palette) && (dark || !r.dark))
        .flat_map(|r| r.colors.iter().copied())
        .collect()
}

macro_rules! colors {
    ($t:ident: $($field:ident $name:literal),* $(,)?) => { Colors { $($field: Color::from_argb_encoded(0xff00_0000 | $t[$name]),)* } };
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
