use std::collections::BTreeMap;

use super::*;

pub(crate) const FILE: &str = "preferencias.json";

pub type Preferences = BTreeMap<String, String>;

pub fn preferences_save(values: Preferences) -> R<()> {
    save(&app_data(FILE)?, &values)
}

pub fn preferences_read() -> Preferences {
    let text = app_data(FILE).and_then(|f| match std::fs::read_to_string(f) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("{}".into()),
        other => other.map_err(err),
    });
    text.and_then(|t| serde_json::from_str(&t).map_err(err))
        .unwrap_or_else(|e| {
            logging::error(&format!("preferences: {e}"));
            Preferences::default()
        })
}

fn save(file: &std::path::Path, values: &Preferences) -> R<()> {
    let text = serde_json::to_string_pretty(values).map_err(err)?;
    if std::fs::read_to_string(file).is_ok_and(|t| t == text) {
        return Ok(());
    }
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(err)?;
    }
    profiles::write_atomic(file, &text).map_err(err)
}
