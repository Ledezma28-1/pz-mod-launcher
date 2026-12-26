use std::ops::Range;

pub const STRONG: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDER: u8 = 4;
pub const STRUCK: u8 = 8;
const TOGETHER: char = '\u{2060}';

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Text(String),
    Break,
    Rule,
    Image(String),
    Video(String),
    Link(String, Vec<Node>),
    Quote(Option<String>, Vec<Node>),
    Code(Vec<Node>),
    List(bool, Vec<Vec<Node>>),
    Table(Vec<(bool, Vec<Vec<Node>>)>),
    Style(&'static str, Vec<Node>),
}

const STYLES: [&str; 8] = ["b", "i", "u", "strike", "h1", "h2", "h3", "spoiler"];
const CONTAINERS: [&str; 9] = [
    "url", "quote", "code", "list", "olist", "table", "tr", "th", "td",
];
const LITERALS: [&str; 3] = ["img", "noparse", "previewyoutube"];
const DEEPEST: usize = 50;

pub fn safe_link(text: &str) -> Option<String> {
    let t = text.trim();
    let t = if t.starts_with("www.") {
        format!("https://{t}")
    } else {
        t.to_string()
    };
    let (scheme, rest) = t.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let host = rest.split(['/', '?', '#']).next()?;
    let good = matches!(scheme.as_str(), "http" | "https")
        && !host.is_empty()
        && !host.contains(|c: char| c.is_whitespace() || "<>\"\\^`{|}".contains(c));
    good.then(|| {
        format!(
            "{scheme}://{}{}",
            rest.replace(' ', "%20"),
            if rest.len() == host.len() { "/" } else { "" }
        )
    })
}

pub fn image_url(text: &str) -> Option<String> {
    safe_link(text).map(|u| u.replacen("http://", "https://", 1))
}

#[derive(Debug)]
enum Raw {
    Text(String),
    Tag {
        tag: String,
        arg: Option<String>,
        children: Vec<Raw>,
    },
}

fn tag_at(s: &str) -> Option<(bool, String, Option<String>, usize)> {
    let body = s.strip_prefix('[')?;
    let (closes, body) = body.strip_prefix('/').map_or((false, body), |b| (true, b));
    let n = body
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '*'))
        .filter(|n| *n > 0)?;
    let (name, rest) = body.split_at(n);
    let before = s.len() - rest.len();
    let (arg, len) = if rest.starts_with(']') {
        (None, before + 1)
    } else {
        let given = rest.strip_prefix('=')?;
        let end = given.find(']')?;
        let quotes = ['"', '\''];
        let x = &given[..end];
        let x = x.strip_prefix(quotes).unwrap_or(x);
        (
            Some(x.strip_suffix(quotes).unwrap_or(x).to_string()),
            before + 1 + end + 1,
        )
    };
    Some((closes, name.to_ascii_lowercase(), arg, len))
}

