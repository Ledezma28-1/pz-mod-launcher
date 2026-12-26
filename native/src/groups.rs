use std::collections::{HashMap, HashSet};

use pzmm_app::Row;
use pzmm_core::conflicts::{Finding, Fix, Kind, Severity};

#[derive(Clone)]
pub struct Entry {
    pub mod_id: String,
    pub severity: Severity,
    pub findings: Vec<Finding>,
    pub fixes: Vec<Fix>,
}

pub struct Cluster {
    pub key: String,
    pub severity: Severity,
    pub entries: Vec<Entry>,
    pub disable: Vec<String>,
}

fn reason(h: &Finding) -> Option<String> {
    Some(match &h.kind {
        Kind::OnlyB41 => "b41".into(),
        Kind::GameVersion { .. } => "version".into(),
        Kind::NoValidFolder { .. } => "nofolder".into(),
        Kind::ModNotFound => "notfound".into(),
        Kind::IdChanged { .. } => "renamed".into(),
        Kind::InfoRejected { .. } => "rejected".into(),
        Kind::RequireTypo { .. } => "typo".into(),
        Kind::MissingDependency {
            requires,
            inactive_installed,
        } => format!("missing:{inactive_installed}:{requires}"),
        Kind::WontLoad { because } => {
            format!("wontload:{}", because.last().map_or("", String::as_str))
        }
        _ => return None,
    })
}

pub fn clusters(findings: &[Finding]) -> Vec<Cluster> {
    let mut by_mod: Vec<Entry> = Vec::new();
    let mut alone: Vec<Entry> = Vec::new();
    for h in findings {
        if h.mods.len() != 1 || reason(h).is_none() {
            alone.push(Entry {
                mod_id: h.mods.join(" · "),
                severity: h.severity,
                findings: vec![h.clone()],
                fixes: h.fixes.clone(),
            });
            continue;
        }
        let i = by_mod
            .iter()
            .position(|e| e.mod_id == h.mods[0])
            .unwrap_or_else(|| {
                by_mod.push(Entry {
                    mod_id: h.mods[0].clone(),
                    severity: h.severity,
                    findings: Vec::new(),
                    fixes: Vec::new(),
                });
                by_mod.len() - 1
            });
        let e = &mut by_mod[i];
        e.severity = e.severity.min(h.severity);
        e.findings.push(h.clone());
        for f in &h.fixes {
            if !e.fixes.contains(f) {
                e.fixes.push(f.clone());
            }
        }
    }
    let mut out: Vec<Cluster> = Vec::new();
    for mut e in by_mod {
        e.findings.sort_by_key(|h| h.severity);
        e.fixes.sort_by_key(|f| matches!(f, Fix::Disable(_)));
        let key = reason(&e.findings[0]).unwrap_or_default();
        let i = out
            .iter()
            .position(|c| c.severity == e.severity && c.key == key)
            .unwrap_or_else(|| {
                out.push(Cluster {
                    key,
                    severity: e.severity,
                    entries: Vec::new(),
                    disable: Vec::new(),
                });
                out.len() - 1
            });
        if e.fixes.contains(&Fix::Disable(e.mod_id.clone())) {
            out[i].disable.push(e.mod_id.clone());
        }
        out[i].entries.push(e);
    }
    out.extend(alone.into_iter().map(|e| Cluster {
        key: String::new(),
        severity: e.severity,
        entries: vec![e],
        disable: Vec::new(),
    }));
    out.sort_by_key(|c| c.severity);
    out
}

pub fn blocked_mods(findings: &[Finding]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for h in findings.iter().filter(|h| h.severity == Severity::Blocks) {
        for f in &h.fixes {
            if let Fix::Disable(m) = f
                && h.mods.contains(m)
                && !out.contains(m)
            {
                out.push(m.clone());
            }
        }
    }
    out
}

pub fn names(clusters: &[Cluster]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in clusters
        .iter()
        .flat_map(|c| &c.entries)
        .flat_map(|e| &e.findings)
        .flat_map(|h| &h.mods)
    {
        if !out.contains(m) {
            out.push(m.clone());
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Header {
        name: Option<String>,
        active: usize,
        total: usize,
        folded: bool,
        blocks: usize,
        warnings: usize,
    },
    Mod(usize),
}

pub fn items(
    rows: &[Row],
    sections: &[String],
    folded: &HashSet<String>,
    search: &str,
    findings: &[Finding],
    selected: Option<&str>,
) -> Vec<Item> {
    let q = search.trim().to_lowercase();
    let shows = |r: &Row| {
        q.is_empty() || r.name.to_lowercase().contains(&q) || r.id.to_lowercase().contains(&q)
    };
    if sections.is_empty() {
        return rows
            .iter()
            .enumerate()
            .filter(|(_, r)| shows(r))
            .map(|(i, _)| Item::Mod(i))
            .collect();
    }
    let known: HashMap<&str, usize> = sections
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i + 1))
        .collect();
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); sections.len() + 1];
    for (i, r) in rows.iter().enumerate() {
        members[r
            .section
            .as_deref()
            .and_then(|s| known.get(s).copied())
            .unwrap_or(0)]
        .push(i);
    }
    let mut out = Vec::new();
    for (k, group) in members.iter().enumerate() {
        let name = k.checked_sub(1).map(|i| sections[i].clone());
        if name.is_none() && group.is_empty() {
            continue;
        }
        let shown: Vec<usize> = group.iter().copied().filter(|i| shows(&rows[*i])).collect();
        if !q.is_empty() && shown.is_empty() {
            continue;
        }
        let ids: HashSet<&str> = group.iter().map(|i| rows[*i].id.as_str()).collect();
        let count = |s: Severity| {
            findings
                .iter()
                .filter(|f| f.severity == s && f.mods.iter().any(|m| ids.contains(m.as_str())))
                .count()
        };
        let open = name.as_ref().is_none_or(|n| !folded.contains(n))
            || !q.is_empty()
            || selected.is_some_and(|s| ids.contains(s));
        out.push(Item::Header {
            name,
            active: group.iter().filter(|i| rows[**i].enabled).count(),
            total: group.len(),
            folded: !open,
            blocks: count(Severity::Blocks),
            warnings: count(Severity::Warning),
        });
        if open {
            out.extend(shown.into_iter().map(Item::Mod));
        }
    }
    out
}

