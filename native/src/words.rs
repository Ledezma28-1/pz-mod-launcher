use pzmm_core::conflicts::{Finding, Fix, Kind, LuaFn, Pair, Severity, Since};
use pzmm_core::java_review::{Risk, What};
use pzmm_core::lua::{Broken, Fault};
use pzmm_core::zb::ApprovalState;

use crate::groups::Cluster;
use crate::texts::{error_inside, fill, text};
use crate::when;

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn quoted(s: &str, en: bool) -> String {
    if en {
        format!("“{s}”")
    } else {
        format!("«{s}»")
    }
}

macro_rules! say {
    ($en:expr, $english:literal, $spanish:literal) => {
        if $en {
            format!($english)
        } else {
            format!($spanish)
        }
    };
}

pub fn range(a: Option<&str>, b: Option<&str>, l: &str) -> String {
    let key = match (a, b) {
        (Some(_), None) => "common.from",
        (None, Some(_)) => "common.up_to",
        _ => "common.range",
    };
    let (a, b) = (a.unwrap_or("…"), b.unwrap_or("…"));
    fill(key, l, &[("a", a), ("b", b)])
}

fn versions(a: Option<&str>, b: Option<&str>, l: &str) -> String {
    match (a, b) {
        (Some(a), Some(b)) if a == b && !a.is_empty() => a.into(),
        _ => range(a, b, l),
    }
}

pub fn cause(h: &Finding, id: &str, l: &str) -> String {
    let en = l == "en";
    match &h.kind {
        Kind::MissingDependency {
            requires,
            inactive_installed,
        } => {
            if !inactive_installed {
                say!(en, "needs {requires}", "falta {requires}")
            } else if h.severity == Severity::Blocks {
                say!(en, "{requires} won’t load", "{requires} no carga")
            } else {
                say!(en, "{requires} off", "{requires} inactivo")
            }
        }
        Kind::ModNotFound => say!(en, "not installed", "no instalado"),
        Kind::IdChanged { now } => say!(en, "now {now}", "ahora es {now}"),
        Kind::InfoRejected { .. } => say!(en, "invalid mod.info", "mod.info no válido"),
        Kind::WontLoad { because } => {
            let root = because.last().map_or("undefined", String::as_str);
            say!(en, "{root} won’t load", "{root} no carga")
        }
        Kind::RequireTypo { .. } => say!(en, "require misspelled", "require mal escrito"),
        Kind::Cycle { .. } => say!(en, "order cycle", "ciclo de orden"),
        Kind::DuplicatedId { .. } => say!(en, "installed twice", "instalado dos veces"),
        Kind::Incompatible { .. } => say!(en, "incompatible", "incompatible"),
        Kind::GameVersion { min, max, .. } => {
            let which = versions(min.as_deref(), max.as_deref(), l);
            say!(en, "for game {which}", "para el juego {which}")
        }
        Kind::OnlyB41 => say!(en, "Build 41 only", "solo Build 41"),
        Kind::NoValidFolder { game } => say!(en, "no folder for {game}", "sin carpeta para {game}"),
        Kind::OverriddenFiles { pairs } => {
            let sum = |of: &dyn Fn(&Pair) -> bool, n: &dyn Fn(&Pair) -> usize| {
                pairs.iter().filter(|p| of(p)).map(n).sum::<usize>()
            };
            let lost = sum(&|p| p.loses == id, &|p| p.total_lost);
            let lose = sum(&|p| p.loses == id, &|p| p.total);
            let win = sum(&|p| p.wins == id, &|p| p.total);
            if lost > 0 {
                let x = if en {
                    count(lost, "script object", "script objects")
                } else {
                    count(lost, "objeto de script", "objetos de script")
                };
                say!(en, "loses {x}", "pierde {x}")
            } else if lose > 0 {
                let x = if en {
                    count(lose, "file", "files")
                } else {
                    count(lose, "archivo", "archivos")
                };
                say!(en, "loses {x}", "pierde {x}")
            } else if win > 0 {
                let x = if en {
                    count(win, "file", "files")
                } else {
                    count(win, "archivo", "archivos")
                };
                say!(en, "wins {x}", "gana {x}")
            } else {
                say!(en, "shares files", "comparte archivos")
            }
        }
        Kind::OverridesGame { total, .. } => {
            let x = count(*total, "game file", "game files");
            say!(en, "replaces {x}", "sustituye {total} del juego")
        }
        Kind::TiledefRepeated { num } => {
            say!(en, "tiledef {num} repeated", "tiledef {num} repetido")
        }
        Kind::LuaGlobalReplaced { total, .. } => {
            if en {
                format!("{} cut off", count(*total, "Lua function", "Lua functions"))
            } else {
                count(*total, "función Lua anulada", "funciones Lua anuladas")
            }
        }
        Kind::JavaLinkBroken { .. } => say!(
            en,
            "Java for another game version",
            "Java de otra versión del juego"
        ),
        Kind::ScriptRedefined {
            total, properties, ..
        } => {
            if *total == 0 {
                say!(en, "identical scripts", "scripts idénticos")
            } else if !properties.is_empty() {
                let x = properties[..properties.len().min(2)].join(", ");
                say!(en, "changes {x}", "cambia {x}")
            } else if en {
                count(*total, "script object", "script objects")
            } else {
                count(*total, "objeto de script", "objetos de script")
            }
        }
        Kind::MapCellsShared { squares, .. } => {
            if *squares == Some(0) {
                say!(en, "map cells, no overlap", "celdas sin pisarse")
            } else {
                say!(en, "overlapping maps", "mapas que se pisan")
            }
        }
        Kind::MapOverTown { .. } => say!(en, "map over a town", "mapa sobre un pueblo"),
        Kind::ZbNotInstalled => say!(en, "needs ZombieBuddy", "falta ZombieBuddy"),
        Kind::ZbVersion { zb, ranges } => match ranges.iter().find_map(|(a, _)| a.as_ref()) {
            Some(min) => say!(en, "needs ZB {min}+", "pide ZB {min}+"),
            None => say!(en, "not for ZB {zb}", "no vale para ZB {zb}"),
        },
        Kind::ZbJarInvalid { .. } => say!(en, "invalid JAR", "JAR no válido"),
        Kind::ZbJarMissing { .. } => say!(en, "JAR missing", "falta el JAR"),
        Kind::ZbRepeatedPackage { .. } => say!(en, "same Java package", "paquete Java repetido"),
        Kind::ZbIncompatibleGame { .. } => say!(en, "ZombieBuddy too old", "ZombieBuddy antiguo"),
        Kind::ZbApproval {
            state: ApprovalState::Denied,
            ..
        } => say!(en, "denied in ZB", "denegado en ZB"),
        Kind::ZbApproval { .. } => say!(en, "not approved", "sin aprobar"),
        Kind::ZbModNotEnabled => say!(en, "ZombieBuddy off", "ZombieBuddy inactivo"),
        Kind::JavaPatchOverlap { .. } => say!(en, "same game method", "mismo método del juego"),
        Kind::SectionOrder { needs, .. } => say!(
            en,
            "{needs} in a later section",
            "{needs} en una sección posterior"
        ),
        Kind::SectionSoftRule { after, .. } => say!(
            en,
            "after {after}: not applied",
            "tras {after}: no se aplica"
        ),
        Kind::ModifiedInstall { .. } => say!(en, "game modified", "juego modificado"),
        Kind::MemoryShort { .. } => say!(en, "low memory", "poca memoria"),
        Kind::WorkshopGone { .. } => say!(en, "withdrawn", "retirado"),
        Kind::WorkshopLeft { .. } => say!(en, "not maintained", "sin mantener"),
        Kind::LuaBroken { .. } => say!(en, "broken Lua", "Lua roto"),
        Kind::JavaCan {
            since: Since::NotBySteam,
            ..
        } => say!(en, "changed on this PC", "cambió en tu PC"),
        Kind::JavaCan { .. } => say!(en, "check its Java", "mira su Java"),
    }
}

