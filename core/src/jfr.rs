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

pub fn summarize_json(text: &str) -> CoreResult<JfrSummary> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| Error::Json {
        path: "jfr".into(),
        source: e,
    })?;
    let events = v
        .pointer("/recording/events")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    let start = events
        .iter()
        .filter_map(|e| e.pointer("/values/startTime")?.as_str().and_then(instant))
        .fold(f64::INFINITY, f64::min);
    let at = |e: &serde_json::Value| {
        e.pointer("/values/startTime")
            .and_then(|t| t.as_str())
            .and_then(instant)
            .map(|t| t - start)
            .unwrap_or(0.0)
    };
    let mb = |b: f64| b / 1_048_576.0;
    let mut s = JfrSummary::default();
    for e in &events {
        let values = &e["values"];
        match e["type"].as_str() {
            Some("jdk.GCHeapSummary") => {
                if let Some(used) = values["heapUsed"].as_f64() {
                    s.heap_used_mb.push((at(e), mb(used)));
                }
                if let Some(max) = values
                    .pointer("/heapSpace/reservedSize")
                    .and_then(|m| m.as_f64())
                {
                    s.heap_max_mb = s.heap_max_mb.max(mb(max));
                }
            }
            Some("jdk.GarbageCollection") => {
                s.gc_count += 1;
                let ms = |k: &str| values[k].as_str().and_then(iso_seconds).unwrap_or(0.0) * 1000.0;
                s.gc_pause_ms_total += ms("sumOfPauses");
                s.gc_pause_ms_max = s.gc_pause_ms_max.max(ms("longestPause"));
            }
            Some("jdk.ZAllocationStall") => {
                s.stall_count += 1;
                let game = values
                    .pointer("/eventThread/javaName")
                    .and_then(|n| n.as_str());
                s.stall_game_count += u64::from(game == Some(GAME_THREAD));
                let ms = values["duration"]
                    .as_str()
                    .and_then(iso_seconds)
                    .unwrap_or(0.0)
                    * 1000.0;
                s.stall_ms_max = s.stall_ms_max.max(ms);
            }
            Some("jdk.CPULoad") => {
                let f = |k: &str| values[k].as_f64().unwrap_or(0.0);
                s.cpu_process.push((at(e), f("jvmUser") + f("jvmSystem")));
                s.cpu_machine.push((at(e), f("machineTotal")));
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
