use std::rc::Rc;

use base64::Engine;
use pzmm_app::{ProfileSummary, R};
use slint::{ComponentHandle, Image, ModelRc, VecModel};

use crate::state::{State, attempt, job, open_outside, state};
use crate::{
    Account, ProfileEntry, Screen, Shell, Tr, bisect, console, help, home, install, library,
    profile, saves, settings, steam, texts, updates, when, zb,
};

pub fn connect(s: &Rc<State>) {
    let shell = s.ui.global::<Shell>();
    shell.on_create(|name| {
        let name = name.trim().to_string();
        if !name.is_empty() {
            attempt(
                move |x| x.create(name, false),
                |s, p| load_profiles(s, Some(p.id)),
            );
        }
    });
    shell.on_open_profile(|id| {
        if let Some(s) = state() {
            profile::choose(&s, &id);
        }
    });
    shell.on_open_account(|| {
        job(
            |x| x.account(),
            |s, a| {
                if let Some(Err(e)) = a.ok().flatten().map(|a| {
                    open_outside(&format!(
                        "https://steamcommunity.com/profiles/{}",
                        a.steamid
                    ))
                }) {
                    s.fail(&e);
                }
            },
        );
    });
    shell.on_look_again(|| {
        if let Some(s) = state() {
            load(&s);
        }
    });
    shell.on_use_folder(|path| {
        let Some(s) = state().filter(|_| !path.trim().is_empty()) else {
            return;
        };
        match s.source.choose_game(path.trim().to_string()) {
            Ok(()) => load(&s),
            Err(e) => {
                s.ui.global::<Shell>()
                    .set_no_game(texts::error(&e, &s.language()).into())
            }
        }
    });
    shell.on_coffee(|| {
        if let (Some(s), Err(e)) = (state(), open_outside("https://buymeacoffee.com/ledezzma")) {
            s.fail(&e);
        }
    });
    shell.on_set_language(|i| {
        if let Some(s) = state() {
            let language = if i == 1 { "en" } else { "es" };
            s.remember("idioma", Some(language));
            s.ui.global::<Tr>().set_language(language.into());
            show(&s);
            settings::show(&s);
        }
    });
    shell.on_close_disclaimer(|hide| {
        if let Some(s) = state() {
            s.ui.global::<Shell>().set_disclaimer(false);
            if hide {
                settings::disclaimer_at_start(&s, false);
            }
        }
    });
}

pub fn load(s: &Rc<State>) {
    let shell = s.ui.global::<Shell>();
    shell.set_searching(s.environment.borrow().is_none());
    shell.set_no_game("".into());
    job(
        |x| Ok((x.environment()?, x.profiles()?)),
        |s, r: R<_>| {
            let shell = s.ui.global::<Shell>();
            shell.set_searching(false);
            let (environment, (profiles, broken)) = match r {
                Ok(v) => v,
                Err(e) => return shell.set_no_game(texts::error(&e, &s.language()).into()),
            };
            *s.environment.borrow_mut() = Some(environment);
            home::UNREADABLE.set(broken);
            receive_profiles(s, profiles, None);
            show(s);
            zb::resume(s);
            bisect::load(s);
            zb::after_change(s);
        },
    );
    load_account(s);
    steam::preload(s);
}

pub fn load_environment(_: &Rc<State>) {
    job(
        |x| x.environment(),
        |s, r| {
            if let Ok(e) = r {
                *s.environment.borrow_mut() = Some(e);
                show(s);
                zb::after_change(s);
                install::show(s);
            }
        },
    );
}

pub fn created(s: &Rc<State>, p: pzmm_app::ProfileSummary, import: bool) {
    if import && p.total == 0 {
        s.notify(s.t("profile.nothing_to_import"));
    }
    load_profiles(s, Some(p.id));
}

pub fn load_profiles(_: &Rc<State>, open: Option<String>) {
    attempt(
        |x| x.profiles(),
        |s, (profiles, broken)| {
            home::UNREADABLE.set(broken);
            receive_profiles(s, profiles, open);
        },
    );
}

fn receive_profiles(s: &Rc<State>, profiles: Vec<ProfileSummary>, open: Option<String>) {
    let now = s
        .open
        .borrow()
        .id
        .clone()
        .filter(|id| profiles.iter().any(|p| p.id == *id));
    let last = profiles
        .iter()
        .rev()
        .max_by_key(|p| p.last_use.unwrap_or(0))
        .map(|p| p.id.clone());
    *s.profiles.borrow_mut() = profiles;
    s.loaded.set(true);
    show_profiles(s);
    home::follow(s);
    if let Some(id) = open {
        profile::choose(s, &id);
    } else if now.is_none()
        && let Some(id) = last
    {
        profile::select(s, &id);
    }
    profile::header(s);
}

pub fn load_account(_: &Rc<State>) {
    job(
        |x| x.account(),
        |s, a| {
            let l = s.language();
            let account = a.ok().flatten().map_or_else(Account::default, |a| {
                let name = if a.name.is_empty() {
                    a.steamid.clone()
                } else {
                    a.name.clone()
                };
                Account {
                    shown: true,
                    initial: name
                        .trim()
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default()
                        .into(),
                    name: name.into(),
                    hours: a
                        .minutes
                        .map(|m| {
                            s.fill(
                                "steam.hours_pz",
                                &[("h", &when::thousands((m as f64 / 60.0).round() as u64, &l))],
                            )
                        })
                        .unwrap_or_default()
                        .into(),
                    last: a
                        .last_played
                        .map(|t| {
                            s.fill(
                                "steam.last_played",
                                &[("c", &when::ago(Some(t), s.source.now(), &l))],
                            )
                        })
                        .unwrap_or_default()
                        .into(),
                    picture: a.avatar.as_deref().and_then(picture).unwrap_or_default(),
                }
            });
            s.ui.global::<Shell>().set_account(account);
        },
    );
}

pub fn picture(data: &str) -> Option<Image> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.split_once(',')?.1)
        .ok()?;
    Image::load_from_data(&bytes, None).ok()
}

pub fn show(s: &Rc<State>) {
    let shell = s.ui.global::<Shell>();
    if let Some(e) = &*s.environment.borrow() {
        let game = if e.game.version.is_empty() {
            "?"
        } else {
            &e.game.version
        };
        let zb =
            e.zb.in_game
                .as_ref()
                .map(|z| format!("\u{a0}· ZB {z}"))
                .unwrap_or_default();
        shell.set_version(format!("PZ {game}{zb}").into());
        shell.set_game_version(e.game.version_text.as_str().into());
        shell.set_version_tip(if e.game.version.is_empty() {
            s.t("nav.version_unknown").into()
        } else {
            e.game.folder.as_str().into()
        });
        let warning = e.zb.warning.as_deref().unwrap_or_default();
        shell.set_zb_warning(texts::error(warning, &s.language()).into());
    }
    show_profiles(s);
    load_account(s);
    profile::show(s);
    home::follow(s);
    console::show(s);
    saves::show(s);
    zb::show(s);
    install::show(s);
    help::show(s);
    updates::show(s);
}

pub fn show_profiles(s: &State) {
    let profiles: Vec<_> = s
        .profiles
        .borrow()
        .iter()
        .map(|p| ProfileEntry {
            id: p.id.as_str().into(),
            name: p.name.as_str().into(),
            active: p.active.to_string().into(),
        })
        .collect();
    s.ui.global::<Shell>()
        .set_profiles(ModelRc::new(VecModel::from(profiles)));
    if s.ui.global::<Shell>().get_screen() == Screen::Library {
        library::target(s);
    }
}
