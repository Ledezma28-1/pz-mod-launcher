use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use pzmm_core::platform;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::gifs;

const KEPT: u64 = 24 << 20;
const DISK: u64 = 150 << 20;
const BIGGEST: usize = 20 << 20;
const AGAIN: Duration = Duration::from_secs(120);

type Asked = Vec<Box<dyn FnOnce(Option<Image>)>>;

thread_local! {
    static READY: RefCell<Vec<(String, Image)>> = const { RefCell::new(Vec::new()) };
    static WAITING: RefCell<HashMap<String, Asked>> = RefCell::default();
    static FAILED: RefCell<HashMap<String, Instant>> = RefCell::default();
}

type Pixels = SharedPixelBuffer<Rgba8Pixel>;

const LARGEST: u64 = 7680 * 4320 * 4;

pub fn address(url: &str, updated: u32, width: u32) -> String {
    let mut out = url.to_string();
    let mut join = if url.contains('?') { '&' } else { '?' };
    if updated > 0 {
        out += &format!("{join}t={updated}");
        join = '&';
    }
    if width > 0 && url.starts_with("https://images.steamusercontent.com/") {
        out += &format!("{join}imw={width}&imh={width}&ima=fit&impolicy=Letterbox&letterbox=false");
    }
    out
}

pub fn failed(url: &str) -> bool {
    FAILED.with_borrow(|f| f.get(url).is_some_and(|t| t.elapsed() < AGAIN))
}

pub fn get(url: &str, then: impl FnOnce(Image) + 'static) {
    ask(url, |p| {
        if let Some(p) = p {
            then(p);
        }
    });
}

pub fn ask(url: &str, then: impl FnOnce(Option<Image>) + 'static) {
    let known = READY.with_borrow_mut(|r| {
        let i = r.iter().position(|(u, _)| u == url)?;
        let x = r.remove(i);
        r.push(x);
        r.last().map(|(_, p)| p.clone())
    });
    if let Some(p) = known {
        return then(Some(p));
    }
    if failed(url) {
        return then(None);
    }
    let first = WAITING.with_borrow_mut(|w| {
        let all = w.entry(url.into()).or_default();
        all.push(Box::new(then));
        all.len() == 1
    });
    if first {
        let _ = workers().send(url.into());
    }
}

fn workers() -> &'static mpsc::Sender<String> {
    static ALL: OnceLock<mpsc::Sender<String>> = OnceLock::new();
    ALL.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        std::thread::spawn(trim);
        for _ in 0..4 {
            let rx = rx.clone();
            std::thread::spawn(move || {
                loop {
                    let next = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(url) = next else { return };
                    let picture = std::panic::catch_unwind(|| read(&url).and_then(prepare));
                    let picture = picture.unwrap_or_default();
                    let _ = slint::invoke_from_event_loop(move || arrived(&url, picture));
                }
            });
        }
        tx
    })
}

fn prepare(bytes: Vec<u8>) -> Option<Pixels> {
    if gifs::is_gif(&bytes) {
        return gifs::first_frame(&bytes);
    }
    let picture = Image::load_from_data(&bytes, None).ok()?;
    let size = picture.size();
    let pixels = u64::from(size.width) * u64::from(size.height);
    (pixels * 4 <= LARGEST).then(|| picture.to_rgba8())?
}

fn arrived(url: &str, picture: Option<Pixels>) {
    let asked = WAITING
        .with_borrow_mut(|w| w.remove(url))
        .unwrap_or_default();
    let ready = picture.map(Image::from_rgba8);
    if ready.is_none() {
        FAILED.with_borrow_mut(|f| f.insert(url.into(), Instant::now()));
    }
    if let Some(p) = &ready {
        READY.with_borrow_mut(|r| {
            r.push((url.into(), p.clone()));
            let size = |i: &Image| u64::from(i.size().width) * u64::from(i.size().height) * 4;
            let mut total: u64 = r.iter().map(|x| size(&x.1)).sum();
            while total > KEPT && r.len() > 1 {
                total -= size(&r.remove(0).1);
            }
        });
    }
    asked.into_iter().for_each(|then| then(ready.clone()));
}

fn folder() -> Option<PathBuf> {
    #[cfg(feature = "demo")]
    if crate::demo::asked() {
        return Some(std::env::temp_dir().join("pzmm-demo-imagenes"));
    }
    Some(platform::config_dir()?.join(pzmm_app::IMAGES))
}

pub fn read(url: &str) -> Option<Vec<u8>> {
    #[cfg(feature = "demo")]
    if let Some(path) = url.strip_prefix("demo:") {
        return std::fs::read(path).ok();
    }
    let mut h = DefaultHasher::new();
    url.hash(&mut h);
    let path = folder()?.join(format!("{:016x}", h.finish()));
    if let Ok(b) = std::fs::read(&path) {
        return Some(b);
    }
    let bytes = platform::https_get(url, BIGGEST).ok()?;
    let part = path.with_extension(format!("{}.part", std::process::id()));
    if std::fs::create_dir_all(path.parent()?)
        .and_then(|()| std::fs::write(&part, &bytes))
        .and_then(|()| std::fs::rename(&part, &path))
        .is_err()
    {
        let _ = std::fs::remove_file(&part);
    }
    Some(bytes)
}

fn trim() {
    let Some(all) = folder().and_then(|d| std::fs::read_dir(d).ok()) else {
        return;
    };
    let mut files: Vec<_> = all
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?, e.path())))
        .filter(|(m, _)| m.is_file())
        .collect();
    files.sort_by_key(|(m, _)| std::cmp::Reverse(m.modified().ok()));
    let mut total = 0;
    for (m, path) in files {
        total += m.len();
        if total > DISK {
            let _ = std::fs::remove_file(path);
        }
    }
}
