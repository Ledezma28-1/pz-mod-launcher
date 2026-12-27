use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use pzmm_app::{R, SandboxProgress, SandboxSchema, SandboxValues};
use pzmm_core::sandbox::{Kind, UiOption, UiPage, Value};
use slint::{ComponentHandle, Model};

use crate::order::{list, renew};
use crate::state::{State, attempt, job, state};
use crate::{Profile, Sand, SandPage, SandRow, Tab, clipboard, notices, texts};

type Values = BTreeMap<String, Value>;

#[derive(Clone, Default)]
struct Saved {
    origin: String,
    sandbox: Values,
    server: Values,
}

#[derive(Clone)]
struct Draft {
    origin: String,
    name: String,
    sandbox: Values,
    server: Values,
    saved: Saved,
}

#[derive(Default)]
struct Editor {
    of: Option<(String, String)>,
    data: Option<SandboxSchema>,
    error: Option<String>,
    progress: Option<(String, usize, usize)>,
    origin: String,
    sandbox: Values,
    server: Values,
    saved: Saved,
    page: Option<String>,
    loading: bool,
    turn: u32,
    rows: Vec<Row>,
}

#[derive(Clone, PartialEq)]
enum Row {
    Text(String),
    Option { server: bool, name: String },
}

thread_local! {
    static EDITOR: RefCell<Editor> = RefCell::default();
    static DRAFTS: RefCell<HashMap<String, Draft>> = RefCell::default();
}

fn is_server(p: &UiPage) -> bool {
    p.id.starts_with("ini:")
}

fn options(pages: &[UiPage]) -> impl Iterator<Item = &UiOption> {
    pages
        .iter()
        .flat_map(|p| p.groups.iter().flat_map(|g| &g.options))
}

fn default_of(k: &Kind) -> Value {
    match k {
        Kind::Boolean { default_value } => Value::Boolean(*default_value),
        Kind::Integer { default_value, .. } => Value::Integer(*default_value),
        Kind::Decimal { default_value, .. } => Value::Decimal(*default_value),
        Kind::List { default_value, .. } => Value::Integer(i64::from(*default_value)),
        Kind::Text { default_value, .. } => Value::Text(default_value.clone()),
    }
}

fn same(a: Option<&Value>, b: &Value) -> bool {
    let number = |v: &Value| match v {
        Value::Integer(i) => Some(*i as f64),
        Value::Decimal(d) => Some(*d),
        _ => None,
    };
    a.is_some_and(|a| a == b || number(a).is_some() && number(a) == number(b))
}

fn unsaved(saved: &Values, now: &Values) -> usize {
    now.iter().filter(|(k, v)| !same(saved.get(*k), v)).count()
}

fn with_defaults(pages: &[UiPage], values: &Values) -> Values {
    options(pages)
        .map(|o| {
            (
                o.name.clone(),
                values
                    .get(&o.name)
                    .cloned()
                    .unwrap_or_else(|| default_of(&o.kind)),
            )
        })
        .collect()
}

fn written(v: &Value) -> String {
    match v {
        Value::Boolean(b) => b.to_string(),
        Value::Integer(i) => i.to_string(),
        Value::Decimal(d) => d.to_string(),
        Value::Text(t) => t.clone(),
    }
}

fn number(k: &Kind, text: &str) -> Option<Value> {
    let text = text.trim().replace(',', ".");
    let n: f64 = if text.is_empty() {
        0.0
    } else {
        text.parse().ok().filter(|n: &f64| n.is_finite())?
    };
    match k {
        Kind::Integer { min, max, .. } => {
            Some(Value::Integer(((n + 0.5).floor() as i64).clamp(*min, *max)))
        }
        Kind::Decimal { min, max, .. } => Some(Value::Decimal(n.clamp(*min, *max))),
        _ => None,
    }
}

impl Editor {
    fn pages(&self) -> impl Iterator<Item = &UiPage> {
        self.data
            .iter()
            .flat_map(|d| d.schema.server.iter().chain(&d.schema.sandbox))
    }

    fn value(&self, server: bool, name: &str) -> Option<&Value> {
        if server { &self.server } else { &self.sandbox }.get(name)
    }

    fn changed(&self, p: &UiPage, o: &UiOption) -> bool {
        !same(self.value(is_server(p), &o.name), &default_of(&o.kind))
    }

    fn unsaved(&self) -> usize {
        unsaved(&self.saved.sandbox, &self.sandbox) + unsaved(&self.saved.server, &self.server)
    }

