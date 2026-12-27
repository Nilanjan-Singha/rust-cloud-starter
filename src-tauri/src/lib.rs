use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

mod services;

const GITHUB_OWNER: &str = "Nilanjan-Singha";
const GITHUB_REPO: &str = "potion-notes";

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn config_path(app: &AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Potion"));
    dir.join("potion-config.json")
}

fn default_config() -> Value {
    json!({
        "vaultPath": null,
        "recentVaults": [],
        "onboarded": false,
        "theme": "obsidian",
        "font": "sans",
        "measure": "standard",
        "glassIntensity": "medium",
        "layoutMode": "classic",
        "bookmarks": [],
        "windowBounds": { "width": 1280, "height": 820 }
    })
}

fn is_vault_accessible(vault_path: &str) -> bool {
    if vault_path.is_empty() {
        return false;
    }
    let p = Path::new(vault_path);
    if let Some(Component::Prefix(prefix)) = p.components().next() {
        let root = PathBuf::from(prefix.as_os_str()).join("\\");
        if !root.exists() {
            return false;
        }
    }
    if !p.exists() {
        let _ = fs::create_dir_all(p);
    }
    p.exists()
}

fn read_config_sync(app: &AppHandle) -> Value {
    let path = config_path(app);
    let mut cfg = default_config();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(&raw) {
            if let Some(obj) = cfg.as_object_mut() {
                for (k, v) in parsed {
                    obj.insert(k, v);
                }
            }
        }
    }

    if let Some(vp) = cfg.get("vaultPath").and_then(|v| v.as_str()).map(String::from) {
        if !is_vault_accessible(&vp) {
            let fallback_recent = cfg
                .get("recentVaults")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .find(|p| *p != vp && is_vault_accessible(p))
                        .map(String::from)
                });
            let fallback_default = dirs::document_dir()
                .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
                .join("Potion Vault");
            let resolved = fallback_recent.or_else(|| {
                let s = fallback_default.to_string_lossy().to_string();
                if is_vault_accessible(&s) {
                    Some(s)
                } else {
                    None
                }
            });
            if let Some(res_path) = resolved {
                let mut recents = vec![Value::String(res_path.clone())];
                if let Some(arr) = cfg.get("recentVaults").and_then(|v| v.as_array()) {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            if s != res_path && recents.len() < 6 {
                                recents.push(Value::String(s.to_string()));
                            }
                        }
                    }
                }
                if let Some(obj) = cfg.as_object_mut() {
                    obj.insert("vaultPath".to_string(), Value::String(res_path));
                    obj.insert("recentVaults".to_string(), Value::Array(recents));
                }
                save_config_raw(&path, &cfg);
            }
        }
    }

    cfg
}

fn save_config_raw(path: &Path, cfg: &Value) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, text);
    }
}

fn write_config_sync(app: &AppHandle, patch: Value) -> Value {
    let mut current = read_config_sync(app);
    if let (Some(curr_obj), Value::Object(patch_obj)) = (current.as_object_mut(), patch) {
        for (k, v) in patch_obj {
            curr_obj.insert(k, v);
        }
    }
    save_config_raw(&config_path(app), &current);
    current
}

fn get_vault_path(app: &AppHandle) -> Result<PathBuf, String> {
    let cfg = read_config_sync(app);
    cfg.get("vaultPath")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "No vault selected".to_string())
}

fn sanitize_name(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && (*c as u32) >= 0x20)
        .collect::<String>()
        .trim()
        .chars()
        .take(120)
        .collect()
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn assert_inside_vault(vault: &Path, target: &Path) -> Result<PathBuf, String> {
    let v = normalize_path(vault);
    let t = normalize_path(target);
    let v_str = v.to_string_lossy().to_lowercase();
    let t_str = t.to_string_lossy().to_lowercase();
    if t_str == v_str || t.starts_with(&v) || t_str.starts_with(&format!("{}{}", v_str, std::path::MAIN_SEPARATOR)) {
        Ok(t)
    } else {
        Err("Access outside vault is not permitted".to_string())
    }
}

fn to_rel_posix(vault: &Path, full: &Path) -> String {
    full.strip_prefix(vault)
        .unwrap_or(full)
        .to_string_lossy()
        .replace('\\', "/")
}

fn is_note_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".txt")
}

