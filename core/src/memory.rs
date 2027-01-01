use serde::{Deserialize, Serialize};

pub const GAME_GB: u32 = 3;
const REST_GB: u64 = 4;
pub const LONG_ENOUGH_S: f64 = 600.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Advice {
    pub gb: u32,
    pub measured_mb: Option<f64>,
    pub mods: usize,
    pub ram_gb: u32,
}

pub fn advise(ram: u64, mods: usize, maps: bool, measured_mb: Option<f64>) -> Option<Advice> {
    let ram_gb = (ram as f64 / (1u64 << 30) as f64).round() as u64;
    let most = ram_gb.checked_sub(REST_GB)?.min(64) as u32;
    if most < GAME_GB {
        return None;
    }
    let need = match measured_mb {
        Some(mb) => (mb * 1.5 / 1024.0).ceil() as u32,
        None => GAME_GB + (mods / 50) as u32 + u32::from(maps),
    };
    Some(Advice {
        gb: need.clamp(GAME_GB, most),
        measured_mb,
        mods,
        ram_gb: ram_gb as u32,
    })
}

pub fn mb_of(xmx: &str) -> Option<u32> {
    let x = xmx.trim();
    if x.is_empty() {
        return Some(GAME_GB * 1024);
    }
    if !crate::profiles::is_valid_xmx(x) {
        return None;
    }
    let (n, unit) = x.split_at(x.len() - 1);
    let n: u32 = n.parse().ok()?;
    if unit.eq_ignore_ascii_case("g") {
        n.checked_mul(1024)
    } else {
        Some(n)
    }
}

impl Advice {
    pub fn short(&self, xmx: &str) -> bool {
        let Some(has) = mb_of(xmx) else { return false };
        let need = f64::from(self.gb) * 1024.0;
        f64::from(has)
            < need
                * if self.measured_mb.is_some() {
                    0.75
                } else {
                    0.5
                }
    }
}