fn tree(s: &str) -> Vec<Raw> {
    let mut open: Vec<(String, Option<String>, Vec<Raw>)> = vec![(String::new(), None, Vec::new())];
    fn close(open: &mut Vec<(String, Option<String>, Vec<Raw>)>, down_to: usize) {
        while open.len() > down_to {
            let (tag, arg, children) = open.pop().unwrap_or_default();
            if let Some(up) = open.last_mut() {
                up.2.push(Raw::Tag { tag, arg, children });
            }
        }
    }
    let put = |open: &mut Vec<(String, Option<String>, Vec<Raw>)>, x: Raw| {
        if let Some(up) = open.last_mut() {
            up.2.push(x);
        }
    };
    let (mut at, mut from) = (0, 0);
    while let Some(i) = s[at..].find('[').map(|i| i + at) {
        let Some((closes, tag, arg, len)) = tag_at(&s[i..]) else {
            at = i + 1;
            continue;
        };
        if i > from {
            put(&mut open, Raw::Text(s[from..i].into()));
        }
        (at, from) = (i + len, i + len);
        let name = tag.as_str();
        if !closes && LITERALS.contains(&name) {
            let mark = format!("[/{name}]");
            let end = (at..s.len()).find(|k| {
                s.as_bytes()[*k..].len() >= mark.len()
                    && s.as_bytes()[*k..*k + mark.len()].eq_ignore_ascii_case(mark.as_bytes())
            });
            let inside = s[at..end.unwrap_or(s.len())].to_string();
            put(
                &mut open,
                Raw::Tag {
                    tag,
                    arg,
                    children: vec![Raw::Text(inside)],
                },
            );
            at = end.map_or(s.len(), |e| e + mark.len());
            from = at;
        } else if !closes && name == "hr" {
            put(
                &mut open,
                Raw::Tag {
                    tag,
                    arg,
                    children: Vec::new(),
                },
            );
        } else if !closes && name == "*" {
            if let Some(k) = open
                .iter()
                .rposition(|o| matches!(o.0.as_str(), "list" | "olist" | "*"))
                .filter(|k| open[*k].0 == "*")
            {
                close(&mut open, k);
            }
            if open.len() > DEEPEST {
                put(&mut open, Raw::Text(s[i..i + len].into()));
            } else {
                open.push((tag, arg, Vec::new()));
            }
        } else if !closes
            && open.len() <= DEEPEST
            && (STYLES.contains(&name) || CONTAINERS.contains(&name))
        {
            open.push((tag, arg, Vec::new()));
        } else if let Some(k) = open
            .iter()
            .rposition(|o| closes && o.0 == tag)
            .filter(|k| *k > 0)
        {
            close(&mut open, k);
        } else {
            put(&mut open, Raw::Text(s[i..i + len].into()));
        }
    }
    if from < s.len() {
        put(&mut open, Raw::Text(s[from..].into()));
    }
    close(&mut open, 1);
    open.pop().map(|o| o.2).unwrap_or_default()
}

fn plain(all: &[Raw]) -> String {
    all.iter()
        .map(|x| match x {
            Raw::Text(t) => t.clone(),
            Raw::Tag { children, .. } => plain(children),
        })
        .collect()
}

fn text_nodes(t: &str) -> Vec<Node> {
    let mut out = Vec::new();
    for (i, line) in t.split('\n').enumerate() {
        if i > 0 {
            out.push(Node::Break);
        }
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !line.is_empty() {
            out.push(Node::Text(line.into()));
        }
    }
    out
}

