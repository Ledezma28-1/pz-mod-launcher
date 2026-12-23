use crate::{CoreResult, Error};
use serde::{Deserialize, Serialize};
use std::io::BufRead;
use std::path::Path;
use std::time::Duration;

const GAME_THREAD: &str = "MainThread";
const LIMIT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JfrSummary {
    pub heap_used_mb: Vec<(f64, f64)>,
    pub heap_max_mb: f64,
    pub gc_count: u64,
    pub gc_pause_ms_total: f64,
    pub gc_pause_ms_max: f64,
    pub cpu_process: Vec<(f64, f64)>,
    pub cpu_machine: Vec<(f64, f64)>,
    pub stall_count: u64,
    pub stall_game_count: u64,
    pub stall_ms_max: f64,
    pub samples: u64,
    pub java_mods: Vec<JavaModCost>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JavaModCost {
    pub id: String,
    pub samples: u64,
}

struct Samples {
    packages: Vec<String>,
    counts: Vec<u64>,
    total: u64,
    open: bool,
}

impl Samples {
    fn new(packages: &[String]) -> Self {
        Samples {
            packages: packages.iter().map(|p| format!("{p}.")).collect(),
            counts: vec![0; packages.len()],
            total: 0,
            open: false,
        }
    }

    fn line(&mut self, line: &str) {
        let l = line.trim_start();
        if let Some(thread) = l.strip_prefix("sampledThread = \"") {
            self.open = thread
                .strip_prefix(GAME_THREAD)
                .is_some_and(|r| r.starts_with('"'));
            self.total += u64::from(self.open);
        } else if self.open {
            let found = self
                .packages
                .iter()
                .enumerate()
                .filter(|(_, p)| l.starts_with(p.as_str()))
                .max_by_key(|(_, p)| p.len());
            if let Some((i, _)) = found {
                self.counts[i] += 1;
                self.open = false;
            }
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Printed {
    recording: Recording,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Recording {
    events: Vec<Event>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    values: Values,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Values {
    start_time: Option<String>,
    duration: Option<String>,
    heap_used: Option<f64>,
    heap_space: Option<HeapSpace>,
    sum_of_pauses: Option<String>,
    longest_pause: Option<String>,
    event_thread: Option<EventThread>,
    jvm_user: Option<f64>,
    jvm_system: Option<f64>,
    machine_total: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct HeapSpace {
    reserved_size: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct EventThread {
    java_name: Option<String>,
}

pub fn summarize_json(text: &str) -> CoreResult<JfrSummary> {
    let printed: Printed = serde_json::from_str(text).map_err(|e| Error::Json {
        path: "jfr".into(),
        source: e,
    })?;
    let events = printed.recording.events;
    let when = |v: &Values| v.start_time.as_deref().and_then(instant);
    let start = events
        .iter()
        .filter_map(|e| when(&e.values))
        .fold(f64::INFINITY, f64::min);
    let at = |v: &Values| when(v).map_or(0.0, |t| t - start);
    let ms = |d: &Option<String>| d.as_deref().and_then(iso_seconds).unwrap_or(0.0) * 1000.0;
    let mb = |b: f64| b / 1_048_576.0;
    let mut s = JfrSummary::default();
    for Event { kind, values } in &events {
        match kind.as_str() {
            "jdk.GCHeapSummary" => {
                if let Some(used) = values.heap_used {
                    s.heap_used_mb.push((at(values), mb(used)));
                }
                if let Some(max) = values.heap_space.as_ref().and_then(|h| h.reserved_size) {
                    s.heap_max_mb = s.heap_max_mb.max(mb(max));
                }
            }
            "jdk.GarbageCollection" => {
                s.gc_count += 1;
                s.gc_pause_ms_total += ms(&values.sum_of_pauses);
                s.gc_pause_ms_max = s.gc_pause_ms_max.max(ms(&values.longest_pause));
            }
            "jdk.ZAllocationStall" => {
                s.stall_count += 1;
                let thread = values.event_thread.as_ref();
                let game = thread.and_then(|t| t.java_name.as_deref());
                s.stall_game_count += u64::from(game == Some(GAME_THREAD));
                s.stall_ms_max = s.stall_ms_max.max(ms(&values.duration));
            }
            "jdk.CPULoad" => {
                let f = |x: Option<f64>| x.unwrap_or(0.0);
                let process = f(values.jvm_user) + f(values.jvm_system);
                s.cpu_process.push((at(values), process));
                s.cpu_machine.push((at(values), f(values.machine_total)));
            }
            _ => {}
        }
    }
    Ok(s)
}

pub fn print(game: &Path, recording: &Path) -> CoreResult<String> {
    let mut out = String::new();
    run(
        game,
        &[
            "--json",
            "--events",
            "jdk.GCHeapSummary,jdk.GarbageCollection,jdk.CPULoad,jdk.ZAllocationStall",
        ],
        recording,
        |l| {
            out.push_str(l);
            out.push('\n');
        },
    )?;
    Ok(out)
}

pub fn java_mods(
    game: &Path,
    recording: &Path,
    mods: &[(String, String)],
) -> CoreResult<(u64, Vec<JavaModCost>)> {
    let packages: Vec<String> = mods.iter().map(|(_, p)| p.clone()).collect();
    let mut s = Samples::new(&packages);
    run(
        game,
        &["--stack-depth", "64", "--events", "jdk.ExecutionSample"],
        recording,
        |l| s.line(l),
    )?;
    let mut out: Vec<JavaModCost> = mods
        .iter()
        .zip(s.counts)
        .map(|((id, _), samples)| JavaModCost {
            id: id.clone(),
            samples,
        })
        .collect();
    out.sort_by_key(|m| std::cmp::Reverse(m.samples));
    Ok((s.total, out))
}

fn run(game: &Path, args: &[&str], recording: &Path, mut line: impl FnMut(&str)) -> CoreResult<()> {
    let tool = game
        .join("jre64")
        .join("bin")
        .join(if cfg!(windows) { "jfr.exe" } else { "jfr" });
    if !tool.is_file() {
        return Err(Error::NotFound(tool.display().to_string()));
    }
    use crate::platform::NoWindow;
    let mut child = std::process::Command::new(&tool)
        .arg("print")
        .args(args)
        .arg(recording)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .no_window()
        .spawn()
        .map_err(Error::io(&tool))?;
    let out = child.stdout.take().expect("piped above");
    let (done, ended) = std::sync::mpsc::channel::<()>();
    let guard = std::thread::spawn(move || {
        let late = ended.recv_timeout(LIMIT) == Err(std::sync::mpsc::RecvTimeoutError::Timeout);
        if late {
            let _ = child.kill();
        }
        let _ = child.wait();
        late
    });
    let mut out = std::io::BufReader::new(out);
    let mut buffer = Vec::new();
    let read = loop {
        buffer.clear();
        match out.read_until(b'\n', &mut buffer) {
            Ok(0) => break Ok(()),
            Ok(_) => line(String::from_utf8_lossy(&buffer).trim_end()),
            Err(e) => break Err(Error::io(&tool)(e)),
        }
    };
    drop(out);
    drop(done);
    if guard.join().unwrap_or(true) {
        return Err(Error::io(&tool)(std::io::ErrorKind::TimedOut.into()));
    }
    read
}

fn iso_seconds(d: &str) -> Option<f64> {
    let mut rest = d.strip_prefix("PT")?;
    let mut total = 0.0;
    for (unit, factor) in [('H', 3600.0), ('M', 60.0), ('S', 1.0)] {
        if let Some((n, r)) = rest.split_once(unit) {
            total += n.parse::<f64>().ok()? * factor;
            rest = r;
        }
    }
    rest.is_empty().then_some(total)
}

fn instant(t: &str) -> Option<f64> {
    let (date, time) = t.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>());
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let (clock, offset) = if let Some(c) = time.strip_suffix('Z') {
        (c, 0.0)
    } else {
        let i = time.rfind(['+', '-'])?;
        let (c, o) = time.split_at(i);
        let sign = if o.starts_with('-') { -1.0 } else { 1.0 };
        let (h, mi) = o[1..].split_once(':')?;
        (
            c,
            sign * (h.parse::<f64>().ok()? * 3600.0 + mi.parse::<f64>().ok()? * 60.0),
        )
    };
    let mut c = clock.split(':');
    let (h, mi, sec) = (
        c.next()?.parse::<f64>().ok()?,
        c.next()?.parse::<f64>().ok()?,
        c.next()?.parse::<f64>().ok()?,
    );
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days as f64 * 86_400.0 + h * 3600.0 + mi * 60.0 + sec - offset)
}
