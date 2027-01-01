use crate::jfr::JfrSummary;
use crate::meter::{MeterView, ModCost};
use crate::modinfo::normalize_id;
use crate::profiles::Profile;
use crate::{CoreResult, Error};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FOLDER: &str = "mediciones";
pub const KEEP: usize = 20;
pub const SHORT_S: f64 = 60.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    pub at: u64,
    pub view: MeterView,
    #[serde(default)]
    pub jfr: Option<JfrSummary>,
    #[serde(default)]
    pub mods_loaded_s: Option<f64>,
    #[serde(default)]
    pub without: Option<String>,
    #[serde(default)]
    pub active: Option<usize>,
}

pub fn save(profile_dir: &Path, m: &Measurement) -> CoreResult<()> {
    let dir = profile_dir.join(FOLDER);
    std::fs::create_dir_all(&dir).map_err(Error::io(&dir))?;
    let path = dir.join(format!("{}.json", m.at));
    let json = serde_json::to_string(m).map_err(|e| Error::Json {
        path: path.clone(),
        source: e,
    })?;
    crate::profiles::write_atomic(&path, &json)?;
    let mut files = names(&dir);
    while files.len() > KEEP {
        let old = dir.join(files.remove(0));
        std::fs::remove_file(&old).map_err(Error::io(&old))?;
    }
    Ok(())
}

pub fn add_recording(profile_dir: &Path, since: u64, jfr: &JfrSummary) -> CoreResult<bool> {
    let Some(mut m) = newest::<Measurement>(profile_dir)
        .next()
        .filter(|m| m.at >= since && m.jfr.is_none())
    else {
        return Ok(false);
    };
    m.jfr = Some(jfr.clone());
    save(profile_dir, &m)?;
    Ok(true)
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<(u64, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let at = name.strip_suffix(".json")?.parse().ok()?;
            Some((at, name))
        })
        .collect();
    v.sort();
    v.into_iter().map(|(_, n)| n).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub at: u64,
    pub meter: String,
    pub precise: bool,
    pub elapsed_s: f64,
    pub played_s: f64,
    pub fps: f64,
    pub mods_loaded_s: Option<f64>,
    pub without: Option<String>,
    pub jfr: Option<JfrFigures>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JfrFigures {
    pub heap_peak_mb: f64,
    pub heap_max_mb: f64,
    pub gc_count: u64,
    pub gc_pause_ms_total: f64,
    pub gc_pause_ms_max: f64,
    pub has_cpu: bool,
    pub stall_count: u64,
    pub stall_game_count: u64,
    pub stall_ms_max: f64,
    pub samples: u64,
    pub java_mods: Vec<crate::jfr::JavaModCost>,
}

impl From<JfrSummary> for JfrFigures {
    fn from(j: JfrSummary) -> Self {
        JfrFigures {
            heap_peak_mb: j.heap_used_mb.iter().map(|p| p.1).fold(0.0, f64::max),
            heap_max_mb: j.heap_max_mb,
            gc_count: j.gc_count,
            gc_pause_ms_total: j.gc_pause_ms_total,
            gc_pause_ms_max: j.gc_pause_ms_max,
            has_cpu: !j.cpu_process.is_empty(),
            stall_count: j.stall_count,
            stall_game_count: j.stall_game_count,
            stall_ms_max: j.stall_ms_max,
            samples: j.samples,
            java_mods: j.java_mods,
        }
    }
}

#[derive(Deserialize)]
struct Light {
    at: u64,
    view: LightView,
    #[serde(default)]
    jfr: Option<JfrSummary>,
    #[serde(default)]
    mods_loaded_s: Option<f64>,
    #[serde(default)]
    without: Option<String>,
    #[serde(default)]
    active: Option<usize>,
}

#[derive(Deserialize)]
struct LightView {
    meter: String,
    precise: bool,
    elapsed_s: f64,
    played_s: f64,
    summary: LightSummary,
}

#[derive(Deserialize)]
struct LightSummary {
    fps: f64,
}

fn newest<T: serde::de::DeserializeOwned>(profile_dir: &Path) -> impl Iterator<Item = T> {
    let dir = profile_dir.join(FOLDER);
    names(&dir)
        .into_iter()
        .rev()
        .filter_map(move |n| serde_json::from_slice(&std::fs::read(dir.join(n)).ok()?).ok())
}

pub fn headers(profile_dir: &Path) -> Vec<Header> {
    newest::<Light>(profile_dir)
        .map(|m| Header {
            at: m.at,
            meter: m.view.meter,
            precise: m.view.precise,
            elapsed_s: m.view.elapsed_s,
            played_s: m.view.played_s,
            fps: m.view.summary.fps,
            mods_loaded_s: m.mods_loaded_s,
            without: m.without,
            jfr: m.jfr.map(JfrFigures::from),
        })
        .collect()
}

