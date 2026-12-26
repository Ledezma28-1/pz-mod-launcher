#[derive(Debug)]
pub enum Part {
    Text(&'static str),
    Any,
    Least,
    AnyOrNone,
    JarOrDll,
    Word,
    #[allow(dead_code)]
    OneOf(&'static [&'static str]),
}

include!(concat!(env!("OUT_DIR"), "/texts.rs"));

pub const REPO: &str = "https://github.com/Ledezma28-1/pz-mod-launcher";

fn find(list: &'static [(&str, &str)], key: &str) -> Option<&'static str> {
    list.binary_search_by(|(k, _)| (*k).cmp(key))
        .ok()
        .map(|i| list[i].1)
}

pub fn text(key: &str, language: &str) -> String {
    let list = if language == "en" { EN } else { ES };
    let linux = cfg!(target_os = "linux").then(|| format!("{key}@linux"));
    linux
        .and_then(|k| find(list, &k))
        .or_else(|| find(list, key))
        .or_else(|| find(ES, key))
        .unwrap_or(key)
        .to_string()
}

pub fn fill(key: &str, language: &str, values: &[(&str, &str)]) -> String {
    let one = format!("{key}_one");
    let list = if language == "en" { EN } else { ES };
    let single = values.contains(&("n", "1")) && find(list, &one).is_some();
    let mut s = text(if single { &one } else { key }, language);
    for (k, v) in values {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

pub fn percent(n: impl std::fmt::Display, language: &str) -> String {
    let space = if language == "en" { "" } else { " " };
    format!("{n}{space}%")
}

pub fn error(message: &str, language: &str) -> String {
    let s = error_inside(message, language);
    let word = s.split(' ').next().unwrap_or_default();
    match word.chars().next() {
        Some(c) if word.len() < s.len() && word.chars().all(char::is_lowercase) => {
            c.to_uppercase().collect::<String>() + &s[c.len_utf8()..]
        }
        _ => s,
    }
}

pub fn error_inside(message: &str, language: &str) -> String {
    if language != "en" {
        return message.to_string();
    }
    for (parts, en) in ERRORS {
        if let Some(found) = matches(parts, message) {
            let mut s = en.to_string();
            for (i, x) in found.iter().enumerate() {
                s = s.replace(&format!("${}", i + 1), &error_inside(x, language));
            }
            return s;
        }
    }
    message.to_string()
}

fn matches<'a>(parts: &[Part], s: &'a str) -> Option<Vec<&'a str>> {
    let Some((first, rest)) = parts.split_first() else {
        return s.is_empty().then(Vec::new);
    };
    let ends: Vec<usize> = s.char_indices().map(|(i, _)| i).chain([s.len()]).collect();
    let take = |i: usize, ok: &dyn Fn(&str) -> bool| {
        let taken = &s[..i];
        let mut found = if ok(taken) {
            matches(rest, &s[i..])?
        } else {
            return None;
        };
        found.insert(0, taken);
        Some(found)
    };
    let longest = |ok: &dyn Fn(&str) -> bool| ends.iter().rev().find_map(|i| take(*i, ok));
    match first {
        Part::Text(t) => matches(rest, s.strip_prefix(t)?),
        Part::Any => longest(&|x| !x.is_empty()),
        Part::Least => ends.iter().find_map(|i| take(*i, &|x| !x.is_empty())),
        Part::JarOrDll => longest(&|x| {
            x.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
                && x.len() > 4
                && (x.ends_with(".jar") || x.ends_with(".dll"))
        }),
        Part::AnyOrNone => longest(&|_| true),
        Part::Word => longest(&|x| !x.is_empty() && !x.contains(char::is_whitespace)),
        Part::OneOf(list) => longest(&|x| list.contains(&x)),
    }
}

pub fn size(bytes: u64, language: &str) -> String {
    let short = |x: f64| {
        let s = format!("{x:.1}");
        let s = s.strip_suffix(".0").unwrap_or(&s).to_string();
        if language == "en" {
            s
        } else {
            s.replace('.', ",")
        }
    };
    const MB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= MB * 1024.0 {
        format!("{} GB", short(b / MB / 1024.0))
    } else if b >= MB {
        format!("{} MB", short(b / MB))
    } else {
        format!("{} KB", (b / 1024.0).round().max(1.0))
    }
}