pub fn why(h: &Finding, l: &str) -> String {
    let en = l == "en";
    match &h.kind {
        Kind::OnlyB41 => text("conflict.why.b41", l),
        Kind::GameVersion { min, max, game } => fill(
            "conflict.why.version",
            l,
            &[
                ("r", &versions(min.as_deref(), max.as_deref(), l)),
                ("g", game),
            ],
        ),
        Kind::NoValidFolder { game } => fill("conflict.why.nofolder", l, &[("g", game)]),
        Kind::ModNotFound => text("conflict.why.notfound", l),
        Kind::IdChanged { now } => fill("conflict.why.renamed", l, &[("i", now)]),
        Kind::InfoRejected { line } => fill("conflict.why.rejected", l, &[("l", line)]),
        Kind::MissingDependency {
            requires,
            inactive_installed,
        } => fill(
            &format!("conflict.why.{}", missing(h, *inactive_installed)),
            l,
            &[("r", requires)],
        ),
        Kind::WontLoad { because } => {
            let chain: Vec<_> = because.iter().map(|b| quoted(b, en)).collect();
            fill("conflict.why.wontload", l, &[("c", &chain.join(" → "))])
        }
        Kind::WorkshopGone { .. } => text("conflict.why.gone", l),
        Kind::WorkshopLeft { says } => fill("conflict.why.left", l, &[("s", says)]),
        _ => finding(h, l),
    }
}

fn missing(h: &Finding, installed: bool) -> &'static str {
    match (installed, h.severity) {
        (false, _) => "missing_none",
        (true, Severity::Blocks) => "missing_broken",
        (true, _) => "missing_off",
    }
}

pub fn cluster_title(c: &Cluster, l: &str) -> String {
    let n = c.entries.len().to_string();
    let h = &c.entries[0].findings[0];
    let say = |key: &str, more: &[(&str, &str)]| {
        fill(
            &format!("conflict.cluster.{key}"),
            l,
            &[&[("n", n.as_str())], more].concat(),
        )
    };
    match &h.kind {
        Kind::OnlyB41 => say("b41", &[]),
        Kind::GameVersion { game, .. } => say("version", &[("g", game)]),
        Kind::NoValidFolder { game } => say("nofolder", &[("g", game)]),
        Kind::ModNotFound => say("notfound", &[]),
        Kind::IdChanged { .. } => say("renamed", &[]),
        Kind::InfoRejected { .. } => say("rejected", &[]),
        Kind::RequireTypo { .. } => say("typo", &[]),
        Kind::MissingDependency {
            requires,
            inactive_installed,
        } => say(missing(h, *inactive_installed), &[("r", requires)]),
        Kind::WontLoad { because } => say(
            "wontload",
            &[("r", because.last().map_or("", String::as_str))],
        ),
        _ => finding(h, l),
    }
}

