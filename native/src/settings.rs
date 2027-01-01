use std::rc::Rc;
use std::time::Duration;

use pzmm_core::app_settings::{AppSettings, NewProfile, UpdateMode, WindowOnPlay};
use slint::platform::WindowEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};

use crate::state::{State, attempt, open_outside, state};
use crate::texts::{self, REPO, VERSION};
use crate::theme::{PALETTES, colors};
use crate::{Draft, Screen, Settings, Shell, Swatch, steam, updates};

const THEMES: [&str; 3] = ["sistema", "claro", "oscuro"];
const MOTIONS: [&str; 3] = ["system", "on", "off"];
const WINDOWS: [WindowOnPlay; 3] = [
    WindowOnPlay::Nothing,
    WindowOnPlay::MinimizeRestore,
    WindowOnPlay::Minimize,
];
const UPDATES: [UpdateMode; 3] = [
    UpdateMode::Instalar,
    UpdateMode::Preguntar,
    UpdateMode::Avisar,
];
pub const ZB_USES: [&str; 3] = ["auto", "si", "no"];
pub const POLICIES: [&str; 3] = ["prompt", "deny-new", "allow-all"];
const IDLE: [u64; 6] = [15, 30, 60, 120, 300, 600];
const DISCORD: &str = ".ledezma.";
const DISCLAIMER: &str = "1";

fn list(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        v.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
}

fn at<T: PartialEq>(all: &[T], x: &T) -> i32 {
    all.iter().position(|y| y == x).unwrap_or(0) as i32
}

fn scale(s: &State) -> i32 {
    let v: f64 = s.pref("escala").and_then(|v| v.parse().ok()).unwrap_or(1.0);
    if (0.9..=1.5).contains(&v) {
        (v * 100.0).round() as i32
    } else {
        100
    }
}

fn idle(s: &State) -> u64 {
    s.pref("steam-inactivo")
        .and_then(|v| v.parse().ok())
        .filter(|n| *n >= 10)
        .unwrap_or(60)
}

fn idles(s: &State) -> Vec<u64> {
    let mut all = IDLE.to_vec();
    if !all.contains(&idle(s)) {
        all.push(idle(s));
    }
    all
}

fn offered(s: &State) -> Vec<&'static str> {
    let dark = s.ui.global::<crate::Theme>().get_dark();
    let same = |p: &str| p == "blackout" && !dark;
    PALETTES.into_iter().filter(|p| !same(p)).collect()
}

pub fn moves(s: &State) -> bool {
    match s.pref("motion").as_deref() {
        Some("off") => false,
        Some("on") => true,
        _ => s.is_demo() || pzmm_core::platform::animations(),
    }
}

pub fn disclaimer_hidden(s: &State) -> bool {
    s.pref("disclaimer-hidden").as_deref() == Some(DISCLAIMER)
}

pub fn disclaimer_at_start(s: &State, on: bool) {
    s.remember("disclaimer-hidden", (!on).then_some(DISCLAIMER));
    s.ui.global::<Settings>().set_disclaimer_at_start(on);
}

pub fn apply_scale(s: &State) {
    let window = s.ui.window();
    let Some(screen) = window.with_winit_window(|w| w.scale_factor() as f32) else {
        return;
    };
    #[cfg(feature = "demo")]
    let screen = crate::demo::arg("--screen-scale")
        .and_then(|v| v.parse().ok())
        .unwrap_or(screen);
    let zoom = scale(s) as f32 / 100.0;
    let factor = screen * zoom;
    if (window.scale_factor() - factor).abs() < 0.001 {
        return;
    }
    let size = window.size();
    s.ui.set_zoom(zoom);
    window.dispatch_event(WindowEvent::ScaleFactorChanged {
        scale_factor: factor,
    });
    window.dispatch_event(WindowEvent::Resized {
        size: size.to_logical(factor),
    });
    window.request_redraw();
}

pub fn follow_scale(s: &State) {
    s.ui.window().on_winit_window_event(|_, _| {
        if let Some(s) = state() {
            slint::Timer::single_shot(Duration::ZERO, move || apply_scale(&s));
        }
        EventResult::Propagate
    });
}

