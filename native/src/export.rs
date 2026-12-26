use std::cell::RefCell;
use std::rc::Rc;

use pzmm_app::{Export, ExportRow, ProfileView};
use slint::ComponentHandle;

use crate::order::list;
use crate::state::{State, attempt, job, open_outside};
use crate::{ExportEntry, Exports, Profile, Tab, clipboard, texts};

thread_local! {
    static DATA: RefCell<Option<Export>> = const { RefCell::new(None) };
    static ASKED: RefCell<(Option<Rc<ProfileView>>, u32)> = const { RefCell::new((None, 0)) };
}

pub fn show(s: &Rc<State>) {
    let Some(v) = s.view() else { return };
    if ASKED.with_borrow(|(of, _)| of.as_ref().is_some_and(|of| Rc::ptr_eq(of, &v))) {
        return draw(s);
    }
    let id = v.id.clone();
    let turn = ASKED.with_borrow_mut(|a| {
        *a = (Some(v), a.1 + 1);
        a.1
    });
    job(
        move |x| x.export(id),
        move |s, r| {
            if ASKED.with_borrow(|a| a.1 != turn) {
                return;
            }
            let ui = s.ui.global::<Exports>();
            match r {
                Ok(d) => {
                    DATA.set(Some(d));
                    ui.set_error("".into());
                    draw(s);
                }
                Err(e) => ui.set_error(texts::error(&e, &s.language()).into()),
            }
        },
    );
}

fn lines(d: &Export) -> [(&'static str, String, usize); 3] {
    let active: Vec<&ExportRow> = d.mods.iter().filter(|m| m.enabled).collect();
    let mut items: Vec<u64> = Vec::new();
    for id in active.iter().filter_map(|m| m.workshop_id) {
        if !items.contains(&id) {
            items.push(id);
        }
    }
    let maps: Vec<&str> = d
        .maps
        .iter()
        .filter(|m| m.server)
        .map(|m| m.folder.as_str())
        .collect();
    let ids: Vec<String> = active
        .iter()
        .map(|m| m.id.strip_prefix('\\').unwrap_or(&m.id).to_string())
        .collect();
    [
        ("Mods", format!("Mods={}", ids.join(";")), ids.len()),
        (
            "WorkshopItems",
            format!(
                "WorkshopItems={}",
                items
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(";")
            ),
            items.len(),
        ),
        ("Map", format!("Map={}", maps.join(";")), maps.len()),
    ]
}

fn draw(s: &State) {
    let ui = s.ui.global::<Exports>();
    DATA.with_borrow(|d| {
        let Some(d) = d else { return };
        let [mods, items, maps] = lines(d);
        ui.set_mods(mods.1.into());
        ui.set_mods_n(mods.2 as i32);
        ui.set_items(items.1.into());
        ui.set_items_n(items.2 as i32);
        ui.set_maps(maps.1.into());
        ui.set_maps_n(maps.2 as i32);
        let lost = d.mods.iter().filter(|m| m.enabled && !m.found).count();
        ui.set_not_installed(if lost > 0 {
            s.count("export.not_installed", lost).into()
        } else {
            Default::default()
        });
        ui.set_lost_maps(if d.lost_maps.is_empty() {
            Default::default()
        } else {
            s.fill("export.lost_maps", &[("m", &d.lost_maps.join(", "))])
                .into()
        });
        let only = ui.get_only_enabled();
        let rows = d
            .mods
            .iter()
            .filter(|m| !only || m.enabled)
            .map(|m| ExportEntry {
                n: m.slot.to_string().into(),
                name: m.name.as_str().into(),
                id: m.id.as_str().into(),
                item: m
                    .workshop_id
                    .map_or_else(
                        || {
                            s.t(if m.found {
                                "export.local"
                            } else {
                                "table.not_found"
                            })
                        },
                        |x| x.to_string(),
                    )
                    .into(),
                on: m.enabled,
            })
            .collect();
        ui.set_rows(list(rows));
        ui.set_default_txt(d.default_txt.as_str().into());
        ui.set_ready(true);
    });
}

fn copied(s: &State, what: i32) -> Option<(String, String)> {
    let only = s.ui.global::<Exports>().get_only_enabled();
    DATA.with_borrow(|d| {
        let d = d.as_ref()?;
        let rows: Vec<&ExportRow> = d.mods.iter().filter(|m| !only || m.enabled).collect();
        let column = |f: &dyn Fn(&ExportRow) -> Option<String>| {
            rows.iter()
                .filter_map(|m| f(m))
                .collect::<Vec<_>>()
                .join("\n")
        };
        Some(match what {
            0..=2 => {
                let (name, text, _) = lines(d)[what as usize].clone();
                (text, name.into())
            }
            3 => {
                let head = [
                    "export.slot",
                    "table.name",
                    "export.mod_id",
                    "export.workshop_id",
                ]
                .map(|k| s.t(k))
                .join("\t");
                let table = column(&|m| {
                    Some(format!(
                        "{}\t{}\t{}\t{}",
                        m.slot,
                        m.name,
                        m.id,
                        m.workshop_id.map(|x| x.to_string()).unwrap_or_default()
                    ))
                });
                (format!("{head}\n{table}"), s.t("export.list"))
            }
            4 => (column(&|m| Some(m.id.clone())), "Mod IDs".into()),
            5 => (
                column(&|m| m.workshop_id.map(|x| x.to_string())),
                "Workshop IDs".into(),
            ),
            _ => (d.default_txt.clone(), "default.txt".into()),
        })
    })
}

pub fn connect(s: &Rc<State>) {
    let ui = s.ui.global::<Exports>();
    on!(ui, on_changed, |s| draw(&s));
    on!(
        ui,
        on_copy,
        |s, what| if let Some((text, name)) = copied(&s, what) {
            clipboard::copy(&s.ui, &text);
            s.notify(s.fill("export.copied", &[("q", &name)]));
        }
    );
    on!(ui, on_open_maps, |s| s
        .ui
        .global::<Profile>()
        .set_tab(Tab::Maps));
    on!(ui, on_share, |s| {
        let id = s.open.borrow().id.clone().unwrap_or_default();
        attempt(
            move |x| x.share(id),
            |s, path| {
                s.notify(s.fill("share.saved", &[("r", &path)]));
                s.ui.global::<Exports>().set_shared(path.into());
            },
        );
    });
    on!(ui, on_open_shared, |s| {
        let path = s.ui.global::<Exports>().get_shared().to_string();
        let folder = std::path::Path::new(&path)
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if let Err(e) = open_outside(&folder) {
            s.fail(&e);
        }
    });
}
