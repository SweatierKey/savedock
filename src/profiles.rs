use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, PCWSTR};

use crate::archive::{self, SaveStats};
use crate::config::{self, AppConfig};
use crate::sync;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const DEFAULT_PROFILE_COLORS: &[&str] = &[
    "#5EEAD4", // teal
    "#FF8A5B", // coral
    "#E84797", // magenta
    "#FBBF24", // amber
    "#818CF8", // indigo
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub remote_prefix: Option<String>,
    #[serde(default)]
    pub created_utc: i64,
    #[serde(default)]
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileRegistry {
    pub schema: u32,
    pub profiles: Vec<ProfileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ActiveProfileState {
    active_id: String,
    updated_utc: i64,
}

#[derive(Debug, Clone)]
pub struct ProfileSummary {
    pub entry: ProfileEntry,
    pub is_active: bool,
    pub has_local: bool,
    pub local_files: usize,
    pub local_bytes: u64,
    pub local_mtime: i64,
    pub in_cloud: bool,
}

pub fn sanitize_profile_id(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "profile".to_string() } else { out }
}

pub fn effective_remote_prefix(cfg: &AppConfig, entry: &ProfileEntry) -> String {
    if let Some(ref p) = entry.remote_prefix {
        return p.trim().trim_matches('/').to_string();
    }
    if entry.id == cfg.default_profile_id {
        return cfg.base_remote_prefix.clone();
    }
    if cfg.base_remote_prefix.is_empty() {
        format!("profiles/{}", entry.id)
    } else {
        format!("{}/profiles/{}", cfg.base_remote_prefix, entry.id)
    }
}

pub fn registry_path(cfg: &AppConfig) -> PathBuf {
    cfg.profiles_dir.join("registry.json")
}

pub fn profile_slot_dir(cfg: &AppConfig, id: &str) -> PathBuf {
    cfg.profiles_dir.join(id)
}

pub fn load_local_registry(cfg: &AppConfig) -> Vec<ProfileEntry> {
    let path = registry_path(cfg);
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<ProfileRegistry>(&s).ok())
        .map(|r| r.profiles)
        .unwrap_or_default()
}

pub fn save_local_registry(cfg: &AppConfig, entries: &[ProfileEntry]) -> Result<(), String> {
    let path = registry_path(cfg);
    config::ensure_parent(&path)?;
    let doc = ProfileRegistry {
        schema: 1,
        profiles: entries.to_vec(),
    };
    let txt = serde_json::to_string_pretty(&doc)
        .map_err(|e| format!("Failed to serialize profile registry: {e}"))?;
    let part = path.with_extension("json.part");
    fs::write(&part, txt).map_err(|e| format!("Failed to write profile registry: {e}"))?;
    let _ = fs::remove_file(&path);
    fs::rename(&part, &path).map_err(|e| format!("Failed to commit profile registry: {e}"))?;
    Ok(())
}

pub fn merged_profiles(cfg: &AppConfig, cloud_profiles: &[ProfileEntry]) -> Vec<ProfileEntry> {
    let mut out: Vec<ProfileEntry> = Vec::new();
    let mut push_unique = |mut e: ProfileEntry| {
        e.id = sanitize_profile_id(&e.id);
        if e.name.trim().is_empty() {
            e.name = e.id.clone();
        }
        if e.color.trim().is_empty() {
            let idx = out.len() % DEFAULT_PROFILE_COLORS.len();
            e.color = DEFAULT_PROFILE_COLORS[idx].to_string();
        }
        if let Some(existing) = out.iter_mut().find(|x| x.id == e.id) {
            if !e.name.trim().is_empty() {
                existing.name = e.name;
            }
            if !e.description.trim().is_empty() {
                existing.description = e.description;
            }
            if !e.color.trim().is_empty() {
                existing.color = e.color;
            }
            // Keep builtin = true if already marked builtin from savedock.json
        } else {
            out.push(e);
        }
    };

    for p in &cfg.configured_profiles {
        let mut p = p.clone();
        p.builtin = true;
        push_unique(p);
    }
    for p in load_local_registry(cfg) {
        push_unique(p);
    }
    for p in cloud_profiles {
        let mut p = p.clone();
        p.builtin = false;
        push_unique(p);
    }

    if out.is_empty() {
        out.push(ProfileEntry {
            id: cfg.default_profile_id.clone(),
            name: "Main".to_string(),
            description: String::new(),
            color: DEFAULT_PROFILE_COLORS[0].to_string(),
            remote_prefix: Some(cfg.base_remote_prefix.clone()),
            created_utc: 0,
            builtin: true,
        });
    }
    out
}

