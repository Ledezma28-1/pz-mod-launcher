use super::*;

#[tauri::command]
pub(crate) async fn update_check(app: AppHandle, manual: bool) -> R<updater::UpdateStatus> {
    let (mode, open) = {
        let e = app.state::<AppState>();
        let mode = lock(&e.settings).update_mode;
        (mode, game_open(&e))
    };
    updater::check(app, mode, manual, open).await
}

#[tauri::command]
pub(crate) async fn update_install(app: AppHandle) -> R<()> {
    let open = game_open(&app.state::<AppState>());
    updater::install(app, open).await
}

#[tauri::command(async)]
pub(crate) fn update_status(app: AppHandle) -> updater::UpdateStatus {
    let open = game_open(&app.state::<AppState>());
    updater::status(&app, open)
}

#[tauri::command]
pub(crate) fn update_unsaved(app: AppHandle, unsaved: bool) {
    updater::set_unsaved(&app, unsaved);
}
