use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use pzmm_app::R;
use serde::de::DeserializeOwned;
use serde_json::Value;
use slint::ComponentHandle;

use crate::source::Source;
use crate::state::{self, State};
use crate::*;

pub struct Demo {
    answers: RwLock<HashMap<String, Value>>,
    pub now: i64,
}

impl Demo {
    pub fn read(name: &str) -> Demo {
        let path = format!("{}/demo/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut all: HashMap<String, Value> = serde_json::from_str(&text).expect(&path);
        let now = all
            .remove("now")
            .and_then(|v| v.as_i64())
            .expect("the demo's time");
        Demo {
            answers: RwLock::new(all.into_iter().map(|(k, v)| (same(&k), v)).collect()),
            now,
        }
    }

    pub fn answer<T: DeserializeOwned>(&self, command: &str, args: Value) -> R<T> {
        let key = format!("{command} {args}");
        let known = self.answers.read().unwrap().get(&key).cloned();
        if let Some(then) = known.as_ref().and_then(|v| v["then"].as_object()) {
            let then = then.iter().map(|(k, v)| (same(k), v.clone()));
            self.answers.write().unwrap().extend(then);
        }
        match known {
            Some(v) if v.get("never").is_some() => loop {
                std::thread::park();
            },
            Some(v) => match v.get("err") {
                Some(e) => Err(e.as_str().unwrap_or_default().into()),
                None => serde_json::from_value(v["ok"].clone()).map_err(|e| format!("{key}: {e}")),
            },
            None => match self.answers.read().unwrap().get(command) {
                Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("{command}: {e}")),
                None => serde_json::from_value(Value::Null)
                    .map_err(|_| format!("la demo no hace esto ({command})")),
            },
        }
    }
}

fn same(key: &str) -> String {
    match key.split_once(' ') {
        Some((command, args)) => {
            format!("{command} {}", serde_json::from_str::<Value>(args).unwrap())
        }
        None => key.into(),
    }
}

pub fn map_picture(path: &str) -> Option<Vec<u8>> {
    let (_, tile) = pzmm_app::maps_view::tile_request(path)?;
    let (level, x, y) = tile?;
    pzmm_core::maps::read_tile(arg("--gamemap")?.as_ref(), level, x, y)
}

pub fn arg(name: &str) -> Option<String> {
    let mut args = std::env::args().skip_while(|a| a != name);
    args.next()?;
    Some(args.next().unwrap_or_default())
}

fn shoot(s: &State, file: &str) {
    match s.ui.window().take_snapshot() {
        Ok(p) => std::fs::write(
            format!("{file}-{}x{}.rgba", p.width(), p.height()),
            p.as_bytes(),
        )
        .unwrap(),
        Err(e) => eprintln!("{e}"),
    }
}

fn act(mut steps: std::collections::VecDeque<String>, file: String) {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    let (Some(step), Some(s)) = (steps.pop_front(), state::state()) else {
        let _ = slint::quit_event_loop();
        return;
    };
    let (verb, rest) = step.split_once(' ').unwrap_or((&step, ""));
    let window = s.ui.window();
    let place = || {
        let (x, y) = rest.split_once(',').expect("X,Y");
        slint::LogicalPosition::new(x.parse().unwrap(), y.parse().unwrap())
    };
    let mut wait = 30;
    match verb {
        "move" => window.dispatch_event(WindowEvent::PointerMoved { position: place() }),
        "click" => {
            let (position, button) = (place(), PointerEventButton::Left);
            window.dispatch_event(WindowEvent::PointerMoved { position });
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        }
        "down" | "up" | "right" => {
            let (position, button) = (
                place(),
                if verb == "right" {
                    PointerEventButton::Right
                } else {
                    PointerEventButton::Left
                },
            );
            window.dispatch_event(WindowEvent::PointerMoved { position });
            if verb != "up" {
                window.dispatch_event(WindowEvent::PointerPressed { position, button });
            }
            if verb != "down" {
                window.dispatch_event(WindowEvent::PointerReleased { position, button });
            }
        }
        "selected" => println!("{}", slint::StyledText::page_text()),
        "key" => {
            let text: slint::SharedString = match rest {
                "tab" => Key::Tab.into(),
                "enter" => Key::Return.into(),
                "escape" => Key::Escape.into(),
                "down" => Key::DownArrow.into(),
                "up" => Key::UpArrow.into(),
                "pagedown" => Key::PageDown.into(),
                other => other.into(),
            };
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
        }
        "wait" => wait = rest.parse().unwrap(),
        "shot" => shoot(&s, &format!("{file}-{rest}")),
        _ => eprintln!("unknown step: {step}"),
    }
    slint::Timer::single_shot(Duration::from_millis(wait), move || act(steps, file));
}