pub fn persist_active_profile(cfg: &AppConfig, active_id: &str) -> Result<(), String> {
    config::ensure_parent(&cfg.active_profile_file)?;
    let state = ActiveProfileState {
        active_id: active_id.to_string(),
        updated_utc: sync::now_utc_secs(),
    };
    let txt = serde_json::to_string_pretty(&state)
        .map_err(|e| format!("Failed to serialize active profile: {e}"))?;
    let part = cfg.active_profile_file.with_extension("json.part");
    fs::write(&part, txt).map_err(|e| format!("Failed to write active profile: {e}"))?;
    let _ = fs::remove_file(&cfg.active_profile_file);
    fs::rename(&part, &cfg.active_profile_file)
        .map_err(|e| format!("Failed to commit active profile: {e}"))?;
    Ok(())
}

pub fn load_active_profile_id(cfg: &AppConfig) -> Option<String> {
    fs::read_to_string(&cfg.active_profile_file)
        .ok()
        .and_then(|s| serde_json::from_str::<ActiveProfileState>(&s).ok())
        .map(|st| sanitize_profile_id(&st.active_id))
        .filter(|id| !id.is_empty())
}

pub fn apply_profile_to_config(cfg: &mut AppConfig, entry: &ProfileEntry) {
    cfg.active_profile_id = entry.id.clone();
    cfg.active_profile_name = entry.name.clone();
    cfg.active_profile_color = if entry.color.trim().is_empty() {
        DEFAULT_PROFILE_COLORS[0].to_string()
    } else {
        entry.color.clone()
    };
    cfg.remote_prefix = effective_remote_prefix(cfg, entry);
}

pub fn init_active_profile(cfg: &mut AppConfig) {
    let all = merged_profiles(cfg, &[]);
    let desired_id = load_active_profile_id(cfg).unwrap_or_else(|| cfg.default_profile_id.clone());
    let chosen = all
        .iter()
        .find(|p| p.id == desired_id)
        .or_else(|| all.first())
        .cloned();
    if let Some(entry) = chosen {
        apply_profile_to_config(cfg, &entry);
        if cfg.profiles_enabled && !cfg.active_profile_file.is_file() {
            let _ = persist_active_profile(cfg, &entry.id);
        }
    }
}