    fn option(&self, server: bool, name: &str) -> Option<&UiOption> {
        let d = self.data.as_ref()?;
        options(if server {
            &d.schema.server
        } else {
            &d.schema.sandbox
        })
        .find(|o| o.name == name)
    }
}

pub fn has_unsaved() -> bool {
    DRAFTS.with_borrow(|d| !d.is_empty())
}

pub fn may_close() -> bool {
    thread_local!(static SAID: Cell<Option<Instant>> = const { Cell::new(None) });
    let just_said = SAID
        .get()
        .is_some_and(|t| t.elapsed() < Duration::from_secs(15));
    if just_said || !has_unsaved() {
        return true;
    }
    SAID.set(Some(Instant::now()));
    if let Some(s) = state() {
        s.tell(s.t("sb.close_unsaved"), true, None, None);
    }
    false
}

pub fn is_loaded(s: &Rc<State>) -> bool {
    let now = s.view().map(|v| (v.id.clone(), s.language()));
    EDITOR.with_borrow(|e| e.of == now)
}

pub fn load(s: &Rc<State>, fresh: bool) {
    let Some(id) = s.view().map(|v| v.id.clone()) else {
        return;
    };
    let (lang, ui) = (s.language(), s.ui.global::<Sand>());
    let turn = EDITOR.with_borrow_mut(|e| {
        let other = e.of.as_ref().is_none_or(|(p, _)| *p != id);
        if fresh || other {
            ui.set_search("".into());
            ui.set_only_changed(false);
            ui.set_name("servertest".into());
            ui.set_as_server(true);
            ui.set_as_preset(true);
            ui.set_top(0.0);
            *e = Editor {
                turn: e.turn,
                origin: "default".into(),
                ..Default::default()
            };
        }
        e.of = Some((id.clone(), lang.clone()));
        (e.data, e.error, e.progress) = (None, None, None);
        e.turn += 1;
        e.turn
    });
    ui.set_state(0);
    slint::Timer::single_shot(Duration::from_millis(200), move || {
        if let Some(s) = state()
            && EDITOR.with_borrow(|e| e.turn == turn && e.data.is_none() && e.error.is_none())
        {
            s.ui.global::<Sand>().set_state(2);
        }
    });
    progress(s, None);
    job(
        move |x| x.sandbox_schema(id, lang),
        move |s, r| {
            let ok = EDITOR.with_borrow_mut(|e| {
                if e.turn != turn {
                    return None;
                }
                match r {
                    Err(m) => e.error = Some(m),
                    Ok(d) => {
                        if !d
                            .schema
                            .server
                            .iter()
                            .chain(&d.schema.sandbox)
                            .any(|p| Some(&p.id) == e.page.as_ref())
                        {
                            e.page = d
                                .schema
                                .server
                                .first()
                                .or(d.schema.sandbox.first())
                                .map(|p| p.id.clone());
                        }
                        e.data = Some(d);
                    }
                }
                Some((e.of.clone()?.0, e.data.as_ref()?.servers.first().cloned()))
            });
            let Some((id, server)) = ok else {
                return show(s);
            };
            if let Some(d) = DRAFTS.with_borrow(|d| d.get(&id).cloned()) {
                s.ui.global::<Sand>().set_name(d.name.into());
                EDITOR.with_borrow_mut(|e| {
                    let Some(x) = &e.data else { return };
                    let whole = |sb: &Values, sv: &Values| {
                        (
                            with_defaults(&x.schema.sandbox, sb),
                            with_defaults(&x.schema.server, sv),
                        )
                    };
                    let ((sandbox, server), (was_sb, was_sv)) = (
                        whole(&d.sandbox, &d.server),
                        whole(&d.saved.sandbox, &d.saved.server),
                    );
                    e.saved = Saved {
                        origin: d.saved.origin,
                        sandbox: was_sb,
                        server: was_sv,
                    };
                    (e.sandbox, e.server, e.origin) = (sandbox, server, d.origin);
                });
                show(s);
            } else {
                let from = server.map_or("default".into(), |n| {
                    s.ui.global::<Sand>().set_name(n.as_str().into());
                    format!("server:{n}")
                });
                values(s, from, |_| ());
            }
        },
    );
}