fn change(f: impl FnOnce(&mut AppSettings)) {
    let Some(s) = state() else { return };
    let Some(mut new) = s.settings.borrow().clone() else {
        return;
    };
    f(&mut new);
    let saved = new.clone();
    attempt(
        move |x| x.save_settings(saved),
        move |s, ()| {
            *s.settings.borrow_mut() = Some(new);
            show(s);
        },
    );
    show(&s);
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Settings>();
    on!(ui, on_set_theme, |s, i| {
        s.remember("tema", Some(THEMES[i as usize]));
        s.paint();
        show(&s);
    });
    on!(ui, on_set_palette, |s, i| {
        s.remember("palette", offered(&s).get(i as usize).copied());
        s.paint();
        show(&s);
    });
    on!(ui, on_set_scale, |s, v| {
        s.remember("escala", Some(&format!("{}", f64::from(v) / 100.0)));
        apply_scale(&s);
        show(&s);
    });
    on!(ui, on_set_motion, |s, i| {
        s.remember("motion", Some(MOTIONS[i as usize]));
        s.ui.global::<crate::Theme>().set_moves(moves(&s));
        show(&s);
    });
    ui.on_set_window(|i| {
        change(|x| x.window_on_play = WINDOWS[i as usize]);
        if let Some(s) = state()
            && cfg!(target_os = "linux")
            && i > 0
            && s.pref("sin-probar-visto:minimize").is_none()
        {
            s.remember("sin-probar-visto:minimize", Some("1"));
            s.ui.global::<Settings>().set_minimize_note(true);
        }
    });
    ui.on_set_integrity(|v| change(|x| x.integrity_check = v));
    ui.on_set_copies(|v| change(|x| x.save_copies = v));
    ui.on_set_ws_status(|v| change(|x| x.workshop_status = v));
    ui.on_set_keep(|n| change(|x| x.save_copies_keep = n as u8));
    ui.on_set_update_mode(|i| change(|x| x.update_mode = UPDATES[i as usize]));
    on!(ui, on_save_draft, |s| save_draft(&s));
    on!(
        ui,
        on_open_folder,
        |s, path| if let Err(e) = open_outside(&path) {
            s.fail(&e)
        }
    );
    ui.on_use_game(|path| {
        let path = path.trim().to_string();
        if path.is_empty() {
            return false;
        }
        let Some(s) = state() else { return false };
        match s.source.choose_game(path) {
            Ok(()) => {
                s.notify(s.t("settings.folder.changed"));
                crate::shell::load(&s);
                load_sizes(&s);
                true
            }
            Err(e) => {
                s.fail(&e);
                false
            }
        }
    });
    on!(ui, on_set_idle, |s, i| {
        let n = idles(&s)[i as usize];
        let _ = s.source.idle(n);
        s.remember("steam-inactivo", Some(&n.to_string()));
        show(&s);
    });
    on!(ui, on_rescan, |s| {
        s.ui.global::<Settings>().set_reading(true);
        crate::state::job(
            |x| x.rescan(),
            |s, r| {
                s.ui.global::<Settings>().set_reading(false);
                match r {
                    Ok(n) => s.notify(s.fill("settings.rescan_done", &[("n", &n.to_string())])),
                    Err(e) => s.fail(&e),
                }
                crate::shell::load(s);
            },
        );
    });
    ui.on_clear_pictures(|| clear("pictures"));
    ui.on_clear_workshop(|| clear("workshop"));
    ui.on_clear_logs(|| clear("logs"));
    ui.on_open_logs(open_logs);
    on!(ui, on_set_look_for_updates, |s, v| {
        updates::set_asks(&s, v);
        show(&s);
    });
    on!(ui, on_set_star, |s, v| {
        updates::set_star_off(&s, !v);
        show(&s);
    });
    on!(ui, on_check_now, |s| updates::check(&s, true));
    on!(ui, on_whats_new, |s| {
        s.ui.global::<Shell>().set_screen(Screen::Home);
        updates::whats_new(&s, None);
    });
    on!(ui, on_set_disclaimer_at_start, |s, v| disclaimer_at_start(
        &s, v
    ));
    on!(ui, on_report, |s| {
        let mut url = format!("{REPO}/issues/new?template=bug.yml&app={VERSION}");
        if let Some(e) = &*s.environment.borrow() {
            for (k, v) in [
                ("game", Some(&e.game.version)),
                ("zb", e.zb.in_game.as_ref()),
            ] {
                if let Some(v) = v.filter(|v| !v.is_empty()) {
                    url += &format!(
                        "&{k}={}",
                        v.replace(
                            |c: char| !c.is_ascii_alphanumeric() && !"._-".contains(c),
                            "+"
                        )
                    );
                }
            }
        }
        if let Err(e) = open_outside(&url) {
            s.fail(&e)
        }
    });
    on!(ui, on_copy_discord, |s| {
        crate::clipboard::copy(&s.ui, DISCORD);
        s.notify(s.fill("contact.copied", &[("u", DISCORD)]));
    });
}

pub fn open_logs() {
    attempt(
        |x| x.logs_folder().and_then(|f| open_outside(&f)),
        |_, ()| (),
    );
}

fn clear(what: &'static str) {
    attempt(
        move |x| x.clear(what.into()),
        move |s, n| {
            if what == "workshop" {
                steam::forget();
            }
            s.notify(s.fill(
                "settings.maint.freed",
                &[("n", &texts::size(n, &s.language()))],
            ));
            load_sizes(s);
        },
    );
}

