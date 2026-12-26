use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::order::list;
use crate::state::State;
use crate::{
    Help, HelpBit, HelpGroup, HelpHit, HelpLink, HelpStep, HelpText, KeyGroup, KeyRow, Profile,
    Screen, Shell, Tab, names, profile, settings, when,
};

#[derive(Clone, Copy)]
enum Go {
    Screen(Screen, &'static str),
    Tab(Tab, &'static str),
}

impl Go {
    fn name(&self) -> &'static str {
        match self {
            Go::Screen(_, name) | Go::Tab(_, name) => name,
        }
    }
}

struct Step(&'static str, Option<Go>, bool);

struct Topic {
    id: &'static str,
    words: &'static str,
    steps: &'static [Step],
    details: usize,
    see: &'static [&'static str],
    loose: bool,
}

const fn plain() -> Step {
    Step("", None, false)
}
const fn draws(piece: &'static str) -> Step {
    Step(piece, None, false)
}
const fn to(go: Go) -> Step {
    Step("", Some(go), false)
}
const fn both(piece: &'static str, go: Go) -> Step {
    Step(piece, Some(go), false)
}

const CONSOLE: Go = Go::Tab(Tab::Console, "profile.tab.console");
const CONFLICTS: Go = Go::Tab(Tab::Conflicts, "profile.tab.conflicts");
const PERFORMANCE: Go = Go::Tab(Tab::Performance, "profile.tab.performance");
const EXPORT: Go = Go::Tab(Tab::Export, "profile.tab.export");
const SANDBOX: Go = Go::Tab(Tab::Sandbox, "profile.tab.sandbox");
const ORDER: Go = Go::Tab(Tab::Order, "profile.tab.order_short");
const MAPS: Go = Go::Tab(Tab::Maps, "profile.tab.maps");
const HOME: Go = Go::Screen(Screen::Home, "nav.home");
const WORKSHOP: Go = Go::Screen(Screen::Workshop, "nav.workshop");
const LIBRARY: Go = Go::Screen(Screen::Library, "nav.library");
const ZB: Go = Go::Screen(Screen::Zb, "nav.zombiebuddy");
const SAVES: Go = Go::Screen(Screen::Saves, "nav.saves");
const INSTALL: Go = Go::Screen(Screen::Install, "nav.install");
const SETTINGS: Go = Go::Screen(Screen::Settings, "nav.settings");

const fn topic(
    id: &'static str,
    words: &'static str,
    steps: &'static [Step],
    details: usize,
    see: &'static [&'static str],
) -> Topic {
    Topic {
        id,
        words,
        steps,
        details,
        see,
        loose: false,
    }
}