fn values(s: &Rc<State>, origin: String, then: impl FnOnce(&Rc<State>) + Send + 'static) {
    let Some((id, lang, turn)) = EDITOR.with_borrow_mut(|e| {
        e.loading = true;
        let (id, lang) = e.of.clone()?;
        Some((id, lang, e.turn))
    }) else {
        return;
    };
    s.ui.global::<Sand>().set_loading(true);
    let asked = origin.clone();
    job(
        move |x| x.sandbox_values(id, lang, asked),
        move |s, r: R<SandboxValues>| {
            if EDITOR.with_borrow(|e| e.turn != turn) {
                return;
            }
            s.ui.global::<Sand>().set_loading(false);
            let ok = r.is_ok();
            EDITOR.with_borrow_mut(|e| e.loading = false);
            match r {
                Err(m) => {
                    if EDITOR.with_borrow(|e| e.sandbox.is_empty()) {
                        s.ui.global::<Sand>().set_name("".into());
                    }
                    s.fail(&m);
                }
                Ok(v) => {
                    let name = EDITOR.with_borrow_mut(|e| e.take(&origin, v));
                    if let Some(n) = name {
                        s.ui.global::<Sand>().set_name(n.into());
                    }
                }
            }
            show(s);
            if ok {
                then(s);
            }
        },
    );
}

impl Editor {
    fn take(&mut self, origin: &str, v: SandboxValues) -> Option<String> {
        let whole = origin == "default" || origin.starts_with("server:");
        if whole || self.server.is_empty() {
            self.server.clone_from(&v.server);
        }
        self.sandbox.clone_from(&v.sandbox);
        self.origin = origin.into();
        if whole || origin.starts_with("profile:") {
            let server = if whole {
                v.server
            } else {
                std::mem::take(&mut self.saved.server)
            };
            self.saved = Saved {
                origin: origin.into(),
                sandbox: v.sandbox,
                server,
            };
        }
        origin
            .split_once(':')
            .filter(|(k, _)| matches!(*k, "server" | "profile"))
            .map(|(_, n)| n.into())
    }
}

pub fn progress(s: &Rc<State>, p: Option<SandboxProgress>) {
    let ui = s.ui.global::<Sand>();
    EDITOR.with_borrow_mut(|e| {
        if let Some(p) = p {
            e.progress = Some((p.stage.to_string(), p.done, p.total));
        }
        let (done, step) =
            e.progress
                .as_ref()
                .map_or_else(Default::default, |(stage, done, total)| {
                    let step = s.fill(
                        "sb.step",
                        &[
                            ("h", &(done + 1).min(*total).to_string()),
                            ("n", &total.to_string()),
                        ],
                    );
                    (
                        *done as f32 / (*total).max(1) as f32,
                        format!("{} · {step}", s.t(&format!("sb.stage.{stage}"))),
                    )
                });
        ui.set_done(done);
        ui.set_step(step.into());
    });
}

fn origins(s: &State, d: &SandboxSchema) -> Vec<(String, String, i32)> {
    let mut all = vec![(s.t("sb.default"), "default".to_string(), 0)];
    for (title, kind, names) in [
        ("sb.servers_profile", "server", &d.servers),
        ("sb.game_presets", "game", &d.game_presets),
        ("sb.profile_presets", "profile", &d.profile_presets),
        ("sb.user_presets", "user", &d.user_presets),
    ] {
        if !names.is_empty() || kind == "game" {
            all.push((s.t(title), String::new(), 1));
            all.extend(names.iter().map(|n| (n.clone(), format!("{kind}:{n}"), 2)));
        }
    }
    all
}

fn title_of(s: &State, p: &UiPage) -> String {
    if p.title.is_empty() {
        s.t(if is_server(p) {
            "sb.others_server"
        } else {
            "sb.others_sandbox"
        })
    } else {
        p.title.clone()
    }
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Sand>();
    let draft = EDITOR.with_borrow_mut(|e| {
        if let Some(m) = &e.error {
            ui.set_error(texts::error(m, &s.language()).into());
            ui.set_state(1);
            return None;
        }
        let d = e.data.as_ref()?;
        if e.saved.origin.is_empty() {
            return None;
        }
        let from = origins(s, d);
        ui.set_origin(from.iter().position(|x| x.1 == e.origin).unwrap_or(0) as i32);
        renew(ui.get_levels(), from.iter().map(|x| x.2).collect(), |m| {
            ui.set_levels(m)
        });
        renew(
            ui.get_origins(),
            from.into_iter().map(|x| x.0.into()).collect(),
            |m| ui.set_origins(m),
        );
        let n = e.unsaved();
        ui.set_unsaved(if n > 0 {
            s.count("sb.unsaved", n).into()
        } else {
            Default::default()
        });
        pages(s, e);
        rows(s, e);
        ui.set_state(3);
        if e.loading {
            return None;
        }
        let id = e.of.clone()?.0;
        Some((
            id,
            (n > 0).then(|| Draft {
                origin: e.origin.clone(),
                name: ui.get_name().into(),
                sandbox: e.sandbox.clone(),
                server: e.server.clone(),
                saved: e.saved.clone(),
            }),
        ))
    });
    if let Some((id, draft)) = draft {
        DRAFTS.with_borrow_mut(|d| match draft {
            Some(x) => drop(d.insert(id, x)),
            None => drop(d.remove(&id)),
        });
    }
}