fn strip_note_ext(name: &str) -> String {
    for ext in [".markdown", ".md", ".txt"] {
        if name.to_lowercase().ends_with(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    name.to_string()
}

fn file_time_ms(t: Result<SystemTime, std::io::Error>) -> u64 {
    t.ok()
        .and_then(|st| st.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn scan_directory(dir: &Path, vault_root: &Path, depth: usize) -> Vec<Value> {
    if depth > 8 {
        return vec![];
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };

    let mut folders: Vec<(String, Value)> = Vec::new();
    let mut files: Vec<(String, Value)> = Vec::new();

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let full = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let rel = to_rel_posix(vault_root, &full);
        if meta.is_dir() {
            let children = scan_directory(&full, vault_root, depth + 1);
            folders.push((
                name.to_lowercase(),
                json!({
                    "type": "folder",
                    "name": name,
                    "path": full.to_string_lossy(),
                    "relPath": rel,
                    "children": children
                }),
            ));
        } else if meta.is_file() && is_note_file(&name) {
            let stem = strip_note_ext(&name);
            files.push((
                stem.to_lowercase(),
                json!({
                    "type": "file",
                    "name": stem,
                    "fileName": name,
                    "path": full.to_string_lossy(),
                    "relPath": rel,
                    "mtimeMs": file_time_ms(meta.modified()),
                    "size": meta.len()
                }),
            ));
        }
    }

    folders.sort_by(|a, b| a.0.cmp(&b.0));
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::with_capacity(folders.len() + files.len());
    out.extend(folders.into_iter().map(|(_, v)| v));
    out.extend(files.into_iter().map(|(_, v)| v));
    out
}

fn push_recent_vault(app: &AppHandle, vault_path: &str) -> Value {
    let cfg = read_config_sync(app);
    let mut recents = vec![Value::String(vault_path.to_string())];
    if let Some(arr) = cfg.get("recentVaults").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(s) = item.as_str() {
                if s != vault_path && recents.len() < 6 {
                    recents.push(Value::String(s.to_string()));
                }
            }
        }
    }
    write_config_sync(
        app,
        json!({
            "vaultPath": vault_path,
            "recentVaults": recents
        }),
    )
}

#[tauri::command]
fn potion_get_config(app: AppHandle) -> Value {
    read_config_sync(&app)
}

#[tauri::command]
fn potion_update_config(app: AppHandle, patch: Option<Value>) -> Value {
    write_config_sync(&app, patch.unwrap_or_else(|| json!({})))
}

#[tauri::command]
async fn potion_select_vault(app: AppHandle, options: Option<Value>) -> Result<Option<Value>, String> {
    let default_dir = options
        .as_ref()
        .and_then(|o| o.get("defaultPath"))
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
        .or_else(dirs::document_dir);

    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file().set_title("Choose your Potion notes folder");
    if let Some(dir) = default_dir {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder(move |folder| {
        let _ = tx.send(folder);
    });

    let picked = rx.await.map_err(|e| e.to_string())?;
    let Some(folder) = picked else {
        return Ok(None);
    };
    let vault_path = folder.to_string();
    let next = push_recent_vault(&app, &vault_path);
    Ok(Some(json!({ "vaultPath": vault_path, "config": next })))
}

#[tauri::command]
fn potion_use_default_vault(app: AppHandle) -> Result<Value, String> {
    let vault_dir = dirs::document_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("Potion Vault");
    fs::create_dir_all(&vault_dir).map_err(|e| e.to_string())?;
    let vp = vault_dir.to_string_lossy().to_string();
    let next = push_recent_vault(&app, &vp);
    Ok(json!({ "vaultPath": vp, "config": next }))
}

#[tauri::command]
fn potion_switch_vault(app: AppHandle, vault_path: String) -> Result<Value, String> {
    if vault_path.is_empty() || !Path::new(&vault_path).exists() {
        return Err("Folder no longer exists".to_string());
    }
    let next = push_recent_vault(&app, &vault_path);
    Ok(json!({ "vaultPath": vault_path, "config": next }))
}

fn detect_cloud_folders_internal() -> (Option<String>, Option<String>) {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let mut onedrive_candidates = Vec::new();
    for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Ok(val) = std::env::var(var) {
            if !val.is_empty() {
                onedrive_candidates.push(PathBuf::from(val));
            }
        }
    }
    onedrive_candidates.push(home.join("OneDrive"));
    let onedrive = onedrive_candidates
        .into_iter()
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().to_string());

    let gdrive_candidates = vec![
        PathBuf::from("G:\\My Drive"),
        PathBuf::from("H:\\My Drive"),
        PathBuf::from("I:\\My Drive"),
        home.join("Google Drive").join("My Drive"),
        home.join("Google Drive"),
        home.join("My Drive"),
    ];
    let gdrive = gdrive_candidates
        .into_iter()
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().to_string());

    (onedrive, gdrive)
}