pub fn risk(r: &Risk, l: &str) -> String {
    let en = l == "en";
    let what = match r.what {
        What::Programs => say!(en, "Starts other programs", "Abre otros programas"),
        What::Internet => say!(en, "Connects to the internet", "Se conecta a internet"),
        What::Native => say!(
            en,
            "Uses native code (not Java)",
            "Usa código nativo (no es Java)"
        ),
        What::LoadsCode => say!(
            en,
            "Loads code that isn’t in its JAR",
            "Carga código que no está en su JAR"
        ),
        What::Hidden => say!(
            en,
            "Hides a file under a different extension",
            "Esconde un archivo con otra extensión"
        ),
        What::Obfuscated => say!(
            en,
            "The names in its code are hidden",
            "Los nombres de su código están ocultos"
        ),
        What::Loose => say!(en, "Brings a loose program", "Trae un programa suelto"),
        What::Script => say!(en, "Brings a loose script", "Trae un script suelto"),
        What::Unreadable => say!(
            en,
            "Has code that can’t be read",
            "Tiene código que no se puede leer"
        ),
        What::Text => say!(
            en,
            "Contains a text malware often uses",
            "Contiene un texto habitual en programas maliciosos"
        ),
        What::Files => say!(en, "Writes or deletes files", "Escribe o borra archivos"),
        What::Reflection => say!(
            en,
            "Uses reflection (reaches the inside of other code)",
            "Usa reflexión (accede por dentro a otro código)"
        ),
        What::Patches => say!(
            en,
            "Changes classes while the game runs",
            "Cambia clases mientras el juego funciona"
        ),
        What::Clipboard => say!(
            en,
            "Uses the clipboard or the mouse",
            "Usa el portapapeles o el ratón"
        ),
    };
    let more = match r.times.saturating_sub(1) {
        0 => String::new(),
        n => say!(en, " and {n} more", " y {n} más"),
    };
    let (at, with) = (&r.at, &r.with);
    match (at.is_empty(), with.is_empty()) {
        (true, _) => what,
        (_, true) => format!("{what}: {at}{more}"),
        _ => say!(
            en,
            "{what}: {with} in {at}{more}",
            "{what}: {with} en {at}{more}"
        ),
    }
}

fn called_fine(h: &Finding) -> bool {
    h.fixes.iter().any(|f| matches!(f, Fix::Fine(_, false)))
}

pub fn risks(h: &Finding, l: &str) -> String {
    let Kind::JavaCan { risks, .. } = &h.kind else {
        return String::new();
    };
    risks
        .iter()
        .map(|r| format!("\n· {}", risk(r, l)))
        .collect()
}

pub fn broken(file: &str, b: &Broken, l: &str) -> String {
    let en = l == "en";
    let line = b.line;
    let why = match &b.fault {
        Fault::Text => say!(en, "a text is not closed", "hay un texto sin cerrar"),
        Fault::Long => say!(
            en,
            "a long text or comment is not closed",
            "hay un texto o un comentario largo sin cerrar"
        ),
        Fault::Open(x) => say!(
            en,
            "the “{x}” on this line is never closed",
            "el «{x}» de esta línea no se cierra"
        ),
        Fault::Close(x) => say!(en, "there is one “{x}” too many", "sobra un «{x}»"),
    };
    say!(
        en,
        "{file}, line {line}: {why}",
        "{file}, línea {line}: {why}"
    )
}

pub fn gb(mb: f64, l: &str) -> String {
    let v = mb / 1024.0;
    let digits = usize::from((v - v.round()).abs() >= 0.05);
    format!("{} GB", when::decimal(v, digits, l))
}

fn fix_mod(a: &Fix) -> String {
    match a {
        Fix::Win(x, _)
        | Fix::Keep(x, _)
        | Fix::MoveToSection(x, _)
        | Fix::UseId(_, x)
        | Fix::Enable(x)
        | Fix::Disable(x)
        | Fix::RemoveCopy(x) => x.clone(),
        Fix::OpenWorkshop(id) => id.to_string(),
        Fix::Accept(_) | Fix::UpdateZb | Fix::ProfileSettings | Fix::Fine(..) => String::new(),
    }
}

fn fix_name(a: &Fix) -> &'static str {
    match a {
        Fix::Enable(_) => "Enable",
        Fix::Disable(_) => "Disable",
        Fix::OpenWorkshop(_) => "OpenWorkshop",
        Fix::UpdateZb => "UpdateZb",
        Fix::Win(..) => "Win",
        Fix::Accept(_) => "Accept",
        Fix::RemoveCopy(_) => "RemoveCopy",
        Fix::Keep(..) => "Keep",
        Fix::MoveToSection(..) => "MoveToSection",
        Fix::UseId(..) => "UseId",
        Fix::ProfileSettings => "ProfileSettings",
        Fix::Fine(_, true) => "Fine",
        Fix::Fine(_, false) => "FineOff",
    }
}

pub fn fix(a: &Fix, l: &str, name: impl Fn(&str) -> String) -> String {
    let section = match a {
        Fix::MoveToSection(_, s) if s.is_empty() => text("sections.none", l),
        Fix::MoveToSection(_, s) => s.clone(),
        _ => String::new(),
    };
    let of = fix_mod(a);
    let of = if matches!(a, Fix::UseId(..)) {
        of
    } else {
        name(&of)
    };
    fill(
        &format!("conflict.fix.{}", fix_name(a)),
        l,
        &[("d", &of), ("s", &section)],
    )
}

