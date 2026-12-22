use super::*;

pub(crate) const STEAM_IDLE: Duration = Duration::from_secs(60);

pub(crate) fn steam_idle(e: &AppState) -> Duration {
    match e.steam_idle.load(std::sync::atomic::Ordering::Relaxed) {
        0 => STEAM_IDLE,
        s => Duration::from_secs(s),
    }
}

#[tauri::command]
pub(crate) fn workshop_idle(state: State<AppState>, seconds: u64) {
    state.steam_idle.store(
        seconds.clamp(10, 1800),
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub(crate) fn with_steam<T>(app: &AppHandle, f: impl FnOnce(&mut Steamworks) -> R<T>) -> R<T> {
    let e = app.state::<AppState>();
    if game_open(&e) {
        return Err("cierra el juego para usar el Workshop desde aquí".into());
    }
    let j = game(&e)?;
    let mut g = lock(&e.steam);
    if g.is_none() {
        *g = Some((Steamworks::start(&j).map_err(err)?, Instant::now()));
    }
    let (s, last_used) = g.as_mut().expect("just opened");
    *last_used = Instant::now();
    f(s)
}

pub(crate) fn watch_steam(app: &AppHandle) {
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let e = app.state::<AppState>();
        let mut g = lock(&e.steam);
        match g.as_ref() {
            Some((_, last_used)) if last_used.elapsed() > steam_idle(&e) => *g = None,
            Some((s, _)) => s.pump(),
            None => {}
        }
    }
}

#[tauri::command]
pub(crate) fn workshop_tags() -> Vec<&'static str> {
    steamworks::TAGS.to_vec()
}