fn convert(all: Vec<Raw>) -> Vec<Node> {
    let mut out = Vec::new();
    for x in all {
        let (tag, arg, children) = match x {
            Raw::Text(t) => {
                out.extend(text_nodes(&t));
                continue;
            }
            Raw::Tag { tag, arg, children } => (tag, arg, children),
        };
        let content = if let Some(Raw::Text(t)) = children.first() {
            t.clone()
        } else {
            String::new()
        };
        match tag.as_str() {
            "hr" => out.push(Node::Rule),
            "img" => match image_url(&content) {
                Some(src) => out.push(Node::Image(src)),
                None if content.trim().is_empty() => {}
                None => out.push(Node::Text(content.trim().into())),
            },
            "previewyoutube" => {
                let id = arg
                    .as_deref()
                    .unwrap_or(&content)
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if (6..=20).contains(&id.len())
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                {
                    out.push(Node::Video(id));
                }
            }
            "code" => out.push(Node::Code(trim(convert(children)))),
            "noparse" => out.extend(text_nodes(&content)),
            "url" => {
                let href = safe_link(&arg.unwrap_or_else(|| plain(&children)));
                let children = convert(children);
                match href {
                    Some(h) => out.push(Node::Link(
                        h.clone(),
                        if children.is_empty() {
                            vec![Node::Text(h)]
                        } else {
                            children
                        },
                    )),
                    None => out.extend(children),
                }
            }
            "quote" => out.push(Node::Quote(
                arg.and_then(|a| a.split(';').next().map(String::from))
                    .filter(|a| !a.is_empty()),
                trim(convert(children)),
            )),
            "list" | "olist" => out.push(Node::List(
                tag == "olist",
                children
                    .into_iter()
                    .filter_map(|c| {
                        if let Raw::Tag { tag, children, .. } = c {
                            (tag == "*").then(|| trim(convert(children)))
                        } else {
                            None
                        }
                    })
                    .collect(),
            )),
            "table" => {
                let rows = children.into_iter().filter_map(|r| {
                    if let Raw::Tag { tag, children, .. } = r {
                        (tag == "tr").then_some(children)
                    } else {
                        None
                    }
                });
                let rows = rows.map(|r| {
                    let cells: Vec<(bool, Vec<Raw>)> = r
                        .into_iter()
                        .filter_map(|c| {
                            if let Raw::Tag { tag, children, .. } = c {
                                matches!(tag.as_str(), "td" | "th")
                                    .then_some((tag == "th", children))
                            } else {
                                None
                            }
                        })
                        .collect();
                    (
                        cells.iter().any(|c| c.0),
                        cells
                            .into_iter()
                            .map(|c| trim(convert(c.1)))
                            .collect::<Vec<_>>(),
                    )
                });
                out.push(Node::Table(rows.filter(|r| !r.1.is_empty()).collect()));
            }
            t => match STYLES.iter().find(|s| **s == t) {
                Some(s) => {
                    let children = convert(children);
                    out.push(Node::Style(
                        s,
                        if s.starts_with('h') {
                            trim(children)
                        } else {
                            children
                        },
                    ));
                }
                None => out.extend(convert(children)),
            },
        }
    }
    out
}

fn trim(mut n: Vec<Node>) -> Vec<Node> {
    let from = n.iter().take_while(|x| **x == Node::Break).count();
    n.drain(..from);
    while n.last() == Some(&Node::Break) {
        n.pop();
    }
    n
}