fn when_ready(tries: u32) {
    slint::Timer::single_shot(Duration::from_millis(100), move || {
        let Some(s) = state::state() else { return };
        if !s.ui.global::<Profile>().get_ready() && tries > 0 {
            return when_ready(tries - 1);
        }
        slint::Timer::single_shot(Duration::from_millis(150), || {
            if let Some(s) = state::state() {
                pose(&s);
            }
        });
        let Some(file) = arg("--shot") else { return };
        let wait = arg("--wait").and_then(|n| n.parse().ok()).unwrap_or(1300);
        slint::Timer::single_shot(Duration::from_millis(wait + 150), move || {
            if let Some(steps) = arg("--do") {
                let steps = steps.split(';').map(|x| x.trim().to_string()).collect();
                return act(steps, file);
            }
            shoot(&s, &file);
            let _ = slint::quit_event_loop();
        });
    });
}

fn pose_map() {
    let Some(s) = state::state() else { return };
    let (maps, world) = (s.ui.global::<Maps>(), s.ui.global::<World>());
    if let Some(k) = arg("--mapsel") {
        maps.invoke_choose(k.into());
    }
    if let Some(q) = arg("--mapgo") {
        maps.set_query(q.into());
        maps.invoke_go();
    }
    if arg("--mapkeys").is_some() {
        slint::Timer::single_shot(std::time::Duration::from_millis(250), || {
            if let Some(s) = state::state() {
                s.ui.global::<World>().invoke_step(1, 0);
                s.ui.global::<World>().invoke_enter();
            }
        });
    }
    if arg("--mappreview").is_some() {
        ["cp6", "bunker"]
            .into_iter()
            .for_each(|k| maps.invoke_preview(k.into()));
        maps.set_layer_spawns(true);
        maps.invoke_layers_changed();
    }
    if arg("--mapfill").is_some() {
        maps.set_fill(0);
        maps.set_layer_towns(false);
        maps.invoke_layers_changed();
        (0..5).for_each(|_| world.invoke_zoom(1));
    }
    if let Some((x, y)) = arg("--maptip").and_then(|v| {
        v.split_once(',')
            .map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap()))
    }) {
        world.invoke_moved(x, y);
    }
}