fn pages(s: &State, e: &Editor) {
    let ui = s.ui.global::<Sand>();
    let filters = !ui.get_search().trim().is_empty() || ui.get_only_changed();
    let section = |p: &UiPage| {
        if is_server(p) {
            0
        } else {
            1 + i32::from(p.from_mod.is_some() || p.id.starts_with("mod:"))
        }
    };
    let mut out: Vec<SandPage> = Vec::new();
    for (i, key) in ["sb.section.server", "sb.section.sandbox", "sb.section.mods"]
        .iter()
        .enumerate()
    {
        let from = out.len();
        for p in e.pages().filter(|p| section(p) == i as i32) {
            let n = p
                .groups
                .iter()
                .flat_map(|g| &g.options)
                .filter(|o| e.changed(p, o))
                .count();
            out.push(SandPage {
                id: p.id.as_str().into(),
                title: title_of(s, p).into(),
                n: if n > 0 { n.to_string() } else { String::new() }.into(),
                tip: s
                    .count(
                        if n == 1 {
                            "sb.n_changed_one"
                        } else {
                            "sb.n_changed"
                        },
                        n,
                    )
                    .into(),
                current: !filters && e.page.as_ref() == Some(&p.id),
                head: false,
            });
        }
        if out.len() > from {
            out.insert(
                from,
                SandPage {
                    title: s.t(key).into(),
                    head: true,
                    ..Default::default()
                },
            );
        }
    }
    renew(ui.get_pages(), out, |m| ui.set_pages(m));
}

fn rows(s: &State, e: &mut Editor) {
    let ui = s.ui.global::<Sand>();
    let typed = ui.get_search();
    let (q, only) = (typed.trim().to_lowercase(), ui.get_only_changed());
    let filters = !q.is_empty() || only;
    let mut out: Vec<SandRow> = Vec::new();
    let mut of: Vec<Row> = Vec::new();
    let line = |out: &mut Vec<SandRow>, of: &mut Vec<Row>, kind: i32, title: String| {
        of.push(Row::Text(format!("{kind}{title}")));
        out.push(SandRow {
            kind,
            title: title.into(),
            ..Default::default()
        });
    };
    for p in e
        .pages()
        .filter(|p| filters || Some(&p.id) == e.page.as_ref())
    {
        let matches = |o: &UiOption| {
            (q.is_empty()
                || o.title.to_lowercase().contains(&q)
                || o.name.to_lowercase().contains(&q)
                || o.help
                    .as_ref()
                    .is_some_and(|h| h.to_lowercase().contains(&q)))
                && (!only || e.changed(p, o))
        };
        let groups: Vec<_> = p
            .groups
            .iter()
            .map(|g| {
                (
                    g,
                    g.options.iter().filter(|o| matches(o)).collect::<Vec<_>>(),
                )
            })
            .filter(|g| !g.1.is_empty())
            .collect();
        if groups.is_empty() {
            continue;
        }
        if filters {
            line(&mut out, &mut of, 0, title_of(s, p));
        } else if is_server(p) {
            line(&mut out, &mut of, 1, s.t("sb.note_server"));
        }
        for (g, all) in groups {
            if let Some(t) = g.title.as_ref().filter(|t| !t.is_empty()) {
                line(&mut out, &mut of, 2, t.clone());
            }
            for o in all {
                of.push(Row::Option {
                    server: is_server(p),
                    name: o.name.clone(),
                });
                out.push(row(
                    s,
                    o,
                    e.value(is_server(p), &o.name)
                        .unwrap_or(&default_of(&o.kind)),
                    e.changed(p, o),
                ));
            }
        }
    }
    ui.set_nothing(if !out.is_empty() {
        Default::default()
    } else if q.is_empty() {
        s.t("sb.nothing_changed").into()
    } else {
        s.fill("sb.without_results", &[("q", &typed)]).into()
    });
    let old = ui.get_rows();
    if of == e.rows {
        for (r, was) in out.iter_mut().zip(old.iter()) {
            r.choices = was.choices;
            if r.changed == was.changed {
                r.rich = was.rich;
            }
        }
        renew(old, out, |m| ui.set_rows(m));
    } else {
        ui.set_rows(list(out));
        e.rows = of;
    }
}

