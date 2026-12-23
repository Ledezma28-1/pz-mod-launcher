use super::*;
use pzmm_core::modinfo::normalize_id;
use pzmm_core::server_list::{self, ServerList};

fn entries(list: &ServerList, visible: &[ScannedMod]) -> Vec<ModEntry> {
    let from_server = |m: &&ScannedMod| matches!(m.source, mods::Source::Workshop { id } if list.items.contains(&id));
    list.mods
        .iter()
        .map(|id| {
            let same_id = |m: &&ScannedMod| m.id().is_some_and(|i| normalize_id(i) == *id);
            let local = visible
                .iter()
                .find(|m| same_id(m) && from_server(m))
                .or_else(|| visible.iter().find(same_id));
            ModEntry {
                key: local.map_or_else(|| format!("id:{id}"), |m| m.key.clone()),
                id: id.clone(),
                enabled: true,
                pinned: false,
                section: None,
            }
        })
        .collect()
}

fn missing_items(items: &[u64], content: Option<&std::path::Path>) -> Vec<u64> {
    items
        .iter()
        .filter(|id| !content.is_some_and(|c| c.join(id.to_string()).is_dir()))
        .copied()
        .collect()
}

fn split_pending(missing: Vec<u64>, pending: &[u64]) -> ServerItems {
    let (coming, missing): (Vec<u64>, Vec<u64>) =
        missing.into_iter().partition(|i| pending.contains(i));
    ServerItems {
        missing,
        downloading: coming.len(),
    }
}

fn content_folder(j: &Game) -> Option<PathBuf> {
    j.library
        .as_ref()
        .map(|b| steam::workshop_content_folder(b, PZ_APP_ID))
}

#[tauri::command]
pub(crate) async fn server_preview(
    app: AppHandle,
    text: String,
    file: Option<String>,
) -> R<ServerPreview> {
    in_thread(move || {
        let list = server_list::parse(&text)?;
        let e = app.state::<AppState>();
        let content = content_folder(&game(&e)?);
        let vis = visible_mods(&e, false)?;
        let installed = entries(&list, &vis)
            .iter()
            .filter(|m| !m.key.starts_with("id:"))
            .count();
        Ok(ServerPreview {
            mods: list.mods.len(),
            maps: list.maps.len(),
            installed,
            missing_items: missing_items(&list.items, content.as_deref()).len(),
            skipped: list.skipped,
            name: list.name.or(file).unwrap_or_default(),
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn server_import(app: AppHandle, text: String, name: String) -> R<ProfileSummary> {
    in_thread(move || {
        let list = server_list::parse(&text)?;
        if name.trim().is_empty() {
            return Err("el perfil necesita un nombre".into());
        }
        let vis = visible_mods(&app.state::<AppState>(), false)?;
        let a = store()?;
        let mut p = a.create(name.trim()).map_err(err)?;
        p.mods = entries(&list, &vis);
        p.maps = list.maps;
        p.server_items = list.items;
        save_new(&a, &p)?;
        logging::info(&format!(
            "profile imported from a server: “{}” ({} mods, {} items)",
            p.name,
            p.mods.len(),
            p.server_items.len()
        ));
        Ok(ProfileSummary::of(&p))
    })
    .await
}

#[tauri::command]
pub(crate) async fn server_items(app: AppHandle, id: String) -> R<ServerItems> {
    in_thread(move || {
        let p = store()?.load(&id).map_err(err)?;
        if p.server_items.is_empty() {
            return Ok(ServerItems::default());
        }
        let j = game(&app.state::<AppState>())?;
        let pending = j
            .library
            .as_ref()
            .and_then(|b| steam::read_workshop_state(b, PZ_APP_ID).ok())
            .map(|w| w.pending_ids())
            .unwrap_or_default();
        let missing = missing_items(&p.server_items, content_folder(&j).as_deref());
        Ok(split_pending(missing, &pending))
    })
    .await
}

#[tauri::command(async)]
pub(crate) fn server_items_forget(id: String) -> R<()> {
    modify(&id, |p| {
        p.server_items.clear();
        Ok(())
    })
}
