use crate::modinfo::normalize_id;
use crate::profiles::{is_valid_id, is_valid_map};

const MAX_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerList {
    pub name: Option<String>,
    pub mods: Vec<String>,
    pub items: Vec<u64>,
    pub maps: Vec<String>,
    pub skipped: usize,
}

pub fn parse(text: &str) -> Result<ServerList, &'static str> {
    if text.len() > MAX_BYTES {
        return Err("el archivo es demasiado grande para ser el .ini de un servidor");
    }
    let mut out = ServerList::default();
    let (mut mods, mut items, mut maps) = (None, None, "");
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        match line.split_once('=') {
            Some(("Mods", v)) => mods = Some(v),
            Some(("WorkshopItems", v)) => items = Some(v),
            Some(("Map", v)) => maps = v,
            Some(("PublicName", v)) => {
                out.name = Some(v.trim().to_string()).filter(|n| !n.is_empty());
            }
            _ => {}
        }
    }
    if mods.is_none() && items.is_none() {
        return Err("no es el .ini de un servidor");
    }
    for id in parts(mods.unwrap_or_default()) {
        let id = normalize_id(id);
        if !is_valid_id(&id) {
            out.skipped += 1;
        } else if !out.mods.contains(&id) {
            out.mods.push(id);
        }
    }
    if out.mods.is_empty() {
        return Err("ese servidor no tiene mods");
    }
    for item in parts(items.unwrap_or_default()) {
        match item.parse() {
            Ok(n) if !out.items.contains(&n) => out.items.push(n),
            Ok(_) => {}
            Err(_) => out.skipped += 1,
        }
    }
    for map in parts(maps).filter(|m| is_valid_map(m)) {
        if !out.maps.iter().any(|m| m == map) {
            out.maps.push(map.to_string());
        }
    }
    Ok(out)
}

fn parts(list: &str) -> impl Iterator<Item = &str> {
    list.split(';').map(str::trim).filter(|x| !x.is_empty())
}
