use crate::{CoreResult, Error};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JfrSummary {
    pub heap_used_mb: Vec<(f64, f64)>,
    pub heap_max_mb: f64,
    pub gc_count: u64,
    pub gc_pause_ms_total: f64,
    pub gc_pause_ms_max: f64,
    pub cpu_process: Vec<(f64, f64)>,
    pub cpu_machine: Vec<(f64, f64)>,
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
    let tool = game
        .join("jre64")
        .join("bin")
        .join(if cfg!(windows) { "jfr.exe" } else { "jfr" });
    if !tool.is_file() {
        return Err(Error::NotFound(tool.display().to_string()));
    }
    use crate::platform::NoWindow;
    let out = std::process::Command::new(&tool)
        .args([
            "print",
            "--json",
            "--events",
            "jdk.GCHeapSummary,jdk.GarbageCollection,jdk.CPULoad",
        ])
        .arg(recording)
        .no_window()
        .output()
        .map_err(Error::io(&tool))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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
