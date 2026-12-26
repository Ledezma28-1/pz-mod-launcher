use std::cell::RefCell;
use std::time::{Duration, Instant};

use slint::{Model, ModelRc, SharedString};

pub fn option(
    options: ModelRc<SharedString>,
    levels: ModelRc<i32>,
    at: i32,
    key: SharedString,
) -> i32 {
    thread_local!(static SO_FAR: RefCell<(String, Option<Instant>)> = const { RefCell::new((String::new(), None)) });
    let Some(c) = key.chars().next().filter(|c| c.is_alphanumeric()) else {
        return -1;
    };
    let start = SO_FAR.with_borrow_mut(|(text, last)| {
        if last.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            text.clear();
        }
        *last = Some(Instant::now());
        text.extend(c.to_lowercase());
        text.clone()
    });
    let names: Vec<_> = options.iter().collect();
    let titles: Vec<_> = levels.iter().map(|l| l == 1).collect();
    next(&names, &titles, at.max(0) as usize, &start).map_or(-1, |i| i as i32)
}

fn next(names: &[SharedString], titles: &[bool], at: usize, start: &str) -> Option<usize> {
    let first = start.chars().next()?;
    let (start, from) = if start.chars().all(|c| c == first) {
        (first.to_string(), 1)
    } else {
        (start.to_string(), 0)
    };
    let n = names.len();
    (0..n)
        .map(|i| (at + from + i) % n)
        .find(|i| titles.get(*i) != Some(&true) && names[*i].to_lowercase().starts_with(&start))
}
