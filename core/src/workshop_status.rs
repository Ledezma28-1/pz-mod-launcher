use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const URL: &str =
    "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";

pub const AT_ONCE: usize = 100;
pub const MAX_ANSWER: usize = 16 << 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub gone: bool,
    pub left: Option<String>,
}

pub fn form(ids: &[u64]) -> String {
    let mut out = format!("itemcount={}", ids.len());
    for (i, id) in ids.iter().enumerate() {
        out += &format!("&publishedfileids[{i}]={id}");
    }
    out
}

pub fn read(json: &[u8]) -> Option<BTreeMap<u64, Status>> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let list = v["response"]["publishedfiledetails"].as_array()?;
    let text = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
    let one = |d: &serde_json::Value| {
        let id: u64 = d["publishedfileid"].as_str()?.parse().ok()?;
        let status = match d["result"].as_i64()? {
            1 => Status {
                gone: d["banned"].as_i64() == Some(1),
                left: left(&text(&d["title"]), &text(&d["description"])),
            },
            9 => Status {
                gone: true,
                left: None,
            },
            _ => return None,
        };
        Some((id, status))
    };
    Some(list.iter().filter_map(one).collect())
}

const IN_TITLE: [&str; 15] = [
    "obsolete",
    "deprecated",
    "depricated",
    "discontinued",
    "abandoned",
    "unmaintained",
    "outdated",
    "not maintained",
    "no longer maintained",
    "no longer supported",
    "no longer updated",
    "no longer needed",
    "abandonado",
    "abandonada",
    "obsoleto",
];
const IN_TEXT: [&str; 13] = [
    "is no longer maintained",
    "is no longer being maintained",
    "is no longer supported",
    "is no longer updated",
    "is no longer being updated",
    "is no longer needed",
    "is not maintained",
    "is deprecated",
    "is obsolete",
    "is discontinued",
    "is abandoned",
    "has been discontinued",
    "will no longer be updated",
];

fn left(title: &str, text: &str) -> Option<String> {
    marked(title).or_else(|| said(text))
}

fn marked(title: &str) -> Option<String> {
    const PARTS: [char; 5] = ['-', ':', '|', '/', ','];
    let is = |s: &str| IN_TITLE.iter().any(|p| s.eq_ignore_ascii_case(p));
    let inside = title
        .split(['[', '(', '{', '【'])
        .skip(1)
        .filter_map(|s| s.split([']', ')', '}', '】']).next())
        .flat_map(|s| s.split(PARTS))
        .map(str::trim)
        .find(|s| is(s));
    let first = title.split(PARTS).next().unwrap_or_default().trim();
    let capitals = first.len() < title.trim().len() && !first.chars().any(char::is_lowercase);
    inside
        .or((capitals && is(first)).then_some(first))
        .map(str::to_string)
}

fn said(text: &str) -> Option<String> {
    const ABOUT: &str = "this mod ";
    let low = text.to_ascii_lowercase();
    low.match_indices(ABOUT).find_map(|(i, _)| {
        let before = low[..i].trim_end_matches([' ', '*', '"']).chars().last();
        let opens = before.is_none_or(|c| ".!?:\n\r])".contains(c));
        let after = &low[i + ABOUT.len()..];
        let p = IN_TEXT.iter().find(|p| after.starts_with(**p))?;
        let end = i + ABOUT.len() + p.len();
        let rest = low[end..].trim_start_matches(' ');
        let whole = rest.is_empty()
            || rest.starts_with(['.', ',', ';', ':', '-', '!', '(', '[', '\n', '\r'])
            || rest.starts_with("and ");
        let whole = whole && !rest.trim_start_matches([',', ' ']).starts_with("if ");
        (opens && whole).then(|| text[i..end].to_string())
    })
}
