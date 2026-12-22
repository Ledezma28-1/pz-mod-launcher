use super::*;

#[derive(Clone, serde::Serialize)]
pub(crate) struct SandboxProgress {
    stage: &'static str,
    done: usize,
    total: usize,
}

pub(crate) fn definition_sandbox(
    app: &AppHandle,
    id: &str,
    language: &str,
) -> R<(Arc<pzmm_core::sandbox::Definition>, Profile)> {
    let e = app.state::<AppState>();
    let j = game(&e)?;
    let vis = profile_mods(&e, id)?;
    let p = store()?.load(id).map_err(err)?;
    let resolved = conflicts::profile_entries(&p, &vis);
    let mods: Vec<&ScannedMod> = resolved
        .iter()
        .filter(|x| x.enabled)
        .filter_map(|x| x.found)
        .collect();
    let key = format!(
        "{id}|{language}|{}",
        mods.iter()
            .map(|m| m.key.as_str())
            .collect::<Vec<_>>()
            .join(";")
    );
    let mut g = lock(&e.sandbox);
    if let Some((k, d)) = g.as_ref()
        && *k == key
    {
        return Ok((d.clone(), p));
    }
    let d = Arc::new(
        pzmm_core::sandbox::definition_with_progress(
            &j.folder,
            &mods,
            language,
            &mut |stage, done, total| {
                let _ = app.emit("sandbox-progress", SandboxProgress { stage, done, total });
            },
        )
        .map_err(err)?,
    );
    *g = Some((key, d.clone()));
    Ok((d, p))
}

pub(crate) fn language_tr(language: &str) -> &'static str {
    if language == "en" { "EN" } else { "ES" }
}