fn row(s: &State, o: &UiOption, v: &Value, changed: bool) -> SandRow {
    let default_value = match &o.kind {
        Kind::Boolean { default_value } => s.t(if *default_value {
            "common.yes"
        } else {
            "common.no"
        }),
        Kind::List { default_value, .. } => o
            .values
            .get((*default_value as usize).wrapping_sub(1))
            .cloned()
            .unwrap_or_else(|| default_value.to_string()),
        Kind::Text { default_value, .. } if default_value.is_empty() => s.t("sb.empty"),
        k => written(&default_of(k)),
    };
    let bound = |x: f64| {
        if x.abs() >= 2_147_483_647.0 {
            "∞".into()
        } else {
            x.to_string()
        }
    };
    let range = match &o.kind {
        Kind::Integer { min, max, .. } => Some((bound(*min as f64), bound(*max as f64))),
        Kind::Decimal { min, max, .. } => Some((bound(*min), bound(*max))),
        _ => None,
    };
    let range = range
        .map(|(a, b)| {
            format!(
                " · {}: {}",
                s.t("sb.range"),
                s.fill("common.range", &[("a", &a), ("b", &b)])
            )
        })
        .unwrap_or_default();
    let one_line = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let (title, key) = (
        one_line(&o.title),
        if o.title == o.name { "" } else { &o.name },
    );
    SandRow {
        kind: 3,
        rich: notices::flow(&[
            (&title, i32::from(changed)),
            (if changed { "•" } else { "" }, 5),
            (key, 6),
        ]),
        title: title.into(),
        key: key.into(),
        help: o
            .help
            .as_deref()
            .unwrap_or_default()
            .trim()
            .replace('\r', "")
            .into(),
        standard: format!(
            "{}: {}{range}",
            s.t("sb.default_location"),
            one_line(&default_value)
        )
        .into(),
        control: match &o.kind {
            Kind::Boolean { .. } => 0,
            Kind::List { .. } => 1,
            Kind::Integer { .. } | Kind::Decimal { .. } => 2,
            Kind::Text {
                multiline: false, ..
            } => 3,
            Kind::Text {
                multiline: true, ..
            } => 4,
        },
        on: *v == Value::Boolean(true),
        current: if let (Kind::List { .. }, Value::Integer(i)) = (&o.kind, v) {
            *i as i32 - 1
        } else {
            0
        },
        choices: list(o.values.iter().map(|x| x.as_str().into()).collect()),
        value: written(v).into(),
        changed,
    }
}

fn put(s: &Rc<State>, i: i32, value: impl FnOnce(&Kind) -> Option<Value>) {
    EDITOR.with_borrow_mut(|e| {
        let Some(Row::Option { server, name }) = e.rows.get(i as usize).cloned() else {
            return;
        };
        if let Some(v) = e.option(server, &name).and_then(|o| value(&o.kind)) {
            if server {
                &mut e.server
            } else {
                &mut e.sandbox
            }
            .insert(name, v);
        }
    });
    show(s);
}

fn gone(s: &Rc<State>, id: String, draft: Draft, n: usize) {
    s.tell_undo(s.count("sb.replaced", n), move |s| {
        let here = s.view().is_some_and(|v| v.id == id)
            && s.ui.global::<Profile>().get_tab() == Tab::Sandbox;
        DRAFTS.with_borrow_mut(|d| d.insert(id, draft));
        if here {
            load(s, false);
        }
    });
}

fn draft() -> Option<(String, Draft, usize)> {
    EDITOR.with_borrow(|e| {
        let id = e.of.clone()?.0;
        DRAFTS
            .with_borrow(|d| d.get(&id).cloned())
            .map(|d| (id, d, e.unsaved()))
    })
}

