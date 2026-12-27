use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine;
use minisign_verify::{PublicKey, Signature};
use pzmm_app::update_store;
use pzmm_app::updates::{
    Phase, UpdateStatus, after_failed_check, folder, installable, on_close_install, platform_ok,
    start_download, why_not,
};
use pzmm_app::{App, logging};
use pzmm_core::app_settings::UpdateMode;
use serde::Deserialize;

use crate::state::state;
use crate::texts::{UPDATE_KEY, UPDATE_URL, VERSION};
use crate::updates::{self, is_newer};

#[derive(Clone, Debug, PartialEq)]
struct Found {
    version: String,
    url: String,
    signature: String,
    important: bool,
}

#[derive(Default)]
struct Inner {
    update: Option<Found>,
    phase: Phase,
    failed_install: Option<String>,
}

impl Inner {
    fn downloads(&mut self, u: &Found, phase: Phase) {
        if self.update.as_ref() == Some(u) {
            self.phase = phase;
        }
    }
}

static STATE: Mutex<Option<Inner>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Inner) -> T) -> T {
    let mut s = STATE.lock().unwrap_or_else(|p| p.into_inner());
    f(s.get_or_insert_default())
}

const DEV: bool = cfg!(debug_assertions) && !cfg!(feature = "update-test");

const MOST: (usize, usize) = (1 << 20, 300 << 20);

pub fn start() {
    let Some(dir) = folder() else { return };
    update_store::clear_old(&dir, VERSION);
    let failed = update_store::failed_attempt(&dir, VERSION);
    if let Some(v) = &failed {
        logging::error(&format!("update: {v} was not installed"));
    }
    with(|i| i.failed_install = failed);
}

pub fn status(app: &App) -> UpdateStatus {
    let reason = installable(platform_ok(), DEV, app.game_open()).err();
    with(|i| UpdateStatus {
        version: i.update.as_ref().map(|u| u.version.clone()),
        phase: i.phase.clone(),
        important: i.update.as_ref().is_some_and(|u| u.important),
        reason: reason.map(Into::into),
        failed_install: i.failed_install.clone(),
    })
}

fn set(app: &App, f: impl FnOnce(&mut Inner)) {
    with(f);
    let now = status(app);
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(s) = state() {
            updates::receive(&s, now);
        }
    });
}

fn offered(json: &[u8], system: &str, current: &str) -> Result<Option<Found>, String> {
    #[derive(Deserialize)]
    struct File {
        url: String,
        signature: String,
    }
    #[derive(Deserialize)]
    struct Latest {
        version: String,
        #[serde(default)]
        important: bool,
        platforms: std::collections::HashMap<String, File>,
    }
    let mut l: Latest = serde_json::from_slice(json).map_err(|e| format!("latest.json: {e}"))?;
    let version = l.version.trim_start_matches(['v', 'V']).to_string();
    if !is_newer(&version, current) {
        return Ok(None);
    }
    let file = l
        .platforms
        .remove(system)
        .ok_or_else(|| format!("latest.json: nothing for {system}"))?;
    Ok(Some(Found {
        version,
        url: file.url,
        signature: file.signature,
        important: l.important,
    }))
}

fn verify(bytes: &[u8], signature: &str, key: &str, version: &str) -> Result<(), String> {
    let text = |b64: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or("signature: not readable")
    };
    let wrong = |e: minisign_verify::Error| format!("signature: {e}");
    let key = PublicKey::decode(&text(key)?).map_err(wrong)?;
    let signature = Signature::decode(&text(signature)?).map_err(wrong)?;
    key.verify(bytes, &signature, true).map_err(wrong)?;
    match signed_version(signature.trusted_comment()) {
        Some(v) if v == version => Ok(()),
        v => Err(format!(
            "signature: it is of {}, not of {version}",
            v.unwrap_or("no version")
        )),
    }
}

fn signed_version(comment: &str) -> Option<&str> {
    comment
        .split('\t')
        .find_map(|f| f.strip_prefix("version:"))
        .map(|v| v.trim_start_matches('v'))
}

const SYSTEM: &str = if cfg!(windows) {
    "windows-x86_64"
} else {
    "linux-x86_64"
};

#[cfg(feature = "update-test")]
fn fetch(url: &str, _: usize, mut p: impl FnMut(u64, Option<u64>)) -> Result<Vec<u8>, String> {
    use std::io::{Read, Write};
    let rest = url.strip_prefix("http://").ok_or("not a test address")?;
    let (host, path) = rest.split_once('/').ok_or("no path")?;
    let mut c = std::net::TcpStream::connect(host).map_err(|e| e.to_string())?;
    write!(c, "GET /{path} HTTP/1.0\r\nHost: {host}\r\n\r\n").map_err(|e| e.to_string())?;
    let mut all = Vec::new();
    c.read_to_end(&mut all).map_err(|e| e.to_string())?;
    let end = all.windows(4).position(|w| w == b"\r\n\r\n");
    let body = all.split_off(end.ok_or("no answer")? + 4);
    p(body.len() as u64, Some(body.len() as u64));
    Ok(body)
}

#[cfg(not(feature = "update-test"))]
use pzmm_core::platform::https_download as fetch;