pub fn summarize_profiles(cfg: &AppConfig, cloud_profiles: &[ProfileEntry]) -> Vec<ProfileSummary> {
    let all = merged_profiles(cfg, cloud_profiles);
    let mut out = Vec::with_capacity(all.len());
    for entry in all {
        let is_active = entry.id == cfg.active_profile_id;
        let in_cloud = cloud_profiles.iter().any(|c| sanitize_profile_id(&c.id) == entry.id);
        let dir = if is_active {
            cfg.saves_dir.clone()
        } else {
            profile_slot_dir(cfg, &entry.id).join("saves")
        };
        let stats: Option<SaveStats> = if dir.is_dir() {
            archive::scan_saves(&dir).ok()
        } else {
            None
        };
        let (has_local, local_files, local_bytes, local_mtime) = match stats {
            Some(s) if s.file_count > 0 => (true, s.file_count, s.total_bytes, s.newest_mtime_utc),
            _ => (false, 0, 0, 0),
        };
        out.push(ProfileSummary {
            entry,
            is_active,
            has_local,
            local_files,
            local_bytes,
            local_mtime,
            in_cloud,
        });
    }
    out
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<usize, String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed to create {}: {e}", dst.display()))?;
    let mut count = 0usize;
    for entry in fs::read_dir(src).map_err(|e| format!("Failed to read {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
        let sp = entry.path();
        let meta = fs::symlink_metadata(&sp)
            .map_err(|e| format!("Metadata error {}: {e}", sp.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let dp = dst.join(entry.file_name());
        if meta.is_dir() {
            count += copy_dir_recursive(&sp, &dp)?;
        } else if meta.is_file() {
            fs::copy(&sp, &dp).map_err(|e| format!("Failed to copy {}: {e}", sp.display()))?;
            count += 1;
        }
    }
    Ok(count)
}

fn move_dir_atomic(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    let backup_old = dst.with_file_name(format!(
        "{}.old",
        dst.file_name().and_then(|s| s.to_str()).unwrap_or("saves")
    ));
    let _ = fs::remove_dir_all(&backup_old);
    let had_dst = dst.exists();
    if had_dst {
        fs::rename(dst, &backup_old)
            .map_err(|e| format!("Failed to stage old directory {}: {e}", dst.display()))?;
    }
    match fs::rename(src, dst) {
        Ok(()) => {
            if had_dst {
                let _ = fs::remove_dir_all(&backup_old);
            }
            Ok(())
        }
        Err(_) => {
            // Cross-device fallback: copy then delete source
            if let Err(copy_err) = copy_dir_recursive(src, dst) {
                let _ = fs::remove_dir_all(dst);
                if had_dst {
                    let _ = fs::rename(&backup_old, dst);
                }
                return Err(copy_err);
            }
            let _ = fs::remove_dir_all(src);
            if had_dst {
                let _ = fs::remove_dir_all(&backup_old);
            }
            Ok(())
        }
    }
}

/// Atomically parks the active profile's `saves/` + sync state and activates `target`.
pub fn switch_profile(cfg: &mut AppConfig, target: &ProfileEntry) -> Result<(), String> {
    let old_id = cfg.active_profile_id.clone();
    if old_id == target.id {
        apply_profile_to_config(cfg, target);
        return Ok(());
    }

    // 1. Always create a local safety backup of the outgoing saves first
    archive::create_local_backup(
        &cfg.saves_dir,
        &cfg.backup_dir,
        &format!("profile-switch-{old_id}"),
    )?;

    // 2. Park outgoing profile saves & state
    let old_slot = profile_slot_dir(cfg, &old_id);
    fs::create_dir_all(&old_slot)
        .map_err(|e| format!("Failed to create profile slot {}: {e}", old_slot.display()))?;
    let old_saves_dst = old_slot.join("saves");
    if cfg.saves_dir.exists() {
        move_dir_atomic(&cfg.saves_dir, &old_saves_dst)?;
    }
    let old_state_dst = old_slot.join("state.json");
    if cfg.state_file.is_file() {
        let _ = fs::copy(&cfg.state_file, &old_state_dst);
        let _ = fs::remove_file(&cfg.state_file);
    } else {
        let _ = fs::remove_file(&old_state_dst);
    }

    // 3. Activate incoming profile saves & state
    let new_slot = profile_slot_dir(cfg, &target.id);
    let new_saves_src = new_slot.join("saves");
    if new_saves_src.is_dir() {
        if let Err(e) = move_dir_atomic(&new_saves_src, &cfg.saves_dir) {
            // Rollback to old profile on failure
            let _ = move_dir_atomic(&old_saves_dst, &cfg.saves_dir);
            if old_state_dst.is_file() {
                let _ = fs::copy(&old_state_dst, &cfg.state_file);
            }
            return Err(format!("Failed to activate profile '{}': {e}", target.name));
        }
    } else {
        fs::create_dir_all(&cfg.saves_dir)
            .map_err(|e| format!("Failed to create empty saves dir: {e}"))?;
    }

    let new_state_src = new_slot.join("state.json");
    if new_state_src.is_file() {
        let _ = fs::copy(&new_state_src, &cfg.state_file);
    } else {
        let _ = fs::remove_file(&cfg.state_file);
    }

    // 4. Persist active profile and ensure target is recorded in local registry if non-builtin
    if !target.builtin {
        let mut reg = load_local_registry(cfg);
        if !reg.iter().any(|p| p.id == target.id) {
            reg.push(target.clone());
            let _ = save_local_registry(cfg, &reg);
        }
    }
    persist_active_profile(cfg, &target.id)?;
    apply_profile_to_config(cfg, target);
    cfg.log_sync_line(&format!(
        "PROFILE SWITCH: {} -> {} (remote_prefix='{}')",
        old_id, cfg.active_profile_id, cfg.remote_prefix
    ));
    Ok(())
}

fn allocate_unique_id(cfg: &AppConfig, cloud_profiles: &[ProfileEntry], base_name: &str) -> String {
    let base = sanitize_profile_id(base_name);
    let existing = merged_profiles(cfg, cloud_profiles);
    if !existing.iter().any(|p| p.id == base) {
        return base;
    }
    for n in 2..=99 {
        let cand = format!("{base}-{n}");
        if !existing.iter().any(|p| p.id == cand) {
            return cand;
        }
    }
    format!("{base}-{}", sync::now_utc_secs() % 10000)
}

pub fn suggest_name_from_path(path: &Path) -> String {
    let stem = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Save");
    let stripped = stem
        .strip_suffix(".tar.gz")
        .or_else(|| stem.strip_suffix(".TAR.GZ"))
        .or_else(|| stem.strip_suffix(".tgz"))
        .or_else(|| stem.strip_suffix(".zip"))
        .or_else(|| stem.strip_suffix(".ZIP"))
        .unwrap_or(stem);
    let clean: String = stripped
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean: String = clean.chars().take(28).collect();
    if clean.trim().is_empty() {
        "Imported Save".to_string()
    } else {
        clean
    }
}

/// If an extracted archive wraps everything inside a single top-level directory
/// (e.g. `MySave/slot1.sav`), unwrap up to 2 levels when a directory contains
/// only a single subdirectory and zero files — UNLESS that subdirectory matches
/// an existing top-level directory inside `existing_saves_dir` (such as a Title ID
/// or Steam user ID folder), in which case it is preserved intact.
fn unwrap_single_root(dir: &Path, existing_saves_dir: &Path) -> PathBuf {
    let mut cur = dir.to_path_buf();
    for _ in 0..2 {
        let Ok(rd) = fs::read_dir(&cur) else { break };
        let mut dirs = Vec::new();
        let mut files = 0usize;
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if !name.eq_ignore_ascii_case("__MACOSX") {
                    dirs.push(p);
                }
            } else if p.is_file() {
                files += 1;
            }
        }
        if files == 0 && dirs.len() == 1 {
            let only = &dirs[0];
            if let Some(name) = only.file_name() {
                if existing_saves_dir.join(name).is_dir() {
                    break;
                }
            }
            cur = dirs.remove(0);
        } else {
            break;
        }
    }
    cur
}

fn extract_archive_to_dir(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed to create staging dir: {e}"))?;
    let lower = src.to_string_lossy().to_ascii_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let file = fs::File::open(src).map_err(|e| format!("Failed to open archive: {e}"))?;
        let gz = flate2::read::GzDecoder::new(file);
        let mut ar = tar::Archive::new(gz);
        for entry in ar.entries().map_err(|e| format!("Invalid .tar.gz archive: {e}"))? {
            let mut entry = entry.map_err(|e| format!("Archive entry error: {e}"))?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let rel = entry.path().map_err(|e| format!("Invalid entry path: {e}"))?;
            let mut clean = PathBuf::new();
            for c in rel.components() {
                if let std::path::Component::Normal(seg) = c {
                    clean.push(seg);
                }
            }
            if clean.as_os_str().is_empty() {
                continue;
            }
            let out_p = dst.join(clean);
            if let Some(p) = out_p.parent() {
                let _ = fs::create_dir_all(p);
            }
            entry.unpack(&out_p).map_err(|e| format!("Extract failed: {e}"))?;
        }
        return Ok(());
    }

    // Use Windows built-in bsdtar (supports .zip, .tar, .7z natively without external tools)
    let out = Command::new("C:\\Windows\\System32\\tar.exe")
        .arg("-xf")
        .arg(src)
        .arg("-C")
        .arg(dst)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run tar.exe: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Failed to extract archive: {}", stderr.trim()));
    }
    Ok(())
}

