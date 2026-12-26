use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub use pzmm_app::updates::{Phase, UpdateStatus};
use pzmm_core::app_settings::UpdateMode;
use pzmm_core::platform;
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Timer};

use crate::order::list;
use crate::sandbox;
use crate::state::{State, job, open_outside, state};
use crate::texts::{REPO, VERSION};
use crate::{News, NewsLine, NewsVersion, Screen, Settings, Shell, when};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Release {
    pub version: String,
    pub date: Option<String>,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Star {
    first_use: i64,
    good_sessions: u32,
    last_shown_for: Option<String>,
    off: bool,
}

#[derive(Clone, Default)]
enum Notes {
    #[default]
    Loading,
    Offline,
    Here(Vec<Release>),
}

#[derive(Default)]
struct Desk {
    status: UpdateStatus,
    panel: bool,
    notes_for: String,
    notes: Notes,
    whats_new: Option<(Option<String>, Notes)>,
    folded: Vec<String>,
    unfolded: Vec<String>,
    releases: Option<Vec<Release>>,
    releases_for: String,
    important_between: bool,
    unsaved: bool,
    retrying: bool,
    installing: bool,
    star_open: bool,
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::default();
    static NEXT: Timer = Timer::default();
}

fn parts(v: &str) -> (Vec<u32>, bool) {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = v.split_once('-').map_or((v, false), |(c, _)| (c, true));
    let number = |n: &str| {
        n.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or(0)
    };
    (core.split('.').map(number).collect(), pre)
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    let (a, b) = (parts(remote), parts(local));
    for i in 0..a.0.len().max(b.0.len()) {
        let (x, y) = (a.0.get(i).unwrap_or(&0), b.0.get(i).unwrap_or(&0));
        if x != y {
            return x > y;
        }
    }
    b.1 && !a.1
}

fn between(all: &[Release], from: &str, to: &str) -> Vec<Release> {
    let mut out: Vec<Release> = all
        .iter()
        .filter(|r| !parts(&r.version).1 && is_newer(&r.version, from) && !is_newer(&r.version, to))
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        if is_newer(&a.version, &b.version) {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    out
}

fn section(body: &str, heading: &str) -> String {
    let body = body.replace("\r\n", "\n");
    let from = body
        .lines()
        .skip_while(|l| l.trim() != format!("## {heading}"))
        .skip(1);
    from.take_while(|l| !l.starts_with("## "))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn notes_of(body: &str, language: &str) -> String {
    let order = if language == "en" {
        ["English", "Español", "Changes"]
    } else {
        ["Español", "English", "Changes"]
    };
    order
        .iter()
        .map(|h| section(body, h))
        .find(|t| !t.is_empty())
        .unwrap_or_default()
}

fn lines(body: &str, language: &str) -> Vec<NewsLine> {
    let kept = |l: &&str| !l.is_empty() && !l.starts_with("<!--");
    notes_of(body, language)
        .lines()
        .map(str::trim)
        .filter(kept)
        .map(|l| {
            l.strip_prefix("- ").or(l.strip_prefix("* ")).map_or(
                NewsLine {
                    item: false,
                    text: l.into(),
                },
                |t| NewsLine {
                    item: true,
                    text: t.into(),
                },
            )
        })
        .collect()
}

fn is_important(body: &str) -> bool {
    body.contains("<!-- pzmm: important -->")
}

fn release_url(version: &str) -> String {
    format!(
        "{REPO}/releases/tag/v{}",
        version.trim_start_matches(['v', 'V'])
    )
}

fn star_due(s: &Star, version: &str, now: i64) -> bool {
    !s.off
        && s.good_sessions >= 3
        && now - s.first_use >= 86_400_000
        && s.last_shown_for.as_deref() != Some(version)
}

fn star(s: &State) -> Star {
    s.pref("star-estado")
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_star(s: &State, x: &Star) {
    s.remember("star-estado", serde_json::to_string(x).ok().as_deref());
}

pub fn star_is_off(s: &State) -> bool {
    star(s).off
}

pub fn set_star_off(s: &Rc<State>, off: bool) {
    if off {
        DESK.with_borrow_mut(|d| d.star_open = false);
    }
    save_star(s, &Star { off, ..star(s) });
    show(s);
}

pub fn good_session(s: &State) {
    let x = star(s);
    save_star(
        s,
        &Star {
            good_sessions: x.good_sessions + 1,
            ..x
        },
    );
}

fn releases(
    s: &Rc<State>,
    version: &str,
    then: impl FnOnce(&Rc<State>, Option<Vec<Release>>) + Send + 'static,
) {
    let known = DESK.with_borrow(|d| {
        d.releases
            .clone()
            .filter(|all| all.iter().any(|r| r.version == version) || d.releases_for == version)
    });
    if known.is_some() {
        return then(s, known);
    }
    let version = version.to_string();
    job(
        |x| x.releases(),
        move |s, r| {
            let got = r.ok();
            if let Some(all) = &got {
                DESK.with_borrow_mut(|d| {
                    (d.releases, d.releases_for) = (Some(all.clone()), version)
                });
            }
            then(s, got);
        },
    );
}

pub fn fetch_releases() -> Result<Vec<Release>, String> {
    #[derive(Deserialize)]
    struct One {
        tag_name: Option<String>,
        published_at: Option<String>,
        body: Option<String>,
        #[serde(default)]
        draft: bool,
    }
    let bytes = platform::https_get(
        "https://api.github.com/repos/Ledezma28-1/pz-mod-launcher/releases?per_page=30",
        4 << 20,
    )?;
    let all: Vec<One> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    Ok(all
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            Some(Release {
                version: r.tag_name?.trim_start_matches(['v', 'V']).into(),
                date: r.published_at,
                body: r.body.unwrap_or_default(),
            })
        })
        .collect())
}

pub fn receive(s: &Rc<State>, status: UpdateStatus) {
    DESK.with_borrow_mut(|d| d.status = status);
    show(s);
}

pub fn refresh(_: &Rc<State>) {
    job(
        |x| x.update_status(),
        |s, r| {
            if let Ok(x) = r {
                receive(s, x);
            }
        },
    );
}

pub fn check(_: &Rc<State>, manual: bool) {
    job(
        move |x| x.update_check(manual),
        move |s, r| {
            let failed = match r {
                Ok(x) => {
                    let failed = x.phase == Phase::Failed;
                    let version = x.version.clone();
                    receive(s, x);
                    match version {
                        Some(v) => releases(s, &v.clone(), move |s, all| {
                            let marked = all.is_some_and(|all| {
                                between(&all, VERSION, &v)
                                    .iter()
                                    .any(|r| is_important(&r.body))
                            });
                            DESK.with_borrow_mut(|d| d.important_between = marked);
                            show(s);
                        }),
                        None if manual => s.notify(s.t("update.latest")),
                        None => {}
                    }
                    failed
                }
                Err(e) => {
                    if manual {
                        s.fail_with("update.error", &e);
                    }
                    true
                }
            };
            if asks(s) {
                look_in(Duration::from_secs(if failed { 6 } else { 24 } * 3600));
            }
        },
    );
}

fn asks(s: &State) -> bool {
    s.pref("update-check").as_deref() != Some("off")
}

fn look_in(time: Duration) {
    NEXT.with(|t| {
        t.start(slint::TimerMode::SingleShot, time, || {
            if let Some(s) = state() {
                check(&s, false);
            }
        })
    });
}

pub fn set_asks(s: &Rc<State>, on: bool) {
    s.remember("update-check", Some(if on { "on" } else { "off" }));
    if on {
        check(s, false);
    } else {
        NEXT.with(Timer::stop);
    }
}

pub fn start(s: &Rc<State>, now: i64) {
    refresh(s);
    if asks(s) {
        look_in(Duration::from_secs(if s.is_demo() { 0 } else { 60 }));
    }
    let x = star(s);
    if x.first_use == 0 {
        save_star(
            s,
            &Star {
                first_use: now,
                ..x
            },
        );
    }
    let seen = s.pref("seen-version");
    let had_webview = !s.is_demo() && pzmm_app::had_webview();
    if let Some(from) = news_since(seen.clone(), had_webview) {
        whats_new(s, from);
    }
    if had_webview && seen.as_deref() == Some(VERSION) {
        std::thread::spawn(pzmm_app::remove_what_the_webview_left);
    }
    s.remember("seen-version", Some(VERSION));
}

fn news_since(seen: Option<String>, had_webview: bool) -> Option<Option<String>> {
    match seen {
        Some(v) => is_newer(VERSION, &v).then_some(Some(v)),
        None => had_webview.then_some(None),
    }
}

pub fn whats_new(s: &Rc<State>, from: Option<String>) {
    DESK.with_borrow_mut(|d| {
        d.whats_new = Some((from.clone(), Notes::Loading));
        d.folded.clear();
        d.panel = false;
    });
    show(s);
    releases(s, VERSION, move |s, all| {
        let notes = all.map_or(Notes::Offline, |all| {
            Notes::Here(match &from {
                Some(from) => between(&all, from, VERSION),
                None => all.into_iter().filter(|r| r.version == VERSION).collect(),
            })
        });
        DESK.with_borrow_mut(|d| {
            if let Some(w) = d.whats_new.as_mut().filter(|w| w.0 == from) {
                w.1 = notes;
            }
        });
        show(s);
    });
}

pub fn open_panel(s: &Rc<State>) {
    s.ui.global::<Shell>().set_screen(Screen::Home);
    let new = DESK.with_borrow_mut(|d| {
        d.panel = true;
        d.unsaved = false;
        let v = d.status.version.clone().filter(|v| *v != d.notes_for)?;
        d.notes_for = v.clone();
        d.notes = Notes::Loading;
        d.unfolded.clear();
        Some(v)
    });
    show(s);
    if let Some(v) = new {
        refresh(s);
        releases(s, &v.clone(), move |s, all| {
            DESK.with_borrow_mut(|d| {
                d.notes = all.map_or(Notes::Offline, |all| {
                    Notes::Here(between(&all, VERSION, &v))
                })
            });
            show(s);
        });
    }
}

fn may_close(s: &Rc<State>) -> bool {
    let ask = DESK.with_borrow_mut(|d| {
        d.unsaved = !d.unsaved && sandbox::has_unsaved();
        d.unsaved
    });
    show(s);
    !ask
}

fn install(_: &Rc<State>, look: bool) {
    if DESK.with_borrow_mut(|d| std::mem::replace(&mut d.installing, true)) {
        return;
    }
    job(
        move |x| {
            if look {
                x.update_check(true).and_then(|_| x.update_install())
            } else {
                x.update_install()
            }
        },
        |s, r| {
            DESK.with_borrow_mut(|d| (d.retrying, d.installing) = (false, false));
            if let Err(e) = r {
                s.fail_with("update.install_error", &e);
            }
            show(s);
        },
    );
}

fn important(d: &Desk) -> bool {
    d.status.important || d.important_between
}

fn offer(s: &State, d: &Desk) -> Option<String> {
    let v = d
        .status
        .version
        .clone()
        .filter(|_| d.status.phase != Phase::None)?;
    (important(d) || s.pref("update-dismissed").as_deref() != Some(&v)).then_some(v)
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<News>();
    let l = s.language();
    let mut shown = false;
    DESK.with_borrow_mut(|d| {
        let offered = offer(s, d);
        let shell = s.ui.global::<Shell>();
        let percent = match &d.status.phase {
            Phase::Downloading {
                done,
                total: Some(t),
            } if *t > 0 => Some((*done as f64 / *t as f64 * 100.0).round().min(100.0)),
            _ => None,
        };
        shell.set_update(
            offered
                .as_ref()
                .map(|v| match percent {
                    Some(p) => s.fill(
                        "update.sidebar_downloading",
                        &[("v", v), ("p", &p.to_string())],
                    ),
                    None => s.fill("update.sidebar", &[("v", v)]),
                })
                .unwrap_or_default()
                .into(),
        );
        shell.set_update_important(important(d));
        s.ui.global::<Settings>().set_offer(
            d.status
                .version
                .as_ref()
                .map(|v| s.fill("update.sidebar", &[("v", v)]))
                .unwrap_or_default()
                .into(),
        );

        let failed = d.status.failed_install.clone();
        let game = d.status.reason.as_deref() == Some("game_open");
        ui.set_unsaved(d.unsaved);
        ui.set_game_open(game);
        ui.set_retrying(d.retrying);
        ui.set_important(important(d));
        if let Some(v) = failed.filter(|_| !d.panel) {
            ui.set_kind(1);
            ui.set_title(
                s.fill("update.not_installed", &[("v", &v), ("a", VERSION)])
                    .into(),
            );
        } else if let Some(v) = d.status.version.clone().filter(|_| d.panel) {
            let ready = d.status.phase == Phase::Ready;
            let down = matches!(d.status.phase, Phase::Downloading { .. });
            ui.set_kind(2);
            ui.set_title(
                s.fill(
                    if ready {
                        "update.panel.ready"
                    } else if down {
                        "update.panel.downloading"
                    } else {
                        "update.panel.available"
                    },
                    &[("v", &v)],
                )
                .into(),
            );
            ui.set_versions(
                s.fill("update.panel.versions", &[("a", VERSION), ("b", &v)])
                    .into(),
            );
            ui.set_downloading(down);
            ui.set_percent(percent.unwrap_or(30.0) as f32);
            ui.set_ready(ready);
            ui.set_said(
                if d.status.phase == Phase::Failed {
                    s.fill("update.panel.failed", &[("v", &v)])
                } else {
                    String::new()
                }
                .into(),
            );
            let page = d
                .status
                .reason
                .as_deref()
                .filter(|r| matches!(*r, "not_appimage" | "dev_build"));
            ui.set_page(page.is_some());
            let auto = ready
                && s.settings
                    .borrow()
                    .as_ref()
                    .is_none_or(|x| x.update_mode == UpdateMode::Instalar);
            ui.set_hint(
                match page {
                    Some(r) => s.t(&format!("update.panel.reason.{r}")),
                    None if game => s.t("update.panel.reason.game_open"),
                    None if auto => s.t("update.panel.auto_hint"),
                    None => String::new(),
                }
                .into(),
            );
            let open = |i: usize, v: &str| (i == 0) != d.unfolded.iter().any(|x| x == v);
            put_notes(s, &d.notes, open, &l);
        } else if let Some((from, notes)) = &d.whats_new {
            ui.set_kind(3);
            ui.set_title(
                from.as_ref()
                    .map_or_else(
                        || s.t("settings.whats_new"),
                        |a| s.fill("whatsnew.title", &[("a", a), ("b", VERSION)]),
                    )
                    .into(),
            );
            put_notes(s, notes, |_, v| !d.folded.iter().any(|x| x == v), &l);
        } else if !star(s).off
            && offered.is_none()
            && (d.star_open || star_due(&star(s), VERSION, s.source.now() * 1000))
        {
            ui.set_kind(4);
            shown = !d.star_open;
        } else {
            ui.set_kind(0);
        }
    });
    if shown && s.ui.global::<Shell>().get_screen() == Screen::Home {
        DESK.with_borrow_mut(|d| d.star_open = true);
        save_star(
            s,
            &Star {
                last_shown_for: Some(VERSION.into()),
                ..star(s)
            },
        );
    }
}

fn put_notes(s: &State, notes: &Notes, open: impl Fn(usize, &str) -> bool, l: &str) {
    let ui = s.ui.global::<News>();
    let (state, all) = match notes {
        Notes::Loading => (0, &[][..]),
        Notes::Offline => (1, &[][..]),
        Notes::Here(all) if all.is_empty() => (2, &[][..]),
        Notes::Here(all) => (3, &all[..]),
    };
    ui.set_notes_state(state);
    let rows = all.iter().enumerate().map(|(i, r)| NewsVersion {
        version: r.version.as_str().into(),
        date: r
            .date
            .as_deref()
            .and_then(|d| when::short_day(d, l))
            .unwrap_or_default()
            .into(),
        open: open(i, &r.version),
        lines: list(lines(&r.body, l)),
    });
    ui.set_notes(list(rows.collect()));
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<News>();
    let go = |s: &State, url: &str| {
        if let Err(e) = open_outside(url) {
            s.fail(&e);
        }
    };
    on!(ui, on_open_panel, |s| open_panel(&s));
    on!(ui, on_install, |s| if may_close(&s) {
        install(&s, false);
    });
    on!(ui, on_retry, |s| if may_close(&s) {
        DESK.with_borrow_mut(|d| d.retrying = true);
        show(&s);
        install(&s, DESK.with_borrow(|d| d.status.version.is_none()));
    });
    on!(ui, on_later, |s| {
        DESK.with_borrow_mut(|d| d.panel = false);
        show(&s);
    });
    on!(ui, on_dismiss, |s| {
        let v = DESK.with_borrow_mut(|d| {
            d.panel = false;
            d.status.version.clone()
        });
        s.remember("update-dismissed", v.as_deref());
        show(&s);
    });
    on!(ui, on_understood, |s| {
        DESK.with_borrow_mut(|d| d.whats_new = None);
        show(&s);
    });
    on!(ui, on_fold, |s, v| {
        DESK.with_borrow_mut(|d| {
            let of = if d.panel {
                &mut d.unfolded
            } else {
                &mut d.folded
            };
            if of.iter().any(|x| *x == v.as_str()) {
                of.retain(|x| *x != v.as_str());
            } else {
                of.push(v.to_string());
            }
        });
        show(&s);
    });
    on!(ui, on_open_page, |s, v| {
        let to = match v.as_str() {
            "" => format!("{REPO}/releases"),
            "update" => DESK.with_borrow(|d| {
                release_url(
                    d.status
                        .version
                        .as_deref()
                        .or(d.status.failed_install.as_deref())
                        .unwrap_or(VERSION),
                )
            }),
            v => release_url(v),
        };
        go(&s, &to);
    });
    on!(ui, on_star, |s, give| {
        if give {
            go(&s, REPO);
        }
        set_star_off(&s, true);
    });
}

#[cfg(feature = "demo")]
pub fn pose(s: &Rc<State>, what: &str) {
    match what {
        "news" => whats_new(s, Some("0.6.0".into())),
        "panel" => open_panel(s),
        "star" => {
            save_star(
                s,
                &Star {
                    good_sessions: 3,
                    ..Star::default()
                },
            );
            show(s);
        }
        _ => {}
    }
}
