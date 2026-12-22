use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use pzmm_core::app_settings::UpdateMode;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

use crate::update_store;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Phase {
    None,
    Available,
    Downloading { done: u64, total: Option<u64> },
    Ready,
    Failed,
}

pub fn on_close_install(
    mode: UpdateMode,
    phase: &Phase,
    game_open: bool,
    unsaved: bool,
    failed_before: bool,
) -> bool {
    mode == UpdateMode::Instalar
        && *phase == Phase::Ready
        && !game_open
        && !unsaved
        && !failed_before
}

struct Limits {
    check: Duration,
    stall: Duration,
}

const LIMITS: Limits = Limits {
    check: Duration::from_secs(15),
    stall: Duration::from_secs(60),
};

fn updater_with<R: Runtime>(app: &AppHandle<R>, limits: &Limits) -> Result<Updater, String> {
    let stall = limits.stall;
    app.updater_builder()
        .timeout(limits.check)
        .configure_client(move |c| c.read_timeout(stall))
        .build()
        .map_err(|e| e.to_string())
}

fn folder() -> Option<PathBuf> {
    pzmm_core::platform::config_dir().map(|d| d.join("actualizacion"))
}

const CURRENT: &str = env!("CARGO_PKG_VERSION");

pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let Some(dir) = folder() else { return };
    update_store::clear_old(&dir, CURRENT);
    let failed = update_store::failed_attempt(&dir, CURRENT);
    if let Some(v) = &failed {
        crate::logging::error(&format!("update: {v} was not installed"));
    }
    lock(app.state::<State>().inner()).failed_install = failed;
}

fn mark(version: &str) {
    if let Some(Err(e)) = folder().map(|d| update_store::mark_attempt(&d, version)) {
        crate::logging::error(&format!("update mark: {e}"));
    }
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

pub fn after_error(downloaded: bool) -> Phase {
    if downloaded {
        Phase::Ready
    } else {
        Phase::Failed
    }
}

pub fn start_download(phase: &Phase, downloaded: bool) -> bool {
    !downloaded && !matches!(phase, Phase::Downloading { .. })
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateStatus {
    pub version: Option<String>,
    pub phase: Phase,
    pub important: bool,
    pub reason: Option<&'static str>,
    pub failed_install: Option<String>,
}

#[derive(Default)]
pub struct State {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    update: Option<Update>,
    bytes: Option<Vec<u8>>,
    phase: Option<Phase>,
    important: bool,
    unsaved: bool,
    failed_install: Option<String>,
}

fn lock(s: &State) -> std::sync::MutexGuard<'_, Inner> {
    s.inner.lock().unwrap_or_else(|p| p.into_inner())
}

fn platform_ok() -> bool {
    cfg!(windows) || (cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some())
}

fn status_of(i: &Inner, game_open: bool) -> UpdateStatus {
    UpdateStatus {
        version: i.update.as_ref().map(|u| u.version.clone()),
        phase: i.phase.clone().unwrap_or(Phase::None),
        important: i.important,
        reason: installable(platform_ok(), cfg!(debug_assertions), game_open).err(),
        failed_install: i.failed_install.clone(),
    }
}

pub fn status<R: Runtime>(app: &AppHandle<R>, game_open: bool) -> UpdateStatus {
    status_of(&lock(app.state::<State>().inner()), game_open)
}

fn set<R: Runtime>(app: &AppHandle<R>, game_open: bool, f: impl FnOnce(&mut Inner)) {
    let s = {
        let mut i = lock(app.state::<State>().inner());
        f(&mut i);
        status_of(&i, game_open)
    };
    let _ = app.emit("update-status", &s);
}

pub async fn check<R: Runtime>(
    app: AppHandle<R>,
    mode: UpdateMode,
    manual: bool,
    game_open: bool,
) -> Result<UpdateStatus, String> {
    if cfg!(debug_assertions) && std::env::var_os("PZMM_UPDATE_TEST").is_none() {
        return Ok(status(&app, game_open));
    }
    let found = match updater_with(&app, &LIMITS) {
        Ok(u) => u.check().await.map_err(|e| e.to_string()),
        Err(e) => Err(e),
    };
    match found {
        Ok(Some(u)) => {
            let same = lock(app.state::<State>().inner())
                .update
                .as_ref()
                .is_some_and(|o| o.version == u.version);
            if !same {
                let important = u
                    .raw_json
                    .get("important")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let kept = folder()
                    .and_then(|d| update_store::load(&d, &u.version, |b| u.verify(b).is_ok()));
                set(&app, game_open, |i| {
                    if i.failed_install.as_ref().is_some_and(|v| *v != u.version) {
                        i.failed_install = None;
                        if let Some(d) = folder() {
                            update_store::clear_attempt(&d);
                        }
                    }
                    i.update = Some(u);
                    i.phase = Some(if kept.is_some() {
                        Phase::Ready
                    } else {
                        Phase::Available
                    });
                    i.bytes = kept;
                    i.important = important;
                });
            }
            let start = {
                let i = lock(app.state::<State>().inner());
                start_download(i.phase.as_ref().unwrap_or(&Phase::None), i.bytes.is_some())
            };
            if start && mode != UpdateMode::Avisar && platform_ok() {
                let app2 = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = download(&app2, game_open).await;
                });
            }
            Ok(status(&app, game_open))
        }
        Ok(None) => {
            set(&app, game_open, |i| {
                *i = Inner {
                    unsaved: i.unsaved,
                    ..Inner::default()
                }
            });
            Ok(status(&app, game_open))
        }
        Err(e) => {
            crate::logging::error(&format!("update check: {e}"));
            set(&app, game_open, |i| {
                i.phase = Some(after_error(i.bytes.is_some()))
            });
            if manual {
                Err(e)
            } else {
                Ok(status(&app, game_open))
            }
        }
    }
}