fn compact(n: Vec<Node>) -> Vec<Node> {
    let block = |x: Option<&Node>| {
        matches!(
            x,
            Some(Node::List(..) | Node::Table(_) | Node::Quote(..) | Node::Code(_) | Node::Rule)
        ) || matches!(x, Some(Node::Style(s, _)) if s.starts_with('h'))
    };
    let mut out: Vec<Node> = Vec::new();
    let mut all = n.into_iter().peekable();
    while let Some(x) = all.next() {
        if x == Node::Break
            && (block(out.last())
                || block(all.peek())
                || out.iter().rev().take_while(|b| **b == Node::Break).count() >= 2)
        {
            continue;
        }
        out.push(x);
    }
    trim(out)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    pub text: String,
    pub styles: Vec<(Range<usize>, u8)>,
    pub links: Vec<(Range<usize>, String)>,
    pub spoiler: Option<(usize, Range<usize>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Line(Line),
    Rule,
    Image(String),
    Video(String),
    Table(Vec<(bool, Vec<Vec<Block>>)>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub what: What,
    pub above: Gap,
    pub outside: Gap,
    pub below: Gap,
    pub left: f32,
    pub boxed: u8,
    pub opens: bool,
    pub closes: bool,
    pub marker: Option<String>,
    pub size: f32,
    pub title: bool,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Gap {
    pub px: f32,
    pub lines: f32,
}

#[derive(Clone, Default)]
struct Mark {
    bits: u8,
    link: Option<String>,
    spoiler: Option<usize>,
    size: f32,
    title: bool,
    heading: bool,
    depth: usize,
}

#[derive(Default)]
struct Writer {
    out: Vec<Block>,
    line: Line,
    fixed: Gap,
    margin: f32,
    outside: Gap,
    left: f32,
    boxed: u8,
    opens: bool,
    marker: Option<String>,
    spoilers: usize,
}

impl Writer {
    fn gap(&mut self) -> Gap {
        let g = Gap {
            px: self.fixed.px + std::mem::take(&mut self.margin),
            lines: self.fixed.lines,
        };
        self.fixed = Gap::default();
        g
    }

    fn put(&mut self, what: What, m: &Mark) {
        let above = self.gap();
        let opens = std::mem::take(&mut self.opens);
        self.out.push(Block {
            what,
            above,
            outside: std::mem::take(&mut self.outside),
            below: Gap::default(),
            left: self.left,
            boxed: self.boxed,
            opens,
            closes: false,
            marker: self.marker.take(),
            size: m.size,
            title: m.title,
            height: if m.heading { 1.3 } else { 1.5 },
        });
    }

    fn end_line(&mut self, m: &Mark) {
        let mut l = std::mem::take(&mut self.line);
        if self.boxed != 2 {
            let n = l.text.trim_end_matches(' ').len();
            l.text.truncate(n);
            l.styles.iter_mut().for_each(|s| s.0.end = s.0.end.min(n));
            l.links.iter_mut().for_each(|s| s.0.end = s.0.end.min(n));
        }
        if !l.text.is_empty() {
            self.put(What::Line(l), m);
        }
    }

    fn before(&mut self, margin: f32, m: &Mark) {
        self.end_line(m);
        self.margin = self.margin.max(margin);
    }

    fn text(&mut self, t: &str, m: &Mark) {
        let l = &mut self.line;
        let from = l.text.len();
        for c in t.chars() {
            if c.is_ascii_alphanumeric() && l.text.ends_with('/') {
                l.text.push(TOGETHER);
            }
            if self.boxed == 2 {
                l.text.push(if c == '\t' { ' ' } else { c });
            } else if !(c.is_whitespace() && c != '\u{a0}') {
                l.text.push(c);
            } else if !l.text.is_empty() && !l.text.ends_with(' ') {
                l.text.push(' ');
            }
        }
        let range = from..l.text.len();
        if range.is_empty() {
            return;
        }
        if m.bits > 0 {
            l.styles.push((range.clone(), m.bits));
        }
        if let Some(h) = &m.link {
            l.links.push((range.clone(), h.clone()));
        }
        self.cover(m, range);
    }

    fn edge(&mut self, m: &Mark) {
        let from = self.line.text.len();
        self.line.text.push('\u{2006}');
        self.cover(m, from..self.line.text.len());
    }

    fn cover(&mut self, m: &Mark, range: Range<usize>) {
        if let Some(n) = m.spoiler {
            match &mut self.line.spoiler {
                Some((_, r)) => r.end = range.end,
                other => *other = Some((n, range)),
            }
        }
    }

    fn new_line(&mut self, m: &Mark) {
        if !self.line.text.trim().is_empty() {
            return self.end_line(m);
        }
        self.line = Line::default();
        self.fixed.px += std::mem::take(&mut self.margin);
        self.fixed.lines += m.size;
    }

    fn boxed(&mut self, kind: u8, m: &Mark, inside: impl FnOnce(&mut Writer)) {
        self.before(8.0, m);
        if self.boxed > 0 {
            self.left += 11.0;
            inside(self);
            self.left -= 11.0;
        } else {
            self.outside = self.gap();
            (self.boxed, self.opens) = (kind, true);
            inside(self);
            if self.opens {
                self.put(What::Line(Line::default()), m);
            }
            let below = self.gap();
            if let Some(b) = self.out.last_mut() {
                (b.below, b.closes) = (below, true);
            }
            self.boxed = 0;
        }
        self.margin = 8.0;
    }

    fn nodes(&mut self, all: &[Node], m: &Mark) {
        let mut first = true;
        for n in all {
            match n {
                Node::Text(t) => {
                    self.text(t, m);
                    continue;
                }
                Node::Break => self.new_line(m),
                Node::Rule => {
                    self.before(12.0, m);
                    self.put(What::Rule, m);
                    self.margin = 12.0;
                }
                Node::Image(src) => {
                    self.before(8.0, m);
                    self.put(What::Image(src.clone()), m);
                    self.margin = 8.0;
                }
                Node::Video(id) => {
                    self.end_line(m);
                    self.put(
                        What::Video(format!("https://www.youtube.com/watch?v={id}")),
                        m,
                    );
                }
                Node::Link(h, c) => self.nodes(
                    c,
                    &Mark {
                        link: Some(h.clone()),
                        ..m.clone()
                    },
                ),
                Node::Code(c) => self.boxed(2, m, |w| {
                    let m = Mark {
                        size: m.size * 0.9,
                        ..m.clone()
                    };
                    w.nodes(c, &m);
                    w.end_line(&m);
                }),
                Node::Quote(author, c) => self.boxed(1, m, |w| {
                    if let Some(a) = author {
                        let m = Mark {
                            size: m.size * 0.92,
                            title: true,
                            ..m.clone()
                        };
                        w.text(a, &m);
                        w.end_line(&m);
                    }
                    w.nodes(c, m);
                    w.end_line(m);
                }),
                Node::List(sorted, items) => {
                    self.before(6.0, m);
                    self.left += 22.0;
                    for (i, item) in items.iter().enumerate() {
                        self.margin = self.margin.max(2.0);
                        self.marker = Some(if *sorted {
                            format!("{}.", i + 1)
                        } else {
                            ["•", "◦", "▪"][m.depth.min(2)].into()
                        });
                        let m = Mark {
                            depth: m.depth + usize::from(!sorted),
                            ..m.clone()
                        };
                        self.nodes(item, &m);
                        self.end_line(&m);
                        if self.marker.is_some() {
                            self.put(What::Line(Line::default()), &m);
                        }
                        self.margin = self.margin.max(2.0);
                    }
                    self.left -= 22.0;
                    self.margin = self.margin.max(6.0);
                }
                Node::Table(rows) => {
                    self.before(8.0, m);
                    let cell = |header: bool, c: &Vec<Node>| {
                        let mut w = Writer {
                            spoilers: i32::MAX as usize / 2,
                            ..Default::default()
                        };
                        let m = Mark {
                            size: m.size * 0.95,
                            bits: m.bits,
                            title: header,
                            ..Default::default()
                        };
                        w.nodes(c, &m);
                        w.end_line(&m);
                        w.out
                    };
                    self.put(
                        What::Table(
                            rows.iter()
                                .map(|(h, cells)| (*h, cells.iter().map(|c| cell(*h, c)).collect()))
                                .collect(),
                        ),
                        m,
                    );
                    self.margin = 8.0;
                }
                Node::Style(s, c) if s.starts_with('h') => {
                    self.before(if first { 0.0 } else { 14.0 }, m);
                    let times = [1.35, 1.18, 1.05][usize::from(s.as_bytes()[1] - b'1')];
                    let inner = Mark {
                        size: m.size * times,
                        title: true,
                        heading: true,
                        bits: m.bits & !STRONG,
                        ..m.clone()
                    };
                    self.nodes(c, &inner);
                    self.end_line(&inner);
                    self.margin = self.margin.max(6.0);
                }
                Node::Style(s, c) => {
                    let mut inner = m.clone();
                    match *s {
                        "b" => inner.bits |= STRONG,
                        "i" => inner.bits |= ITALIC,
                        "u" => inner.bits |= UNDER,
                        "strike" => inner.bits |= STRUCK,
                        _ => {
                            inner.spoiler = Some(self.spoilers);
                            self.spoilers += 1;
                            self.edge(&inner);
                            self.nodes(c, &inner);
                            self.edge(&inner);
                            first = false;
                            continue;
                        }
                    }
                    self.nodes(c, &inner);
                }
            }
            first = false;
        }
    }
}

pub fn blocks(text: &str) -> Vec<Block> {
    let mut w = Writer::default();
    let m = Mark {
        size: 1.0,
        ..Default::default()
    };
    w.nodes(&compact(convert(tree(text))), &m);
    w.end_line(&m);
    w.out
}
