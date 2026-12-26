use crate::{CoreResult, Error};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const ID: &str = "pzmm_meter";
pub const OUT: &str = "pzmm-meter.json";
const LIST: &str = "pzmm-meter-list.txt";
const CONFIG: &str = "pzmm-meter-config.txt";
pub const JFR: &str = "pzmm-meter.jfr";
pub const JAVA_PACKAGE: &str = "pzmm.meter";
pub const JARS: [&str; 2] = ["pzmm-meter-zb2.jar", "pzmm-meter-zb3.jar"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeterKind {
    #[serde(rename = "lua")]
    Lua,
    #[serde(rename = "zb-estable")]
    ZbStable,
    #[serde(rename = "zb-beta")]
    ZbBeta,
}

impl MeterKind {
    pub fn is_java(self) -> bool {
        !matches!(self, MeterKind::Lua)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Unavailable {
    NoZombieBuddy,
    OtherChannel { installed: String },
    PolicyDenyNew,
}

pub fn availability(
    kind: MeterKind,
    zb_installed: Option<&str>,
    policy: &str,
) -> Result<(), Unavailable> {
    if !kind.is_java() {
        return Ok(());
    }
    let installed = zb_installed.ok_or(Unavailable::NoZombieBuddy)?;
    let beta = crate::zb::compare(installed, "3.0.0") != std::cmp::Ordering::Less;
    if beta != (kind == MeterKind::ZbBeta) {
        return Err(Unavailable::OtherChannel {
            installed: installed.to_string(),
        });
    }
    if policy == "deny-new" {
        return Err(Unavailable::PolicyDenyNew);
    }
    Ok(())
}

const MOD_INFO: &str = "name=PZ Mod Manager meter\nid=pzmm_meter\nauthor=PZ Mod Manager\n\
description=Measures what each mod's Lua costs (only in PZ Mod Manager profiles).\n";

const LUA_METER: &str = include_str!("meter.lua");

fn folder(cache: &Path) -> PathBuf {
    cache.join("mods").join(ID)
}

fn storage(cache: &Path) -> PathBuf {
    cache.join("mod_storage").join(ID)
}

pub fn install(
    cache: &Path,
    kind: MeterKind,
    memory: bool,
    list: &str,
    jars: Option<&Path>,
) -> CoreResult<()> {
    let root = folder(cache);
    if root.is_dir() && !crate::links::is_link(&root) {
        fs::remove_dir_all(&root).map_err(Error::io(&root))?;
    }
    let mut info = MOD_INFO.to_string();
    let mut files: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    if kind.is_java() {
        for name in JARS {
            let jar = jars
                .map(|d| d.join(name))
                .filter(|j| j.is_file())
                .ok_or_else(|| Error::NotFound(format!("el medidor Java ({name})")))?;
            let bytes = fs::read(&jar).map_err(Error::io(&jar))?;
            files.push((root.join("42").join("media").join("java").join(name), bytes));
        }
        info.push_str(&format!(
            "javaPkgName={JAVA_PACKAGE}\njavaJarFile=media/java/{}\nZBVersionMax=2.99.99\n\
             javaJarFile2=media/java/{}\nZBVersionMin2=3.0.0\n",
            JARS[0], JARS[1]
        ));
    } else {
        files.push((
            root.join("42")
                .join("media")
                .join("lua")
                .join("shared")
                .join("aaaa_pzmm_meter.lua"),
            LUA_METER.as_bytes().to_vec(),
        ));
    }
    files.push((
        root.join("common").join("mod.info"),
        MOD_INFO.as_bytes().to_vec(),
    ));
    files.push((root.join("42").join("mod.info"), info.into_bytes()));
    let store = storage(cache);
    files.push((store.join(LIST), list.as_bytes().to_vec()));
    files.push((
        store.join(CONFIG),
        format!("memory={}\n", u8::from(memory)).into_bytes(),
    ));
    for (path, bytes) in files {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).map_err(Error::io(p))?;
        }
        fs::write(&path, bytes).map_err(Error::io(&path))?;
    }
    for old in [store.join(OUT), cache.join(JFR)] {
        if old.is_file() {
            fs::remove_file(&old).map_err(Error::io(&old))?;
        }
    }
    let jfr = cache.join("jfr");
    if jfr.is_dir() {
        fs::remove_dir_all(&jfr).map_err(Error::io(&jfr))?;
    }
    fs::create_dir_all(&jfr).map_err(Error::io(&jfr))?;
    Ok(())
}

pub fn remove(cache: &Path) -> CoreResult<()> {
    let root = folder(cache);
    if root.is_dir() && !crate::links::is_link(&root) {
        fs::remove_dir_all(&root).map_err(Error::io(&root))?;
    }
    let report = storage(cache).join(OUT);
    if report.is_file() {
        fs::remove_file(&report).map_err(Error::io(&report))?;
    }
    Ok(())
}

pub fn jfr_args(cache: &Path) -> Vec<String> {
    let dir = cache.join("jfr");
    vec![
        format!(
            "-XX:StartFlightRecording=filename={},settings=default,dumponexit=true",
            cache.join(JFR).display()
        ),
        format!(
            "-XX:FlightRecorderOptions=repository={0},dumppath={0}",
            dir.display()
        ),
    ]
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MeterReport {
    pub meter: String,
    pub resolution_ns: u64,
    pub elapsed_s: f64,
    #[serde(default)]
    pub list: String,
    #[serde(default)]
    pub frames: Frames,
    #[serde(default)]
    pub calls: Vec<Call>,
    #[serde(default)]
    pub load: Vec<LoadCost>,
    #[serde(default)]
    pub system: Vec<SystemPoint>,
    #[serde(default)]
    pub before: Vec<String>,
    #[serde(default)]
    pub overhead_ns: u64,
    #[serde(default)]
    pub game_start_s: Option<f64>,
    #[serde(default)]
    pub paused_s: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Frames {
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub sum_ms: Option<f64>,
    #[serde(default)]
    pub max_ms: Option<f64>,
    #[serde(default)]
    pub histogram_ms: Vec<u64>,
    #[serde(default)]
    pub slow: Vec<SlowFrame>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SlowFrame {
    pub at_s: f64,
    pub ms: f64,
    #[serde(default)]
    pub lua_ms: Option<f64>,
    #[serde(default)]
    pub costs: Vec<SlowCost>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SlowCost {
    pub key: String,
    pub ms: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub file: String,
    #[serde(default, rename = "mod")]
    pub mod_id: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
    #[serde(default, rename = "fn")]
    pub function: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
    pub ns: u64,
    pub calls: u64,
    #[serde(default)]
    pub max_ns: u64,
    #[serde(default)]
    pub errors: u64,
    #[serde(default)]
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoadCost {
    pub file: String,
    pub ns: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SystemPoint {
    pub at_s: f64,
    #[serde(default)]
    pub heap_mb: Option<f64>,
    #[serde(default)]
    pub cpu_ms: Option<f64>,
    #[serde(default)]
    pub gpu_ms: Option<f64>,
    #[serde(default)]
    pub zombies: Option<u64>,
    #[serde(default)]
    pub gc_count: Option<u64>,
    #[serde(default)]
    pub gc_ms: Option<u64>,
    #[serde(default)]
    pub cpu_process: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReadResult {
    None,
    Bad(String),
    Report(Box<MeterReport>),
}

pub fn read(cache: &Path) -> ReadResult {
    let path = storage(cache).join(OUT);
    let Ok(text) = fs::read_to_string(&path) else {
        return ReadResult::None;
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => return ReadResult::Bad(e.to_string()),
    };
    match value.get("format").and_then(|f| f.as_u64()) {
        Some(1) => {}
        other => return ReadResult::Bad(format!("format {other:?}")),
    }
    match serde_json::from_value(value) {
        Ok(r) => ReadResult::Report(Box::new(r)),
        Err(e) => ReadResult::Bad(e.to_string()),
    }
}

pub const GAME: &str = "game";
const FEW_CALLS: u64 = 30;
pub const SLOW_FRAME_MS: usize = 20;
fn slow_before() -> u64 {
    SLOW_FRAME_MS as u64
}

const SLOW_TIMES_USUAL: f64 = 1.5;
const SPIKE_COSTS: usize = 3;
pub const MAX_ROWS: usize = 300;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModCost {
    pub key: Option<String>,
    pub id: Option<String>,
    pub ns: u64,
    pub calls: u64,
    pub max_ns: u64,
    pub errors: u64,
    pub bytes: u64,
    pub share: f64,
    pub few_data: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CallCost {
    pub id: Option<String>,
    pub call: Call,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub fps: f64,
    pub frame_ms_avg: f64,
    pub frame_ms_p99: f64,
    #[serde(default)]
    pub frame_ms_max: f64,
    pub frames: u64,
    pub slow_frames: u64,
    #[serde(default = "slow_before")]
    pub slow_from_ms: u64,
    pub top: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SlowFrameView {
    pub at_s: f64,
    pub ms: f64,
    #[serde(default)]
    pub lua_ms: Option<f64>,
    #[serde(default)]
    pub costs: Vec<SpikeCost>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SpikeCost {
    pub name: String,
    pub ms: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MeterView {
    pub meter: String,
    pub precise: bool,
    pub elapsed_s: f64,
    pub played_s: f64,
    pub overhead_ns: u64,
    pub other_list: bool,
    pub summary: Summary,
    pub mods: Vec<ModCost>,
    pub calls: Vec<CallCost>,
    pub spikes: Vec<SlowFrameView>,
    pub load: Vec<ModCost>,
    pub system: Vec<SystemPoint>,
    pub before: Vec<String>,
    pub game_start_s: Option<f64>,
}

fn normalized(p: &str) -> String {
    let p = p.replace('\\', "/");
    if cfg!(windows) { p.to_lowercase() } else { p }
}

struct Owners<'a> {
    roots: Vec<(String, &'a crate::mods::ScannedMod)>,
    game: Option<String>,
}

impl<'a> Owners<'a> {
    fn new(
        mods: &[&'a crate::mods::ScannedMod],
        game: Option<&Path>,
        cache: Option<&Path>,
    ) -> Self {
        let slash = |p: &Path| {
            let mut s = normalized(&p.display().to_string());
            if !s.ends_with('/') {
                s.push('/');
            }
            s
        };
        let mut roots: Vec<(String, &crate::mods::ScannedMod)> = mods
            .iter()
            .flat_map(|m| m.roots().into_iter().map(move |r| (slash(&r), *m)))
            .collect();
        if let Some(c) = cache {
            for m in mods.iter().filter(|m| m.key.starts_with("local:")) {
                if let Some(folder) = m.folder.file_name() {
                    roots.push((slash(&c.join("mods").join(folder)), *m));
                }
            }
        }
        roots.sort_by_key(|(r, _)| std::cmp::Reverse(r.len()));
        let game = game.map(slash);
        Owners { roots, game }
    }

    fn of(&self, file: &str, mod_id: Option<&str>) -> (Option<String>, Option<String>) {
        if let Some(id) = mod_id {
            let m = self.roots.iter().find(|(_, m)| m.id() == Some(id));
            return (m.map(|(_, m)| m.key.clone()), Some(id.to_string()));
        }
        let f = normalized(file);
        if let Some((_, m)) = self.roots.iter().find(|(r, _)| f.starts_with(r.as_str())) {
            return (Some(m.key.clone()), m.id().map(String::from));
        }
        if self
            .game
            .as_ref()
            .is_some_and(|g| f.starts_with(g.as_str()))
        {
            return (None, Some(GAME.to_string()));
        }
        (None, None)
    }
}

fn add(list: &mut Vec<ModCost>, key: Option<String>, id: Option<String>, c: &Call) {
    let i = match list.iter().position(|m| m.id == id && m.key == key) {
        Some(i) => i,
        None => {
            list.push(ModCost {
                key,
                id,
                ..ModCost::default()
            });
            list.len() - 1
        }
    };
    let m = &mut list[i];
    m.ns += c.ns;
    m.calls += c.calls;
    m.max_ns = m.max_ns.max(c.max_ns);
    m.errors += c.errors;
    m.bytes += c.bytes;
}

fn finish(list: &mut [ModCost]) {
    let total: u64 = list.iter().map(|m| m.ns).sum();
    for m in list.iter_mut() {
        m.share = if total == 0 {
            0.0
        } else {
            m.ns as f64 / total as f64
        };
        m.few_data = m.calls < FEW_CALLS;
    }
    let rank = |m: &ModCost| match m.id.as_deref() {
        None => 2,
        Some(GAME) => 1,
        _ => 0,
    };
    list.sort_by(|a, b| rank(a).cmp(&rank(b)).then(b.ns.cmp(&a.ns)));
}

fn summary(f: &Frames) -> Summary {
    let count: u64 = f.histogram_ms.iter().sum();
    let mut s = Summary {
        frames: f.count.max(count),
        ..Summary::default()
    };
    if count == 0 {
        return s;
    }
    let sum: f64 = f
        .histogram_ms
        .iter()
        .enumerate()
        .map(|(i, n)| (i as f64 + 0.5) * *n as f64)
        .sum();
    s.frame_ms_avg = f.sum_ms.unwrap_or(sum) / count as f64;
    s.fps = if s.frame_ms_avg > 0.0 {
        1000.0 / s.frame_ms_avg
    } else {
        0.0
    };
    let bucket = |n: u64| {
        let mut seen = 0;
        f.histogram_ms
            .iter()
            .position(|c| {
                seen += c;
                seen >= n
            })
            .unwrap_or(0)
    };
    let want = (count as f64 * 0.99).ceil() as u64;
    let p99 = bucket(want);
    s.frame_ms_p99 = p99 as f64 + 1.0;
    if p99 + 1 == f.histogram_ms.len() {
        let mut slow: Vec<f64> = f.slow.iter().map(|x| x.ms).collect();
        slow.sort_by(|a, b| b.total_cmp(a));
        if let Some(ms) = slow.get((count - want) as usize) {
            s.frame_ms_p99 = *ms;
        }
    }
    s.frame_ms_max = f.max_ms.unwrap_or(0.0);
    let usual = bucket(count.div_ceil(2)) as f64 + 0.5;
    let from = ((usual * SLOW_TIMES_USUAL) as usize).max(SLOW_FRAME_MS);
    s.slow_from_ms = from as u64;
    s.slow_frames = f.histogram_ms.iter().skip(from).sum();
    s
}

pub fn attribute(
    report: &MeterReport,
    mods: &[&crate::mods::ScannedMod],
    current_list: &str,
    game: Option<&Path>,
    cache: Option<&Path>,
) -> MeterView {
    let owners = Owners::new(mods, game, cache);
    let mut by_mod = Vec::new();
    let mut calls = Vec::new();
    for c in &report.calls {
        let (key, id) = owners.of(&c.file, c.mod_id.as_deref());
        add(&mut by_mod, key, id.clone(), c);
        calls.push(CallCost {
            id,
            call: c.clone(),
        });
    }
    finish(&mut by_mod);
    calls.sort_by_key(|c| std::cmp::Reverse(c.call.ns));
    calls.truncate(MAX_ROWS);
    let mut load = Vec::new();
    for l in &report.load {
        let (key, id) = owners.of(&l.file, None);
        let c = Call {
            ns: l.ns,
            calls: 1,
            max_ns: l.ns,
            ..Call::default()
        };
        add(&mut load, key, id, &c);
    }
    finish(&mut load);
    load.truncate(MAX_ROWS);
    let name = |k: &str| {
        let file = k.split('|').next().unwrap_or(k);
        match owners.of(file, None) {
            (_, Some(id)) => id,
            _ => file.rsplit(['/', '\\']).next().unwrap_or(file).to_string(),
        }
    };
    let mut summary = summary(&report.frames);
    let mut spikes: Vec<SlowFrameView> = report
        .frames
        .slow
        .iter()
        .filter(|f| f.ms >= summary.slow_from_ms as f64)
        .map(|f| {
            let mut costs: Vec<SpikeCost> = Vec::new();
            for c in &f.costs {
                let name = name(&c.key);
                match costs.iter_mut().find(|x| x.name == name) {
                    Some(x) => x.ms += c.ms,
                    None => costs.push(SpikeCost { name, ms: c.ms }),
                }
            }
            costs.sort_by(|a, b| b.ms.total_cmp(&a.ms));
            costs.truncate(SPIKE_COSTS);
            SlowFrameView {
                at_s: f.at_s,
                ms: f.ms,
                lua_ms: f.lua_ms,
                costs,
            }
        })
        .collect();
    spikes.sort_by(|a, b| b.ms.total_cmp(&a.ms));
    summary.top = by_mod
        .iter()
        .find(|m| m.key.is_some() && m.ns > 0)
        .and_then(|m| m.id.clone());
    MeterView {
        meter: report.meter.clone(),
        precise: report.resolution_ns < 1_000_000,
        elapsed_s: report.elapsed_s,
        played_s: (report.elapsed_s
            - report.game_start_s.unwrap_or(0.0)
            - report.paused_s.unwrap_or(0.0))
        .max(0.0),
        overhead_ns: report.overhead_ns,
        other_list: !report.list.is_empty()
            && !report
                .list
                .split_whitespace()
                .eq(current_list.split_whitespace()),
        summary,
        mods: by_mod,
        calls,
        spikes,
        load,
        system: report.system.clone(),
        before: report.before.clone(),
        game_start_s: report.game_start_s,
    }
}
