const MARKED: [(&str, char); 12] = [
    ("áàäâãåāă", 'a'),
    ("çćč", 'c'),
    ("éèëêēę", 'e'),
    ("íìïîī", 'i'),
    ("ł", 'l'),
    ("ńň", 'n'),
    ("óòöôõøō", 'o'),
    ("řŕ", 'r'),
    ("śšş", 's'),
    ("úùüûū", 'u'),
    ("ýÿ", 'y'),
    ("źżž", 'z'),
];

const SIGNS: &str = "_-‐‑–—,;:!¡?¿.…·'‘’\"“”«»()[]{}§@*/\\&#%`´^¨°©®+±<=>|~¤¢$£¥€";

pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| {
            if c == 'ñ' {
                'n'
            } else {
                MARKED
                    .iter()
                    .find(|(m, _)| m.contains(c))
                    .map_or(c, |(_, b)| *b)
            }
        })
        .collect()
}

pub fn key(name: &str) -> (Vec<u32>, Vec<u32>, Vec<bool>) {
    let (mut places, mut marks, mut capitals) = (Vec::new(), Vec::new(), Vec::new());
    for c in name.chars() {
        let low = c.to_lowercase().next().unwrap_or(c);
        let base = MARKED
            .iter()
            .find(|(m, _)| m.contains(low))
            .map_or(low, |(_, b)| *b);
        places.push(if c.is_whitespace() {
            1
        } else if let Some(i) = SIGNS.chars().position(|s| s == c) {
            10 + i as u32
        } else if base.is_ascii_digit() {
            1000 + base as u32
        } else if base == 'ñ' {
            2001 + 2 * 'n' as u32
        } else if base.is_alphabetic() {
            2000 + 2 * base as u32
        } else {
            500 + base as u32 % 400
        });
        marks.push(if base == low { 0 } else { low as u32 });
        capitals.push(c != low);
    }
    (places, marks, capitals)
}

pub fn bare(id: &str) -> &str {
    id.trim_start_matches('\\')
}

pub fn initials(title: &str) -> String {
    title
        .split_whitespace()
        .filter_map(|w| w.chars().next().filter(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}