fn copy_missing_recursive(src: &Path, dst: &Path) -> u64 {
    if !src.exists() || normalize_path(src) == normalize_path(dst) {
        return 0;
    }
    let _ = fs::create_dir_all(dst);
    let Ok(entries) = fs::read_dir(src) else {
        return 0;
    };
    let mut copied = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let s = entry.path();
        let d = dst.join(&name);
        if s.is_dir() {
            copied += copy_missing_recursive(&s, &d);
        } else if s.is_file() && !d.exists() && fs::copy(&s, &d).is_ok() {
            copied += 1;
        }
    }
    copied
}

#[tauri::command]
fn potion_detect_cloud_folders() -> Value {
    let (onedrive, gdrive) = detect_cloud_folders_internal();
    json!({ "onedrive": onedrive, "gdrive": gdrive })
}

#[tauri::command]
async fn potion_connect_cloud_folder(app: AppHandle, opts: Option<Value>) -> Result<Option<Value>, String> {
    let provider = opts
        .as_ref()
        .and_then(|o| o.get("provider"))
        .and_then(|v| v.as_str())
        .unwrap_or("onedrive");
    let (onedrive, gdrive) = detect_cloud_folders_internal();
    let mut base_dir = opts
        .as_ref()
        .and_then(|o| o.get("folderPath"))
        .and_then(|v| v.as_str())
        .map(String::from)
        .or_else(|| if provider == "gdrive" { gdrive } else { onedrive });

    if base_dir.as_ref().map(|p| !Path::new(p).exists()).unwrap_or(true) {
        let title = if provider == "gdrive" {
            "Select your Google Drive folder"
        } else {
            "Select your OneDrive folder"
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        app.dialog()
            .file()
            .set_title(title)
            .pick_folder(move |folder| {
                let _ = tx.send(folder);
            });
        let Some(picked) = rx.await.map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        base_dir = Some(picked.to_string());
    }

    let base = base_dir.unwrap();
    let target = if base.trim().to_lowercase().ends_with("potion") {
        PathBuf::from(&base)
    } else {
        PathBuf::from(&base).join("Potion")
    };
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;

    let copied = if let Ok(curr_vault) = get_vault_path(&app) {
        copy_missing_recursive(&curr_vault, &target)
    } else {
        0
    };
    let target_str = target.to_string_lossy().to_string();
    let next = push_recent_vault(&app, &target_str);
    Ok(Some(json!({
        "vaultPath": target_str,
        "config": next,
        "copiedCount": copied
    })))
}

#[tauri::command]
fn potion_list_tree(app: AppHandle) -> Vec<Value> {
    match get_vault_path(&app) {
        Ok(vp) if vp.exists() => scan_directory(&vp, &vp, 0),
        _ => vec![],
    }
}

#[tauri::command]
fn potion_read_note(app: AppHandle, file_path: String) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    let safe = assert_inside_vault(&vault, Path::new(&file_path))?;
    let content = fs::read_to_string(&safe).map_err(|e| e.to_string())?;
    let meta = fs::metadata(&safe).map_err(|e| e.to_string())?;
    Ok(json!({
        "path": safe.to_string_lossy(),
        "content": content,
        "mtimeMs": file_time_ms(meta.modified()),
        "birthtimeMs": file_time_ms(meta.created())
    }))
}

#[tauri::command]
fn potion_write_note(app: AppHandle, file_path: String, content: String) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    let safe = assert_inside_vault(&vault, Path::new(&file_path))?;
    if let Some(parent) = safe.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&safe, content).map_err(|e| e.to_string())?;
    let meta = fs::metadata(&safe).map_err(|e| e.to_string())?;
    Ok(json!({
        "ok": true,
        "mtimeMs": file_time_ms(meta.modified())
    }))
}