/// Imports a save folder or `.zip`/`.tar.gz` archive as a brand-new profile in `profiles/<id>/saves/`.
pub fn create_profile_from_import(
    cfg: &AppConfig,
    cloud_profiles: &[ProfileEntry],
    source: &Path,
    name: &str,
    description: &str,
    color: &str,
) -> Result<ProfileEntry, String> {
    if !source.exists() {
        return Err(format!("Selected source does not exist: {}", source.display()));
    }
    let display_name = if name.trim().is_empty() {
        suggest_name_from_path(source)
    } else {
        name.trim().chars().take(32).collect()
    };
    let id = allocate_unique_id(cfg, cloud_profiles, &display_name);

    let staging = cfg.profiles_dir.join(format!(".tmp-import-{id}"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("Failed to create import staging: {e}"))?;

    let import_res: Result<(), String> = if source.is_dir() {
        copy_dir_recursive(source, &staging).map(|_| ())
    } else {
        extract_archive_to_dir(source, &staging)
    };
    if let Err(e) = import_res {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }

    let content_root = unwrap_single_root(&staging, &cfg.saves_dir);
    let stats = archive::scan_saves(&content_root)?;
    if stats.file_count == 0 {
        let _ = fs::remove_dir_all(&staging);
        return Err("No save files found inside the selected folder or archive.".to_string());
    }

    let slot_saves = profile_slot_dir(cfg, &id).join("saves");
    let _ = fs::remove_dir_all(&slot_saves);
    move_dir_atomic(&content_root, &slot_saves)?;
    let _ = fs::remove_dir_all(&staging);

    let mut reg = load_local_registry(cfg);
    let chosen_color = if color.trim().is_empty() {
        let idx = (reg.len() + cfg.configured_profiles.len()) % DEFAULT_PROFILE_COLORS.len();
        DEFAULT_PROFILE_COLORS[idx].to_string()
    } else {
        color.trim().to_string()
    };
    let entry = ProfileEntry {
        id,
        name: display_name,
        description: description.trim().chars().take(64).collect(),
        color: chosen_color,
        remote_prefix: None,
        created_utc: sync::now_utc_secs(),
        builtin: false,
    };
    reg.push(entry.clone());
    save_local_registry(cfg, &reg)?;
    cfg.log_sync_line(&format!(
        "PROFILE IMPORT: '{}' ({}) from {} ({} files, {} B)",
        entry.name,
        entry.id,
        source.display(),
        stats.file_count,
        stats.total_bytes
    ));
    Ok(entry)
}

/// Creates a brand-new empty profile (for starting a fresh playthrough without touching other saves).
pub fn create_empty_profile(
    cfg: &AppConfig,
    cloud_profiles: &[ProfileEntry],
    name: &str,
    description: &str,
    color: &str,
) -> Result<ProfileEntry, String> {
    let display_name = if name.trim().is_empty() {
        "New Playthrough".to_string()
    } else {
        name.trim().chars().take(32).collect()
    };
    let id = allocate_unique_id(cfg, cloud_profiles, &display_name);
    let slot_saves = profile_slot_dir(cfg, &id).join("saves");
    fs::create_dir_all(&slot_saves)
        .map_err(|e| format!("Failed to create profile slot: {e}"))?;

    let mut reg = load_local_registry(cfg);
    let chosen_color = if color.trim().is_empty() {
        let idx = (reg.len() + cfg.configured_profiles.len()) % DEFAULT_PROFILE_COLORS.len();
        DEFAULT_PROFILE_COLORS[idx].to_string()
    } else {
        color.trim().to_string()
    };
    let entry = ProfileEntry {
        id,
        name: display_name,
        description: description.trim().chars().take(64).collect(),
        color: chosen_color,
        remote_prefix: None,
        created_utc: sync::now_utc_secs(),
        builtin: false,
    };
    reg.push(entry.clone());
    save_local_registry(cfg, &reg)?;
    cfg.log_sync_line(&format!("PROFILE CREATED (empty): '{}' ({})", entry.name, entry.id));
    Ok(entry)
}

/// Updates a profile's display name and accent color (works for both custom and builtin profiles).
pub fn update_profile_metadata(
    cfg: &mut AppConfig,
    cloud_profiles: &[ProfileEntry],
    target_id: &str,
    new_name: &str,
    new_color: &str,
) -> Result<Vec<ProfileEntry>, String> {
    let id = sanitize_profile_id(target_id);
    let clean_name: String = new_name.trim().chars().take(32).collect();
    if clean_name.is_empty() {
        return Err("Profile name cannot be empty.".to_string());
    }
    let clean_color = new_color.trim().to_string();

    let all = merged_profiles(cfg, cloud_profiles);
    let mut reg = load_local_registry(cfg);
    if let Some(existing) = reg.iter_mut().find(|p| sanitize_profile_id(&p.id) == id) {
        existing.name = clean_name.clone();
        if !clean_color.is_empty() {
            existing.color = clean_color.clone();
        }
    } else if let Some(base) = all.iter().find(|p| p.id == id) {
        let mut updated = base.clone();
        updated.name = clean_name.clone();
        if !clean_color.is_empty() {
            updated.color = clean_color.clone();
        }
        reg.push(updated);
    } else {
        return Err(format!("Profile '{id}' not found."));
    }
    save_local_registry(cfg, &reg)?;

    if cfg.active_profile_id == id {
        cfg.active_profile_name = clean_name.clone();
        if !clean_color.is_empty() {
            cfg.active_profile_color = clean_color;
        }
    }

    // Build updated merged list with cloud list also updated so the new name immediately wins
    let updated_cloud: Vec<ProfileEntry> = cloud_profiles
        .iter()
        .map(|p| {
            if sanitize_profile_id(&p.id) == id {
                let mut c = p.clone();
                c.name = clean_name.clone();
                if !new_color.trim().is_empty() {
                    c.color = new_color.trim().to_string();
                }
                c
            } else {
                p.clone()
            }
        })
        .collect();
    let merged = merged_profiles(cfg, &updated_cloud);
    cfg.log_sync_line(&format!("PROFILE RENAMED: '{}' -> '{}'", id, clean_name));
    Ok(merged)
}

/// Safely removes a non-active, non-builtin profile after creating a local backup in `saves-backup/`.
pub fn delete_profile(
    cfg: &AppConfig,
    cloud_profiles: &[ProfileEntry],
    target_id: &str,
) -> Result<Vec<ProfileEntry>, String> {
    let id = sanitize_profile_id(target_id);
    if id == cfg.active_profile_id {
        return Err("Cannot delete the currently active profile.".to_string());
    }
    if id == cfg.default_profile_id || cfg.configured_profiles.iter().any(|p| p.id == id) {
        return Err("Built-in profiles defined in savedock.json cannot be deleted from the UI.".to_string());
    }

    let slot_dir = profile_slot_dir(cfg, &id);
    let slot_saves = slot_dir.join("saves");
    if slot_saves.is_dir() {
        archive::create_local_backup(&slot_saves, &cfg.backup_dir, &format!("profile-delete-{id}"))?;
    }
    if slot_dir.exists() {
        let _ = fs::remove_dir_all(&slot_dir);
    }

    let mut reg = load_local_registry(cfg);
    reg.retain(|p| sanitize_profile_id(&p.id) != id);
    save_local_registry(cfg, &reg)?;

    let remaining_cloud: Vec<ProfileEntry> = cloud_profiles
        .iter()
        .filter(|p| sanitize_profile_id(&p.id) != id)
        .cloned()
        .collect();
    let merged = merged_profiles(cfg, &remaining_cloud);
    cfg.log_sync_line(&format!("PROFILE DELETED: '{}'", id));
    Ok(merged)
}

/// Opens the native Windows IFileOpenDialog to pick either a save folder or a `.zip`/`.tar.gz` archive.
pub fn pick_import_source(owner: HWND, pick_folder: bool, dialog_title: &str) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let mut opts = dialog.GetOptions().ok()?;
        opts |= FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST;
        if pick_folder {
            opts |= FOS_PICKFOLDERS;
        } else {
            opts |= FOS_FILEMUSTEXIST;
        }
        dialog.SetOptions(opts).ok()?;

        let wtitle = HSTRING::from(dialog_title);
        let _ = dialog.SetTitle(PCWSTR(wtitle.as_ptr()));

        let name_arch = HSTRING::from("Save Archives (*.zip; *.tar.gz; *.tgz)");
        let spec_arch = HSTRING::from("*.zip;*.tar.gz;*.tgz");
        let name_all = HSTRING::from("All Files (*.*)");
        let spec_all = HSTRING::from("*.*");
        if !pick_folder {
            let filters = [
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name_arch.as_ptr()),
                    pszSpec: PCWSTR(spec_arch.as_ptr()),
                },
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name_all.as_ptr()),
                    pszSpec: PCWSTR(spec_all.as_ptr()),
                },
            ];
            let _ = dialog.SetFileTypes(&filters);
        }

        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        path_str.map(PathBuf::from)
    }
}
