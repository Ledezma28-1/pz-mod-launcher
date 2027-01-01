use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::CoreResult;
use crate::profiles::write_atomic;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum About {
    Java,
    Lua,
    Gone,
    Left,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fine {
    pub about: About,
    #[serde(rename = "mod")]
    pub mod_id: String,
    pub mark: String,
    #[serde(default)]
    pub updated: Option<u64>,
}

pub fn read(path: &Path) -> Vec<Fine> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn set(path: &Path, f: Fine, on: bool) -> CoreResult<Option<Fine>> {
    let mut all = read(path);
    let same = |x: &Fine| (x.about, &x.mod_id) == (f.about, &f.mod_id);
    let before = all.iter().position(same).map(|i| all.remove(i));
    if on {
        all.push(f);
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(crate::error::Error::io(d))?;
    }
    write_atomic(path, &serde_json::to_string(&all).expect("plain data"))?;
    Ok(before)
}
