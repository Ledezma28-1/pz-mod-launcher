use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use pzmm_app::{CopyView, PlaceView, R, RestoreInfo, SaveView};
use pzmm_core::platform::local_time;
use slint::{ComponentHandle, Image, Model};

use crate::order::list;
use crate::source::Source;
use crate::state::{State, job};
use crate::{SaveLine, Saves, Screen, Shell, names, shell, texts, when};

const PICTURES: usize = 80;

#[derive(Default)]
struct Shown {
    places: Option<Vec<PlaceView>>,
    open: Option<HashSet<String>>,
    targets: HashMap<String, String>,
    rows: Vec<(usize, Option<usize>, Option<usize>)>,
    pictures: Vec<(String, Option<Image>)>,
    asked: HashSet<String>,
    checking: bool,
}

thread_local!(static SHOWN: RefCell<Shown> = RefCell::default());

fn played(s: &SaveView) -> u64 {
    s.changed
        .or_else(|| s.copies.first().map(|c| c.made))
        .unwrap_or(0)
}

fn rows(
    places: &[PlaceView],
    query: &str,
    open: &HashSet<String>,
) -> Vec<(usize, Option<usize>, Option<usize>)> {
    let q = names::fold(query.trim());
    let mut out = Vec::new();
    for (p, place) in places.iter().enumerate() {
        let mut saves: Vec<usize> = (0..place.saves.len())
            .filter(|i| {
                [&place.saves[*i].name, &place.saves[*i].mode]
                    .iter()
                    .any(|t| names::fold(t).contains(&q))
            })
            .collect();
        saves.sort_by_key(|i| std::cmp::Reverse(played(&place.saves[*i])));
        if !saves.is_empty() {
            out.push((p, None, None));
        }
        for i in saves {
            out.push((p, Some(i), None));
            if open.contains(&place.saves[i].key) {
                out.extend((0..place.saves[i].copies.len()).map(|c| (p, Some(i), Some(c))));
            }
        }
    }
    out
}

fn copy_label(made: u64) -> String {
    let [y, m, d, h, min, _] = local_time(made as i64).unwrap_or_default();
    format!("{y}-{m:02}-{d:02}_{h:02}-{min:02}")
}

pub fn follow(s: &Rc<State>) {
    if s.ui.global::<Shell>().get_screen() == Screen::Saves {
        load(s);
    }
}

pub fn load(_: &Rc<State>) {
    job(
        |x| x.save_copies(),
        |s, r| {
            let ui = s.ui.global::<Saves>();
            match r {
                Ok(places) => {
                    SHOWN.with_borrow_mut(|x| {
                        if x.open.is_none() {
                            let all = rows(&places, "", &HashSet::new());
                            let first = all
                                .iter()
                                .filter_map(|(p, i, _)| Some(&places[*p].saves[(*i)?]))
                                .find(|v| !v.copies.is_empty());
                            x.open = Some(first.map(|v| v.key.clone()).into_iter().collect());
                        }
                        x.places = Some(places);
                    });
                    ui.set_error("".into());
                }
                Err(e) => ui.set_error(texts::error(&e, &s.language()).into()),
            }
            show(s);
        },
    );
}

pub fn show(s: &Rc<State>) {
    let ui = s.ui.global::<Saves>();
    let l = s.language();
    if let Some(x) = &*s.settings.borrow() {
        let auto = if x.save_copies {
            format!(
                "{} {}",
                s.t("savecopy.auto"),
                s.count("savecopy.keep", x.save_copies_keep.into())
            )
        } else {
            s.t("savecopy.auto_off")
        };
        ui.set_text(format!("{auto} {}", s.t("savecopy.scope")).into());
    }
    {
        let o = s.open.borrow();
        ui.set_playing(o.starting || o.playing());
    }
    SHOWN.with_borrow_mut(|x| {
        let Some(places) = &x.places else { return };
        x.rows = rows(
            places,
            &ui.get_search(),
            x.open.as_ref().unwrap_or(&HashSet::new()),
        );
        let kept: Vec<&PlaceView> = places.iter().filter(|p| !p.gone).collect();
        let name = |p: &PlaceView| {
            p.name
                .clone()
                .unwrap_or_else(|| s.t("savecopy.game_folder"))
        };
        ui.set_targets(list(kept.iter().map(|p| name(p).into()).collect()));
        let lines = x.rows.iter().map(|(p, i, c)| {
            let place = &places[*p];
            let Some(save) = i.map(|i| &place.saves[i]) else {
                let to = x.targets.get(&place.place).map_or("juego", String::as_str);
                return SaveLine {
                    title: if place.gone {
                        s.fill(
                            "savecopy.gone",
                            &[("p", place.name.as_deref().unwrap_or_default())],
                        )
                    } else {
                        name(place)
                    }
                    .into(),
                    gone: place.gone,
                    target: kept.iter().position(|k| k.place == to).unwrap_or(0) as i32,
                    ..Default::default()
                };
            };
            if let Some(c) = c.map(|c| &save.copies[c]) {
                return copy_line(s, c, &l);
            }
            let when = save.changed.map_or_else(
                || s.t("savecopy.deleted"),
                |t| when::ago(Some(t as i64), s.source.now(), &l),
            );
            let copies = if save.copies.is_empty() {
                s.t("savecopy.none")
            } else {
                s.count("savecopy.n", save.copies.len())
            };
            let picture = x
                .pictures
                .iter()
                .find(|(k, _)| *k == save.key)
                .and_then(|(_, p)| p.clone());
            SaveLine {
                kind: 1,
                title: save.name.as_str().into(),
                sub: format!("{} · {when} · {copies}", save.mode).into(),
                tip: s.fill("savecopy.show", &[("n", &save.name)]).into(),
                there: save.changed.is_some(),
                folds: !save.copies.is_empty(),
                open: x.open.as_ref().is_some_and(|o| o.contains(&save.key)),
                pictured: picture.is_some(),
                picture: picture.unwrap_or_default(),
                delete_ask: Default::default(),
                ..Default::default()
            }
        });
        let mut lines: Vec<SaveLine> = lines.collect();
        for (line, (p, i, c)) in lines.iter_mut().zip(&x.rows) {
            if let (Some(i), Some(_)) = (i, c) {
                line.delete_ask = s
                    .fill(
                        "savecopy.delete_confirm",
                        &[("n", &places[*p].saves[*i].name)],
                    )
                    .into();
            }
        }
        ui.set_none(places.iter().all(|p| p.saves.is_empty()));
        ui.set_rows(list(lines));
        ui.set_read(true);
    });
}