pub const ROW: f32 = 30.0;
pub const HEAD: f32 = 28.0;

pub fn reveal_top(k: usize, up: f32, height: f32) -> f32 {
    let top = k as f32 * ROW;
    if top < up {
        top
    } else {
        up.max(HEAD + top + ROW - height)
    }
}

pub fn travel(from: f32, to: f32, up: f32, height: f32) -> f32 {
    let (above, below) = (up - ROW, up + height);
    if to < above || to > below {
        return 0.0;
    }
    from.max(above).min(below) - to
}

pub fn eased(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let at = |s: f32, a: f32, b: f32| {
        3.0 * (1.0 - s).powi(2) * s * a + 3.0 * (1.0 - s) * s * s * b + s.powi(3)
    };
    let x = x.clamp(0.0, 1.0);
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let mid = f32::midpoint(low, high);
        if at(mid, x1, x2) < x {
            low = mid
        } else {
            high = mid
        }
    }
    at(high, y1, y2)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Requires,
    Dependent,
    Broken,
}

pub struct Threads {
    pub strokes: Vec<(String, Tone, f32)>,
    pub dots: Vec<(f32, Tone)>,
}

const MARGIN: f32 = 40.0;

pub fn threads(i: usize, others: &[(usize, Tone)]) -> Threads {
    let mid = |k: usize| k as f32 * ROW + ROW / 2.0;
    let mut sorted = others.to_vec();
    sorted.sort_by_key(|(j, _)| j.abs_diff(i));
    let (mut lines, mut ends) = (
        Vec::<(f32, Tone, f32, f32)>::new(),
        Vec::<(String, Tone)>::new(),
    );
    let mut starts = Vec::new();
    let mut dots = Vec::new();
    for (n, (j, tone)) in sorted.into_iter().enumerate() {
        let lane = MARGIN - 10.0 - n.min(5) as f32 * 5.0;
        let (y1, y2) = (mid(i), mid(j));
        let r = ((y2 - y1).abs() / 2.0).min(4.0);
        let dir = if y2 > y1 { 1.0 } else { -1.0 };
        let (a, b) = (y1 + dir * r, y2 - dir * r);
        lines.push((lane, tone, a.min(b), a.max(b)));
        if !starts.contains(&(lane as i32, tone, y2 > y1)) {
            starts.push((lane as i32, tone, y2 > y1));
            ends.push((
                format!("M {MARGIN} {y1} H {} Q {lane} {y1} {lane} {a} ", lane + r),
                tone,
            ));
        }
        ends.push((
            format!(
                "M {lane} {b} Q {lane} {y2} {} {y2} H {} ",
                lane + r,
                MARGIN - 2.0
            ),
            tone,
        ));
        dots.push((y2, tone));
    }
    let mut strokes: Vec<(String, Tone, f32)> = Vec::new();
    let mut done: Vec<(f32, Tone)> = Vec::new();
    for (lane, tone, ..) in &lines {
        if done.contains(&(*lane, *tone)) {
            continue;
        }
        done.push((*lane, *tone));
        let mut parts: Vec<_> = lines
            .iter()
            .filter(|l| (l.0, l.1) == (*lane, *tone))
            .map(|l| (l.2, l.3))
            .collect();
        parts.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut joined: Vec<(f32, f32)> = Vec::new();
        for (a, b) in parts {
            match joined.last_mut() {
                Some(u) if a <= u.1 => u.1 = u.1.max(b),
                _ => joined.push((a, b)),
            }
        }
        strokes.extend(
            joined
                .into_iter()
                .filter(|(a, b)| b > a)
                .map(|(a, b)| (format!("M {lane} {a} V {b} "), *tone, a % 6.0)),
        );
    }
    strokes.extend(ends.into_iter().map(|(d, tone)| (d, tone, 0.0)));
    let mut fewer: Vec<(String, Tone, f32)> = Vec::new();
    for (d, tone, at) in strokes {
        match fewer.last_mut() {
            Some(last) if last.1 == tone && (tone != Tone::Broken || last.2 == at) => {
                last.0.push_str(&d)
            }
            _ => fewer.push((d, tone, at)),
        }
    }
    Threads {
        strokes: fewer,
        dots,
    }
}