#[tauri::command]
fn potion_create_note(
    app: AppHandle,
    folder_path: Option<String>,
    title: Option<String>,
    initial_content: Option<String>,
) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    let target_dir = match folder_path.as_deref() {
        Some(fp) if !fp.is_empty() => assert_inside_vault(&vault, Path::new(fp))?,
        _ => assert_inside_vault(&vault, &vault)?,
    };
    fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;

    let raw_title = title.unwrap_or_default();
    let base_name = {
        let s = sanitize_name(&raw_title);
        if s.is_empty() { "Untitled".to_string() } else { s }
    };

    let mut candidate = target_dir.join(format!("{base_name}.md"));
    let mut counter = 1u32;
    while candidate.exists() {
        candidate = target_dir.join(format!("{base_name} {counter}.md"));
        counter += 1;
    }

    fs::write(&candidate, initial_content.unwrap_or_default()).map_err(|e| e.to_string())?;
    let file_name = candidate
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let name = strip_note_ext(&file_name);
    let rel = to_rel_posix(&vault, &candidate);

    Ok(json!({
        "type": "file",
        "name": name,
        "fileName": file_name,
        "path": candidate.to_string_lossy(),
        "relPath": rel,
        "mtimeMs": now_ms()
    }))
}

#[tauri::command]
fn potion_create_folder(
    app: AppHandle,
    parent_path: Option<String>,
    name: Option<String>,
) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    let target_dir = match parent_path.as_deref() {
        Some(pp) if !pp.is_empty() => assert_inside_vault(&vault, Path::new(pp))?,
        _ => assert_inside_vault(&vault, &vault)?,
    };
    let base_name = {
        let s = sanitize_name(&name.unwrap_or_default());
        if s.is_empty() { "New Folder".to_string() } else { s }
    };

    let mut candidate = target_dir.join(&base_name);
    let mut counter = 1u32;
    while candidate.exists() {
        candidate = target_dir.join(format!("{base_name} {counter}"));
        counter += 1;
    }
    fs::create_dir_all(&candidate).map_err(|e| e.to_string())?;

    let final_name = candidate
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(json!({
        "type": "folder",
        "name": final_name,
        "path": candidate.to_string_lossy(),
        "relPath": to_rel_posix(&vault, &candidate),
        "children": []
    }))
}

#[tauri::command]
fn potion_rename_entry(app: AppHandle, target_path: String, new_name: String) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    let safe_old = assert_inside_vault(&vault, Path::new(&target_path))?;
    let meta = fs::metadata(&safe_old).map_err(|e| e.to_string())?;
    let clean = sanitize_name(&new_name);
    if clean.is_empty() {
        return Err("Invalid name".to_string());
    }

    let is_dir = meta.is_dir();
    let ext = if is_dir {
        String::new()
    } else {
        safe_old
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_else(|| ".md".to_string())
    };
    let final_name = if is_dir {
        clean.clone()
    } else if clean.ends_with(&ext) {
        clean.clone()
    } else {
        format!("{clean}{ext}")
    };

    let parent = safe_old.parent().unwrap_or(&vault);
    let safe_new = assert_inside_vault(&vault, &parent.join(&final_name))?;
    if safe_old.to_string_lossy().to_lowercase() != safe_new.to_string_lossy().to_lowercase()
        && safe_new.exists()
    {
        return Err("An item with that name already exists".to_string());
    }
    fs::rename(&safe_old, &safe_new).map_err(|e| e.to_string())?;

    let display_name = if is_dir {
        final_name
    } else {
        strip_note_ext(&final_name)
    };
    Ok(json!({
        "oldPath": safe_old.to_string_lossy(),
        "newPath": safe_new.to_string_lossy(),
        "name": display_name,
        "relPath": to_rel_posix(&vault, &safe_new)
    }))
}

#[tauri::command]
fn potion_move_entry(
    app: AppHandle,
    source_path: String,
    target_folder_path: Option<String>,
) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    let safe_src = assert_inside_vault(&vault, Path::new(&source_path))?;
    let safe_dest_dir = match target_folder_path.as_deref() {
        Some(tf) if !tf.is_empty() => assert_inside_vault(&vault, Path::new(tf))?,
        _ => assert_inside_vault(&vault, &vault)?,
    };

    if safe_src == safe_dest_dir || safe_dest_dir.starts_with(&safe_src) {
        return Err("Cannot move a folder into itself".to_string());
    }

    let base_name = safe_src
        .file_name()
        .ok_or_else(|| "Invalid source path".to_string())?;
    let safe_new = assert_inside_vault(&vault, &safe_dest_dir.join(base_name))?;
    if safe_src != safe_new {
        fs::create_dir_all(&safe_dest_dir).map_err(|e| e.to_string())?;
        fs::rename(&safe_src, &safe_new).map_err(|e| e.to_string())?;
    }

    Ok(json!({
        "oldPath": safe_src.to_string_lossy(),
        "newPath": safe_new.to_string_lossy(),
        "relPath": to_rel_posix(&vault, &safe_new)
    }))
}