pub fn fix_help(a: &Fix, l: &str) -> Option<String> {
    let names = |r: &[String]| {
        r.iter()
            .map(|x| format!("«{x}»"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let key = format!("conflict.fix.{}_help", fix_name(a));
    match a {
        Fix::Win(d, r) => Some(fill(&key, l, &[("d", d), ("r", &names(r))])),
        Fix::Keep(_, r) => Some(fill(&key, l, &[("r", &names(r))])),
        Fix::Accept(_) | Fix::MoveToSection(..) | Fix::UseId(..) | Fix::Fine(_, true) => {
            Some(text(&key, l))
        }
        _ => None,
    }
}

pub fn pair(p: &Pair, l: &str) -> String {
    let en = l == "en";
    let (wins, loses) = (&p.wins, &p.loses);
    let mut parts = vec![if p.total == 0 {
        say!(
            en,
            "“{wins}” and “{loses}” share files",
            "«{wins}» y «{loses}» comparten archivos"
        )
    } else {
        let n = if en {
            count(p.total, "file", "files")
        } else {
            count(p.total, "archivo", "archivos")
        };
        say!(
            en,
            "“{wins}” overrides “{loses}” in {n}",
            "«{wins}» pisa a «{loses}» en {n}"
        )
    }];
    if p.total_lost > 0 {
        let n = if en {
            count(p.total_lost, "script object", "script objects")
        } else {
            count(p.total_lost, "objeto de script", "objetos de script")
        };
        parts.push(say!(en, "“{loses}” loses {n}", "«{loses}» pierde {n}"));
    }
    if p.identical > 0 {
        parts.push(if en {
            format!("{} identical", p.identical)
        } else {
            count(p.identical, "idéntico", "idénticos")
        });
    }
    if p.total_not_load > 0 {
        let n = p.total_not_load;
        parts.push(say!(
            en,
            "{n} the game doesn’t load",
            "{n} que el juego no carga"
        ));
    }
    if p.related {
        parts.push(say!(
            en,
            "one requires the other or both come from the same Workshop item, likely intended",
            "uno requiere al otro o son del mismo elemento del Workshop: seguramente es a propósito"
        ));
    } else if p.accepted {
        parts.push(say!(en, "you kept it this way", "lo diste por bueno"));
    }
    parts.join(" · ")
}

pub fn lua(f: &LuaFn, wins: Option<&str>, l: &str) -> String {
    let en = l == "en";
    let lost: Vec<_> = f
        .lost
        .iter()
        .map(|x| {
            format!(
                "{} ({}{})",
                x.mod_id,
                x.at,
                if !x.wraps {
                    ""
                } else if en {
                    ", wrapped it"
                } else {
                    ", la envolvía"
                }
            )
        })
        .collect();
    let lost = lost.join(", ");
    let who = wins.unwrap_or(if en { "the game" } else { "el juego" });
    let (name, at) = (&f.name, &f.wins_at);
    let table = &name[..name.rfind('.').unwrap_or(name.len().saturating_sub(1))];
    if f.remade {
        say!(
            en,
            "{name}: {who} makes {table} again in {at}, which wipes it · lost: {lost}",
            "{name}: {who} vuelve a crear {table} en {at} y la borra · se pierde: {lost}"
        )
    } else {
        say!(
            en,
            "{name}: {who} in {at} · lost: {lost}",
            "{name}: manda {who} en {at} · se pierde: {lost}"
        )
    }
}

pub fn finding(h: &Finding, l: &str) -> String {
    let said = sentence(h, l);
    if called_fine(h) && !matches!(h.kind, Kind::JavaCan { .. }) {
        return format!("{said} {}", text("conflict.fine_said", l));
    }
    said
}

fn sentence(h: &Finding, l: &str) -> String {
    let en = l == "en";
    let m = h.mods.join(", ");
    let ms = h
        .mods
        .iter()
        .map(|m| quoted(m, en))
        .collect::<Vec<_>>()
        .join(", ");
    match &h.kind {
        Kind::MissingDependency {
            requires: r,
            inactive_installed,
        } => match (inactive_installed, h.severity) {
            (true, Severity::Blocks) => say!(
                en,
                "“{m}” requires “{r}”, which is installed but the game can’t load it. It won’t load “{m}” either.",
                "«{m}» requiere «{r}», que está instalado pero el juego no podrá cargarlo. Tampoco cargará «{m}»."
            ),
            (true, _) => say!(
                en,
                "“{m}” requires “{r}”, which is installed but not enabled. The game loads it anyway, right before “{m}”; enable it to see it in the list.",
                "«{m}» requiere «{r}», que está instalado pero no activo. El juego lo cargará igualmente, justo antes de «{m}»; actívalo para verlo en la lista."
            ),
            _ => say!(
                en,
                "“{m}” requires “{r}”, which isn’t installed. The game won’t load “{m}” and won’t say why.",
                "«{m}» requiere «{r}», que no está instalado. El juego no cargará «{m}» y no avisará."
            ),
        },
        Kind::ModNotFound => say!(
            en,
            "“{m}” is in the profile but isn’t installed.",
            "«{m}» está en el perfil pero no está instalado."
        ),
        Kind::IdChanged { now } => say!(
            en,
            "An update changed the ID of “{m}”: it is now “{now}”. The game looks for the old one, doesn’t find it and won’t load the mod.",
            "Una actualización cambió el ID de «{m}»: ahora es «{now}». El juego busca el de antes, no lo encuentra y no cargará el mod."
        ),
        Kind::InfoRejected { line } => say!(
            en,
            "The game won’t load “{m}”: it doesn’t accept the line “{line}” of its mod.info. Only its author can fix it.",
            "El juego no cargará «{m}»: no acepta la línea «{line}» de su mod.info. Solo puede arreglarlo su autor."
        ),
        Kind::WontLoad { because } => {
            let chain = because
                .iter()
                .map(|b| quoted(b, en))
                .collect::<Vec<_>>()
                .join(" → ");
            let root = because.last().map_or("undefined", String::as_str);
            say!(
                en,
                "“{m}” won’t load: it needs {chain}, and “{root}” doesn’t load (see its own finding).",
                "«{m}» no cargará: necesita {chain}, y «{root}» no carga (mira su propio aviso)."
            )
        }
        Kind::Cycle { hard, .. } => {
            let why = match (hard, en) {
                (false, _) => ".",
                (true, true) => {
                    ": each requires the other. The game loads requirements first without checking for loops, so it closes on startup (StackOverflowError). Disable one of them."
                }
                (true, false) => {
                    ": cada uno requiere al otro. El juego carga los requisitos primero sin vigilar los bucles, así que se cierra al arrancar (StackOverflowError). Desactiva uno de ellos."
                }
            };
            say!(
                en,
                "Load order cycle between {ms}{why}",
                "Ciclo de orden entre {ms}{why}"
            )
        }
        Kind::DuplicatedId {
            keys,
            used: Some(used),
        } => {
            let others = keys
                .iter()
                .filter(|k| *k != used)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            say!(
                en,
                "“{m}” is installed in more than one place. The game uses {used} and ignores {others}.",
                "«{m}» está instalado en varios sitios. El juego usa {used} e ignora {others}."
            )
        }
        Kind::DuplicatedId { keys, used: None } => {
            let all = keys.join(", ");
            say!(
                en,
                "“{m}” is installed in more than one place: {all}.",
                "«{m}» está instalado en varios sitios: {all}."
            )
        }
        Kind::RequireTypo { empty: true, .. } => say!(
            en,
            "“{m}”: its mod.info has an empty require=, or one with two commas in a row. The game won’t load “{m}” and doesn’t say why.",
            "«{m}»: su mod.info tiene un require= vacío o con dos comas seguidas. El juego no cargará «{m}» y no dice por qué."
        ),
        Kind::RequireTypo {
            spaced,
            semicolon,
            ignored,
            ..
        } => {
            let lost = spaced
                .iter()
                .chain(semicolon)
                .map(|r| quoted(r, en))
                .collect::<Vec<_>>()
                .join(", ");
            let ignored = ignored.join(", ");
            if lost.is_empty() {
                say!(
                    en,
                    "“{m}”: the game ignores part of its require ({ignored}): “Require=” with a capital letter, or a require= line followed by another one.",
                    "«{m}»: el juego no lee parte de su require ({ignored}): «Require=» con mayúscula, o una línea require= seguida de otra."
                )
            } else {
                say!(
                    en,
                    "“{m}”: the game reads its require as {lost} (a space or a semicolon in mod.info), doesn’t find it and won’t load “{m}”.",
                    "«{m}»: el juego lee su require como {lost} (un espacio o un punto y coma en mod.info), no lo encuentra y no cargará «{m}»."
                )
            }
        }
        Kind::Incompatible { .. } if h.mods.len() > 2 => {
            let n = h.mods.len();
            say!(
                en,
                "{n} mods that must not go together: {ms}. The game loads them all anyway; choose which one to keep.",
                "{n} mods que no deben ir juntos: {ms}. El juego los carga todos igualmente; elige con cuál quedarte."
            )
        }
        Kind::Incompatible { declared } => {
            let of = |i: usize| h.mods.get(i).cloned().unwrap_or_default();
            let (a, b) = (of(0), of(1));
            let (who, whom) = declared.first().cloned().unwrap_or((a.clone(), b.clone()));
            let says = if declared.len() > 1 {
                say!(
                    en,
                    "“{a}” and “{b}” say they don’t work together",
                    "«{a}» y «{b}» dicen que no funcionan juntos"
                )
            } else {
                say!(
                    en,
                    "“{who}” says it doesn’t work with “{whom}”",
                    "«{who}» dice que no funciona con «{whom}»"
                )
            };
            say!(
                en,
                "{says}. The game loads both anyway; keep one.",
                "{says}. El juego carga los dos igualmente; quédate con uno."
            )
        }
        Kind::GameVersion { min, max, game } => {
            let r = range(min.as_deref(), max.as_deref(), l);
            say!(
                en,
                "“{m}” is for game {r} and you have {game}. The game won’t load it.",
                "«{m}» es para el juego {r} y tienes {game}. El juego no lo cargará."
            )
        }
        Kind::OnlyB41 => say!(
            en,
            "“{m}” is a Build 41 mod. Build 42 doesn’t load it.",
            "«{m}» es un mod de Build 41. Build 42 no lo carga."
        ),
        Kind::NoValidFolder { game } => say!(
            en,
            "“{m}” has no folder for game {game}.",
            "«{m}» no tiene carpeta para el juego {game}."
        ),
        Kind::OverriddenFiles { pairs } => overridden(h, pairs, &ms, en),
        Kind::OverridesGame {
            total, behavior, ..
        } => {
            let n = if en {
                count(*total, "game file", "game files")
            } else {
                count(*total, "archivo", "archivos")
            };
            if *behavior > 0 {
                say!(
                    en,
                    "“{m}” replaces {n}, {behavior} of them Lua or scripts: it changes how the game plays, and a game update to that part will not reach you while it is enabled.",
                    "«{m}» sustituye {n} del juego, {behavior} de Lua o scripts: cambia cómo funciona el juego, y si una actualización del juego toca esa parte no te llegará mientras esté activo."
                )
            } else {
                say!(
                    en,
                    "“{m}” replaces {n}, no Lua or scripts: it changes how things look, sound or animate, not how the game plays.",
                    "«{m}» sustituye {n} del juego, ninguno de Lua ni de scripts: cambia cómo se ve, suena o se anima, no cómo funciona."
                )
            }
        }
        Kind::TiledefRepeated { num } => say!(
            en,
            "{ms} use the same tiledef number {num}.",
            "{ms} usan el mismo número de tiledef {num}."
        ),
        Kind::JavaLinkBroken { total, game, .. } => {
            let n = if en {
                count(*total, "thing", "things")
            } else {
                count(*total, "cosa", "cosas")
            };
            say!(
                en,
                "“{m}” was built for another version of the game: its Java code uses {n} that {game} does not have, so that part fails when it runs (NoSuchFieldError, NoSuchMethodError…). Look for an update of the mod.",
                "«{m}» está hecho para otra versión del juego: su código Java usa {n} que {game} no tiene, así que esa parte falla al ejecutarse (NoSuchFieldError, NoSuchMethodError…). Busca una actualización del mod."
            )
        }
        Kind::LuaGlobalReplaced { .. } => lua_replaced(h, en),
        Kind::ScriptRedefined { .. } => script_redefined(h, &ms, en),
        Kind::MapCellsShared {
            maps: (a, b),
            cells,
            sample,
            squares,
        } => {
            let n = if en {
                count(*cells, "cell", "cells")
            } else {
                count(*cells, "celda", "celdas")
            };
            let s = sample.join(", ");
            match squares {
                Some(0) => say!(
                    en,
                    "Maps “{a}” and “{b}” share {n} ({s}) but fill different squares, so both show up whole.",
                    "Los mapas «{a}» y «{b}» comparten {n} ({s}) pero ocupan casillas distintas, así que los dos salen enteros."
                ),
                None => say!(
                    en,
                    "Maps “{a}” and “{b}” share {n} ({s}) and their files couldn’t be measured. Where they overlap, “{a}” wins because it comes first in the map order (Maps tab).",
                    "Los mapas «{a}» y «{b}» comparten {n} ({s}) y no se pudieron medir sus archivos. Donde coincidan, manda «{a}» porque va antes en el orden de mapas (pestaña Mapas)."
                ),
                Some(q) => {
                    let same = match (q, en) {
                        (1, true) => "square".to_string(),
                        (1, false) => "la misma casilla".to_string(),
                        (q, true) => format!("{q} squares"),
                        (q, false) => format!("las mismas {q} casillas"),
                    };
                    say!(
                        en,
                        "Maps “{a}” and “{b}” fill the same {same} in {n} ({s}). There “{a}” wins because it comes first in the map order (Maps tab).",
                        "Los mapas «{a}» y «{b}» ocupan {same} en {n} ({s}). Ahí manda «{a}» porque va antes en el orden de mapas (pestaña Mapas)."
                    )
                }
            }
        }
        Kind::MapOverTown { map, cells } => {
            let n = if en {
                count(*cells, "town cell", "town cells")
            } else {
                count(*cells, "celda", "celdas")
            };
            say!(
                en,
                "Map “{map}” covers {n} of the base game and replaces what was there on the squares it fills.",
                "El mapa «{map}» ocupa {n} de pueblo del juego y cambia lo que había en las casillas que rellena."
            )
        }
        Kind::ZbNotInstalled => say!(
            en,
            "“{m}” is a Java mod and ZombieBuddy isn’t installed.",
            "«{m}» es un mod Java y ZombieBuddy no está instalado."
        ),
        Kind::ZbVersion { zb, ranges } => {
            let all: Vec<_> = ranges
                .iter()
                .map(|(a, b)| range(a.as_deref(), b.as_deref(), l))
                .collect();
            let all = all.join(if en { " or " } else { " o " });
            say!(
                en,
                "“{m}” doesn’t fit ZombieBuddy {zb} (needs {all}). Its Java part won’t load.",
                "«{m}» no vale para ZombieBuddy {zb} (pide {all}). Su parte Java no se cargará."
            )
        }
        Kind::ZbJarInvalid { reason } => say!(
            en,
            "“{m}”: invalid Java mod.info ({reason}).",
            "«{m}»: mod.info Java no válido ({reason})."
        ),
        Kind::ZbJarMissing { jar } => say!(
            en,
            "“{m}”: the JAR {jar} is missing.",
            "«{m}»: falta el JAR {jar}."
        ),
        Kind::ZbRepeatedPackage { pkg, load } => say!(
            en,
            "{ms} use the Java package {pkg}. ZombieBuddy only loads “{load}”.",
            "{ms} usan el paquete Java {pkg}. ZombieBuddy solo carga «{load}»."
        ),
        Kind::ZbIncompatibleGame { zb, game, .. } => say!(
            en,
            "ZombieBuddy {zb} doesn’t load Java mods on game {game}. Update ZombieBuddy.",
            "ZombieBuddy {zb} no carga mods Java en el juego {game}. Actualiza ZombieBuddy."
        ),
        Kind::ZbApproval { state, policy } => match state {
            ApprovalState::Denied => say!(
                en,
                "“{m}”: you denied it in ZombieBuddy.",
                "«{m}»: lo denegaste en ZombieBuddy."
            ),
            ApprovalState::Pending if policy == "prompt" => say!(
                en,
                "“{m}”: new or changed JAR. ZombieBuddy will ask you to approve it.",
                "«{m}»: JAR nuevo o cambiado. ZombieBuddy te pedirá aprobarlo."
            ),
            _ => say!(
                en,
                "“{m}”: not approved, and this profile only loads approved Java mods.",
                "«{m}»: sin aprobar, y este perfil solo carga mods Java ya aprobados."
            ),
        },
        Kind::ZbModNotEnabled => say!(
            en,
            "Java mods are enabled but the “ZombieBuddy” mod isn’t in the list: it won’t update itself.",
            "Hay mods Java activos y el mod «ZombieBuddy» no está en la lista: no se actualizará solo."
        ),
        Kind::JavaPatchOverlap { methods, replaced } if replaced.is_empty() => {
            let x = methods.join(", ");
            say!(
                en,
                "{ms} patch the same game methods ({x}). They usually chain; if the game crashes there, they are the first suspects.",
                "{ms} parchean los mismos métodos del juego ({x}). Suelen encadenarse; si el juego falla ahí, son los primeros sospechosos."
            )
        }
        Kind::JavaPatchOverlap { replaced, .. } => {
            let x = replaced.join(", ");
            say!(
                en,
                "{ms} both replace the same game method ({x}). ZombieBuddy allows one replacement per method, so one of them won’t work.",
                "{ms} sustituyen el mismo método del juego ({x}). ZombieBuddy solo admite una sustitución por método: uno de los dos no funcionará."
            )
        }
        Kind::SectionOrder { needs, .. } => {
            let shown = h
                .mods
                .iter()
                .take(3)
                .map(|x| quoted(x, en))
                .collect::<Vec<_>>()
                .join(", ");
            let rest = h.mods.len().saturating_sub(3);
            let who = if rest > 0 {
                say!(en, "{shown} and {rest} more", "{shown} y {rest} más")
            } else {
                shown
            };
            let needs_it = match (h.mods.len() == 1, en) {
                (true, true) => "needs",
                (false, true) => "need",
                (true, false) => "necesita",
                (false, false) => "necesitan",
            };
            let q = quoted(needs, en);
            say!(
                en,
                "{who} {needs_it} {q}, which is in a later section. The game loads {q} first anyway, so the list doesn’t show the real order.",
                "{who} {needs_it} {q}, que está en una sección posterior. El juego cargará {q} antes igualmente, así que la lista no enseña el orden real."
            )
        }
        Kind::SectionSoftRule { after, section } => say!(
            en,
            "“{m}” asks to load after “{after}”, which is in the later section “{section}”. The automatic order doesn’t cross sections, so it isn’t applied.",
            "«{m}» pide cargar después de «{after}», que está en la sección posterior «{section}». El orden automático no cruza secciones, así que no se aplica."
        ),
        Kind::MemoryShort { advice, has } => {
            let has =
                pzmm_core::memory::mb_of(has).map_or_else(|| has.clone(), |mb| gb(mb.into(), l));
            let need = gb(f64::from(advice.gb) * 1024.0, l);
            let n = advice.mods;
            match advice.measured_mb.map(|mb| gb(mb, l)) {
                Some(used) => say!(
                    en,
                    "This profile gives the game {has} of memory and it needs about {need}: in its last measured session the game used {used}.",
                    "Este perfil da al juego {has} de memoria y necesita unos {need}: en la última sesión medida el juego usó {used}."
                ),
                None => say!(
                    en,
                    "This profile gives the game {has} of memory. With {n} mods it should have about {need}. It is an estimate.",
                    "Este perfil da al juego {has} de memoria. Con {n} mods conviene que tenga unos {need}. Es una estimación."
                ),
            }
        }
        Kind::WorkshopGone { .. } => say!(
            en,
            "“{m}” is no longer in the Workshop: it was removed, or its author hid it. Your copy still works, but it will get no updates and nobody else can download it.",
            "«{m}» ya no está en el Workshop: lo han retirado o su autor lo ha ocultado. Tu copia sigue funcionando, pero no recibirá actualizaciones y nadie más podrá descargarlo."
        ),
        Kind::WorkshopLeft { says } => say!(
            en,
            "The author of “{m}” says in the Workshop that it is no longer maintained: “{says}”.",
            "El autor de «{m}» dice en el Workshop que ya no lo mantiene: «{says}»."
        ),
        Kind::LuaBroken { total, .. } => {
            let n = if en {
                count(*total, "Lua file", "Lua files")
            } else {
                count(*total, "archivo Lua", "archivos Lua")
            };
            say!(
                en,
                "The game can’t read {n} of “{m}”, so that part of the mod does nothing. Only its author can fix it.",
                "El juego no puede leer {n} de «{m}», así que esa parte del mod no hace nada. Solo puede arreglarlo su autor."
            )
        }
        Kind::JavaCan {
            since: Since::NotBySteam,
            ..
        } => say!(
            en,
            "The files of “{m}” changed after you marked it as fine, and Steam had not updated it: something else on your PC changed them. Reinstall the mod if it wasn’t you.",
            "Los archivos de «{m}» han cambiado desde que lo diste por bueno, y Steam no lo había actualizado: los cambió otra cosa en tu PC. Si no fuiste tú, reinstala el mod."
        ),
        Kind::JavaCan {
            since: Since::Changed,
            ..
        } => say!(
            en,
            "“{m}” is not what you marked as fine: it was updated, or it uses other files with this version of the game. Its Java code does things worth a look.",
            "«{m}» ya no es lo que diste por bueno: se ha actualizado o usa otros archivos con esta versión del juego. Su código Java hace cosas que conviene mirar."
        ),
        Kind::JavaCan { .. } if called_fine(h) => say!(
            en,
            "You marked the Java code of “{m}” as fine. What it can do:",
            "Diste por bueno el código Java de «{m}». Lo que puede hacer:"
        ),
        Kind::JavaCan { .. } if h.severity == Severity::Detail => say!(
            en,
            "What the Java code of “{m}” can do:",
            "Lo que puede hacer el código Java de «{m}»:"
        ),
        Kind::JavaCan { .. } => say!(
            en,
            "The Java code of “{m}” does things worth a look. That doesn’t make it bad: some good mods need them.",
            "El código Java de «{m}» hace cosas que conviene mirar. Eso no significa que sea malo: hay mods buenos que las necesitan."
        ),
        Kind::ModifiedInstall { detail } => {
            let d = error_inside(detail, l);
            say!(
                en,
                "Game installation modified: {d}.",
                "Instalación del juego modificada: {d}."
            )
        }
    }
}

fn overridden(h: &Finding, pairs: &[Pair], ms: &str, en: bool) -> String {
    let real: usize = pairs.iter().map(|p| p.total).sum();
    let lost: usize = pairs.iter().map(|p| p.total_lost).sum();
    if h.severity == Severity::Warning && lost > 0 {
        let n = if en {
            count(
                lost,
                "script object of the others is",
                "script objects of the others are",
            )
        } else {
            count(
                lost,
                "objeto de script de los demás no llega",
                "objetos de script de los demás no llegan",
            )
        };
        return say!(
            en,
            "{ms} bring script files with the same name: the game reads only the last one, and {n} never defined. Changing the order doesn’t fix it.",
            "{ms} traen archivos de script con el mismo nombre: el juego solo lee el del último y {n} a existir. Cambiar el orden no lo arregla."
        );
    }
    if h.severity == Severity::Warning {
        return say!(
            en,
            "{ms} have different files in the same paths ({real}); the one that loads later wins.",
            "{ms} tienen archivos distintos en las mismas rutas ({real}); gana el que carga después."
        );
    }
    let any = |f: &dyn Fn(&Pair) -> bool| pairs.iter().any(f);
    let reasons: Vec<&str> = [
        (
            any(&|p| p.identical > 0),
            "identical files",
            "archivos idénticos",
        ),
        (
            any(&|p| p.total_not_load > 0),
            "files the game doesn’t load",
            "archivos que el juego no carga",
        ),
        (
            any(&|p| p.total > 0 && p.related),
            "related on purpose",
            "relacionados a propósito",
        ),
        (
            any(&|p| p.total > 0 && !p.related && p.accepted),
            "you kept it this way",
            "lo diste por bueno",
        ),
    ]
    .iter()
    .filter(|r| r.0)
    .map(|r| if en { r.1 } else { r.2 })
    .collect();
    let list = reasons.join(", ");
    say!(
        en,
        "{ms} share file paths, but there’s nothing to choose ({list}).",
        "{ms} comparten rutas de archivo, pero no hay nada que elegir ({list})."
    )
}

fn lua_replaced(h: &Finding, en: bool) -> String {
    let Kind::LuaGlobalReplaced {
        wins,
        functions,
        total,
        related,
        accepted,
        movable,
    } = &h.kind
    else {
        return String::new();
    };
    let winner = wins.as_ref().map_or_else(
        || say!(en, "a game file", "un archivo del juego"),
        |w| quoted(w, en),
    );
    let mut losers: Vec<String> = Vec::new();
    for x in functions.iter().flat_map(|f| &f.lost) {
        let q = quoted(&x.mod_id, en);
        if !losers.contains(&q) {
            losers.push(q);
        }
    }
    let losers = losers.join(", ");
    let how = if *related {
        say!(
            en,
            " One requires the other: most likely a patch on purpose.",
            " Uno requiere al otro: seguramente es un parche a propósito."
        )
    } else if *accepted {
        say!(en, " You kept it this way.", " Lo diste por bueno.")
    } else if *movable {
        say!(
            en,
            " Loading one of the others after it makes that one win instead.",
            " Si cargas otro después, mandará ese en su lugar."
        )
    } else {
        say!(
            en,
            " One of these files replaces another’s, so it runs in that file’s place: changing the order does not change who wins.",
            " Uno de estos archivos sustituye a otro y se ejecuta en su sitio: cambiar el orden no cambia quién manda."
        )
    };
    let one = *total == 1;
    if en {
        let (n, it) = (
            count(*total, "global Lua function", "global Lua functions"),
            if one { "it" } else { "them" },
        );
        format!(
            "Several mods define {n}. The definition of {winner} runs last and replaces {it} whole, so the code of {losers} for {it} never runs.{how}"
        )
    } else {
        let n = count(*total, "función Lua global", "funciones Lua globales");
        let (whole, it) = if one {
            ("la sustituye entera", "ella")
        } else {
            ("las sustituye enteras", "ellas")
        };
        format!(
            "Varios mods definen {n}. La de {winner} se ejecuta la última y {whole}, así que el código de {losers} para {it} no se ejecuta.{how}"
        )
    }
}

fn script_redefined(h: &Finding, ms: &str, en: bool) -> String {
    let Kind::ScriptRedefined {
        wins,
        objects,
        total,
        identical,
        properties,
        related,
        accepted,
    } = &h.kind
    else {
        return String::new();
    };
    if *total == 0 {
        let n = if en {
            count(
                *identical,
                "identical script object",
                "identical script objects",
            )
        } else {
            count(
                *identical,
                "objeto de script idéntico",
                "objetos de script idénticos",
            )
        };
        return say!(
            en,
            "{ms} define {n}: it doesn’t matter which one wins.",
            "{ms} definen {n}: da igual cuál mande."
        );
    }
    let same = match (*identical, en) {
        (0, _) => String::new(),
        (n, true) => format!(" {} identical.", count(n, "more is", "more are")),
        (1, false) => " Otro es idéntico.".into(),
        (n, false) => format!(" Otros {n} son idénticos."),
    };
    let names = properties.join(", ");
    let props = if properties.is_empty() {
        String::new()
    } else {
        say!(en, " Changes: {names}.", " Cambian: {names}.")
    };
    let list = objects.join(", ") + if *total > objects.len() { ", …" } else { "" };
    let why = if *related {
        say!(
            en,
            " One requires the other: likely on purpose.",
            " Uno requiere al otro: seguramente es a propósito."
        )
    } else if *accepted {
        say!(en, " You kept it this way.", " Lo diste por bueno.")
    } else {
        String::new()
    };
    let n = if en {
        count(*total, "script object", "script objects")
    } else {
        count(*total, "objeto de script", "objetos de script")
    };
    say!(
        en,
        "{ms} define {n} with the same name and different content ({list}). “{wins}”’s properties win because its file comes later by name; the mod order doesn’t change it.{props}{same}{why}",
        "{ms} definen {n} con el mismo nombre y distinto contenido ({list}). Mandan las propiedades de «{wins}» porque su archivo va después por nombre; el orden de mods no lo cambia.{props}{same}{why}"
    )
}
