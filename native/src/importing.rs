use std::io::Read;
use std::rc::Rc;

use pzmm_core::platform;
use slint::ComponentHandle;

use crate::state::{Action, State, attempt, job};
use crate::{Home, Import, Profile, Tab, profile, shell, subscribe, texts};

const MAX_INI: u64 = 1024 * 1024;

fn is_shared(text: &str, file: &str) -> bool {
    let file = file.to_ascii_lowercase();
    file.ends_with(".pzprofile")
        || file.ends_with(".json")
        || text
            .trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
            .starts_with('{')
}

fn blank_unused(text: &str) -> String {
    if is_shared(text, "") {
        return text.into();
    }
    let kept = |line: &str| {
        ["Mods", "WorkshopItems", "Map", "PublicName"]
            .iter()
            .any(|k| {
                line.trim_start()
                    .strip_prefix(k)
                    .is_some_and(|r| r.starts_with('='))
            })
    };
    text.split_inclusive('\n')
        .map(|l| {
            let line = l.trim_end_matches(['\r', '\n']);
            let end = &l[line.len()..];
            match line.find('=').filter(|_| !kept(line)) {
                Some(i) => format!("{}{end}", &line[..=i]),
                None => l.to_string(),
            }
        })
        .collect()
}

fn failed(s: &State, e: &str) {
    s.ui.global::<Import>()
        .set_error(texts::error(e, &s.language()).into());
}

pub fn close(s: &State) {
    s.ui.global::<Home>().set_importing(false);
}

fn open(s: &State) {
    let ui = s.ui.global::<Import>();
    ui.set_text("".into());
    ui.set_name("".into());
    ui.set_error("".into());
    ui.set_previewed(false);
    ui.set_busy(false);
}

pub fn read(s: &Rc<State>, text: String, file: Option<String>) {
    let ui = s.ui.global::<Import>();
    ui.set_error("".into());
    ui.set_busy(true);
    if is_shared(&text, file.as_deref().unwrap_or_default()) {
        return shared(s, text);
    }
    let stem = file.map(|f| f.rsplit_once('.').map_or(f.clone(), |(a, _)| a.to_string()));
    let kept = blank_unused(&text);
    job(
        move |x| x.server_preview(text, stem),
        move |s, r| {
            let ui = s.ui.global::<Import>();
            ui.set_busy(false);
            let p = match r {
                Ok(p) => p,
                Err(e) => return failed(s, &e),
            };
            ui.set_text(kept.into());
            ui.set_name(
                if p.name.is_empty() {
                    s.t("import.default_name")
                } else {
                    p.name
                }
                .into(),
            );
            let mut facts = vec![
                s.count("import.mods", p.mods),
                s.count("import.installed", p.installed),
                s.count("import.maps", p.maps),
            ];
            if p.missing_items > 0 {
                facts.push(s.count("import.missing", p.missing_items));
            }
            ui.set_facts(facts.join(" · ").into());
            ui.set_skipped(
                if p.skipped > 0 {
                    s.count("import.skipped", p.skipped)
                } else {
                    String::new()
                }
                .into(),
            );
            ui.set_previewed(true);
        },
    );
}

fn shared(_: &Rc<State>, text: String) {
    job(
        move |x| x.import_profile(text),
        |s, r| {
            s.ui.global::<Import>().set_busy(false);
            let r = match r {
                Ok(r) => r,
                Err(e) => return s.fail(&e),
            };
            close(s);
            let ignored = if r.ignored.is_empty() {
                String::new()
            } else {
                format!(
                    "{} ",
                    s.fill("share.ignored", &[("a", &r.ignored.join(" "))])
                )
            };
            let (id, bad) = (r.profile.id.clone(), !r.ignored.is_empty());
            if r.missing.is_empty() {
                s.tell(
                    ignored + &s.fill("share.imported", &[("p", &r.profile.name)]),
                    bad,
                    None,
                    None,
                );
            } else {
                let (ids, to) = (r.missing.clone(), id.clone());
                let act: Action = Box::new(move |s| {
                    subscribe::subscribe(s, ids.clone(), Some(to.clone()), |_, _| (), |_, _| ())
                });
                s.tell(
                    ignored + &s.count("share.missing_many", r.missing.len()),
                    bad,
                    None,
                    Some((s.t("ws.subscribe"), act)),
                );
            }
            shell::load_profiles(s, Some(id));
        },
    );
}

fn create(s: &Rc<State>) {
    let ui = s.ui.global::<Import>();
    let written = ui.get_name().trim().to_string();
    let name = if written.is_empty() {
        s.t("import.default_name")
    } else {
        written
    };
    let text = ui.get_text().to_string();
    ui.set_busy(true);
    job(
        move |x| x.server_import(text, name),
        |s, r| {
            s.ui.global::<Import>().set_busy(false);
            match r {
                Ok(p) => {
                    close(s);
                    s.notify(s.fill("share.imported", &[("p", &p.name)]));
                    shell::load_profiles(s, Some(p.id));
                    s.ui.global::<Profile>().set_tab(Tab::Order);
                    profile::tab(s, false);
                }
                Err(e) => failed(s, &e),
            }
        },
    );
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Import>();
    on!(ui, on_opened, |s| open(&s));
    on!(ui, on_close, |s| close(&s));
    on!(ui, on_write, |s, text| s
        .ui
        .global::<Import>()
        .set_text(blank_unused(&text).into()));
    on!(ui, on_choose, |s| {
        let title = s.t("share.import");
        attempt(
            move |_| {
                let Some(path) = platform::pick_file(&title, &["pzprofile", "json", "ini"])? else {
                    return Ok(None);
                };
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let most = if is_shared("", &name) {
                    u64::MAX
                } else {
                    MAX_INI + 1
                };
                let mut bytes = Vec::new();
                std::fs::File::open(&path)
                    .and_then(|f| f.take(most).read_to_end(&mut bytes))
                    .map_err(|e| e.to_string())?;
                Ok(Some((String::from_utf8_lossy(&bytes).into_owned(), name)))
            },
            |s, chosen| {
                if let Some((text, name)) = chosen {
                    read(s, text, Some(name));
                }
            },
        );
    });
    on!(ui, on_submit, |s| {
        let ui = s.ui.global::<Import>();
        if ui.get_busy() {
        } else if ui.get_previewed() {
            create(&s);
        } else {
            read(&s, ui.get_text().into(), None);
        }
    });
}
