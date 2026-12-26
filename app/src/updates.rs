use std::path::PathBuf;

use pzmm_core::app_settings::UpdateMode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Phase {
    #[default]
    None,
    Available,
    Downloading {
        done: u64,
        total: Option<u64>,
    },
    Ready,
    Failed,
}

pub fn on_close_install(
    mode: UpdateMode,
    phase: &Phase,
    game_open: bool,
    failed_before: bool,
) -> bool {
    mode == UpdateMode::Instalar && *phase == Phase::Ready && !game_open && !failed_before
}

pub fn folder() -> Option<PathBuf> {
    pzmm_core::platform::config_dir().map(|d| d.join("actualizacion"))
}

pub fn installable(platform_ok: bool, dev: bool, game_open: bool) -> Result<(), &'static str> {
    if !platform_ok {
        Err("not_appimage")
    } else if dev {
        Err("dev_build")
    } else if game_open {
        Err("game_open")
    } else {
        Ok(())
    }
}

pub fn after_failed_check(phase: &Phase) -> Phase {
    match phase {
        Phase::Ready | Phase::Downloading { .. } => phase.clone(),
        _ => Phase::Failed,
    }
}

pub fn start_download(phase: &Phase) -> bool {
    !matches!(phase, Phase::Ready | Phase::Downloading { .. })
}

pub fn why_not(reason: &str) -> String {
    match reason {
        "game_open" => "cierra el juego para actualizar",
        "dev_build" => "una versión de desarrollo no se actualiza sola",
        _ => "esta copia no se puede actualizar sola: descarga la versión nueva",
    }
    .to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub version: Option<String>,
    #[serde(default)]
    pub phase: Phase,
    pub important: bool,
    pub reason: Option<String>,
    pub failed_install: Option<String>,
}

pub fn platform_ok() -> bool {
    cfg!(windows) || (cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some())
}
