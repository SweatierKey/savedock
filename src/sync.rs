use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::FileTimeToSystemTime;

use crate::archive::{self, SaveStats};
use crate::config::{self, AppConfig};
use crate::i18n::Strings;
use crate::profiles::{ProfileEntry, ProfileRegistry};
use crate::vault::{REMOTE_NAME, Vault, sanitize_err};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotMeta {
    pub schema: u32,
    pub snapshot: String,
    pub blake3: String,
    pub pc_name: String,
    pub created_utc: i64,
    pub file_count: usize,
    pub uncompressed_bytes: u64,
    pub compressed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CloudHistory {
    pub schema: u32,
    pub snapshots: Vec<SnapshotMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LocalSyncState {
    pub last_synced_blake3: String,
    pub last_synced_snapshot: String,
    pub last_synced_pc: String,
    pub last_synced_utc: i64,
}

#[derive(Debug, Clone)]
pub enum SyncOutcome {
    NotConfigured {
        local_stats: SaveStats,
    },
    AlreadyUpToDate {
        latest: SnapshotMeta,
        history: Vec<SnapshotMeta>,
        local_stats: SaveStats,
    },
    DownloadedNewer {
        restored: SnapshotMeta,
        history: Vec<SnapshotMeta>,
        local_stats: SaveStats,
    },
    UploadedLocal {
        uploaded: SnapshotMeta,
        history: Vec<SnapshotMeta>,
        local_stats: SaveStats,
        was_initial: bool,
    },
    Conflict {
        local_stats: SaveStats,
        cloud_latest: SnapshotMeta,
        history: Vec<SnapshotMeta>,
    },
    AuthExpired {
        message: String,
        detail: String,
    },
    OfflineOrError {
        message: String,
        detail: String,
    },
}

pub fn now_utc_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn remote_join(cfg: &AppConfig, rel: &str) -> String {
    if cfg.remote_prefix.is_empty() {
        format!("{REMOTE_NAME}:{rel}")
    } else {
        format!("{REMOTE_NAME}:{}/{rel}", cfg.remote_prefix)
    }
}

fn remote_join_base(cfg: &AppConfig, rel: &str) -> String {
    if cfg.base_remote_prefix.is_empty() {
        format!("{REMOTE_NAME}:{rel}")
    } else {
        format!("{REMOTE_NAME}:{}/{rel}", cfg.base_remote_prefix)
    }
}

/// Fetches the shared cloud profile index (`profiles-index.json`) so profiles created on one PC
/// automatically appear on every other PC linked to the same Google Drive appDataFolder.
pub fn fetch_cloud_profiles(vault: &Vault, cfg: &AppConfig) -> Vec<ProfileEntry> {
    if !cfg.rclone_exe.is_file() || !vault.is_configured(&cfg.rclone_exe) {
        return Vec::new();
    }
    let full = remote_join_base(cfg, "profiles-index.json");
    let Ok(out) = vault.run_rclone(&cfg.rclone_exe, &["cat", &full], 20) else {
        return Vec::new();
    };
    if !out.success || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<ProfileRegistry>(&out.stdout)
        .map(|r| r.profiles)
        .unwrap_or_default()
}

/// Publishes the merged profile list to `profiles-index.json` on Google Drive appDataFolder.
pub fn publish_cloud_profiles(vault: &Vault, cfg: &AppConfig, entries: &[ProfileEntry]) -> Result<(), String> {
    if !cfg.rclone_exe.is_file() || !vault.is_configured(&cfg.rclone_exe) {
        return Ok(());
    }
    let tmp = temp_dir(cfg);
    let idx_path = tmp.join("profiles-index.json");
    let doc = ProfileRegistry {
        schema: 1,
        profiles: entries.to_vec(),
    };
    let txt = serde_json::to_string_pretty(&doc)
        .map_err(|e| format!("Failed to serialize cloud profile index: {e}"))?;
    fs::write(&idx_path, txt).map_err(|e| format!("Failed to write cloud profile index: {e}"))?;
    let full = remote_join_base(cfg, "profiles-index.json");
    let local_str = idx_path.to_string_lossy().to_string();
    let res = vault.run_rclone(&cfg.rclone_exe, &["copyto", &local_str, &full], 25);
    let _ = fs::remove_file(&idx_path);
    match res {
        Ok(out) if out.success => Ok(()),
        Ok(out) => Err(sanitize_err(&out.stderr, &out.stdout)),
        Err(e) => Err(e),
    }
}

pub fn load_local_state(cfg: &AppConfig) -> LocalSyncState {
    fs::read_to_string(&cfg.state_file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_local_state(cfg: &AppConfig, state: &LocalSyncState) -> Result<(), String> {
    config::ensure_parent(&cfg.state_file)?;
    let txt = serde_json::to_string_pretty(state)
        .map_err(|e| format!("Failed to serialize state: {e}"))?;
    let part = cfg.state_file.with_extension("json.part");
    fs::write(&part, txt).map_err(|e| format!("Failed to write state: {e}"))?;
    let _ = fs::remove_file(&cfg.state_file);
    fs::rename(&part, &cfg.state_file).map_err(|e| format!("Failed to commit state: {e}"))?;
    Ok(())
}

fn is_auth_error(text: &str) -> bool {
    let lo = text.to_ascii_lowercase();
    lo.contains("invalid_grant")
        || lo.contains("token expired")
        || lo.contains("empty token")
        || lo.contains("making oauth client")
        || lo.contains("couldn't fetch token")
        || lo.contains("oauth2")
        || lo.contains("unauthenticated")
        || lo.contains("401 unauthorized")
}

fn is_not_found(text: &str) -> bool {
    let lo = text.to_ascii_lowercase();
    lo.contains("object not found")
        || lo.contains("directory not found")
        || lo.contains("not found")
        || lo.contains("doesn't exist")
}

fn rclone_cat_optional(vault: &Vault, cfg: &AppConfig, rel: &str) -> Result<Option<String>, (bool, String)> {
    let full = remote_join(cfg, rel);
    let out = vault
        .run_rclone(&cfg.rclone_exe, &["cat", &full], 25)
        .map_err(|e| (false, e))?;
    if out.success {
        return Ok(Some(out.stdout));
    }
    let combined = format!("{}\n{}", out.stderr, out.stdout);
    if is_not_found(&combined) {
        return Ok(None);
    }
    Err((is_auth_error(&combined), sanitize_err(&out.stderr, &out.stdout)))
}

fn rclone_upload_file(vault: &Vault, cfg: &AppConfig, local_path: &PathBuf, rel: &str, timeout: u64) -> Result<(), (bool, String)> {
    let full = remote_join(cfg, rel);
    let local_str = local_path.to_string_lossy().to_string();
    let out = vault
        .run_rclone(&cfg.rclone_exe, &["copyto", &local_str, &full], timeout)
        .map_err(|e| (false, e))?;
    if out.success {
        return Ok(());
    }
    let combined = format!("{}\n{}", out.stderr, out.stdout);
    Err((is_auth_error(&combined), sanitize_err(&out.stderr, &out.stdout)))
}

fn rclone_download_file(vault: &Vault, cfg: &AppConfig, rel: &str, local_path: &PathBuf, timeout: u64) -> Result<(), (bool, String)> {
    let full = remote_join(cfg, rel);
    let local_str = local_path.to_string_lossy().to_string();
    let out = vault
        .run_rclone(&cfg.rclone_exe, &["copyto", &full, &local_str], timeout)
        .map_err(|e| (false, e))?;
    if out.success {
        return Ok(());
    }
    let combined = format!("{}\n{}", out.stderr, out.stdout);
    Err((is_auth_error(&combined), sanitize_err(&out.stderr, &out.stdout)))
}

fn temp_dir(cfg: &AppConfig) -> PathBuf {
    let d = cfg.backup_dir.join(".tmp-sync");
    let _ = fs::create_dir_all(&d);
    d
}

pub fn fetch_cloud_metadata(vault: &Vault, cfg: &AppConfig) -> Result<(Option<SnapshotMeta>, Vec<SnapshotMeta>), (bool, String)> {
    let latest_opt = match rclone_cat_optional(vault, cfg, "latest.json")? {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<SnapshotMeta>(&raw).ok(),
        _ => None,
    };
    let mut history = match rclone_cat_optional(vault, cfg, "history.json")? {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<CloudHistory>(&raw)
            .map(|h| h.snapshots)
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    if let Some(ref latest) = latest_opt {
        if !history.iter().any(|s| s.snapshot == latest.snapshot) {
            history.insert(0, latest.clone());
        }
    }
    history.sort_by(|a, b| b.created_utc.cmp(&a.created_utc));
    Ok((latest_opt, history))
}

pub fn upload_new_snapshot<F: Fn(f32, &str)>(
    vault: &Vault,
    cfg: &AppConfig,
    existing_history: &[SnapshotMeta],
    on_progress: F,
) -> Result<(SnapshotMeta, Vec<SnapshotMeta>, SaveStats), (bool, String)> {
    on_progress(0.08, "Hashing local save files (BLAKE3)…");
    let stats = archive::scan_saves(&cfg.saves_dir).map_err(|e| (false, e))?;
    if stats.file_count == 0 {
        return Err((false, "No local save files found.".to_string()));
    }

    let now = now_utc_secs();
    let stamp = format_filename_utc(now);
    let short_hash = &stats.blake3[..8];
    let filename = format!("{stamp}_{}_{short_hash}.tar.gz", cfg.device_name);

    let tmp = temp_dir(cfg);
    let archive_local = tmp.join(&filename);
    let _ = fs::remove_file(&archive_local);

    on_progress(0.15, "Compressing snapshot (.tar.gz)…");
    let compressed_bytes = archive::pack_snapshot(&cfg.saves_dir, &archive_local, |p| {
        on_progress(0.15 + p * 0.35, "Compressing snapshot (.tar.gz)…");
    })
    .map_err(|e| (false, e))?;

    let remote_snap = format!("snapshots/{filename}");
    let mb = compressed_bytes as f64 / (1024.0 * 1024.0);
    on_progress(0.55, &format!("Uploading to Google Drive ({mb:.1} MB)…"));
    let upload_res = rclone_upload_file(vault, cfg, &archive_local, &remote_snap, 120);
    let _ = fs::remove_file(&archive_local);
    upload_res?;

    let meta = SnapshotMeta {
        schema: 1,
        snapshot: filename.clone(),
        blake3: stats.blake3.clone(),
        pc_name: cfg.device_name.clone(),
        created_utc: now,
        file_count: stats.file_count,
        uncompressed_bytes: stats.total_bytes,
        compressed_bytes,
    };

    let mut history: Vec<SnapshotMeta> = Vec::with_capacity(existing_history.len() + 1);
    history.push(meta.clone());
    for item in existing_history {
        if item.snapshot != meta.snapshot {
            history.push(item.clone());
        }
    }
    history.sort_by(|a, b| b.created_utc.cmp(&a.created_utc));
    let evicted: Vec<SnapshotMeta> = if history.len() > cfg.max_cloud_snapshots {
        history.split_off(cfg.max_cloud_snapshots)
    } else {
        Vec::new()
    };

    on_progress(0.82, "Updating cloud history index…");
    let history_doc = CloudHistory {
        schema: 1,
        snapshots: history.clone(),
    };
    let hist_local = tmp.join("history.json");
    let latest_local = tmp.join("latest.json");
    fs::write(&hist_local, serde_json::to_string_pretty(&history_doc).unwrap_or_default())
        .map_err(|e| (false, format!("Write history.json: {e}")))?;
    fs::write(&latest_local, serde_json::to_string_pretty(&meta).unwrap_or_default())
        .map_err(|e| (false, format!("Write latest.json: {e}")))?;

    let r1 = rclone_upload_file(vault, cfg, &hist_local, "history.json", 30);
    let r2 = rclone_upload_file(vault, cfg, &latest_local, "latest.json", 30);
    let _ = fs::remove_file(&hist_local);
    let _ = fs::remove_file(&latest_local);
    r1?;
    r2?;

    if !evicted.is_empty() {
        on_progress(0.92, "Pruning older cloud snapshots…");
        for old in evicted {
            let remote_old = remote_join(cfg, &format!("snapshots/{}", old.snapshot));
            let _ = vault.run_rclone(&cfg.rclone_exe, &["deletefile", &remote_old], 20);
        }
    }

    let state = LocalSyncState {
        last_synced_blake3: meta.blake3.clone(),
        last_synced_snapshot: meta.snapshot.clone(),
        last_synced_pc: meta.pc_name.clone(),
        last_synced_utc: meta.created_utc,
    };
    save_local_state(cfg, &state).map_err(|e| (false, e))?;
    cfg.log_sync_line(&format!(
        "UPLOAD OK: {} ({} files, {} B -> {} B)",
        meta.snapshot, meta.file_count, meta.uncompressed_bytes, meta.compressed_bytes
    ));

    on_progress(1.0, "Done");
    Ok((meta, history, stats))
}

pub fn restore_cloud_snapshot<F: Fn(f32, &str)>(
    vault: &Vault,
    cfg: &AppConfig,
    target: &SnapshotMeta,
    promote_as_latest: bool,
    current_history: &[SnapshotMeta],
    on_progress: F,
) -> Result<(SaveStats, Vec<SnapshotMeta>), (bool, String)> {
    let tmp = temp_dir(cfg);
    let archive_local = tmp.join(&target.snapshot);
    let _ = fs::remove_file(&archive_local);

    let mb = target.compressed_bytes as f64 / (1024.0 * 1024.0);
    on_progress(0.15, &format!("Downloading {} ({mb:.1} MB)…", target.pc_name));
    let remote_snap = format!("snapshots/{}", target.snapshot);
    rclone_download_file(vault, cfg, &remote_snap, &archive_local, 120)?;

    on_progress(0.55, "Creating local backup & extracting…");
    let stats = archive::restore_snapshot(&archive_local, &cfg.saves_dir, &cfg.backup_dir, |p| {
        on_progress(0.55 + p * 0.35, "Creating local backup & extracting…");
    })
    .map_err(|e| (false, e))?;
    let _ = fs::remove_file(&archive_local);

    let mut updated_history = current_history.to_vec();
    if promote_as_latest {
        let latest_local = tmp.join("latest.json");
        let promoted = SnapshotMeta {
            created_utc: now_utc_secs(),
            ..target.clone()
        };
        if let Ok(json) = serde_json::to_string_pretty(&promoted) {
            if fs::write(&latest_local, json).is_ok() {
                let _ = rclone_upload_file(vault, cfg, &latest_local, "latest.json", 30);
                let _ = fs::remove_file(&latest_local);
            }
        }
        if !updated_history.iter().any(|s| s.snapshot == target.snapshot) {
            updated_history.insert(0, target.clone());
        }
    }

    let state = LocalSyncState {
        last_synced_blake3: stats.blake3.clone(),
        last_synced_snapshot: target.snapshot.clone(),
        last_synced_pc: target.pc_name.clone(),
        last_synced_utc: target.created_utc,
    };
    save_local_state(cfg, &state).map_err(|e| (false, e))?;
    cfg.log_sync_line(&format!(
        "RESTORE OK: {} (promote={promote_as_latest}, {} files)",
        target.snapshot, stats.file_count
    ));
    on_progress(1.0, "Done");
    Ok((stats, updated_history))
}

pub fn run_prelaunch_sync<F: Fn(f32, &str)>(vault: &Vault, cfg: &AppConfig, on_progress: F) -> SyncOutcome {
    on_progress(0.08, "Scanning local saves…");
    let local_stats = match archive::scan_saves(&cfg.saves_dir) {
        Ok(s) => s,
        Err(e) => {
            return SyncOutcome::OfflineOrError {
                message: "Local saves scan failed".to_string(),
                detail: e,
            };
        }
    };

    if !cfg.rclone_exe.is_file() {
        return SyncOutcome::OfflineOrError {
            message: "rclone.exe not found".to_string(),
            detail: format!("Place rclone.exe at {}", cfg.rclone_exe.display()),
        };
    }

    on_progress(0.15, "Checking DPAPI vault…");
    if !vault.is_configured(&cfg.rclone_exe) {
        return SyncOutcome::NotConfigured { local_stats };
    }

    on_progress(0.28, "Connecting to Google Drive (appDataFolder)…");
    let (cloud_latest_opt, history) = match fetch_cloud_metadata(vault, cfg) {
        Ok(res) => res,
        Err((true, detail)) => {
            return SyncOutcome::AuthExpired {
                message: "Google Drive authorization expired or revoked".to_string(),
                detail,
            };
        }
        Err((false, detail)) => {
            return SyncOutcome::OfflineOrError {
                message: "Could not reach Google Drive".to_string(),
                detail,
            };
        }
    };

    let local_state = load_local_state(cfg);

    let Some(cloud_latest) = cloud_latest_opt else {
        if local_stats.file_count > 0 {
            match upload_new_snapshot(vault, cfg, &history, |p, msg| {
                on_progress(0.35 + p * 0.65, msg);
            }) {
                Ok((uploaded, new_history, stats)) => {
                    return SyncOutcome::UploadedLocal {
                        uploaded,
                        history: new_history,
                        local_stats: stats,
                        was_initial: true,
                    };
                }
                Err((true, detail)) => {
                    return SyncOutcome::AuthExpired {
                        message: "Google Drive authorization expired".to_string(),
                        detail,
                    };
                }
                Err((false, detail)) => {
                    return SyncOutcome::OfflineOrError {
                        message: "Initial cloud upload failed".to_string(),
                        detail,
                    };
                }
            }
        } else {
            let empty_meta = SnapshotMeta {
                schema: 1,
                snapshot: String::new(),
                blake3: local_stats.blake3.clone(),
                pc_name: cfg.device_name.clone(),
                created_utc: now_utc_secs(),
                file_count: 0,
                uncompressed_bytes: 0,
                compressed_bytes: 0,
            };
            return SyncOutcome::AlreadyUpToDate {
                latest: empty_meta,
                history: Vec::new(),
                local_stats,
            };
        }
    };

    if local_stats.blake3 == cloud_latest.blake3 {
        let state = LocalSyncState {
            last_synced_blake3: cloud_latest.blake3.clone(),
            last_synced_snapshot: cloud_latest.snapshot.clone(),
            last_synced_pc: cloud_latest.pc_name.clone(),
            last_synced_utc: cloud_latest.created_utc,
        };
        let _ = save_local_state(cfg, &state);
        on_progress(1.0, "Synced");
        return SyncOutcome::AlreadyUpToDate {
            latest: cloud_latest,
            history,
            local_stats,
        };
    }

    let local_unchanged = local_stats.file_count == 0
        || (!local_state.last_synced_blake3.is_empty()
            && local_stats.blake3 == local_state.last_synced_blake3);
    if local_unchanged {
        match restore_cloud_snapshot(vault, cfg, &cloud_latest, false, &history, |p, msg| {
            on_progress(0.35 + p * 0.65, msg);
        }) {
            Ok((new_stats, new_history)) => {
                return SyncOutcome::DownloadedNewer {
                    restored: cloud_latest,
                    history: new_history,
                    local_stats: new_stats,
                };
            }
            Err((true, detail)) => {
                return SyncOutcome::AuthExpired {
                    message: "Google Drive authorization expired".to_string(),
                    detail,
                };
            }
            Err((false, detail)) => {
                return SyncOutcome::OfflineOrError {
                    message: "Failed to download newer saves".to_string(),
                    detail,
                };
            }
        }
    }

    let cloud_unchanged = !local_state.last_synced_blake3.is_empty()
        && cloud_latest.blake3 == local_state.last_synced_blake3;
    if cloud_unchanged {
        match upload_new_snapshot(vault, cfg, &history, |p, msg| {
            on_progress(0.35 + p * 0.65, msg);
        }) {
            Ok((uploaded, new_history, stats)) => {
                return SyncOutcome::UploadedLocal {
                    uploaded,
                    history: new_history,
                    local_stats: stats,
                    was_initial: false,
                };
            }
            Err((true, detail)) => {
                return SyncOutcome::AuthExpired {
                    message: "Google Drive authorization expired".to_string(),
                    detail,
                };
            }
            Err((false, detail)) => {
                return SyncOutcome::OfflineOrError {
                    message: "Failed to upload local progress".to_string(),
                    detail,
                };
            }
        }
    }

    on_progress(1.0, "Conflict detected");
    SyncOutcome::Conflict {
        local_stats,
        cloud_latest,
        history,
    }
}

fn unix_to_local_systemtime(unix_secs: i64) -> Option<SYSTEMTIME> {
    if unix_secs <= 0 {
        return None;
    }
    let ticks = (unix_secs as u64).checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let ft_utc = FILETIME {
        dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut ft_local = FILETIME::default();
    let mut st = SYSTEMTIME::default();
    unsafe {
        FileTimeToLocalFileTime(&ft_utc, &mut ft_local).ok()?;
        FileTimeToSystemTime(&ft_local, &mut st).ok()?;
    }
    Some(st)
}

pub fn format_filename_utc(unix_secs: i64) -> String {
    let secs = unix_secs.max(0) as u64;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}_{hh:02}{mm:02}{ss:02}")
}

pub fn format_local_time(unix_secs: i64, s: &Strings) -> String {
    let Some(st) = unix_to_local_systemtime(unix_secs) else {
        return s.time_unknown.clone();
    };
    let now = unsafe { GetLocalTime() };
    let mon = s
        .months
        .get(st.wMonth.saturating_sub(1) as usize)
        .map(|m| m.as_str())
        .unwrap_or("???");

    if st.wYear == now.wYear && st.wMonth == now.wMonth && st.wDay == now.wDay {
        format!("{}, {:02}:{:02}", s.time_today, st.wHour, st.wMinute)
    } else if st.wYear == now.wYear && st.wMonth == now.wMonth && st.wDay + 1 == now.wDay {
        format!("{}, {:02}:{:02}", s.time_yesterday, st.wHour, st.wMinute)
    } else {
        format!("{} {} · {:02}:{:02}", st.wDay, mon, st.wHour, st.wMinute)
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