#[tauri::command]
pub(crate) async fn sandbox_schema(
    app: AppHandle,
    id: String,
    language: String,
) -> R<SandboxSchema> {
    in_thread(move || {
        let (def, _) = definition_sandbox(&app, &id, language_tr(&language))?;
        let e = app.state::<AppState>();
        let j = game(&e)?;
        let cache = store()?.cache(&id);
        let user_presets = j.user_folder().map(|z| z.join("Sandbox Presets"));
        Ok(SandboxSchema {
            schema: def.schema(),
            game_presets: pzmm_core::sandbox::game_presets(&j.folder),
            profile_presets: pzmm_core::sandbox::names_with(&cache.join("Sandbox Presets"), ".cfg"),
            user_presets: user_presets
                .map(|d| pzmm_core::sandbox::names_with(&d, ".cfg"))
                .unwrap_or_default(),
            servers: pzmm_core::sandbox::names_with(&cache.join("Server"), ".ini"),
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn sandbox_values(
    app: AppHandle,
    id: String,
    language: String,
    origin: String,
) -> R<SandboxValues> {
    use pzmm_core::sandbox::{self as sb, Definition};
    in_thread(move || {
        let (def, _) = definition_sandbox(&app, &id, language_tr(&language))?;
        let e = app.state::<AppState>();
        let j = game(&e)?;
        let cache = store()?.cache(&id);
        let read =
            |p: PathBuf| std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()));
        let valid = |n: &str| -> R<String> {
            if sb::is_valid_name(n) {
                Ok(n.trim().to_string())
            } else {
                Err("nombre no válido".into())
            }
        };
        let (sandbox, server) = match origin.split_once(':') {
            None if origin == "default" => (Default::default(), Default::default()),
            Some(("game", n)) => (
                sb::read_lua(&read(
                    j.folder
                        .join("media/lua/shared/Sandbox")
                        .join(format!("{}.lua", valid(n)?)),
                )?),
                Default::default(),
            ),
            Some(("profile", n)) => (
                sb::read_ini(&read(
                    cache
                        .join("Sandbox Presets")
                        .join(format!("{}.cfg", valid(n)?)),
                )?),
                Default::default(),
            ),
            Some(("user", n)) => {
                let z = j.user_folder().ok_or("sin carpeta de usuario")?;
                (
                    sb::read_ini(&read(
                        z.join("Sandbox Presets").join(format!("{}.cfg", valid(n)?)),
                    )?),
                    Default::default(),
                )
            }
            Some(("server", n)) => {
                let n = valid(n)?;
                let srv = cache.join("Server");
                let lua = read(srv.join(format!("{n}_SandboxVars.lua"))).unwrap_or_default();
                (
                    sb::read_lua(&lua),
                    sb::read_ini(&read(srv.join(format!("{n}.ini")))?),
                )
            }
            _ => return Err("origen desconocido".into()),
        };
        Ok(SandboxValues {
            sandbox: Definition::complete(&def.sandbox, &sandbox),
            server: Definition::complete(&def.server, &server),
        })
    })
    .await
}

pub(crate) fn server_with_profile(
    app: &AppHandle,
    p: &Profile,
    server: &std::collections::BTreeMap<String, pzmm_core::sandbox::Value>,
) -> R<(
    std::collections::BTreeMap<String, pzmm_core::sandbox::Value>,
    String,
)> {
    use pzmm_core::sandbox::Value;
    let e = app.state::<AppState>();
    let vis = profile_mods(&e, &p.id)?;
    let resolved = conflicts::profile_entries(p, &vis);
    let x = Export::of(p, &resolved);
    let active: Vec<&ExportRow> = x.mods.iter().filter(|m| m.enabled).collect();
    let mut ws: Vec<u64> = Vec::new();
    for m in &active {
        if let Some(w) = m.workshop_id
            && !ws.contains(&w)
        {
            ws.push(w);
        }
    }
    let join = |v: Vec<String>| v.join(";");
    let mut srv = server.clone();
    srv.insert(
        "Mods".into(),
        Value::Text(join(active.iter().map(|m| m.id.clone()).collect())),
    );
    srv.insert(
        "WorkshopItems".into(),
        Value::Text(join(ws.iter().map(|w| w.to_string()).collect())),
    );
    srv.insert(
        "Map".into(),
        Value::Text(join(
            x.maps
                .iter()
                .filter(|m| m.server)
                .map(|m| m.folder.clone())
                .collect(),
        )),
    );
    let mut list = String::from("# Puesto\tMod ID\tWorkshop ID\tNombre\r\n");
    for (i, m) in active.iter().enumerate() {
        let w = m.workshop_id.map(|w| w.to_string()).unwrap_or_default();
        list.push_str(&format!("{}\t{}\t{w}\t{}\r\n", i + 1, m.id, m.name));
    }
    Ok((srv, list))
}

#[tauri::command]
pub(crate) async fn sandbox_texts(
    app: AppHandle,
    id: String,
    language: String,
    sandbox: std::collections::BTreeMap<String, pzmm_core::sandbox::Value>,
    server: std::collections::BTreeMap<String, pzmm_core::sandbox::Value>,
) -> R<SandboxTexts> {
    in_thread(move || {
        let (def, p) = definition_sandbox(&app, &id, language_tr(&language))?;
        let (srv, mods) = server_with_profile(&app, &p, &server)?;
        Ok(SandboxTexts {
            ini: def.ini_text(&srv),
            lua: def.lua_text(&sandbox),
            cfg: def.cfg_text(&sandbox),
            mods,
        })
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn sandbox_save(
    app: AppHandle,
    id: String,
    language: String,
    name: String,
    sandbox: std::collections::BTreeMap<String, pzmm_core::sandbox::Value>,
    server: std::collections::BTreeMap<String, pzmm_core::sandbox::Value>,
    as_server: bool,
    as_preset: bool,
) -> R<Vec<String>> {
    use pzmm_core::sandbox as sb;
    in_thread(move || {
        if !sb::is_valid_name(&name) {
            return Err(r#"el nombre no puede estar vacío ni llevar / \ : ; . " < > | ? *"#.into());
        }
        let name = name.trim().to_string();
        let (def, p) = definition_sandbox(&app, &id, language_tr(&language))?;
        let cache = store()?.cache(&id);
        let mut written = Vec::new();
        let write = |path: PathBuf, text: String, written: &mut Vec<String>| -> R<()> {
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d).map_err(err)?;
            }
            if path.is_file() {
                let mut bak = path.clone().into_os_string();
                bak.push(".bak");
                std::fs::copy(&path, PathBuf::from(bak)).map_err(err)?;
            }
            profiles::write_atomic(&path, &text).map_err(err)?;
            written.push(path.display().to_string());
            Ok(())
        };
        if as_server {
            let (srv, _) = server_with_profile(&app, &p, &server)?;
            let dir = cache.join("Server");
            write(
                dir.join(format!("{name}.ini")),
                def.ini_text(&srv),
                &mut written,
            )?;
            write(
                dir.join(format!("{name}_SandboxVars.lua")),
                def.lua_text(&sandbox),
                &mut written,
            )?;
        }
        if as_preset {
            write(
                cache.join("Sandbox Presets").join(format!("{name}.cfg")),
                def.cfg_text(&sandbox),
                &mut written,
            )?;
        }
        Ok(written)
    })
    .await
}