fn copy_line(s: &State, c: &CopyView, l: &str) -> SaveLine {
    SaveLine {
        kind: 2,
        title: when::stamp(c.made as i64, l).into(),
        id: c.id.as_str().into(),
        size: texts::size(c.bytes, l).into(),
        mods: c
            .mods
            .map_or_else(
                || s.t("savecopy.mods_unknown"),
                |n| s.count("savecopy.mods", n),
            )
            .into(),
        pinned: c.pinned,
        damaged: c.damaged,
        ..Default::default()
    }
}

fn painted(_: &Rc<State>, from: usize, to: usize) {
    let want: Vec<String> = SHOWN.with_borrow_mut(|x| {
        let Some(places) = &x.places else {
            return Vec::new();
        };
        let seen: Vec<String> = x
            .rows
            .iter()
            .skip(from)
            .take(to - from)
            .filter(|(.., c)| c.is_none())
            .filter_map(|(p, i, _)| Some(places[*p].saves[(*i)?].key.clone()))
            .collect();
        let new: Vec<String> = seen
            .iter()
            .filter(|k| x.asked.insert((*k).clone()))
            .cloned()
            .collect();
        if x.pictures.len() > PICTURES {
            let over = x.pictures.len() - PICTURES;
            let gone: Vec<String> = x
                .pictures
                .iter()
                .map(|(k, _)| k)
                .filter(|k| !seen.contains(k))
                .take(over)
                .cloned()
                .collect();
            x.pictures.retain(|(k, _)| !gone.contains(k));
            gone.iter().for_each(|k| {
                x.asked.remove(k);
            });
        }
        new
    });
    if want.is_empty() {
        return;
    }
    job(
        move |x| {
            want.into_iter()
                .map(|k| (x.save_thumb(k.clone()).ok().flatten(), k))
                .collect::<Vec<_>>()
        },
        |s, all| {
            let rows = s.ui.global::<Saves>().get_rows();
            SHOWN.with_borrow_mut(|x| {
                for (data, key) in all {
                    let picture = data.as_deref().and_then(shell::picture);
                    let at = x.places.as_ref().and_then(|places| {
                        x.rows.iter().position(|(p, i, c)| {
                            c.is_none() && i.is_some_and(|i| places[*p].saves[i].key == key)
                        })
                    });
                    if let (Some(p), Some(k)) = (&picture, at)
                        && let Some(mut line) = rows.row_data(k)
                    {
                        line.picture = p.clone();
                        line.pictured = true;
                        rows.set_row_data(k, line);
                    }
                    x.pictures.push((key, picture));
                }
            });
        },
    );
}

fn at(k: i32) -> Option<SaveKey> {
    SHOWN.with_borrow(|x| {
        let (p, i, _) = *x.rows.get(k as usize)?;
        Some(SaveKey::of(&x.places.as_ref()?[p].saves[i?]))
    })
}

fn copy_of(id: &str) -> Option<(SaveKey, CopyKey)> {
    SHOWN.with_borrow(|x| {
        let (place, save, c) = x.places.iter().flatten().find_map(|p| {
            let found = |s: &'_ SaveView| s.copies.iter().position(|c| c.id == id);
            p.saves
                .iter()
                .find_map(|s| Some((p, s, &s.copies[found(s)?])))
        })?;
        let to = place.gone.then(|| {
            x.targets
                .get(&place.place)
                .cloned()
                .unwrap_or_else(|| "juego".into())
        });
        let copy = CopyKey {
            id: c.id.clone(),
            made: c.made,
            pinned: c.pinned,
            to,
        };
        Some((SaveKey::of(save), copy))
    })
}