#[derive(Serialize, Deserialize, Clone)]
struct BucketInfo {
    name: String,
    #[serde(rename = "originalRelPath")]
    original_rel_path: String,
    #[serde(rename = "timestampMs")]
    timestamp_ms: u64,
}

fn read_bucket_meta(bucket_dir: &Path) -> HashMap<String, BucketInfo> {
    let p = bucket_dir.join("manifest.json");
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_bucket_meta(bucket_dir: &Path, meta: &HashMap<String, BucketInfo>) {
    let _ = fs::create_dir_all(bucket_dir);
    if let Ok(s) = serde_json::to_string_pretty(meta) {
        let _ = fs::write(bucket_dir.join("manifest.json"), s);
    }
}

fn move_to_bucket(vault: &Path, target: &Path, bucket_name: &str) -> Result<Value, String> {
    let safe = assert_inside_vault(vault, target)?;
    if safe == normalize_path(vault) {
        return Err("Cannot move vault root".to_string());
    }
    let bucket_dir = vault.join(bucket_name);
    fs::create_dir_all(&bucket_dir).map_err(|e| e.to_string())?;
    let base_name = safe
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "item".to_string());
    let ts = now_ms();
    let stored_name = format!("{ts}__{base_name}");
    let dest = bucket_dir.join(&stored_name);
    let orig_rel = to_rel_posix(vault, &safe);

    fs::rename(&safe, &dest).map_err(|e| e.to_string())?;
    let mut meta = read_bucket_meta(&bucket_dir);
    meta.insert(
        stored_name,
        BucketInfo {
            name: strip_note_ext(&base_name),
            original_rel_path: orig_rel,
            timestamp_ms: ts,
        },
    );
    write_bucket_meta(&bucket_dir, &meta);
    Ok(json!({ "ok": true }))
}

fn list_bucket(vault: &Path, bucket_name: &str) -> Vec<Value> {
    let bucket_dir = vault.join(bucket_name);
    if !bucket_dir.exists() {
        return vec![];
    }
    let meta = read_bucket_meta(&bucket_dir);
    let Ok(entries) = fs::read_dir(&bucket_dir) else {
        return vec![];
    };
    let mut items: Vec<(u64, Value)> = Vec::new();
    for entry in entries.flatten() {
        let entry_name = entry.file_name().to_string_lossy().to_string();
        if entry_name == "manifest.json" {
            continue;
        }
        let full = entry.path();
        let fallback_clean = entry_name
            .split_once("__")
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_else(|| entry_name.clone());
        let info = meta.get(&entry_name);
        let ts = info.map(|i| i.timestamp_ms).unwrap_or_else(now_ms);
        let name = info
            .map(|i| i.name.clone())
            .unwrap_or_else(|| strip_note_ext(&fallback_clean));
        let orig_rel = info
            .map(|i| i.original_rel_path.clone())
            .unwrap_or(fallback_clean);
        items.push((
            ts,
            json!({
                "path": full.to_string_lossy(),
                "name": name,
                "originalRelPath": orig_rel,
                "timestampMs": ts
            }),
        ));
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    items.into_iter().map(|(_, v)| v).collect()
}

fn restore_from_bucket(vault: &Path, stored_path: &Path, bucket_name: &str) -> Result<Value, String> {
    let bucket_dir = vault.join(bucket_name);
    let safe_stored = assert_inside_vault(&bucket_dir, stored_path)?;
    let stored_name = safe_stored
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut meta = read_bucket_meta(&bucket_dir);
    let rel_target = meta
        .get(&stored_name)
        .map(|i| i.original_rel_path.clone())
        .unwrap_or_else(|| {
            stored_name
                .split_once("__")
                .map(|(_, rest)| rest.to_string())
                .unwrap_or_else(|| stored_name.clone())
        });
    let mut dest = assert_inside_vault(vault, &vault.join(&rel_target))?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if dest.exists() {
        let stem = dest
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "restored".to_string());
        let ext = dest
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        dest = dest
            .parent()
            .unwrap_or(vault)
            .join(format!("{stem} (restored){ext}"));
    }
    fs::rename(&safe_stored, &dest).map_err(|e| e.to_string())?;
    meta.remove(&stored_name);
    write_bucket_meta(&bucket_dir, &meta);
    Ok(json!({
        "ok": true,
        "restoredPath": dest.to_string_lossy()
    }))
}

