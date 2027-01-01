use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::class_file::Class;
use crate::mods::ScannedMod;
use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum What {
    Programs,
    Internet,
    Native,
    LoadsCode,
    Hidden,
    Obfuscated,
    Loose,
    Unreadable,
    Text,
    Files,
    Script,
    Reflection,
    Patches,
    Clipboard,
}

impl What {
    pub fn serious(self) -> bool {
        self < What::Files
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Risk {
    pub what: What,
    pub at: String,
    pub with: String,
    pub times: usize,
}

const CALLS: [(&str, What); 46] = [
    ("java/lang/ProcessBuilder", What::Programs),
    ("java/lang/Runtime.exec", What::Programs),
    ("java/awt/Desktop", What::Programs),
    ("java/net/Socket", What::Internet),
    ("java/net/ServerSocket", What::Internet),
    ("java/net/DatagramSocket", What::Internet),
    ("java/net/URL.openConnection", What::Internet),
    ("java/net/URL.openStream", What::Internet),
    ("java/net/URL.getContent", What::Internet),
    ("java/net/HttpURLConnection", What::Internet),
    ("java/net/http/", What::Internet),
    ("javax/net/", What::Internet),
    ("java/nio/channels/SocketChannel", What::Internet),
    (
        "java/nio/channels/AsynchronousSocketChannel",
        What::Internet,
    ),
    ("java/nio/channels/DatagramChannel", What::Internet),
    ("okhttp3/", What::Internet),
    ("org/javacord/", What::Internet),
    ("java/lang/System.load", What::Native),
    ("java/lang/System.loadLibrary", What::Native),
    ("java/lang/Runtime.load", What::Native),
    ("java/lang/Runtime.loadLibrary", What::Native),
    ("java/lang/foreign/", What::Native),
    ("com/sun/jna/", What::Native),
    ("org/lwjgl/system/Library", What::Native),
    ("java/net/URLClassLoader", What::LoadsCode),
    ("java/lang/ClassLoader.defineClass", What::LoadsCode),
    (
        "java/lang/invoke/MethodHandles$Lookup.defineClass",
        What::LoadsCode,
    ),
    (
        "java/lang/invoke/MethodHandles$Lookup.defineHiddenClass",
        What::LoadsCode,
    ),
    ("com/sun/tools/attach/", What::LoadsCode),
    ("javax/script/", What::LoadsCode),
    ("javax/tools/", What::LoadsCode),
    ("java/io/FileOutputStream", What::Files),
    ("java/io/FileWriter", What::Files),
    ("java/io/RandomAccessFile", What::Files),
    ("java/io/File.delete", What::Files),
    ("java/nio/file/Files.write", What::Files),
    ("java/nio/file/Files.writeString", What::Files),
    ("java/nio/file/Files.newOutputStream", What::Files),
    ("java/nio/file/Files.newBufferedWriter", What::Files),
    ("java/nio/file/Files.delete", What::Files),
    ("java/nio/file/Files.copy", What::Files),
    ("java/lang/reflect/", What::Reflection),
    ("java/lang/Class.forName", What::Reflection),
    ("java/lang/instrument/", What::Patches),
    ("java/awt/datatransfer/", What::Clipboard),
    ("java/awt/Robot", What::Clipboard),
];

const TEXTS: [&str; 28] = [
    "discord.com/api/webhooks",
    "discordapp.com/api/webhooks",
    "api.telegram.org",
    "pastebin.com/raw",
    "webhook.site",
    "iplogger",
    "grabify",
    "powershell",
    "cmd.exe",
    "mshta",
    "rundll32",
    "regsvr32",
    "schtasks",
    "certutil",
    "bitsadmin",
    "add-mppreference",
    "set-mppreference",
    "currentversion\\run",
    "start menu\\programs\\startup",
    "chrome\\user data",
    "chrome/user data",
    "logins.json",
    "key4.db",
    "cookies.sqlite",
    "loginusers.vdf",
    "wallet.dat",
    ".ssh/id_",
    "discord\\local storage",
];

const LOADERS: [&str; 3] = [
    "java/lang/ClassLoader",
    "java/security/SecureClassLoader",
    "java/net/URLClassLoader",
];

const MAX_DEPTH: usize = 3;
const MAX_BYTES: u64 = 256 << 20;
const MAX_ENTRY: u64 = 64 << 20;
const HEAD: u64 = 64 << 10;
const MAX_NAME: usize = 120;

fn matches(name: &str, rule: &str) -> bool {
    match name.strip_prefix(rule) {
        Some("") => true,
        Some(rest) => rule.ends_with('/') || (!rule.contains('.') && rest.starts_with('$')),
        None => false,
    }
}

fn unpacked(s: &str) -> Option<String> {
    let b = s.trim_end_matches('=').as_bytes();
    if s.len() < 16 || s.len() > 64 << 10 || !s.len().is_multiple_of(4) {
        return None;
    }
    let (mut out, mut bits, mut n) = (Vec::new(), 0u32, 0);
    for &c in b {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    String::from_utf8(out).ok()
}

pub(crate) fn short(s: &str) -> String {
    let odd = |c: &char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let mut out: String = s.chars().filter(|c| !odd(c)).take(MAX_NAME + 1).collect();
    if out.chars().count() > MAX_NAME {
        out.pop();
        out.push('…');
    }
    out
}

#[derive(Default)]
struct Found {
    all: BTreeMap<What, Risk>,
    classes: usize,
    short: usize,
    read: u64,
}

impl Found {
    fn add(&mut self, what: What, at: &str, with: &str) {
        self.all
            .entry(what)
            .or_insert_with(|| Risk {
                what,
                at: short(at),
                with: short(with),
                times: 0,
            })
            .times += 1;
    }

    fn class(&mut self, name: &str, bytes: Vec<u8>) {
        self.classes += 1;
        let at = name
            .strip_suffix(".class")
            .unwrap_or(name)
            .replace('/', ".");
        let simple = at.rsplit('.').next().unwrap_or_default();
        self.short += usize::from(simple.chars().count() <= 2);
        let Ok(c) = Class::read(bytes) else {
            self.add(What::Unreadable, name, "");
            return;
        };
        let classes = c.class_refs();
        let methods: Vec<String> = c
            .references()
            .into_iter()
            .map(|(class, name, _)| format!("{class}.{name}"))
            .collect();
        let mut seen: BTreeMap<What, &str> = BTreeMap::new();
        for (rule, what) in CALLS {
            let names = if rule.contains('.') {
                &methods
            } else {
                &classes
            };
            if let Some(n) = names.iter().find(|n| matches(n, rule)) {
                seen.entry(what).or_insert(n);
            }
        }
        for (what, with) in seen {
            self.add(what, &at, &with.replace('/', "."));
        }
        if let Ok(m) = c.members()
            && let Some(s) = m.super_class.filter(|s| LOADERS.contains(&s.as_str()))
        {
            self.add(What::LoadsCode, &at, &s.replace('/', "."));
        }
        let text = c.texts().find_map(|t| {
            let has = |t: &str| {
                let low = t.to_lowercase();
                TEXTS.iter().find(|x| low.contains(**x)).copied()
            };
            has(t).or_else(|| has(&unpacked(t)?))
        });
        if let Some(t) = text {
            self.add(What::Text, &at, t);
        }
    }

    fn zip(&mut self, z: &mut zip::ZipArchive<impl Read + Seek>, within: &str, depth: usize) {
        for k in 0..z.len() {
            let Ok(mut e) = z.by_index(k) else {
                self.add(What::Unreadable, within, "");
                continue;
            };
            let Ok(name) = e.name().map(|n| format!("{within}{n}")) else {
                self.add(What::Unreadable, within, "");
                continue;
            };
            let folder = e.is_dir();
            let name = name.trim_end_matches('/').to_string();
            if self.read >= MAX_BYTES {
                self.add(What::Unreadable, &name, "");
                return;
            }
            let mut b = Vec::new();
            let mut ok = e.by_ref().take(HEAD).read_to_end(&mut b).is_ok();
            if ok && b.is_empty() && folder {
                continue;
            }
            let class = b.starts_with(&[0xCA, 0xFE, 0xBA, 0xBE]);
            let zip = b.starts_with(b"PK\x03\x04");
            if ok && (class || zip || b.starts_with(b"MZ")) {
                ok = e.by_ref().take(MAX_ENTRY).read_to_end(&mut b).is_ok()
                    && b.len() as u64 <= MAX_ENTRY;
            }
            self.read += b.len() as u64;
            drop(e);
            let ending = name.rsplit('.').next().unwrap_or_default().to_lowercase();
            if !ok || (ending == "class" && !class) {
                self.add(What::Unreadable, &name, "");
            } else if class {
                if ending != "class" {
                    self.add(What::Hidden, &name, "class");
                }
                self.class(&name, b);
            } else if zip {
                if ending != "jar" && ending != "zip" {
                    self.add(What::Hidden, &name, "zip");
                }
                if depth < MAX_DEPTH {
                    self.open(Cursor::new(b), &name, &format!("{name}!/"), depth + 1);
                } else {
                    self.add(What::Unreadable, &name, "");
                }
            } else if is_program(&b) {
                self.add(What::Native, &name, "");
                let plain = name.rsplit('/').next().is_some_and(|n| !n.contains('.'));
                if !plain && !["dll", "so", "dylib", "jnilib", "exe"].contains(&ending.as_str()) {
                    self.add(What::Hidden, &name, "exe");
                }
            }
        }
    }

    fn jar(&mut self, jar: &Path) {
        let name = jar.file_name().unwrap_or_default().to_string_lossy();
        match std::fs::File::open(paths::long(jar)) {
            Ok(f) => self.open(std::io::BufReader::new(f), &name, "", 0),
            Err(_) => self.add(What::Unreadable, &name, ""),
        }
    }

    fn open(&mut self, mut f: impl Read + Seek, name: &str, within: &str, depth: usize) {
        let index = index_of(&mut f);
        match zip::ZipArchive::new(f) {
            Ok(mut z) => {
                if index != Some((z.central_directory_start(), z.len())) {
                    self.add(What::Unreadable, name, "");
                }
                self.zip(&mut z, within, depth);
            }
            Err(_) => self.add(What::Unreadable, name, ""),
        }
    }

    fn done(mut self) -> Vec<Risk> {
        if self.classes >= 10 && self.short * 10 >= self.classes * 8 {
            self.add(What::Obfuscated, "", "");
            let n = self.short;
            self.all.entry(What::Obfuscated).and_modify(|r| r.times = n);
        }
        self.all.into_values().collect()
    }
}

fn index_of(f: &mut (impl Read + Seek)) -> Option<(u64, usize)> {
    const END: usize = 22;
    const ENTRY: usize = 46;
    let two = |b: &[u8], i: usize| usize::from(u16::from_le_bytes([b[i], b[i + 1]]));
    let four = |b: &[u8], i: usize| {
        u64::from(u32::from_le_bytes(b[i..i + 4].try_into().expect("4 bytes")))
    };
    let size = f.seek(SeekFrom::End(0)).ok()?;
    let from = size.saturating_sub(END as u64 + u64::from(u16::MAX));
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut tail = Vec::new();
    f.read_to_end(&mut tail).ok()?;
    let at = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let end = tail.get(at..at + END)?;
    let (length, start) = (four(end, 12), four(end, 16));
    if at + END + two(end, 20) != tail.len()
        || start + length != from + at as u64
        || length > MAX_ENTRY
    {
        return None;
    }
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut index = Vec::new();
    f.by_ref().take(length).read_to_end(&mut index).ok()?;
    f.seek(SeekFrom::Start(0)).ok()?;
    let (mut left, mut files) = (index.as_slice(), 0);
    while !left.is_empty() {
        let entry = left.get(..ENTRY)?;
        if !entry.starts_with(b"PK\x01\x02") {
            return None;
        }
        left = left.get(ENTRY + two(entry, 28) + two(entry, 30) + two(entry, 32)..)?;
        files += 1;
    }
    Some((start, files))
}

const LOOSE: [&str; 8] = ["exe", "dll", "so", "dylib", "lnk", "scr", "msi", "vbs"];
const SCRIPTS: [&str; 4] = ["bat", "cmd", "ps1", "sh"];

const MAX_FILES: usize = 200_000;

#[derive(Debug)]
pub(crate) struct Kept {
    stamp: Vec<(PathBuf, Option<(u64, SystemTime)>)>,
    review: Option<(Vec<Risk>, String)>,
}

fn stamp(p: &Path) -> Option<(u64, SystemTime)> {
    let md = std::fs::metadata(paths::long(p)).ok()?;
    Some((md.len(), md.modified().ok()?))
}

pub fn of_mod(m: &ScannedMod) -> Option<(Vec<Risk>, String)> {
    let mut kept = m.data.java.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = kept
        .as_ref()
        .is_some_and(|k| k.stamp.iter().all(|(p, s)| stamp(p) == *s));
    if !fresh {
        *kept = Some(read_mod(m));
    }
    kept.as_ref()?.review.clone()
}

pub fn all_files(mark: &str) -> &str {
    mark.split(' ').next().unwrap_or_default()
}

fn read_mod(m: &ScannedMod) -> Kept {
    let java = m.info.as_ref().and_then(|i| i.java.as_ref());
    let named = java.iter().flat_map(|j| &j.candidates);
    let named: Vec<PathBuf> = named
        .filter_map(|c| Some(plain(&crate::zb::jar_path(m, &c.jar)?)))
        .collect();
    let is_jar = |p: &PathBuf| runs(p) == Some(None);
    let media = m.relative_paths().iter();
    let media = media.filter(|r| runs(r.as_ref()) == Some(None)).count();
    if named.is_empty() && media == 0 && !walk(&m.folder, false).0.iter().any(is_jar) {
        return Kept {
            stamp: Vec::new(),
            review: None,
        };
    }
    let roots: Vec<PathBuf> = m.roots().iter().map(|r| plain(r)).collect();
    let used = |f: &Path| {
        let rest = f.strip_prefix(&m.folder).unwrap_or(f);
        let media = rest.iter().any(|x| x.eq_ignore_ascii_case("media"));
        !media || roots.iter().any(|r| f.starts_with(r))
    };
    let (all, cut) = walk(&m.folder, true);
    let mut found: BTreeMap<String, (PathBuf, Option<What>, bool)> = BTreeMap::new();
    let named = named.into_iter().map(|f| (f, true));
    for (f, used) in all.into_iter().map(|f| (f.clone(), used(&f))).chain(named) {
        let Some(what) = runs(&f) else { continue };
        let at = f.strip_prefix(&m.folder).unwrap_or(&f);
        let mut at = at.to_string_lossy().replace('\\', "/");
        if cfg!(windows) {
            at = at.to_lowercase();
        }
        found.entry(at).or_insert((f, what, false)).2 |= used;
    }
    let mut stamps = BTreeMap::new();
    for (f, ..) in found.values() {
        for p in [Some(f.as_path()), f.parent()].into_iter().flatten() {
            stamps.insert(p.to_path_buf(), stamp(p));
        }
    }
    let mark = |only_used: bool| {
        let files = found.iter().filter(|(_, v)| v.2 || !only_used);
        let each: Vec<String> = files
            .map(|(at, (f, ..))| format!("{at}:{}", crate::zb::jar_hash(f).unwrap_or_default()))
            .collect();
        crate::backups::sha256_of(each.join("\n").as_bytes())
    };
    let mark = format!("{} {}", mark(false), mark(true));
    let mut risks = Found::default();
    for (f, what, used) in found.values() {
        match what {
            _ if !used => {}
            None => risks.jar(f),
            Some(what) => {
                let at = f.strip_prefix(&m.folder).unwrap_or(f).to_string_lossy();
                risks.add(*what, &at.replace('\\', "/"), "");
            }
        }
    }
    if cut {
        risks.add(What::Unreadable, "", "");
    }
    Kept {
        stamp: stamps.into_iter().collect(),
        review: Some((risks.done(), mark)),
    }
}

fn plain(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\")
        .map_or_else(|| p.to_path_buf(), PathBuf::from)
}

fn runs(f: &Path) -> Option<Option<What>> {
    let ending = f.extension()?.to_string_lossy().to_lowercase();
    match ending.as_str() {
        "jar" => Some(None),
        x if LOOSE.contains(&x) => Some(Some(What::Loose)),
        x if SCRIPTS.contains(&x) => Some(Some(What::Script)),
        _ => None,
    }
}

fn walk(folder: &Path, media: bool) -> (Vec<PathBuf>, bool) {
    let mut out = Vec::new();
    let mut left = MAX_FILES;
    let mut dirs = vec![folder.to_path_buf()];
    while let Some(d) = dirs.pop() {
        let entries = std::fs::read_dir(paths::long(&d));
        for e in entries.into_iter().flatten().flatten() {
            left = left.saturating_sub(1);
            if left == 0 {
                return (out, true);
            }
            let (p, Ok(kind)) = (d.join(e.file_name()), e.file_type()) else {
                continue;
            };
            if !kind.is_dir() {
                if runs(&p).is_some() {
                    out.push(p);
                }
            } else if media || !e.file_name().eq_ignore_ascii_case("media") {
                dirs.push(p);
            }
        }
    }
    (out, false)
}

fn is_program(b: &[u8]) -> bool {
    let windows = b.starts_with(b"MZ")
        && b.get(0x3c..0x40)
            .and_then(|x| b.get(u32::from_le_bytes(x.try_into().ok()?) as usize..))
            .is_some_and(|x| x.starts_with(b"PE\0\0"));
    windows || b.starts_with(b"\x7fELF") || b.starts_with(&[0xCF, 0xFA, 0xED, 0xFE])
}