pub fn check(app: &App, manual: bool) -> Result<UpdateStatus, String> {
    if DEV {
        return Ok(status(app));
    }
    let found = fetch(UPDATE_URL, MOST.0, |_, _| {}).and_then(|j| offered(&j, SYSTEM, VERSION));
    match found {
        Ok(Some(u)) => {
            if with(|i| i.update.as_ref() != Some(&u)) {
                let kept = kept(&u).is_some();
                set(app, |i| {
                    if i.failed_install.as_ref().is_some_and(|v| *v != u.version) {
                        i.failed_install = None;
                        if let Some(d) = folder() {
                            update_store::clear_attempt(&d);
                        }
                    }
                    i.phase = if kept { Phase::Ready } else { Phase::Available };
                    i.update = Some(u);
                });
            }
            let start = with(|i| start_download(&i.phase));
            if start && app.update_mode() != UpdateMode::Avisar && platform_ok() {
                let app = app.clone();
                std::thread::spawn(move || download(&app));
            }
        }
        Ok(None) => set(app, |i| *i = Inner::default()),
        Err(e) => {
            logging::error(&format!("update check: {e}"));
            set(app, |i| i.phase = after_failed_check(&i.phase));
            if manual {
                return Err(e);
            }
        }
    }
    Ok(status(app))
}

fn kept(u: &Found) -> Option<Vec<u8>> {
    update_store::load(&folder()?, &u.version, |b| {
        verify(b, &u.signature, UPDATE_KEY, &u.version).is_ok()
    })
}

fn download(app: &App) -> Result<(), String> {
    let u = with(|i| {
        let u = i.update.clone().ok_or("no hay ninguna versión nueva")?;
        if !start_download(&i.phase) {
            return Err("la versión nueva ya se está descargando");
        }
        i.phase = Phase::Downloading {
            done: 0,
            total: None,
        };
        Ok(u)
    })?;
    set(app, |_| {});
    let mut shown = 0;
    let got = fetch(&u.url, MOST.1, |done, total| {
        if done - shown > total.map_or(1 << 20, |t| t / 50) {
            shown = done;
            set(app, |i| i.downloads(&u, Phase::Downloading { done, total }));
        }
    })
    .and_then(|bytes| {
        verify(&bytes, &u.signature, UPDATE_KEY, &u.version)?;
        let dir = folder().ok_or("no se encuentra la carpeta de la app")?;
        update_store::save(&dir, &u.version, &bytes).map_err(|e| e.to_string())
    });
    if let Err(e) = &got {
        logging::error(&format!("update download: {e}"));
    }
    let phase = if got.is_ok() {
        Phase::Ready
    } else {
        Phase::Failed
    };
    set(app, |i| i.downloads(&u, phase));
    got
}

pub fn install(app: &App) -> Result<(), String> {
    installable(platform_ok(), DEV, app.game_open()).map_err(why_not)?;
    let mut waited = false;
    while with(|i| matches!(i.phase, Phase::Downloading { .. })) {
        waited = true;
        std::thread::sleep(Duration::from_millis(300));
    }
    let ready = with(|i| i.phase == Phase::Ready);
    if !ready && waited {
        return Err("no se pudo descargar la versión nueva".into());
    }
    if !ready {
        download(app)?;
    }
    installable(platform_ok(), DEV, app.game_open()).map_err(why_not)?;
    let r = put_in_place(true);
    if r.is_err() {
        set(app, |i| {
            i.failed_install = i.update.as_ref().map(|u| u.version.clone());
            i.phase = Phase::Available;
        });
        return r;
    }
    let _ = slint::invoke_from_event_loop(|| {
        let _ = slint::quit_event_loop();
    });
    Ok(())
}

pub fn close(app: &App) {
    let ready = with(|i| {
        let version = i.update.as_ref().map(|u| &u.version);
        let failed_before = version.is_some() && i.failed_install.as_ref() == version;
        on_close_install(app.update_mode(), &i.phase, app.game_open(), failed_before)
    });
    if !ready || installable(platform_ok(), DEV, app.game_open()).is_err() {
        return;
    }
    if let Err(e) = put_in_place(false) {
        logging::error(&format!("update install on close: {e}"));
    }
}

fn put_in_place(reopen: bool) -> Result<(), String> {
    let u = with(|i| i.update.clone()).ok_or("no hay ninguna actualización descargada")?;
    let bytes = kept(&u).ok_or("no hay ninguna actualización descargada")?;
    let dir = folder().ok_or("no se encuentra la carpeta de la app")?;
    update_store::mark_attempt(&dir, &u.version).map_err(|e| e.to_string())?;
    logging::info(&format!("installing the update to {}", u.version));
    run(&dir, &u.version, &bytes, reopen)
}

fn installer_args(reopen: bool) -> &'static [&'static str] {
    if reopen {
        &["/P", "/UPDATE", "/R", "/ARGS"]
    } else {
        &["/P", "/UPDATE"]
    }
}

#[cfg(windows)]
fn run(dir: &Path, version: &str, bytes: &[u8], reopen: bool) -> Result<(), String> {
    let setup = dir.join(format!("update-{version}-setup.exe"));
    std::fs::write(&setup, bytes).map_err(|e| e.to_string())?;
    std::process::Command::new(&setup)
        .args(installer_args(reopen))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(not(windows))]
fn run(_: &Path, _: &str, bytes: &[u8], reopen: bool) -> Result<(), String> {
    let _ = installer_args;
    let image = std::path::PathBuf::from(
        std::env::var_os("APPIMAGE").ok_or("esta copia no es un AppImage")?,
    );
    replace(&image, bytes).map_err(|e| e.to_string())?;
    if reopen {
        std::process::Command::new(&image)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(any(not(windows), test))]
fn replace(image: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut half = image.as_os_str().to_owned();
    half.push(".pzmm-tmp");
    let half = std::path::PathBuf::from(half);
    let done = std::fs::write(&half, bytes)
        .and_then(|()| std::fs::set_permissions(&half, std::fs::metadata(image)?.permissions()))
        .and_then(|()| std::fs::rename(&half, image));
    if done.is_err() {
        let _ = std::fs::remove_file(&half);
    }
    done
}