async fn download<R: Runtime>(app: &AppHandle<R>, game_open: bool) -> Result<(), String> {
    let Some(u) = lock(app.state::<State>().inner()).update.clone() else {
        return Err("no hay ninguna versión nueva".into());
    };
    let mut done = 0u64;
    let mut shown = 0u64;
    set(app, game_open, |i| {
        i.phase = Some(Phase::Downloading {
            done: 0,
            total: None,
        })
    });
    let got = u
        .download(
            |chunk, total| {
                done += chunk as u64;
                if done - shown > total.map_or(1 << 20, |t| t / 50) {
                    shown = done;
                    set(app, game_open, |i| {
                        i.phase = Some(Phase::Downloading { done, total })
                    });
                }
            },
            || {},
        )
        .await;
    match got {
        Ok(bytes) => {
            if let Some(Err(e)) = folder().map(|d| update_store::save(&d, &u.version, &bytes)) {
                crate::logging::error(&format!("update kept on disk: {e}"));
            }
            set(app, game_open, |i| {
                if i.update.as_ref().is_some_and(|n| n.version == u.version) {
                    i.bytes = Some(bytes);
                    i.phase = Some(Phase::Ready);
                }
            });
            Ok(())
        }
        Err(e) => {
            crate::logging::error(&format!("update download: {e}"));
            set(app, game_open, |i| {
                i.phase = Some(after_error(i.bytes.is_some()))
            });
            Err(e.to_string())
        }
    }
}

pub async fn install<R: Runtime>(app: AppHandle<R>, game_open: bool) -> Result<(), String> {
    installable(platform_ok(), cfg!(debug_assertions), game_open).map_err(|r| {
        match r {
            "game_open" => "cierra el juego para actualizar",
            "dev_build" => "una versión de desarrollo no se actualiza sola",
            _ => "esta copia no se puede actualizar sola: descarga la versión nueva",
        }
        .to_string()
    })?;
    let mut waited = false;
    while matches!(
        lock(app.state::<State>().inner()).phase,
        Some(Phase::Downloading { .. })
    ) {
        waited = true;
        tauri::async_runtime::spawn_blocking(|| {
            std::thread::sleep(std::time::Duration::from_millis(300))
        })
        .await
        .ok();
    }
    if lock(app.state::<State>().inner()).bytes.is_none() {
        if waited {
            return Err("no se pudo descargar la versión nueva".into());
        }
        download(&app, game_open).await?;
    }
    let (u, bytes) = {
        let i = lock(app.state::<State>().inner());
        (i.update.clone(), i.bytes.clone())
    };
    let (Some(u), Some(bytes)) = (u, bytes) else {
        return Err("no hay ninguna actualización descargada".into());
    };
    mark(&u.version);
    if let Err(e) = u.install(bytes) {
        set(&app, game_open, |i| {
            i.failed_install = Some(u.version.clone())
        });
        return Err(e.to_string());
    }
    app.restart();
}

pub fn set_unsaved<R: Runtime>(app: &AppHandle<R>, unsaved: bool) {
    lock(app.state::<State>().inner()).unsaved = unsaved;
}

pub fn close<R: Runtime>(app: &AppHandle<R>, mode: UpdateMode, game_open: bool) -> bool {
    let (update, bytes) = {
        let i = lock(app.state::<State>().inner());
        let phase = i.phase.clone().unwrap_or(Phase::None);
        let failed_before = i.failed_install.is_some()
            && i.failed_install == i.update.as_ref().map(|u| u.version.clone());
        if !on_close_install(mode, &phase, game_open, i.unsaved, failed_before)
            || installable(platform_ok(), cfg!(debug_assertions), game_open).is_err()
        {
            return false;
        }
        (i.update.clone(), i.bytes.clone())
    };
    let (Some(u), Some(bytes)) = (update, bytes) else {
        return false;
    };
    mark(&u.version);
    if let Err(e) = u.restart_after_install(false).install(bytes) {
        crate::logging::error(&format!("update install on close: {e}"));
    }
    app.exit(0);
    true
}
