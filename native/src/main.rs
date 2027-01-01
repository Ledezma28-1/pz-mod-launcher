#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

macro_rules! on {
    ($ui:ident, $name:ident, |$s:ident $(, $a:ident)*| $body:expr) => {
        $ui.$name(move |$($a),*| { if let Some($s) = $crate::state::state() { $body; } })
    };
}

mod bbcode;
mod bisect;
mod clipboard;
mod conflicts;
mod console;
#[cfg(feature = "demo")]
mod demo;
mod details;
mod export;
mod gifs;
mod groups;
mod help;
mod home;
mod images;
mod importing;
mod install;
mod library;
mod map_view;
mod maps;
mod meter;
mod names;
mod notices;
mod order;
mod palettes;
mod profile;
mod profile_settings;
mod sandbox;
mod saves;
mod settings;
mod shell;
mod source;
mod state;
mod steam;
mod subscribe;
mod texts;
mod theme;
mod typed;
mod updater;
mod updates;
mod when;
mod words;
mod workshop;
mod zb;

use std::rc::Rc;

use pzmm_app::logging;
use source::Source;
use state::State;

fn resources(program: &std::path::Path) -> Option<std::path::PathBuf> {
    let lib = program.parent()?.join("lib").join(pzmm_app::TITLE);
    Some(if lib.is_dir() { lib } else { program.into() })
}

fn main() -> Result<(), slint::PlatformError> {
    logging::watch_panics();
    #[cfg(feature = "demo")]
    if demo::asked() {
        return demo::run();
    }
    #[cfg(feature = "demo")]
    if std::env::var_os("PZMM_REAL").is_none() {
        eprintln!("use --demo <data>, or PZMM_REAL=1 with test folders");
        std::process::exit(2);
    }
    let Some(_lock) = pzmm_app::only_copy() else {
        logging::info("already open: showing that window");
        return Ok(());
    };
    logging::info(&format!("PZ Mod Manager {} starting", texts::VERSION));
    let ui = window()?;
    let resources = std::env::current_exe()
        .ok()
        .and_then(|p| resources(p.parent()?));
    let app = pzmm_app::App::new(pzmm_app::load_settings(), resources, |event| {
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(s) = state::state() {
                profile::receive(&s, event);
            }
        });
    });
    let s = start(&ui, Source::App(app.clone()), pzmm_app::preferences_read());
    ui.global::<Shell>()
        .set_disclaimer(!settings::disclaimer_hidden(&s));
    updater::start();
    let closing = app.clone();
    ui.window().on_close_requested(move || {
        if !sandbox::may_close() {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        updater::close(&closing);
        slint::CloseRequestResponse::HideWindow
    });
    app.start();
    subscribe::add_downloaded(&s, None);
    if !pzmm_core::platform::can_download() {
        s.fail("para usar la red hace falta curl o wget");
    }
    updates::start(&s, s.source.now() * 1000);
    settings::follow_scale(&s);
    #[cfg(feature = "demo")]
    demo::place(&ui);
    ui.show()?;
    slint::run_event_loop()?;
    State::stop();
    Ok(())
}

fn window() -> Result<App, slint::PlatformError> {
    if std::env::var_os("SLINT_BACKEND").is_none() {
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("skia-software".into())
            .select()?;
    }
    let _ = slint::set_xdg_app_id("pz-mod-manager");
    App::new()
}

fn start(ui: &App, source: Source, prefs: pzmm_app::Preferences) -> Rc<State> {
    let s = State::start(ui.clone_strong(), source, prefs);
    let tr = ui.global::<Tr>();
    tr.on_look(|key, language| texts::text(&key, &language).into());
    tr.on_look_with(|key, value, language| texts::fill(&key, &language, &[("n", &value)]).into());
    let language = s.pref("idioma").filter(|l| l == "es" || l == "en");
    tr.set_language(
        language
            .unwrap_or_else(|| {
                if pzmm_core::platform::speaks_spanish() {
                    "es"
                } else {
                    "en"
                }
                .into()
            })
            .into(),
    );
    if !cfg!(windows) {
        ui.invoke_use_system_fonts();
    }
    ui.global::<Theme>().set_moves(settings::moves(&s));
    ui.on_system_dark_changed(|| {
        if let Some(s) = state::state() {
            s.paint();
            settings::show(&s);
        }
    });
    s.paint();
    ui.global::<Keyed>().on_typed(typed::option);
    shell::connect(&s);
    settings::connect(&s);
    profile::connect(&s);
    order::connect(&s);
    notices::connect(&s);
    details::connect(&s);
    conflicts::connect(&s);
    library::connect(&s);
    home::connect(&s);
    console::connect(&s);
    bisect::connect(&s);
    meter::connect(&s);
    sandbox::connect(&s);
    maps::connect(&s);
    workshop::connect(&s);
    help::connect(&s);
    importing::connect(&s);
    updates::connect(&s);
    gifs::connect(&s.ui);
    saves::connect(&s);
    zb::connect(&s);
    install::connect(&s);
    export::connect(&s);
    profile_settings::connect(&s);
    settings::show(&s);
    shell::load(&s);
    settings::load(&s);
    s
}
