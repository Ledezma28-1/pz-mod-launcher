use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::game::{self, Depot, Game};
use crate::platform::NoWindow;
use crate::profiles::Profile;
use crate::{CoreResult, Error};

#[derive(Debug, Clone, Serialize)]
pub struct LaunchLine {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub directory: PathBuf,
    pub env: Vec<(String, String)>,
    pub through_steam: bool,
}

impl LaunchLine {
    pub fn text(&self) -> String {
        let quote = |a: &str| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.to_string()
            }
        };
        self.env
            .iter()
            .map(|(k, v)| format!("{k}={}", quote(v)))
            .chain(std::iter::once(quote(&self.program.display().to_string())))
            .chain(self.args.iter().map(|a| quote(a)))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Clone, Default)]
pub struct ZbOptions {
    pub policy: String,
    pub verbosity: i32,
}

fn args_windows(per_windows: &[(String, Vec<String>)], system: &[u32]) -> Vec<String> {
    let parse = |k: &str| {
        k.split('.')
            .filter_map(|n| n.parse::<u32>().ok())
            .collect::<Vec<_>>()
    };
    per_windows
        .iter()
        .filter(|(k, _)| parse(k).as_slice() <= system)
        .max_by(|a, b| parse(&a.0).cmp(&parse(&b.0)))
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

pub const CRASH_FILE_PATTERN: &str = "hs_err_pid%p.log";

pub fn absolute_cache(game: &Path, cache: &Path) -> CoreResult<PathBuf> {
    let abs = std::path::absolute(cache).map_err(Error::io(cache))?;
    if inside(game, &abs)? {
        return Err(Error::Backup(format!(
            "la carpeta del perfil ({}) no puede estar dentro de la del juego",
            abs.display()
        )));
    }
    Ok(abs)
}

#[cfg(windows)]
fn inside(game: &Path, path: &Path) -> CoreResult<bool> {
    let norm = |p: &Path| crate::paths::display(&crate::paths::long(p)).to_lowercase();
    let (j, c) = (norm(game), norm(path));
    Ok(c == j || c.starts_with(&format!("{}\\", j.trim_end_matches('\\'))))
}

#[cfg(not(windows))]
fn inside(game: &Path, path: &Path) -> CoreResult<bool> {
    let game = std::path::absolute(game).map_err(Error::io(game))?;
    let real = |p: &Path| {
        p.ancestors()
            .find_map(|a| Some(fs::canonicalize(a).ok()?.join(p.strip_prefix(a).ok()?)))
            .unwrap_or_else(|| p.to_path_buf())
    };
    Ok(real(path).starts_with(real(&game)))
}

pub fn build(
    game: &Game,
    profile: &Profile,
    cache: &Path,
    zb: Option<&ZbOptions>,
) -> CoreResult<LaunchLine> {
    let native = match game.depot {
        Depot::Windows => false,
        Depot::LinuxNative if game.sandbox().is_some() => {
            return steam_line(game, profile, cache, zb);
        }
        Depot::LinuxNative => true,
        Depot::Proton => return steam_line(game, profile, cache, zb),
    };
    let cache = &absolute_cache(&game.root(), cache)?;
    let launcher = game
        .launcher
        .as_ref()
        .ok_or_else(|| Error::NotFound("ProjectZomboid64.json legible".into()))?;
    let java = game.java();
    if !java.is_file() {
        return Err(Error::NotFound(java.display().to_string()));
    }
    let mut args: Vec<String> = Vec::new();
    if let Some(o) = zb {
        args.push(if native {
            agent_arg(
                format!(
                    "-javaagent:{}",
                    game.folder.join("ZombieBuddy.jar").display()
                ),
                o,
            )
        } else {
            agent_arg("-agentlib:zbNative".into(), o)
        });
    }
    let xmx = profile.launch.xmx.trim();
    for a in &launcher.vm_args {
        if game::foreign_arg(a) {
            continue;
        }
        if !xmx.is_empty() && a.starts_with("-Xmx") {
            args.push(format!("-Xmx{xmx}"));
        } else {
            args.push(a.clone());
        }
    }
    if !xmx.is_empty() && !launcher.vm_args.iter().any(|a| a.starts_with("-Xmx")) {
        args.push(format!("-Xmx{xmx}"));
    }
    if !native {
        let so = crate::platform::windows_version().unwrap_or_else(|| vec![10, 0, 0]);
        args.extend(
            args_windows(&launcher.per_windows, &so)
                .into_iter()
                .filter(|a| !game::foreign_arg(a)),
        );
    }
    args.extend(
        profile
            .launch
            .jvm_extra
            .iter()
            .filter(|a| !is_dangerous_arg(a))
            .cloned(),
    );
    args.push(format!(
        "-XX:ErrorFile={}",
        cache.join(CRASH_FILE_PATTERN).display()
    ));
    args.push("-cp".into());
    args.push(launcher.classpath.join(if native { ":" } else { ";" }));
    args.push(launcher.class_main.clone());
    args.push(format!("-cachedir={}", cache.display()));
    if !profile.launch.modfolders.is_empty() {
        args.push("-modfolders".into());
        args.push(profile.launch.modfolders.join(","));
    }
    args.extend(
        profile
            .launch
            .game_extra
            .iter()
            .filter(|a| !is_dangerous_arg(a))
            .cloned(),
    );
    let env = if native {
        native_env(&game.folder, |k| std::env::var(k).ok())
    } else {
        Vec::new()
    };
    Ok(LaunchLine {
        program: java,
        args,
        directory: game.folder.clone(),
        env,
        through_steam: false,
    })
}

fn agent_arg(mut a: String, o: &ZbOptions) -> String {
    let mut params = Vec::new();
    if ["deny-new", "allow-all"].contains(&o.policy.as_str()) {
        params.push(format!("policy={}", o.policy));
    }
    if o.verbosity != 0 {
        params.push(format!("verbosity={}", o.verbosity));
    }
    if !params.is_empty() {
        a.push('=');
        a.push_str(&params.join(","));
    }
    a
}

/// (ZombieBuddy's `-agentlib:zbNative --` form). Steam asks the user to pick the launch option and
/// accept the options first. The safe-mode option breaks it: Steam puts `-safemode` in front, among
/// the Java options, and the game ends at once.
/// - The Windows game under Proton: the app (a Linux program) cannot start its Java. Paths go as
///   Wine sees them (`Z:/home/…`).
/// - The native game of a Flatpak Steam: from outside the sandbox Steam drops the game's
///   connection, so it has to run inside, and the profile's folder has to be one the sandbox
///   can write in.
fn steam_line(
    game: &Game,
    profile: &Profile,
    cache: &Path,
    zb: Option<&ZbOptions>,
) -> CoreResult<LaunchLine> {
    let cache = &absolute_cache(&game.root(), cache)?;
    let proton = game.depot == Depot::Proton;
    if let Some(sandbox) = game.sandbox() {
        let profile_folder = cache.parent().unwrap_or(cache);
        if !crate::platform::sandbox_sees(&sandbox, profile_folder) {
            let store = profile_folder.parent().unwrap_or(profile_folder);
            let id = sandbox.file_name().unwrap_or_default().to_string_lossy();
            return Err(Error::Backup(format!(
                "el Steam de Flatpak no puede escribir en la carpeta de perfiles: dale acceso con «flatpak override --user --filesystem='{}' {id}», reinicia Steam y vuelve a lanzar",
                store.display()
            )));
        }
    }
    let path = |p: &Path| {
        if proton {
            crate::paths::wine_path(p)
        } else {
            p.display().to_string()
        }
    };
    let mut jvm: Vec<String> = Vec::new();
    if let Some(o) = zb {
        let agent = if proton {
            "-agentlib:zbNative".to_string()
        } else {
            format!(
                "-javaagent:{}",
                game.folder.join("ZombieBuddy.jar").display()
            )
        };
        jvm.push(agent_arg(agent, o));
    }
    let xmx = profile.launch.xmx.trim();
    if !xmx.is_empty() {
        jvm.push(format!("-Xmx{xmx}"));
    }
    jvm.extend(
        profile
            .launch
            .jvm_extra
            .iter()
            .filter(|a| !is_dangerous_arg(a))
            .cloned(),
    );
    jvm.push(format!(
        "-XX:ErrorFile={}",
        path(&cache.join(CRASH_FILE_PATTERN))
    ));
    let mut play = vec![format!("-cachedir={}", path(cache))];
    if !profile.launch.modfolders.is_empty() {
        play.push("-modfolders".into());
        play.push(profile.launch.modfolders.join(","));
    }
    play.extend(
        profile
            .launch
            .game_extra
            .iter()
            .filter(|a| !is_dangerous_arg(a))
            .cloned(),
    );
    let quote = |a: &String| {
        if a.contains([' ', '"']) {
            format!("\"{}\"", a.replace('"', ""))
        } else {
            a.clone()
        }
    };
    let text = jvm
        .iter()
        .map(quote)
        .chain(std::iter::once("--".to_string()))
        .chain(play.iter().map(quote))
        .collect::<Vec<_>>()
        .join(" ");
    let (program, mut args) = steam_command(game);
    args.push(format!(
        "steam://run/{}//{}/",
        crate::PZ_APP_ID,
        percent_encode(&text)
    ));
    Ok(LaunchLine {
        program,
        args,
        directory: game.root(),
        env: Vec::new(),
        through_steam: true,
    })
}

fn steam_command(game: &Game) -> (PathBuf, Vec<String>) {
    let folder = game.folder.to_string_lossy();
    if let Some(id) = game
        .sandbox()
        .and_then(|s| s.file_name().map(|n| n.to_owned()))
    {
        (
            "flatpak".into(),
            vec!["run".into(), id.to_string_lossy().into_owned()],
        )
    } else if folder.contains("/snap/steam/") {
        ("snap".into(), vec!["run".into(), "steam".into()])
    } else {
        ("steam".into(), Vec::new())
    }
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn native_env(folder: &Path, current: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let f = folder.display();
    let after = |own: String, k: &str| match current(k).filter(|v| !v.is_empty()) {
        Some(v) => format!("{own}:{v}"),
        None => own,
    };
    let preload = "libjsig.so:libPZXInitThreads64.so";
    vec![
        (
            "LD_LIBRARY_PATH".into(),
            after(format!("{f}/natives:{f}:{f}/jre64/lib"), "LD_LIBRARY_PATH"),
        ),
        (
            "LD_PRELOAD".into(),
            match current("LD_PRELOAD").filter(|v| !v.is_empty()) {
                Some(v) => format!("{v}:{preload}"),
                None => preload.into(),
            },
        ),
        ("XMODIFIERS".into(), String::new()),
    ]
}

pub fn is_dangerous_arg(a: &str) -> bool {
    let a = a.trim().to_ascii_lowercase();
    [
        "-javaagent",
        "-agentpath",
        "-agentlib",
        "-xbootclasspath",
        "-xx:onerror",
        "-xx:onoutofmemoryerror",
        "-xx:errorfile",
        "-djava.library.path",
        "-cachedir",
        "-modfolders",
    ]
    .iter()
    .any(|p| a.starts_with(p))
}

#[derive(Debug)]
pub enum Running {
    Child(Child),
    Process(u32),
}

impl Running {
    pub fn id(&self) -> u32 {
        match self {
            Running::Child(c) => c.id(),
            Running::Process(p) => *p,
        }
    }

    pub fn code_known(&self) -> bool {
        matches!(self, Running::Child(_))
    }

    pub fn ended(&mut self) -> Option<Option<i32>> {
        match self {
            Running::Child(c) => c.try_wait().ok().flatten().map(|s| s.code()),
            Running::Process(p) => (!crate::platform::alive(*p)).then_some(None),
        }
    }

    pub fn kill(&mut self) -> std::io::Result<()> {
        match self {
            Running::Child(c) => {
                c.kill()?;
                c.wait().map(|_| ())
            }
            Running::Process(p) => crate::platform::terminate(*p),
        }
    }
}

const STEAM_START: Duration = Duration::from_secs(600);

pub fn launch(line: &LaunchLine, cancel: &AtomicBool) -> CoreResult<Running> {
    launch_within(line, STEAM_START, cancel)
}

fn launch_within(
    line: &LaunchLine,
    steam_start: Duration,
    cancel: &AtomicBool,
) -> CoreResult<Running> {
    let before = if line.through_steam {
        crate::platform::game_processes()
    } else {
        Vec::new()
    };
    let mut child = Command::new(&line.program)
        .args(&line.args)
        .envs(line.env.iter().map(|(k, v)| (k, v)))
        .no_window()
        .current_dir(&line.directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(Error::io(&line.program))?;
    if !line.through_steam {
        return Ok(Running::Child(child));
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    let start = Instant::now();
    while start.elapsed() < steam_start {
        if cancel.load(Ordering::SeqCst) {
            return Err(Error::Backup("se canceló el arranque".into()));
        }
        if let Some(p) = crate::platform::game_processes()
            .into_iter()
            .find(|p| !before.contains(p))
        {
            return Ok(Running::Process(p));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(Error::Backup(
        "Steam no arrancó el juego: mira si Steam está abierto y si muestra algún aviso. Si pregunta cómo lanzarlo, elige «Play Project Zomboid»; si ya elegiste otra opción, cámbiala en Steam (Propiedades del juego › General)"
            .into(),
    ))
}

#[derive(Debug, Clone, Serialize)]
pub enum End {
    Exited(Option<i32>),
    Idle,
    TimedOut,
}

pub fn wait(game: &mut Running, console: &Path, idle: Duration, max: Duration) -> End {
    let start = Instant::now();
    let (mut size, mut change) = (u64::MAX, Instant::now());
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if let Some(code) = game.ended() {
            return End::Exited(code);
        }
        let t = fs::metadata(console).map(|m| m.len()).unwrap_or(0);
        if t != size {
            (size, change) = (t, Instant::now());
        } else if t > 0 && change.elapsed() >= idle {
            return End::Idle;
        }
        if start.elapsed() >= max {
            return End::TimedOut;
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ConsoleReport {
    pub version: Option<String>,
    pub steam: bool,
    pub loaded: Vec<String>,
    pub overrides: Vec<(String, String)>,
    pub exceptions: Vec<String>,
    pub zb: Vec<String>,
    pub start: (usize, usize),
}

impl ConsoleReport {
    pub fn at_start(&self) -> (&[String], &[(String, String)]) {
        (
            &self.loaded[..self.start.0],
            &self.overrides[..self.start.1],
        )
    }
}

pub fn read_console(text: &str) -> ConsoleReport {
    let mut inf = ConsoleReport::default();
    let mut starting = true;
    for l in text.lines() {
        let body = l.split_once("> ").map(|(_, c)| c).unwrap_or(l);
        starting = starting
            && (inf.loaded.is_empty()
                || body.starts_with('[')
                || (l.contains(": Mod ")
                    && body
                        .strip_prefix("loading ")
                        .is_none_or(|m| !inf.loaded.iter().any(|x| x == m.trim()))));
        if let Some(v) = body.strip_prefix("version=") {
            inf.version
                .get_or_insert_with(|| v.split(" demo=").next().unwrap_or(v).to_string());
        } else if body.starts_with("SteamUtils initialised successfully") {
            inf.steam = true;
        } else if l.contains(": Mod ") && body.starts_with("loading ") {
            inf.loaded.push(body["loading ".len()..].trim().to_string());
        } else if let Some(r) = body.strip_prefix("mod \"")
            && let Some((m, path)) = r.split_once("\" overrides ")
        {
            inf.overrides.push((m.to_string(), path.trim().to_string()));
        } else if body.starts_with("[ZB]") {
            inf.zb.push(body.to_string());
        } else if body.starts_with("Exception in thread")
            || (body.starts_with("java.") && (body.contains("Exception") || body.contains("Error")))
        {
            inf.exceptions.push(body.to_string());
        }
        if starting {
            inf.start = (inf.loaded.len(), inf.overrides.len());
        }
    }
    inf
}