fn save(s: &Rc<State>) {
    let ui = s.ui.global::<Sand>();
    let (name, as_server, as_preset) = (
        String::from(ui.get_name()),
        ui.get_as_server(),
        ui.get_as_preset(),
    );
    if name.trim().is_empty() || !as_server && !as_preset || ui.get_saving() {
        return;
    }
    let Some((of, sandbox, server)) =
        EDITOR.with_borrow(|e| Some((e.of.clone()?, e.sandbox.clone(), e.server.clone())))
    else {
        return;
    };
    ui.set_saving(true);
    let (id, lang) = of.clone();
    let (n, sb, sv) = (name.clone(), sandbox.clone(), server.clone());
    job(
        move |x| {
            let files =
                x.sandbox_save(id.clone(), lang.clone(), n, sb, sv, as_server, as_preset)?;
            Ok((files.len(), x.sandbox_schema(id, lang)?))
        },
        move |s, r: R<_>| {
            s.ui.global::<Sand>().set_saving(false);
            match r {
                Err(m) => s.fail(&m),
                Ok((n, d)) => {
                    s.notify(s.fill("sb.saved", &[("n", &n.to_string()), ("name", &name)]));
                    EDITOR.with_borrow_mut(|e| {
                        if e.of.as_ref() != Some(&of) {
                            return;
                        }
                        let kept = std::mem::take(&mut e.saved.server);
                        e.saved = Saved {
                            origin: format!(
                                "{}:{}",
                                if as_server { "server" } else { "profile" },
                                name.trim()
                            ),
                            sandbox,
                            server: if as_server { server } else { kept },
                        };
                        if let Some(old) = &mut e.data {
                            (old.servers, old.profile_presets) = (d.servers, d.profile_presets);
                        }
                    });
                    show(s);
                }
            }
        },
    );
}

fn copy(what: i32) {
    let Some(((id, lang), sandbox, server)) =
        EDITOR.with_borrow(|e| Some((e.of.clone()?, e.sandbox.clone(), e.server.clone())))
    else {
        return;
    };
    attempt(
        move |x| x.sandbox_texts(id, lang, sandbox, server),
        move |s, x| {
            let (key, text) = [
                ("sb.copy.ini", x.ini),
                ("sb.copy.lua", x.lua),
                ("sb.copy.cfg", x.cfg),
                ("sb.copy.mods", x.mods),
            ]
            .into_iter()
            .nth(what as usize)
            .unwrap_or_default();
            clipboard::copy(&s.ui, &text);
            s.notify(s.fill(
                "sb.copied",
                &[
                    ("q", &s.t(key)),
                    ("n", &text.matches('\n').count().to_string()),
                ],
            ));
        },
    );
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Sand>();
    on!(ui, on_changed, |s| show(&s));
    on!(ui, on_open_page, |s, id| {
        EDITOR.with_borrow_mut(|e| e.page = Some(id.into()));
        let ui = s.ui.global::<Sand>();
        ui.set_search("".into());
        ui.set_only_changed(false);
        show(&s);
    });
    on!(ui, on_load, |s, i| {
        let from =
            EDITOR.with_borrow(|e| origins(&s, e.data.as_ref()?).into_iter().nth(i as usize));
        if let Some((_, origin, _)) = from.filter(|x| x.2 != 1) {
            let had = draft();
            values(&s, origin, move |s| {
                if let Some((id, d, n)) = had {
                    gone(s, id, d, n);
                }
            });
        }
    });
    on!(ui, on_discard, |s| {
        let had = draft();
        EDITOR.with_borrow_mut(|e| {
            (e.origin, e.sandbox, e.server) = (
                e.saved.origin.clone(),
                e.saved.sandbox.clone(),
                e.saved.server.clone(),
            )
        });
        show(&s);
        if let Some((id, d, n)) = had {
            gone(&s, id, d, n);
        }
    });
    on!(ui, on_save, |s| save(&s));
    ui.on_copy(copy);
    on!(ui, on_toggle, |s, i, on| put(&s, i, |_| Some(
        Value::Boolean(on)
    )));
    on!(ui, on_pick, |s, i, n| put(&s, i, |_| Some(Value::Integer(
        i64::from(n) + 1
    ))));
    on!(ui, on_number, |s, i, text| put(&s, i, |k| number(k, &text)));
    on!(ui, on_write, |s, i, text| put(&s, i, |_| Some(
        Value::Text(text.into())
    )));
    on!(ui, on_reset, |s, i| put(&s, i, |k| Some(default_of(k))));
}