#[tauri::command]
pub(crate) async fn workshop_search(app: AppHandle, query: steamworks::Query) -> R<WorkshopPage> {
    in_thread(move || {
        with_steam(&app, |s| {
            let p = s.search(&query).map_err(err)?;
            Ok(WorkshopPage::of(p, |id| s.state(id)))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn workshop_details(
    app: AppHandle,
    ids: Vec<u64>,
    complete: bool,
) -> R<Vec<WorkshopDetails>> {
    in_thread(move || {
        with_steam(&app, |s| {
            let o = steamworks::Options {
                long: complete,
                names: false,
            };
            let v = s.details(&ids, o).map_err(err)?;
            Ok(v.into_iter()
                .map(|e| {
                    let est = s.state(e.id);
                    WorkshopDetails::of(e, est)
                })
                .collect())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn workshop_collection(app: AppHandle, id: u64) -> R<WorkshopCollection> {
    in_thread(move || {
        with_steam(&app, |s| {
            let c = s
                .details(
                    &[id],
                    steamworks::Options {
                        long: true,
                        names: true,
                    },
                )
                .map_err(err)?
                .into_iter()
                .find(|e| e.id == id && e.collection)
                .ok_or("esa colección no existe o es privada")?;
            let children = s
                .details(
                    &c.children,
                    steamworks::Options {
                        long: false,
                        names: false,
                    },
                )
                .map_err(err)?;
            let missing: Vec<u64> = c
                .children
                .iter()
                .filter(|h| !children.iter().any(|x| x.id == **h && !x.title.is_empty()))
                .copied()
                .collect();
            let est = s.state(c.id);
            let mut card = WorkshopDetails::of(c, est);
            if card.item.preview_view.is_empty()
                && let Some(h) = children.iter().find(|h| !h.preview_view.is_empty())
            {
                card.item.preview_view = h.preview_view.clone();
            }
            Ok(WorkshopCollection {
                collection: card,
                items: children
                    .into_iter()
                    .filter(|e| !e.title.is_empty())
                    .map(|e| {
                        let est = s.state(e.id);
                        WorkshopItem::of(e, est)
                    })
                    .collect(),
                missing,
            })
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn workshop_check(app: AppHandle, ids: Vec<u64>) -> R<Vec<(u64, u32)>> {
    in_thread(move || with_steam(&app, |s| s.check(&ids).map_err(err))).await
}

#[tauri::command(async)]
pub(crate) fn workshop_cache_read() -> R<Option<String>> {
    Ok(std::fs::read_to_string(app_data("workshop.json")?).ok())
}

#[tauri::command]
pub(crate) async fn workshop_cache_write(data: String) -> R<()> {
    in_thread(move || {
        let f = app_data("workshop.json")?;
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).map_err(err)?;
        }
        pzmm_core::profiles::write_atomic(&f, &data).map_err(err)
    })
    .await
}

#[tauri::command]
pub(crate) async fn workshop_states(
    app: AppHandle,
    ids: Vec<u64>,
) -> R<Vec<steamworks::LocalState>> {
    in_thread(move || with_steam(&app, |s| Ok(ids.iter().map(|id| s.state(*id)).collect()))).await
}

#[tauri::command]
pub(crate) async fn workshop_download(app: AppHandle, ids: Vec<u64>) -> R<Vec<u64>> {
    in_thread(move || {
        with_steam(&app, |s| {
            Ok(ids.iter().copied().filter(|id| !s.download(*id)).collect())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn workshop_subscribe(app: AppHandle, ids: Vec<u64>) -> R<Vec<(u64, String)>> {
    in_thread(move || {
        with_steam(&app, |s| {
            Ok(ids
                .iter()
                .filter_map(|id| s.subscribe(*id).err().map(|e| (*id, e.to_string())))
                .collect())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn workshop_unsubscribe(app: AppHandle, id: u64) -> R<()> {
    in_thread(move || with_steam(&app, |s| s.unsubscribe(id).map_err(err))).await
}

#[tauri::command]
pub(crate) async fn workshop_waiting(app: AppHandle) -> R<Vec<u64>> {
    in_thread(move || {
        let e = app.state::<AppState>();
        let j = game(&e)?;
        let Some(b) = j.library.as_ref() else {
            return Ok(Vec::new());
        };
        let content = steam::workshop_content_folder(b, PZ_APP_ID);
        Ok(steam::read_workshop_state(b, PZ_APP_ID)
            .map(|w| w.pending_ids())
            .unwrap_or_default()
            .into_iter()
            .filter(|id| !content.join(id.to_string()).is_dir())
            .collect())
    })
    .await
}

#[tauri::command(async)]
pub(crate) fn featured_read() -> R<Option<Featured>> {
    let f = app_data("destacados.json")?;
    match std::fs::read_to_string(&f) {
        Ok(t) => Ok(serde_json::from_str(&t).ok()),
        Err(_) => Ok(None),
    }
}

#[tauri::command]
pub(crate) async fn featured_refresh(app: AppHandle) -> R<Featured> {
    in_thread(move || {
        let read = |collections: bool| -> R<Vec<FeaturedItem>> {
            with_steam(&app, |s| {
                let c = steamworks::Query {
                    text: String::new(),
                    order: steamworks::Order::Trend,
                    tags: if collections {
                        Vec::new()
                    } else {
                        vec!["Build 42".into()]
                    },
                    page: 1,
                    collections,
                };
                let p = s.search(&c).map_err(err)?;
                Ok(WorkshopPage::of(p, |id| s.state(id))
                    .items
                    .into_iter()
                    .take(12)
                    .map(|e| FeaturedItem {
                        id: e.id,
                        title: e.title,
                        author: e.author,
                        subscribers: e.subscribers,
                        preview_view: e.preview_view,
                        collection: e.collection,
                        children: e.children.len(),
                    })
                    .collect())
            })
        };
        let d = Featured {
            parsed: pzmm_core::system::now(),
            mods: read(false)?,
            collections: read(true)?,
        };
        let f = app_data("destacados.json")?;
        if let Some(dir) = f.parent() {
            std::fs::create_dir_all(dir).map_err(err)?;
        }
        profiles::write_atomic(&f, &serde_json::to_string(&d).map_err(err)?).map_err(err)?;
        Ok(d)
    })
    .await
}