#[tauri::command]
fn potion_delete_entry(app: AppHandle, target_path: String) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    move_to_bucket(&vault, Path::new(&target_path), ".potion-trash")
}

#[tauri::command]
fn potion_archive_entry(app: AppHandle, target_path: String) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    move_to_bucket(&vault, Path::new(&target_path), ".potion-archive")
}

#[tauri::command]
fn potion_list_archived(app: AppHandle) -> Vec<Value> {
    get_vault_path(&app)
        .map(|v| list_bucket(&v, ".potion-archive"))
        .unwrap_or_default()
}

#[tauri::command]
fn potion_restore_archived(app: AppHandle, archived_path: String) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    restore_from_bucket(&vault, Path::new(&archived_path), ".potion-archive")
}

#[tauri::command]
fn potion_list_trash(app: AppHandle) -> Vec<Value> {
    get_vault_path(&app)
        .map(|v| list_bucket(&v, ".potion-trash"))
        .unwrap_or_default()
}

#[tauri::command]
fn potion_restore_trash(app: AppHandle, trash_path: String) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    restore_from_bucket(&vault, Path::new(&trash_path), ".potion-trash")
}

#[tauri::command]
fn potion_delete_permanently(app: AppHandle, target_path: String) -> Result<Value, String> {
    let vault = get_vault_path(&app)?;
    let safe = assert_inside_vault(&vault, Path::new(&target_path))?;
    if safe.is_dir() {
        let _ = fs::remove_dir_all(&safe);
    } else if safe.exists() {
        let _ = fs::remove_file(&safe);
    }
    for bucket in [".potion-trash", ".potion-archive"] {
        let bucket_dir = vault.join(bucket);
        if safe.starts_with(&bucket_dir) {
            let mut meta = read_bucket_meta(&bucket_dir);
            if let Some(name) = safe.file_name().map(|n| n.to_string_lossy().to_string()) {
                meta.remove(&name);
                write_bucket_meta(&bucket_dir, &meta);
            }
        }
    }
    Ok(json!({ "ok": true }))
}

#[tauri::command]
fn potion_empty_trash(app: AppHandle) -> Value {
    if let Ok(vault) = get_vault_path(&app) {
        let _ = fs::remove_dir_all(vault.join(".potion-trash"));
    }
    json!({ "ok": true })
}

fn strip_potion_block_trailer(raw: &str) -> &str {
    if let Some(idx) = raw.find("<!-- potion-blocks:") {
        &raw[..idx]
    } else if let Some(idx) = raw.find("<!--potion-blocks:") {
        &raw[..idx]
    } else {
        raw
    }
}

fn search_walk(
    dir: &Path,
    vault_root: &Path,
    needle: &str,
    case_sensitive: bool,
    results: &mut Vec<Value>,
) {
    if results.len() >= 60 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if results.len() >= 60 {
            return;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let full = entry.path();
        if full.is_dir() {
            search_walk(&full, vault_root, needle, case_sensitive, results);
        } else if full.is_file() && is_note_file(&name) {
            let title = strip_note_ext(&name);
            let raw = fs::read_to_string(&full).unwrap_or_default();
            let clean = strip_potion_block_trailer(&raw);
            let hay_title = if case_sensitive {
                title.clone()
            } else {
                title.to_lowercase()
            };
            let hay_body = if case_sensitive {
                clean.to_string()
            } else {
                clean.to_lowercase()
            };

            let title_hit = hay_title.contains(needle);
            let body_pos = hay_body.find(needle);
            if title_hit || body_pos.is_some() {
                let snippet = if let Some(pos) = body_pos {
                    let start_byte = hay_body[..pos]
                        .char_indices()
                        .rev()
                        .nth(38)
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    let end_byte = clean[start_byte..]
                        .char_indices()
                        .nth(110)
                        .map(|(i, _)| start_byte + i)
                        .unwrap_or(clean.len());
                    let s = clean[start_byte..end_byte]
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    let prefix = if start_byte > 0 { "…" } else { "" };
                    let suffix = if end_byte < clean.len() { "…" } else { "" };
                    format!("{prefix}{s}{suffix}")
                } else {
                    String::new()
                };
                results.push(json!({
                    "path": full.to_string_lossy(),
                    "name": title,
                    "relPath": to_rel_posix(vault_root, &full),
                    "snippet": snippet
                }));
            }
        }
    }
}