static TOPICS: [Topic; 20] = [
    topic(
        "crash",
        "crash crashea cuelga colgado pantalla negra negro no abre error fallo java memoria culpable black screen hang freeze closes memory culprit wont start",
        &[draws("crash"), draws("suspect"), to(CONSOLE)],
        3,
        &["console", "report"],
    ),
    topic(
        "noload",
        "no aparece no sale no funciona falta requisito dependencia versión incompatible rojo missing requirement dependency not showing broken version red",
        &[draws("missing"), to(CONFLICTS), to(CONSOLE)],
        1,
        &["conflicts", "order"],
    ),
    topic(
        "slow",
        "lag laguea tirones fps rendimiento stutter medidor lentitud performance slow meter freeze",
        &[to(PERFORMANCE), plain(), draws("costs"), plain()],
        3,
        &["zb", "order"],
    ),
    topic(
        "clash",
        "conflicto pisan sobrescribe mismo archivo incompatibles gana overwrite override same file conflict wins",
        &[draws("clash"), both("choose", CONFLICTS)],
        1,
        &["conflicts", "maps"],
    ),
    topic(
        "profiles",
        "carpeta crear duplicar renombrar borrar folder create duplicate rename delete",
        &[to(HOME), plain()],
        1,
        &["mods", "play"],
    ),
    Topic {
        loose: true,
        ..topic(
            "mods",
            "descargar suscribirse workshop biblioteca desinstalar borrar añadir download subscribe library uninstall remove add",
            &[to(WORKSHOP), to(LIBRARY), plain(), plain()],
            2,
            &["order", "noload"],
        )
    },
    Topic {
        loose: true,
        ..topic(
            "play",
            "lanzar abrir empezar integridad steam launch start integrity",
            &[to(HOME), plain()],
            1,
            &["crash", "slow"],
        )
    },
    topic(
        "share",
        "compartir exportar importar pzprofile amigo servidor ini share export import friend server",
        &[to(EXPORT), plain(), to(HOME)],
        2,
        &["server", "profiles"],
    ),
    topic(
        "order",
        "ordenar sección hilos manual arrastrar sort section threads drag",
        &[to(ORDER), draws("threads"), plain()],
        2,
        &["conflicts", "keys"],
    ),
    topic(
        "conflicts",
        "bloquea aviso rojo ocre ciclo blocking warning red ochre cycle",
        &[draws("blocks"), both("warns", CONFLICTS)],
        1,
        &["noload", "clash"],
    ),
    topic(
        "maps",
        "mapa celda casilla pueblo se pisan spawn cell square town overlap",
        &[both("map", MAPS), plain(), plain()],
        2,
        &["server", "clash"],
    ),
    topic(
        "zb",
        "java parche patch",
        &[to(ZB), plain()],
        2,
        &["backups", "play"],
    ),
    topic(
        "console",
        "log console.txt lua traza debug error trace",
        &[to(CONSOLE), plain(), plain()],
        2,
        &["crash", "report"],
    ),
    topic(
        "server",
        "ini sandboxvars opciones preset options",
        &[to(SANDBOX), to(EXPORT)],
        4,
        &["maps", "share"],
    ),
    topic(
        "saves",
        "guardar guardado partida perdida recuperar restaurar copia backup save saves lost restore copy",
        &[to(SAVES), plain(), to(SETTINGS)],
        2,
        &["crash", "backups"],
    ),
    topic(
        "backups",
        "restaurar archivos restore files",
        &[to(INSTALL)],
        0,
        &["saves", "zb"],
    ),
    Topic {
        loose: true,
        ..topic(
            "settings",
            "ventana minimizar carpetas mantenimiento window minimize folders maintenance",
            &[plain(), plain(), plain(), to(SETTINGS)],
            0,
            &["updates", "play"],
        )
    },
    topic(
        "updates",
        "versión nueva novedades new version changelog",
        &[to(SETTINGS), plain()],
        2,
        &["report"],
    ),
    topic("keys", "tecla ratón ctrl alt shortcut hotkey", &[], 0, &[]),
    topic(
        "report",
        "reportar fallo issue github discord registro contacto bug log contact",
        &[to(CONSOLE), Step("", None, true), plain()],
        1,
        &["crash"],
    ),
];

const GROUPS: [(&str, &[&str]); 4] = [
    ("problems", &["crash", "noload", "slow", "clash"]),
    ("start", &["profiles", "mods", "play", "saves", "share"]),
    ("mods", &["order", "conflicts", "maps", "zb"]),
    (
        "more",
        &[
            "console", "server", "backups", "settings", "updates", "keys", "report",
        ],
    ),
];

const PROBLEMS: [&str; 5] = ["crash", "noload", "slow", "clash", "share"];
const FIRST: [&str; 4] = ["profiles", "mods", "order", "play"];

const KEYS: [(&str, &[&str]); 3] = [
    (
        "table",
        &[
            "choose", "ends", "move", "toggle", "remove", "mark", "range", "rename",
        ],
    ),
    ("map", &["cell", "pick", "zoom", "all", "clear"]),
    ("app", &["undo"]),
];

fn fold(s: &str) -> Vec<char> {
    s.chars()
        .map(|c| {
            names::fold(c.encode_utf8(&mut [0; 4]))
                .chars()
                .next()
                .unwrap_or(c)
        })
        .collect()
}

fn has(text: &[char], what: &[char]) -> bool {
    at(text, what).is_some()
}

fn at(text: &[char], what: &[char]) -> Option<usize> {
    text.windows(what.len().max(1)).position(|w| w == what)
}

struct Said {
    id: &'static str,
    title: String,
    words: &'static str,
    texts: Vec<String>,
}