struct SaveKey {
    key: String,
    name: String,
}

impl SaveKey {
    fn of(s: &SaveView) -> SaveKey {
        SaveKey {
            key: s.key.clone(),
            name: s.name.clone(),
        }
    }
}

struct CopyKey {
    id: String,
    made: u64,
    pinned: bool,
    to: Option<String>,
}

fn run<T: Send + 'static>(
    work: impl FnOnce(&Source) -> R<T> + Send + 'static,
    said: impl FnOnce(&Rc<State>, T) -> Option<String> + Send + 'static,
) {
    job(work, |s, r| {
        match r {
            Ok(v) => {
                if let Some(t) = said(s, v) {
                    s.notify(t);
                }
            }
            Err(e) => s.fail(&e),
        }
        load(s);
    });
}

fn confirmation(s: &State, info: &RestoreInfo, name: &str) -> String {
    if !info.enough_space {
        return s.t("savecopy.confirm_nospace");
    }
    let some = |v: &[String]| {
        if v.len() > 4 {
            s.fill(
                "savecopy.more",
                &[("m", &v[..3].join(", ")), ("n", &(v.len() - 3).to_string())],
            )
        } else {
            v.join(", ")
        }
    };
    let key = if info.writes_game_folder {
        "savecopy.confirm_game"
    } else {
        "savecopy.confirm"
    };
    let mut out = vec![s.fill(
        key,
        &[
            ("f", info.folder.as_deref().unwrap_or_default()),
            ("n", name),
        ],
    )];
    for (key, mods) in [
        ("savecopy.updated", &info.updated),
        ("savecopy.missing", &info.missing),
    ] {
        if !mods.is_empty() {
            out.push(s.fill(key, &[("n", &mods.len().to_string()), ("m", &some(mods))]));
        }
    }
    out.join("\n")
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Saves>();
    on!(ui, on_entered, |s| {
        show(&s);
        load(&s);
    });
    on!(ui, on_changed, |s| show(&s));
    on!(ui, on_painted, |s, from, to| painted(
        &s,
        from.max(0) as usize,
        to.max(from) as usize
    ));
    on!(ui, on_fold, |s, k| {
        if let Some(save) = at(k) {
            SHOWN.with_borrow_mut(|x| {
                let open = x.open.get_or_insert_default();
                if !open.remove(&save.key) {
                    open.insert(save.key);
                }
            });
            show(&s);
        }
    });
    on!(ui, on_retarget, |s, k, to| {
        SHOWN.with_borrow_mut(|x| {
            let Some(places) = &x.places else { return };
            let Some((p, ..)) = x.rows.get(k as usize) else {
                return;
            };
            if let Some(to) = places.iter().filter(|p| !p.gone).nth(to as usize) {
                x.targets.insert(places[*p].place.clone(), to.place.clone());
            }
        });
        show(&s);
    });
    on!(ui, on_copy, |_s, k| if let Some(save) = at(k) {
        let key = save.key.clone();
        run(
            move |x| x.save_copy_now(key),
            move |s, done| {
                if !done {
                    return Some(s.t("savecopy.cancelled"));
                }
                SHOWN.with_borrow_mut(|x| x.open.get_or_insert_default().insert(save.key.clone()));
                Some(s.fill("savecopy.done", &[("n", &save.name)]))
            },
        );
    });
    on!(ui, on_pin, |_s, id| if let Some((_, c)) = copy_of(&id) {
        run(move |x| x.save_copy_pin(c.id, !c.pinned), |_, ()| None);
    });
    on!(ui, on_delete, |_s, id| if let Some((_, c)) = copy_of(&id) {
        run(move |x| x.save_copy_delete(c.id), |_, ()| None);
    });
    on!(ui, on_check, |_s, id| if let Some((save, c)) = copy_of(&id)
        && !SHOWN.with_borrow_mut(|x| std::mem::replace(&mut x.checking, true))
    {
        job(
            move |x| x.save_copy_check(c.id, c.to),
            move |s, r| {
                SHOWN.with_borrow_mut(|x| x.checking = false);
                match r {
                    Ok(info) => {
                        let ui = s.ui.global::<Saves>();
                        ui.set_confirm(confirmation(s, &info, &save.name).into());
                        ui.set_blocked(!info.enough_space);
                        ui.set_asking(id);
                    }
                    Err(e) => s.fail(&e),
                }
            },
        );
    });
    on!(
        ui,
        on_restore,
        |_s, id| if let Some((_, c)) = copy_of(&id) {
            run(
                move |x| x.save_copy_restore(c.id, c.to, copy_label(c.made)),
                |s, n| {
                    Some(n.map_or_else(
                        || s.t("savecopy.cancelled"),
                        |n| s.fill("savecopy.restored", &[("n", &n)]),
                    ))
                },
            );
        }
    );
}