pub fn heap_peak(profile_dir: &Path, active: usize) -> Option<f64> {
    let alike = |then: usize| then.abs_diff(active) <= 5.max(active / 10);
    newest::<Light>(profile_dir)
        .filter(|m| m.without.is_none() && m.view.played_s >= crate::memory::LONG_ENOUGH_S)
        .filter(|m| m.active.is_some_and(alike))
        .find_map(|m| m.jfr)
        .map(|j| JfrFigures::from(j).heap_peak_mb)
        .filter(|mb| *mb > 0.0)
}

pub fn baseline(profile_dir: &Path) -> Option<u64> {
    newest::<Light>(profile_dir)
        .find(|m| m.without.is_none())
        .map(|m| m.at)
}

pub fn newest_without(profile_dir: &Path, mod_id: &str, since: u64) -> Option<u64> {
    newest::<Light>(profile_dir)
        .find(|m| m.at >= since && m.without.as_deref() == Some(mod_id))
        .map(|m| m.at)
}

pub fn load(profile_dir: &Path, at: u64) -> Option<Measurement> {
    let path = profile_dir.join(FOLDER).join(format!("{at}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub fn list(profile_dir: &Path) -> Vec<Measurement> {
    newest(profile_dir).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Side {
    pub ms_per_min: f64,
    pub share: f64,
    pub calls: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub before: Option<Side>,
    pub after: Option<Side>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareWarning {
    DifferentMeters,
    TooShort,
    SmallDifference,
}

const SAME_FRAME: f64 = 0.05;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FramesSide {
    pub fps: f64,
    pub frame_ms_p99: f64,
    pub slow_per_min: f64,
}

fn frames_side(m: &Measurement) -> Option<FramesSide> {
    let s = &m.view.summary;
    (s.frames > 0).then(|| FramesSide {
        fps: s.fps,
        frame_ms_p99: s.frame_ms_p99,
        slow_per_min: s.slow_frames as f64 / (m.view.played_s / 60.0).max(1.0 / 60.0),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    pub before: Option<FramesSide>,
    pub after: Option<FramesSide>,
    pub rows: Vec<Row>,
    pub warnings: Vec<CompareWarning>,
}

fn side(m: &ModCost, elapsed_s: f64) -> Side {
    let minutes = (elapsed_s / 60.0).max(1.0 / 60.0);
    Side {
        ms_per_min: m.ns as f64 / 1e6 / minutes,
        share: m.share,
        calls: m.calls,
    }
}

pub fn compare(a: &Measurement, b: &Measurement) -> Comparison {
    let mut rows: Vec<Row> = Vec::new();
    let mut put = |m: &ModCost, elapsed: f64, after: bool| {
        let Some(id) = m.id.clone() else { return };
        let i = match rows.iter().position(|r| r.id == id) {
            Some(i) => i,
            None => {
                rows.push(Row {
                    id,
                    before: None,
                    after: None,
                });
                rows.len() - 1
            }
        };
        let s = Some(side(m, elapsed));
        if after {
            rows[i].after = s;
        } else {
            rows[i].before = s;
        }
    };
    for m in &a.view.mods {
        put(m, a.view.played_s, false);
    }
    for m in &b.view.mods {
        put(m, b.view.played_s, true);
    }
    let top = |r: &Row| {
        let v = |s: &Option<Side>| s.as_ref().map_or(0.0, |s| s.ms_per_min);
        v(&r.before).max(v(&r.after))
    };
    rows.sort_by(|x, y| top(y).total_cmp(&top(x)));
    let mut warnings = Vec::new();
    if a.view.meter != b.view.meter {
        warnings.push(CompareWarning::DifferentMeters);
    }
    if a.view.played_s < SHORT_S || b.view.played_s < SHORT_S {
        warnings.push(CompareWarning::TooShort);
    }
    let (before, after) = (frames_side(a), frames_side(b));
    let (x, y) = (a.view.summary.frame_ms_avg, b.view.summary.frame_ms_avg);
    if before.is_some() && after.is_some() && (x - y).abs() < x * SAME_FRAME {
        warnings.push(CompareWarning::SmallDifference);
    }
    Comparison {
        before,
        after,
        rows,
        warnings,
    }
}

pub fn without_mod(profile: &Profile, mod_id: &str) -> Profile {
    let mut p = profile.clone();
    let id = normalize_id(mod_id);
    for m in p.mods.iter_mut().filter(|m| normalize_id(&m.id) == id) {
        m.enabled = false;
    }
    p
}