fn find(query: &str, topics: &[Said]) -> Vec<(&'static str, String)> {
    let terms: Vec<Vec<char>> = query.split_whitespace().map(fold).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let all = |s: &str| {
        let s = fold(s);
        terms.iter().all(|t| has(&s, t))
    };
    let mut out: Vec<(u8, &'static str, String)> = topics
        .iter()
        .filter_map(|t| {
            let texts: Vec<String> = t
                .texts
                .iter()
                .map(|s| s.replace(['`', '[', ']'], ""))
                .collect();
            let score = if all(&t.title) {
                3
            } else if all(&format!("{} {}", t.title, t.words)) {
                2
            } else if all(&format!("{} {} {}", t.title, t.words, texts.join(" "))) {
                1
            } else {
                return None;
            };
            let sentence = texts.iter().flat_map(|s| sentences(s)).find(|s| all(s));
            let line = sentence
                .or_else(|| texts.iter().find(|s| all(s)).map(String::as_str))
                .or(texts.first().map(String::as_str));
            Some((score, t.id, line.unwrap_or_default().to_string()))
        })
        .collect();
    out.sort_by_key(|x| std::cmp::Reverse(x.0));
    out.into_iter().map(|(_, id, line)| (id, line)).collect()
}

fn sentences(s: &str) -> impl Iterator<Item = &str> {
    s.split_inclusive(". ").map(|x| {
        if x.ends_with(". ") {
            &x[..x.len() - 1]
        } else {
            x
        }
    })
}

fn cut(text: &str, query: &str) -> [String; 3] {
    let typed = query.trim();
    let folded = fold(text);
    let found = std::iter::once(typed)
        .chain(typed.split_whitespace())
        .filter(|w| !w.is_empty())
        .find_map(|w| {
            let w = fold(w);
            Some((at(&folded, &w)?, w.len()))
        });
    let Some((i, n)) = found else {
        return [text.into(), String::new(), String::new()];
    };
    let c: Vec<char> = text.chars().collect();
    [&c[..i], &c[i..i + n], &c[i + n..]].map(|x| x.iter().collect())
}

fn bits(parts: &[(&str, i32)]) -> HelpText {
    let mut out: Vec<HelpBit> = Vec::new();
    for (text, kind) in parts {
        if *kind == 1 || *kind == 2 {
            out.push(HelpBit {
                text: (*text).into(),
                kind: *kind,
                gap: false,
            });
            continue;
        }
        for (i, w) in text.split(' ').enumerate() {
            if i > 0
                && let Some(last) = out.last_mut()
            {
                last.gap = true;
            }
            if !w.is_empty() {
                out.push(HelpBit {
                    text: w.into(),
                    kind: *kind,
                    gap: false,
                });
            }
        }
    }
    let plain: String = parts.iter().map(|p| p.0).collect();
    HelpText {
        mixed: parts.iter().any(|p| p.1 > 0),
        plain: plain.into(),
        bits: list(out),
    }
}

fn rich(s: &str) -> HelpText {
    let mut parts: Vec<(&str, i32)> = Vec::new();
    let mut left = s;
    while !left.is_empty() {
        let next = left.char_indices().find_map(|(i, c)| {
            let (end, kind) = match c {
                '`' => ('`', 1),
                '[' if !left[i + 1..].starts_with([' ', ']']) => (']', 2),
                _ => return None,
            };
            let n = left[i + 1..].find(end).filter(|n| *n > 0)?;
            Some((i, i + 1 + n, kind))
        });
        let Some((from, to, kind)) = next else {
            parts.push((left, 0));
            break;
        };
        if from > 0 {
            parts.push((&left[..from], 0));
        }
        parts.push((&left[from + 1..to], kind));
        left = &left[to + 1..];
    }
    bits(&parts)
}

#[derive(Default)]
struct Page {
    topic: String,
}

thread_local!(static PAGE: RefCell<Page> = RefCell::default());

fn said(s: &State) -> Vec<Said> {
    let text = |k: &str| s.t(&format!("help.{k}"));
    TOPICS
        .iter()
        .map(|t| {
            let texts = if t.id == "keys" {
                KEYS.iter()
                    .flat_map(|g| g.1)
                    .map(|r| text(&format!("keys.{r}")))
                    .collect()
            } else {
                let steps = (1..=t.steps.len()).flat_map(|i| {
                    [
                        text(&format!("{}.s{i}", t.id)),
                        text(&format!("{}.s{i}p", t.id)),
                    ]
                });
                std::iter::once(text(&format!("{}.lead", t.id)))
                    .chain(steps)
                    .chain((1..=t.details).map(|i| text(&format!("{}.d{i}", t.id))))
                    .collect()
            };
            Said {
                id: t.id,
                title: text(&format!("{}.t", t.id)),
                words: t.words,
                texts,
            }
        })
        .collect()
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Help>();
    let text = |k: &str| s.t(&format!("help.{k}"));
    let topic = PAGE.with_borrow(|p| p.topic.clone());
    let link = |id: &str| HelpLink {
        id: id.into(),
        title: text(&format!("{id}.t")).into(),
        hint: Default::default(),
    };
    ui.set_topic(topic.as_str().into());
    ui.set_groups(list(
        GROUPS
            .iter()
            .map(|(id, all)| HelpGroup {
                title: text(&format!("group.{id}")).into(),
                topics: list(all.iter().map(|t| link(t)).collect()),
            })
            .collect(),
    ));
    ui.set_problems(list(
        PROBLEMS
            .iter()
            .map(|id| HelpLink {
                hint: text(&format!("{id}.hint")).into(),
                ..link(id)
            })
            .collect(),
    ));
    ui.set_first(list(FIRST.iter().map(|id| link(id)).collect()));
    look(s);
    let Some(t) = TOPICS.iter().find(|t| t.id == topic) else {
        ui.set_title(s.t("help.title").into());
        return ui.set_kind(0);
    };
    ui.set_title(text(&format!("{}.t", t.id)).into());
    if t.id == "keys" {
        ui.set_keys(list(
            KEYS.iter()
                .map(|(id, rows)| KeyGroup {
                    title: text(&format!("keys.{id}")).into(),
                    rows: list(
                        rows.iter()
                            .map(|r| KeyRow {
                                text: text(&format!("keys.{r}")).into(),
                                keys: rich(&text(&format!("keys.{r}.k"))),
                            })
                            .collect(),
                    ),
                })
                .collect(),
        ));
        return ui.set_kind(2);
    }
    ui.set_kind(1);
    ui.set_lead(text(&format!("{}.lead", t.id)).into());
    ui.set_loose(t.loose);
    let open = s.open.borrow().id.is_some();
    let steps = t
        .steps
        .iter()
        .enumerate()
        .map(|(i, Step(piece, go, logs))| HelpStep {
            title: text(&format!("{}.s{}", t.id, i + 1)).into(),
            body: rich(&text(&format!("{}.s{}p", t.id, i + 1))),
            piece: (*piece).into(),
            go: go
                .filter(|g| open || matches!(g, Go::Screen(..)))
                .map(|g| s.fill("help.go", &[("s", &s.t(g.name()))]))
                .unwrap_or_default()
                .into(),
            logs: *logs,
        });
    ui.set_steps(list(steps.collect()));
    ui.set_details(list(
        (1..=t.details)
            .map(|i| rich(&text(&format!("{}.d{i}", t.id))))
            .collect(),
    ));
    ui.set_see(list(t.see.iter().map(|id| link(id)).collect()));
    let l = s.language();
    ui.set_costs(list(
        [0.41, 0.22, 0.09]
            .iter()
            .map(|n| when::fixed(*n, 2, &l).into())
            .collect(),
    ));
    let capital = |t: String| {
        let mut c = t.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect::<String>())
            .unwrap_or_default()
    };
    ui.set_bars(list(
        [
            capital(s.t("diag.end.java_crash")),
            capital(s.t("help.piece.clash")),
            capital(s.t("help.piece.blocks")),
            capital(s.t("maps.cell_shared_one")),
            s.fill("conflict.fix.Win", &[("d", "Tomb’s Player Body")]),
            s.fill("conflict.fix.Enable", &[("d", "Neat UI")]),
        ]
        .into_iter()
        .map(Into::into)
        .collect(),
    ));
}