#[tauri::command]
fn potion_search_vault(app: AppHandle, query: String, case_sensitive: Option<bool>) -> Vec<Value> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return vec![];
    }
    let Ok(vault) = get_vault_path(&app) else {
        return vec![];
    };
    let cs = case_sensitive.unwrap_or(false);
    let needle = if cs {
        trimmed.to_string()
    } else {
        trimmed.to_lowercase()
    };
    let mut results = Vec::new();
    search_walk(&vault, &vault, &needle, cs, &mut results);
    results
}

#[tauri::command]
fn potion_reveal_in_explorer(target_path: String) {
    if target_path.is_empty() || !Path::new(&target_path).exists() {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .args(["/select,", &target_path])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .args(["-R", &target_path])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(parent) = Path::new(&target_path).parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

#[tauri::command]
async fn potion_fetch_metadata(url: String) -> Result<Value, String> {
    services::fetch_metadata(&url).await
}

#[tauri::command]
async fn potion_fetch_article(url: String) -> Result<Value, String> {
    services::fetch_article(&url).await
}

#[tauri::command]
async fn potion_search_media(
    category: String,
    query: String,
    api_keys: Option<Value>,
) -> Result<Value, String> {
    services::search_media(&category, &query, api_keys.unwrap_or_else(|| json!({}))).await
}

#[tauri::command]
async fn potion_ai_chat(payload: Value) -> Result<Value, String> {
    services::ai_chat(payload).await
}

fn compare_semver(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> [u32; 3] {
        let mut out = [0u32; 3];
        for (i, part) in s.trim_start_matches(['v', 'V']).split('.').take(3).enumerate() {
            out[i] = part.parse::<u32>().unwrap_or(0);
        }
        out
    };
    parse(a).cmp(&parse(b))
}

#[tauri::command]
async fn potion_check_updates(app: AppHandle) -> Value {
    let current = app.package_info().version.to_string();
    let client = match reqwest::Client::builder()
        .user_agent(format!("Potion/{current}"))
        .build()
    {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "currentVersion": current, "error": e.to_string() }),
    };

    let url = format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest");
    let resp = match client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return json!({ "ok": false, "currentVersion": current, "error": e.to_string() }),
    };

    if resp.status().as_u16() == 404 {
        return json!({
            "ok": true,
            "currentVersion": current,
            "latestVersion": current,
            "updateAvailable": false,
            "noReleases": true,
            "releaseUrl": format!("https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases")
        });
    }
    if !resp.status().is_success() {
        return json!({
            "ok": false,
            "currentVersion": current,
            "error": format!("GitHub returned HTTP {}", resp.status().as_u16())
        });
    }

    let Ok(rel) = resp.json::<Value>().await else {
        return json!({ "ok": false, "currentVersion": current, "error": "Invalid JSON" });
    };
    let latest = rel
        .get("tag_name")
        .or_else(|| rel.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or(&current)
        .trim_start_matches(['v', 'V'])
        .to_string();
    let assets = rel.get("assets").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let best = assets
        .iter()
        .find(|a| a.get("name").and_then(|n| n.as_str()).map(|s| s.to_lowercase().ends_with("setup.exe")).unwrap_or(false))
        .or_else(|| assets.iter().find(|a| a.get("name").and_then(|n| n.as_str()).map(|s| s.to_lowercase().ends_with(".exe")).unwrap_or(false)))
        .or_else(|| assets.first());

    json!({
        "ok": true,
        "currentVersion": current,
        "latestVersion": latest,
        "updateAvailable": compare_semver(&latest, &current) == std::cmp::Ordering::Greater,
        "releaseNotes": rel.get("body").and_then(|v| v.as_str()).unwrap_or("").chars().take(400).collect::<String>(),
        "assetName": best.and_then(|a| a.get("name")).and_then(|v| v.as_str()).unwrap_or(""),
        "downloadUrl": best.and_then(|a| a.get("browser_download_url")).and_then(|v| v.as_str()).unwrap_or(""),
        "releaseUrl": rel.get("html_url").and_then(|v| v.as_str()).unwrap_or(&format!("https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases"))
    })
}