fn pose(s: &std::rc::Rc<State>) {
    if let Some(id) = arg("--open") {
        profile::choose(s, &id);
    }
    if let Some(id) = arg("--sel") {
        profile::pick(s, Some(id));
    }
    if let (Some(n), Some(v)) = (arg("--mark").and_then(|n| n.parse().ok()), s.view()) {
        s.open.borrow_mut().marked = v
            .rows
            .iter()
            .skip(2)
            .take(n)
            .map(|r| r.id.clone())
            .collect();
        order::show(s);
    }
    let ui = s.ui.global::<Order>();
    if arg("--menu").is_some() {
        ui.set_menus(1);
    }
    if arg("--more").is_some() {
        ui.set_menus(2);
    }
    if arg("--add").is_some() {
        s.ui.global::<Add>().set_open(true);
    }
    if arg("--detail").is_some() {
        s.ui.global::<Profile>().set_show_detail(true);
    }
    if arg("--propose").is_some() {
        profile::propose(s, None);
    }
    if arg("--blocks").is_some() {
        s.ui.global::<Notices>().invoke_toggle_blocks();
    }
    if let Some(n) = arg("--filter").and_then(|n| n.parse().ok()) {
        s.ui.global::<Conflicts>().invoke_set_filter(n);
    }
    if arg("--cluster").is_some() {
        use slint::Model;
        let ui = s.ui.global::<Conflicts>();
        let first = ui.get_rows().iter().find(|r| r.kind == 2);
        if let Some(r) = first {
            ui.invoke_unfold(r.target);
        }
    }
    if let Some(n) = arg("--pick").and_then(|n| n.parse::<i32>().ok()) {
        (1..=n).for_each(|k| s.ui.global::<Library>().invoke_mark(k, false));
    }
    if let Some(q) = arg("--find") {
        s.ui.global::<Library>().set_search(q.as_str().into());
        s.ui.global::<Library>().invoke_changed();
        s.ui.global::<Saves>().set_search(q.as_str().into());
        s.ui.global::<Sand>().set_search(q.as_str().into());
        s.ui.global::<Sand>().invoke_changed();
        s.ui.global::<Log>().set_search(q.into());
        s.ui.global::<Log>().invoke_changed();
        s.ui.global::<Saves>().invoke_changed();
    }
    if arg("--create").is_some() {
        s.ui.global::<Home>().invoke_open_create();
    }
    if arg("--other").is_some() {
        use slint::Model;
        let tab = s.ui.global::<Home>().get_tabs().row_data(1);
        if let Some(t) = tab {
            s.ui.global::<Home>().invoke_pick(t.id);
        }
    }
    if let Some(k) = arg("--unfold").and_then(|k| k.parse().ok()) {
        s.ui.global::<Saves>().invoke_fold(k);
    }
    let log = s.ui.global::<Log>();
    if arg("--errors").is_some() {
        log.set_errors_view(true);
        log.set_show_warnings(arg("--warnings").is_some());
        log.invoke_changed();
        if arg("--issue").is_some() {
            log.invoke_toggle(0);
        }
    }
    if arg("--panel").is_some() {
        log.invoke_toggle_panel();
    }
    slint::Timer::single_shot(std::time::Duration::from_millis(150), pose_map);
    if let Some(what) = arg("--importing") {
        s.ui.global::<Home>().set_importing(true);
        let ini = "Mods=NeatUI;TrueActions\nWorkshopItems=3000000001;3000000002\nMap=Muldraugh, KY\nPassword=x";
        let s = s.clone();
        slint::Timer::single_shot(Duration::from_millis(100), move || {
            let ui = s.ui.global::<Import>();
            match what.as_str() {
                "ini" | "preview" => ui.invoke_write(ini.into()),
                "bad" => ui.invoke_write("hola".into()),
                _ => {}
            }
            if what == "preview" || what == "bad" {
                ui.set_text(if what == "bad" { "hola" } else { ini }.into());
                ui.invoke_submit();
            }
        });
    }
    for (option, what) in [("--offer", "panel"), ("--news", "news"), ("--star", "star")] {
        if arg(option).is_some() {
            updates::pose(s, what);
        }
    }
    if let Some(topic) = arg("--topic") {
        help::open(s, &topic);
        s.ui.global::<Help>().set_opened(arg("--opened").is_some());
    }
    if let Some(q) = arg("--query") {
        s.ui.global::<Help>().set_query(q.into());
        s.ui.global::<Help>().invoke_look();
    }
    let ws = s.ui.global::<Ws>();
    if let Some(v) = arg("--wsview") {
        ws.invoke_set_grid_view(v == "grid");
    }
    if arg("--wscol").is_some() {
        ws.invoke_pick_tab(true);
    }
    if arg("--wstags").is_some() {
        ws.set_menus(1);
    }
    if let Some(id) = arg("--wsitem") {
        slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
            if let Some(s) = state::state() {
                workshop::go_to(&s, &id);
            }
        });
    }
    let sand = s.ui.global::<Sand>();
    if let Some(p) = arg("--sbpage") {
        sand.invoke_open_page(p.into());
    }
    if arg("--changed").is_some() {
        sand.set_only_changed(true);
        sand.invoke_changed();
    }
    if arg("--set").is_some() {
        slint::Timer::single_shot(std::time::Duration::from_millis(300), || {
            if let Some(s) = state::state() {
                s.ui.global::<Sand>().invoke_toggle(1, false);
            }
        });
    }
    if arg("--copymenu").is_some() {
        sand.set_menus(1);
    }
    if let Some(done) = arg("--sbprogress").and_then(|n| n.parse().ok()) {
        sandbox::progress(
            s,
            Some(pzmm_app::SandboxProgress {
                stage: "mods",
                done,
                total: 10,
            }),
        );
    }
    if let Some(v) = arg("--view") {
        s.ui.global::<Perf>()
            .set_view(meter::VIEWS.iter().position(|x| *x == v).unwrap_or(0) as i32);
        s.ui.global::<Perf>().invoke_changed();
    }
    if arg("--confirm").is_some() {
        s.ui.global::<Buddy>().set_confirm(true);
    }
    if let Some(y) = arg("--scroll").and_then(|v| v.parse::<f32>().ok()) {
        slint::Timer::single_shot(Duration::from_millis(400), move || {
            if let Some(s) = state::state() {
                s.ui.global::<Conflicts>().set_top(-y);
                s.ui.global::<Exports>().set_top(-y);
                s.ui.global::<ProfileForm>().set_top(-y);
                s.ui.global::<Home>().set_top(-y);
                s.ui.global::<Saves>().set_top(-y);
                s.ui.global::<Sand>().set_top(-y);
            }
        });
    }
    if arg("--playing").is_some()
        && let Some(v) = s.view()
    {
        let session = serde_json::json!({"profile": v.id, "seconds": 95, "requested": 21, "loaded": 20, "loading": arg("--playing").as_deref() == Some("loading"), "finished": false, "code": null,
            "recent_lines": [], "integrity": null, "integrity_skipped": false, "diagnosis": null});
        s.open.borrow_mut().session = serde_json::from_value(session).ok();
        profile::show(s);
    }
    if arg("--ended").is_some()
        && let Some(v) = s.view()
    {
        let lines: Vec<_> = (1..=30)
            .map(|i| format!("ERROR: General f:{i}, t:179> java.lang.RuntimeException at demo {i}"))
            .collect();
        let session = serde_json::json!({"profile": v.id, "seconds": 95, "requested": 21, "loaded": 20, "loading": false, "finished": true, "code": 1,
            "recent_lines": lines, "integrity": null, "integrity_skipped": false, "diagnosis": null});
        s.open.borrow_mut().session = serde_json::from_value(session).ok();
        profile::show(s);
    }
}