fn look(s: &Rc<State>) {
    let ui = s.ui.global::<Help>();
    let q = ui.get_query();
    let q = q.trim();
    ui.set_looking(!q.is_empty());
    if q.is_empty() {
        return;
    }
    let all = said(s);
    let hits = find(q, &all);
    ui.set_found(
        if hits.is_empty() {
            s.t("help.none")
        } else {
            s.fill("help.results", &[("q", q)])
        }
        .into(),
    );
    ui.set_nothing(s.fill("help.no_results", &[("q", q)]).into());
    let marked = |t: &str| {
        let [a, b, c] = cut(t, q);
        let mut parts = vec![(a.as_str(), 0), (b.as_str(), 3), (c.as_str(), 0)];
        parts.retain(|p| !p.0.is_empty());
        bits(&parts)
    };
    let title = |id: &str| {
        all.iter()
            .find(|t| t.id == id)
            .map(|t| t.title.clone())
            .unwrap_or_default()
    };
    ui.set_hits(list(
        hits.iter()
            .map(|(id, line)| HelpHit {
                id: (*id).into(),
                title: marked(&title(id)),
                line: marked(line),
            })
            .collect(),
    ));
}

pub fn open(s: &Rc<State>, id: &str) {
    PAGE.with_borrow_mut(|p| p.topic = id.into());
    let ui = s.ui.global::<Help>();
    ui.set_query("".into());
    ui.set_top(0.0);
    ui.set_opened(false);
    show(s);
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Help>();
    on!(ui, on_entered, |s| show(&s));
    on!(ui, on_open, |s, id| open(&s, &id));
    on!(ui, on_look, |s| look(&s));
    on!(ui, on_go, |s, i| {
        let topic = s.ui.global::<Help>().get_topic();
        let go = TOPICS
            .iter()
            .find(|t| t.id == topic.as_str())
            .and_then(|t| t.steps.get(i as usize)?.1);
        match go {
            Some(Go::Screen(to, _)) => s.ui.global::<Shell>().set_screen(to),
            Some(Go::Tab(tab, _)) => {
                let id = s.open.borrow().id.clone();
                if let Some(id) = id {
                    profile::choose(&s, &id);
                    s.ui.global::<Profile>().set_tab(tab);
                }
            }
            None => {}
        }
    });
    ui.on_logs(settings::open_logs);
}