#[tauri::command]
async fn potion_download_update(
    app: AppHandle,
    download_url: String,
    asset_name: Option<String>,
) -> Value {
    if !download_url.starts_with("http://") && !download_url.starts_with("https://") {
        return json!({ "ok": false, "error": "Missing download URL" });
    }
    let safe_name = sanitize_name(asset_name.as_deref().unwrap_or("Potion-Update.exe"));
    let dest_dir = dirs::download_dir().unwrap_or_else(std::env::temp_dir);
    let dest_path = dest_dir.join(if safe_name.is_empty() { "Potion-Update.exe" } else { &safe_name });

    let client = match reqwest::Client::builder()
        .user_agent("Potion/1.0.0")
        .build()
    {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }),
    };

    let resp = match client.get(&download_url).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => return json!({ "ok": false, "error": format!("Download failed (HTTP {})", r.status().as_u16()) }),
        Err(e) => return json!({ "ok": false, "error": e.to_string() }),
    };

    let total_bytes = resp.content_length().unwrap_or(0);
    let mut received: u64 = 0;
    let mut file = match tokio::fs::File::create(&dest_path).await {
        Ok(f) => f,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }),
    };
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let Ok(bytes) = chunk else {
            return json!({ "ok": false, "error": "Stream interrupted" });
        };
        if tokio::io::AsyncWriteExt::write_all(&mut file, &bytes).await.is_err() {
            return json!({ "ok": false, "error": "Failed to write update file" });
        }
        received += bytes.len() as u64;
        let percent = if total_bytes > 0 {
            ((received as f64 / total_bytes as f64) * 100.0).round().min(100.0) as u64
        } else {
            0
        };
        let _ = app.emit(
            "potion:update-progress",
            json!({
                "percent": percent,
                "receivedBytes": received,
                "totalBytes": total_bytes
            }),
        );
    }

    json!({ "ok": true, "filePath": dest_path.to_string_lossy() })
}

#[tauri::command]
fn potion_install_update(app: AppHandle, file_path: String) -> Value {
    if file_path.is_empty() || !Path::new(&file_path).exists() {
        return json!({ "ok": false, "error": "Downloaded installer not found" });
    }
    #[cfg(target_os = "windows")]
    let res = std::process::Command::new("cmd")
        .args(["/C", "start", "", &file_path])
        .spawn();
    #[cfg(not(target_os = "windows"))]
    let res = std::process::Command::new(&file_path).spawn();

    match res {
        Ok(_) => {
            let handle = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                handle.exit(0);
            });
            json!({ "ok": true })
        }
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
fn potion_window_control(window: WebviewWindow, action: String) -> Value {
    match action.as_str() {
        "minimize" => {
            let _ = window.minimize();
        }
        "maximize" => {
            if window.is_maximized().unwrap_or(false) {
                let _ = window.unmaximize();
            } else {
                let _ = window.maximize();
            }
        }
        "close" => {
            let _ = window.close();
        }
        _ => {}
    }
    json!({ "maximized": window.is_maximized().unwrap_or(false) })
}

#[tauri::command]
fn potion_show_window(window: WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "--disable-features=msWebOOUI,msPdfOOUI,MediaRouter,HardwareMediaKeyHandling",
        );
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1200));
                if let Some(win) = handle.get_webview_window("main") {
                    if !win.is_visible().unwrap_or(true) {
                        let _ = win.show();
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Resized(_) = event {
                let maximized = window.is_maximized().unwrap_or(false);
                let _ = window.emit("potion:window-state", json!({ "maximized": maximized }));
            }
        })
        .invoke_handler(tauri::generate_handler![
            potion_get_config,
            potion_update_config,
            potion_select_vault,
            potion_use_default_vault,
            potion_switch_vault,
            potion_detect_cloud_folders,
            potion_connect_cloud_folder,
            potion_list_tree,
            potion_read_note,
            potion_write_note,
            potion_create_note,
            potion_create_folder,
            potion_rename_entry,
            potion_move_entry,
            potion_delete_entry,
            potion_archive_entry,
            potion_list_archived,
            potion_restore_archived,
            potion_list_trash,
            potion_restore_trash,
            potion_delete_permanently,
            potion_empty_trash,
            potion_search_vault,
            potion_reveal_in_explorer,
            potion_fetch_metadata,
            potion_fetch_article,
            potion_search_media,
            potion_ai_chat,
            potion_check_updates,
            potion_download_update,
            potion_install_update,
            potion_window_control,
            potion_show_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Potion");
}
