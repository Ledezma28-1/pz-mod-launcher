use std::time::{SystemTime, UNIX_EPOCH};

use pzmm_app::maps_view::MapsView;
use pzmm_app::{
    AddedItems, Backup, BisectView, Count, Diagnosis, Environment, Export, Featured, FoldersInfo,
    Imported, LibraryMod, MaintenanceInfo, MeterRead, ModDetails, OrderProposal, PlaceView,
    ProbeReport, ProfileSettings, ProfileSummary, ProfileView, R, RestoreInfo, SandboxSchema,
    SandboxTexts, SandboxValues, ServerItems, ServerPreview, SteamProfileView, TrialInfo,
    Unreadable, WaitingItem, WorkshopCollection, WorkshopDetails, WorkshopPage,
};
use pzmm_core::app_settings::AppSettings;
use pzmm_core::bisect::Answer;
use pzmm_core::console::Issue;
use pzmm_core::measurements::{Comparison, Header};
use pzmm_core::steamworks::Query;

type Values = std::collections::BTreeMap<String, pzmm_core::sandbox::Value>;
use crate::updater;
use crate::updates::{Release, UpdateStatus, fetch_releases};
use pzmm_core::profiles::{GameListChange, ModEntry};
use pzmm_core::saves::SaveGap;
use pzmm_core::sections::Layout;
use pzmm_core::steamworks::LocalState;

#[derive(Clone)]
pub enum Source {
    App(pzmm_app::App),
    #[cfg(feature = "demo")]
    Demo(std::sync::Arc<crate::demo::Demo>),
}

fn guarded<T>(command: impl FnOnce() -> R<T>) -> R<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(command))
        .unwrap_or_else(|_| Err("fallo interno de la app: está en su registro".into()))
}

macro_rules! from {
    ($($name:ident($($a:ident: $t:ty),*) -> $r:ty = $command:ident, |$app:ident| $real:expr;)*) => {
        impl Source {
            $(#[allow(clippy::too_many_arguments)]
            pub fn $name(&self $(, $a: $t)*) -> R<$r> {
                match self {
                    Source::App($app) => guarded(|| { let $app = $app.clone(); let _ = &$app; $real }),
                    #[cfg(feature = "demo")]
                    Source::Demo(d) => {
                        #[allow(unused_mut)]
                        let mut args = serde_json::Map::new();
                        $(args.insert(stringify!($a).into(), serde_json::to_value(&$a).unwrap_or_default());)*
                        d.answer(stringify!($command), serde_json::Value::Object(args))
                    }
                }
            })*
        }
    };
}