pub fn asked() -> bool {
    arg("--demo").is_some()
}

pub fn run() -> Result<(), slint::PlatformError> {
    let ui = window()?;
    let mut prefs = pzmm_app::Preferences::default();
    for (option, key) in [
        ("--theme", "tema"),
        ("--palette", "palette"),
        ("--lang", "idioma"),
        ("--scale", "escala"),
        ("--manual", "orden-manual"),
    ] {
        if let Some(v) = arg(option) {
            prefs.insert(key.into(), v);
        }
    }
    let name = arg("--demo").filter(|n| !n.is_empty() && !n.starts_with('-'));
    let source = Source::Demo(Arc::new(Demo::read(name.as_deref().unwrap_or("default"))));
    let s = start(&ui, source, prefs);
    updates::start(&s, s.source.now() * 1000);
    match arg("--screen").as_deref() {
        Some("settings") => ui.global::<Shell>().set_screen(Screen::Settings),
        Some("disclaimer") => ui.global::<Shell>().set_disclaimer(true),
        Some("library") => ui.global::<Shell>().set_screen(Screen::Library),
        Some("saves") => ui.global::<Shell>().set_screen(Screen::Saves),
        Some("zb") => ui.global::<Shell>().set_screen(Screen::Zb),
        Some("help") => ui.global::<Shell>().set_screen(Screen::Help),
        Some("ws") => ui.global::<Shell>().set_screen(Screen::Workshop),
        Some("install") => ui.global::<Shell>().set_screen(Screen::Install),
        Some(tab) if tab != "home" => {
            ui.global::<Shell>().set_screen(Screen::Profile);
            ui.global::<Profile>().set_tab(match tab {
                "conflicts" => Tab::Conflicts,
                "export" => Tab::Export,
                "psettings" => Tab::Settings,
                "console" => Tab::Console,
                "perf" => Tab::Performance,
                "maps" => Tab::Maps,
                "sandbox" => Tab::Sandbox,
                _ => Tab::Order,
            });
        }
        _ => {}
    }
    ui.global::<Settings>()
        .set_changing(arg("--changing").is_some());
    settings::follow_scale(&s);
    place(&ui);
    ui.show()?;
    if let Some(y) = arg("--scroll").and_then(|v| v.parse::<f32>().ok()) {
        slint::Timer::single_shot(Duration::from_millis(700), move || {
            if let Some(s) = state::state() {
                s.ui.global::<Settings>().set_top(-y);
            }
        });
    }
    when_ready(60);
    slint::run_event_loop()?;
    State::stop();
    Ok(())
}

pub fn place(ui: &App) {
    if let Some((w, h)) = arg("--size").and_then(|v| {
        Some(v.split_once('x')?).map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap()))
    }) {
        ui.window().set_size(slint::LogicalSize::new(w, h));
    }
    if arg("--shot").is_some() {
        ui.window()
            .set_position(slint::PhysicalPosition::new(-4000, 0));
    }
    if let Some((x, y)) = arg("--at").and_then(|v| {
        v.split_once(',')
            .map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap()))
    }) {
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }
}
