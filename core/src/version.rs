use std::fmt;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Version {
    #[serde(alias = "mayor")]
    pub major: u32,
    #[serde(alias = "menor")]
    pub minor: u32,
    #[serde(default)]
    pub patch: u32,
}

pub const NEWEST_KNOWN: Version = Version::new(42, 23);

impl Version {
    pub const fn new(major: u32, minor: u32) -> Self {
        Version {
            major,
            minor,
            patch: 0,
        }
    }

    pub const fn with_patch(self, patch: u32) -> Self {
        Version { patch, ..self }
    }

    pub fn parse(t: &str) -> Option<Version> {
        let t = t.trim();
        if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return None;
        }
        let mut parts = t.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = match parts.next() {
            Some(m) => m.parse().ok()?,
            None => 0,
        };
        if parts.any(|p| p.parse::<u32>().is_err()) {
            return None;
        }
        Some(Version::new(major, minor))
    }

    pub fn from_mod_info(t: &str, patch: u32) -> Option<Version> {
        let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let number = |s: &str| s.parse::<u32>().unwrap_or(0);
        let t = t.trim();
        let n = digits(t);
        let major = number(&t[..n]);
        let rest = t[n..].strip_prefix('.').filter(|_| n > 0)?;
        let n = digits(rest);
        let (minor, mut rest) = (number(&rest[..n]), &rest[n..]);
        let mut found = Version::new(major, minor).with_patch(patch);
        if n == 0 || minor > 999 {
            return None;
        }
        if let Some(p) = rest.strip_prefix('.')
            && digits(p) > 0
        {
            found.patch = number(&p[..digits(p)]);
            rest = &p[digits(p)..];
        }
        let suffix_ok = rest.is_empty()
            || (rest.starts_with(|c: char| c.is_ascii_alphabetic() || "_+-".contains(c))
                && rest
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_+.-".contains(c)));
        (suffix_ok && found.patch <= 999).then_some(found)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)?;
        if self.patch > 0 {
            write!(f, ".{}", self.patch)?;
        }
        Ok(())
    }
}

pub fn pick_folder<'a>(names: impl IntoIterator<Item = &'a str>, game: Version) -> Option<&'a str> {
    names
        .into_iter()
        .filter_map(|n| Some((Version::parse(n)?, n)))
        .filter(|(v, _)| v.major == game.major && *v <= game)
        .max()
        .map(|(_, n)| n)
}