from! {
    environment() -> Environment = environment, |app| pzmm_app::environment(app);
    profiles() -> (Vec<ProfileSummary>, Vec<Unreadable>) = profiles, |app| pzmm_app::profiles();
    create(name: String, do_import: bool) -> ProfileSummary = profile_create, |app| pzmm_app::profile_create(app, name, do_import);
    counts(id: String) -> Count = profile_count, |app| pzmm_app::profile_count(app, id);
    library_count() -> usize = library_count, |app| pzmm_app::library_count(app);
    bisect_open() -> Option<BisectView> = bisect_open, |app| pzmm_app::bisect_open();
    bisect_start(id: String, name: String, flaky: bool) -> BisectView = bisect_start, |app| pzmm_app::bisect_start(app, id, name, flaky);
    bisect_answer(id: String, answer: Answer, round: u32) -> BisectView = bisect_answer, |app| pzmm_app::bisect_answer(app, id, answer, round);
    bisect_undo(id: String, round: u32) -> BisectView = bisect_undo, |app| pzmm_app::bisect_undo(app, id, round);
    bisect_cancel(id: String) -> () = bisect_cancel, |app| pzmm_app::bisect_cancel(app, id);
    maps_view(id: String, language: String) -> std::sync::Arc<MapsView> = profile_maps_view, |app| pzmm_app::profile_maps_view(app, id, language);
    save_maps(id: String, maps: Vec<String>, server_excluded: Vec<String>) -> () = profile_maps, |app| { let _ = app; pzmm_app::profile_maps(id, maps, server_excluded) };
    sandbox_schema(id: String, language: String) -> SandboxSchema = sandbox_schema, |app| pzmm_app::sandbox_schema(app, id, language);
    sandbox_values(id: String, language: String, origin: String) -> SandboxValues = sandbox_values, |app| pzmm_app::sandbox_values(app, id, language, origin);
    sandbox_texts(id: String, language: String, sandbox: Values, server: Values) -> SandboxTexts = sandbox_texts, |app| pzmm_app::sandbox_texts(app, id, language, sandbox, server);
    sandbox_save(id: String, language: String, name: String, sandbox: Values, server: Values, as_server: bool, as_preset: bool) -> Vec<String> = sandbox_save, |app| pzmm_app::sandbox_save(app, id, language, name, sandbox, server, as_server, as_preset);
    console(id: String) -> Vec<String> = console_read, |app| pzmm_app::console_read(app, id);
    console_issues(id: String) -> Vec<Issue> = console_issues, |app| pzmm_app::console_issues(app, id);
    console_analyze(text: String) -> Vec<Issue> = console_analyze, |app| pzmm_app::console_analyze(app, text);
    console_path(id: String) -> String = console_path, |app| pzmm_app::console_path(id);
    session_report(id: String) -> String = session_report, |app| pzmm_app::session_report(id);
    measurements(id: String) -> Vec<Header> = profile_measurements, |app| pzmm_app::profile_measurements(id);
    compare(id: String, before: u64, after: u64) -> Comparison = compare_measurements, |app| pzmm_app::compare_measurements(id, before, after);

    update_status() -> UpdateStatus = update_status, |app| Ok(updater::status(&app));
    update_check(manual: bool) -> UpdateStatus = update_check, |app| updater::check(&app, manual);
    update_install() -> () = update_install, |app| updater::install(&app);
    releases() -> Vec<Release> = releases, |app| fetch_releases();
    server_preview(text: String, file: Option<String>) -> ServerPreview = server_preview, |app| pzmm_app::server_preview(app, text, file);
    server_import(text: String, name: String) -> ProfileSummary = server_import, |app| pzmm_app::server_import(app, text, name);
    import_profile(text: String) -> Imported = profile_import, |app| pzmm_app::profile_import(app, text);

    featured() -> Option<Featured> = featured_read, |app| pzmm_app::featured_read();
    featured_refresh() -> Featured = featured_refresh, |app| pzmm_app::featured_refresh(app);
    workshop_cache() -> Option<String> = workshop_cache_read, |app| pzmm_app::workshop_cache_read();
    workshop_states(ids: Vec<u64>) -> Vec<LocalState> = workshop_states, |app| pzmm_app::workshop_states(app, ids);

    save_copies() -> Vec<PlaceView> = save_copies_view, |app| pzmm_app::save_copies_view(app);
    save_thumb(key: String) -> Option<String> = save_thumb, |app| pzmm_app::save_thumb(app, key);
    save_copy_now(key: String) -> bool = save_copy_now, |app| pzmm_app::save_copy_now(app, key);
    save_copy_pin(id: String, on: bool) -> () = save_copy_pin, |app| pzmm_app::save_copy_pin(id, on);
    save_copy_delete(id: String) -> () = save_copy_delete, |app| pzmm_app::save_copy_delete(id);
    save_copy_check(id: String, target: Option<String>) -> RestoreInfo = save_copy_check, |app| pzmm_app::save_copy_check(app, id, target);
    save_copy_restore(id: String, target: Option<String>, label: String) -> Option<String> = save_copy_restore, |app| pzmm_app::save_copy_restore(app, id, target, label);
    zb_install(channel: String) -> String = zb_install, |app| pzmm_app::zb_install(app, channel);
    zb_uninstall() -> String = zb_uninstall, |app| pzmm_app::zb_uninstall(app);
    backups() -> Vec<Backup> = backups_list, |app| pzmm_app::backups_list();
    backup_restore(name: String) -> usize = backup_restore, |app| pzmm_app::backup_restore(app, name);

    touch(id: String) -> () = profile_touch, |app| pzmm_app::profile_touch(id);
    account() -> Option<SteamProfileView> = steam_profile, |app| Ok(pzmm_app::steam_profile());
    settings() -> AppSettings = settings_get, |app| pzmm_app::settings_get(app);
    save_settings(s: AppSettings) -> () = settings_set, |app| pzmm_app::settings_set(app, s);
    folders() -> FoldersInfo = folders_info, |app| pzmm_app::folders_info(app);
    maintenance() -> MaintenanceInfo = maintenance_info, |app| { let _ = app; pzmm_app::maintenance_info() };
    clear(what: String) -> u64 = maintenance_clear, |app| pzmm_app::maintenance_clear(what);
    choose_game(path: String) -> () = choose_game, |app| pzmm_app::choose_game(app, path);
    rescan() -> usize = rescan, |app| pzmm_app::rescan(app);
    logs_folder() -> String = logs_folder, |app| pzmm_app::logs_folder();
    idle(seconds: u64) -> () = workshop_idle, |app| { pzmm_app::workshop_idle(app, seconds); Ok(()) };
    remember(all: pzmm_app::Preferences) -> () = preferences_save, |app| pzmm_app::preferences_save(all);

    view(id: String) -> ProfileView = profile_view, |app| pzmm_app::profile_view(app, id);
    set_enabled(id: String, mod_id: String, enabled: bool) -> ProfileView = profile_set_enabled, |app| pzmm_app::profile_set_enabled(app, id, mod_id, enabled);
    set_enabled_many(id: String, mod_ids: Vec<String>, enabled: bool) -> usize = profile_set_enabled_many, |app| pzmm_app::profile_set_enabled_many(id, mod_ids, enabled);
    pin(id: String, mod_id: String, pinned: bool) -> () = profile_pin, |app| pzmm_app::profile_pin(id, mod_id, pinned);
    add(id: String, keys: Vec<String>, enabled: Option<bool>, section: Option<String>) -> () = profile_add, |app| pzmm_app::profile_add(app, id, keys, enabled, section);
    remove_many(id: String, mod_ids: Vec<String>) -> Vec<(usize, ModEntry)> = profile_remove_many, |app| pzmm_app::profile_remove_many(id, mod_ids);
    put_back(id: String, removed: Vec<(usize, ModEntry)>) -> () = profile_put_back, |app| pzmm_app::profile_put_back(id, removed);
    move_mod(id: String, from: usize, to: usize, section: Option<String>) -> Layout = profile_move, |app| pzmm_app::profile_move(id, from, to, section);
    restore_layout(id: String, layout: Layout) -> () = profile_restore_layout, |app| pzmm_app::profile_restore_layout(id, layout);
    add_items(id: String, items: Vec<WaitingItem>, outdated: bool) -> AddedItems = profile_add_items, |app| pzmm_app::profile_add_items(app, id, items, outdated);
    section_create(id: String, name: String, at_mod: Option<String>) -> Layout = section_create, |app| pzmm_app::section_create(id, name, at_mod);
    section_rename(id: String, old: String, new: String) -> Layout = section_rename, |app| pzmm_app::section_rename(id, old, new);
    section_move(id: String, name: String, to: usize) -> Layout = section_move, |app| pzmm_app::section_move(id, name, to);
    section_delete(id: String, name: String) -> Layout = section_delete, |app| pzmm_app::section_delete(id, name);
    section_assign(id: String, mod_ids: Vec<String>, name: Option<String>, first: Option<bool>) -> Layout = section_assign, |app| pzmm_app::section_assign(id, mod_ids, name, first);
    sections_from_categories(id: String, names: std::collections::BTreeMap<String, String>) -> Layout = sections_from_categories, |app| pzmm_app::sections_from_categories(app, id, names);
    sort(id: String, section: Option<String>) -> OrderProposal = profile_sort, |app| pzmm_app::profile_sort(app, id, section);
    apply_order(id: String, section: Option<String>) -> Layout = profile_apply_order, |app| pzmm_app::profile_apply_order(app, id, section);
    win(id: String, mod_id: String, rivals: Vec<String>) -> Layout = profile_win, |app| pzmm_app::profile_win(app, id, mod_id, rivals);
    accept(id: String, pairs: Vec<(String, String)>) -> Layout = profile_accept, |app| pzmm_app::profile_accept(id, pairs);
    fine(f: pzmm_core::fine::Fine, on: bool) -> Option<pzmm_core::fine::Fine> = mod_fine, |app| pzmm_app::mod_fine(app, f, on);
    change_id(id: String, old: String, now: String) -> () = profile_change_id, |app| pzmm_app::profile_change_id(id, old, now);
    game_list(id: String) -> Option<GameListChange> = profile_game_list, |app| pzmm_app::profile_game_list(id);
    take_game_list(id: String) -> () = profile_take_game_list, |app| pzmm_app::profile_take_game_list(app, id);
    discard_game_list(id: String) -> () = profile_discard_game_list, |app| pzmm_app::profile_discard_game_list(app, id);
    saves_gaps(id: String) -> Vec<SaveGap> = saves_gaps, |app| pzmm_app::saves_gaps(app, id);
    saves_add(id: String, dirs: Vec<String>) -> usize = saves_add, |app| pzmm_app::saves_add(app, id, dirs);
    saves_restore(id: String, dirs: Vec<String>) -> () = saves_restore, |app| pzmm_app::saves_restore(app, id, dirs);
    saves_ignore(id: String, dirs: Vec<String>) -> () = saves_ignore, |app| pzmm_app::saves_ignore(id, dirs);
    server_items(id: String) -> ServerItems = server_items, |app| pzmm_app::server_items(app, id);
    server_items_forget(id: String) -> () = server_items_forget, |app| pzmm_app::server_items_forget(id);

    library() -> Vec<LibraryMod> = library, |app| pzmm_app::library(app);
    details(key: String, profile: Option<String>) -> ModDetails = mod_details, |app| pzmm_app::mod_details(app, key, profile);
    trash(key: String) -> () = mod_trash, |app| pzmm_app::mod_trash(app, key);
    workshop_tags() -> Vec<String> = workshop_tags, |app| { let _ = app; Ok(pzmm_app::workshop_tags().into_iter().map(String::from).collect()) };
    workshop_search(query: Query) -> WorkshopPage = workshop_search, |app| pzmm_app::workshop_search(app, query);
    workshop_collection(id: u64) -> WorkshopCollection = workshop_collection, |app| pzmm_app::workshop_collection(app, id);
    workshop_check(ids: Vec<u64>) -> Vec<(u64, u32)> = workshop_check, |app| pzmm_app::workshop_check(app, ids);
    workshop_cache_write(data: String) -> () = workshop_cache_write, |app| { let _ = app; pzmm_app::workshop_cache_write(data) };
    workshop_details(ids: Vec<u64>, complete: bool) -> Vec<WorkshopDetails> = workshop_details, |app| pzmm_app::workshop_details(app, ids, complete);
    workshop_subscribe(ids: Vec<u64>) -> Vec<(u64, String)> = workshop_subscribe, |app| pzmm_app::workshop_subscribe(app, ids);
    workshop_unsubscribe(id: u64) -> () = workshop_unsubscribe, |app| pzmm_app::workshop_unsubscribe(app, id);

    workshop_waiting() -> Vec<u64> = workshop_waiting, |app| pzmm_app::workshop_waiting(app);
    workshop_download(ids: Vec<u64>) -> Vec<u64> = workshop_download, |app| pzmm_app::workshop_download(app, ids);
    probe_report(id: String) -> Option<ProbeReport> = probe_report, |app| pzmm_app::probe_report(app, id);
    export(id: String) -> Export = profile_export, |app| pzmm_app::profile_export(app, id);
    share(id: String) -> String = profile_share, |app| pzmm_app::profile_share(id);
    profile_settings(id: String, settings: ProfileSettings) -> () = profile_settings, |app| pzmm_app::profile_settings(id, settings);
    rename(id: String, name: String) -> () = profile_rename, |app| pzmm_app::profile_rename(id, name);
    duplicate(id: String, name: String) -> ProfileSummary = profile_duplicate, |app| pzmm_app::profile_duplicate(id, name);
    delete(id: String) -> () = profile_delete, |app| pzmm_app::profile_delete(app, id);

    launch(id: String) -> u32 = launch, |app| pzmm_app::launch(app, id);
    stop() -> () = session_stop, |app| pzmm_app::session_stop(app);
    last_diagnosis(id: String) -> Option<Diagnosis> = session_last_diagnosis, |app| pzmm_app::session_last_diagnosis(id);
    meter(id: String) -> MeterRead = profile_meter, |app| pzmm_app::profile_meter(app, id);
    trial_info(id: String) -> TrialInfo = trial_info, |app| pzmm_app::trial_info(id);
    launch_without(id: String, mod_id: String, name: String) -> Option<u32> = launch_without, |app| pzmm_app::launch_without(app, id, mod_id, name);
    trial_cancel() -> () = trial_cancel, |app| { pzmm_app::trial_cancel(); Ok(()) };
    save_copy_cancel() -> () = save_copy_cancel, |app| { pzmm_app::save_copy_cancel(); Ok(()) };
}

impl Source {
    pub fn now(&self) -> i64 {
        match self {
            Source::App(_) => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            #[cfg(feature = "demo")]
            Source::Demo(d) => d.now,
        }
    }

    pub fn app(&self) -> Option<&pzmm_app::App> {
        match self {
            Source::App(app) => Some(app),
            #[cfg(feature = "demo")]
            Source::Demo(_) => None,
        }
    }

    pub fn is_demo(&self) -> bool {
        self.app().is_none()
    }
}