fn save_draft(s: &Rc<State>) {
    let Some(mut new) = s.settings.borrow().clone() else {
        return;
    };
    let d = s.ui.global::<Settings>().get_draft();
    new.new_profile = NewProfile {
        xmx: d.xmx.trim().into(),
        game_extra: d.extra.split_whitespace().map(str::to_string).collect(),
        zb_usage: ZB_USES[d.zb as usize].into(),
        zb_policy: POLICIES[d.policy as usize].into(),
        import_game_mods: d.import,
    };
    let saved = new.clone();
    crate::state::job(
        move |x| x.save_settings(saved),
        move |s, r| {
            let ui = s.ui.global::<Settings>();
            ui.set_saved(r.is_ok());
            ui.set_draft_error(
                r.as_ref()
                    .err()
                    .map(|e| texts::error(e, &s.language()))
                    .unwrap_or_default()
                    .into(),
            );
            if r.is_ok() {
                *s.settings.borrow_mut() = Some(new);
                slint::Timer::single_shot(Duration::from_secs(2), || {
                    if let Some(s) = state() {
                        s.ui.global::<Settings>().set_saved(false);
                    }
                });
            }
        },
    );
}

pub fn load(_: &Rc<State>) {
    attempt(
        |x| x.settings(),
        |s, x| {
            let n = &x.new_profile;
            s.ui.global::<Settings>().set_draft(Draft {
                xmx: n.xmx.as_str().into(),
                extra: n.game_extra.join(" ").into(),
                zb: at(&ZB_USES, &n.zb_usage.as_str()),
                policy: at(&POLICIES, &n.zb_policy.as_str()),
                import: n.import_game_mods,
            });
            *s.settings.borrow_mut() = Some(x);
            show(s);
        },
    );
    if let Some(s) = state() {
        let _ = s.source.idle(idle(&s));
        load_sizes(&s);
    }
}

pub fn load_sizes(_: &Rc<State>) {
    attempt(
        |x| x.folders(),
        |s, f| {
            let ui = s.ui.global::<Settings>();
            ui.set_game(f.game.unwrap_or_default().into());
            ui.set_profiles(f.profiles.into());
            ui.set_backups(f.backups.into());
            ui.set_backups_exist(f.backups_exists);
            ui.set_backups_size(texts::size(f.backups_bytes, &s.language()).into());
            ui.set_folders_read(true);
        },
    );
    attempt(
        |x| x.maintenance(),
        |s, m| {
            let ui = s.ui.global::<Settings>();
            let l = s.language();
            ui.set_pictures_size(texts::size(m.pictures_bytes, &l).into());
            ui.set_workshop_size(texts::size(m.workshop_bytes, &l).into());
            ui.set_logs_size(texts::size(m.logs_bytes, &l).into());
            ui.set_pictures_empty(m.pictures_bytes == 0);
            ui.set_workshop_empty(m.workshop_bytes == 0);
            ui.set_measured(true);
        },
    );
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Settings>();
    let theme = s.pref("tema");
    ui.set_theme(
        THEMES
            .iter()
            .position(|t| Some(*t) == theme.as_deref())
            .unwrap_or(0) as i32,
    );
    let dark = s.ui.global::<crate::Theme>().get_dark();
    let palettes = offered(s);
    let current = PALETTES[s.palette()];
    ui.set_palette(palettes.iter().position(|p| *p == current).unwrap_or(0) as i32);
    let swatch = |p: &&str| {
        let c = colors(p, dark);
        let (frame, ground, accent): (Color, Color, Color) = (c.shell, c.ground, c.accent);
        Swatch {
            name: s.t(&format!("palette.{p}")).into(),
            frame,
            ground,
            accent,
        }
    };
    ui.set_swatches(ModelRc::new(VecModel::from(
        palettes.iter().map(swatch).collect::<Vec<_>>(),
    )));
    ui.set_scale(scale(s));
    let motion = s.pref("motion");
    ui.set_motion(
        MOTIONS
            .iter()
            .position(|m| Some(*m) == motion.as_deref())
            .unwrap_or(0) as i32,
    );
    ui.set_numbers(list((1..=20).map(|n| n.to_string())));
    let time = |n: &u64| {
        let (key, n) = if *n < 60 {
            ("settings.seconds", n.to_string())
        } else {
            ("settings.minutes", (*n as f64 / 60.0).to_string())
        };
        s.fill(key, &[("n", &n)])
    };
    ui.set_idle_texts(list(idles(s).iter().map(time)));
    ui.set_idle(at(&idles(s), &idle(s)));
    ui.set_version(VERSION.into());
    ui.set_discord(DISCORD.into());
    ui.set_look_for_updates(s.pref("update-check").as_deref() != Some("off"));
    ui.set_star(!updates::star_is_off(s));
    ui.set_disclaimer_at_start(!disclaimer_hidden(s));
    if cfg!(target_os = "linux") {
        let names = [
            "distros",
            "steam_deck",
            "proton",
            "flatpak",
            "steam_closed",
            "minimize",
        ];
        ui.set_untested(list(names.map(|n| s.t(&format!("untested.{n}")))));
    }
    if let Some(x) = &*s.settings.borrow() {
        ui.set_window(at(&WINDOWS, &x.window_on_play));
        ui.set_integrity(x.integrity_check);
        ui.set_copies(x.save_copies);
        ui.set_ws_status(x.workshop_status);
        ui.set_keep(x.save_copies_keep.into());
        ui.set_update_mode(at(&UPDATES, &x.update_mode));
        ui.set_ready(true);
    }
}
