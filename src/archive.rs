use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

#[derive(Debug, Clone)]
pub struct SaveStats {
    pub blake3: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub newest_mtime_utc: i64,
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf, u64, i64)>) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
        let path = entry.path();
        let meta = entry
            .metadata()
            .map_err(|e| format!("Metadata error for {}: {e}", path.display()))?;
        if meta.is_dir() {
            collect_files(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("Invalid relative path: {e}"))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if rel_str.ends_with(".tmp") || rel_str.ends_with(".part") {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push((rel_str, path, meta.len(), mtime));
        }
    }
    Ok(())
}

pub fn scan_saves(saves_dir: &Path) -> Result<SaveStats, String> {
    let mut files = Vec::new();
    collect_files(saves_dir, saves_dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut hasher = blake3::Hasher::new();
    let mut total_bytes: u64 = 0;
    let mut newest_mtime: i64 = 0;
    let mut buf = vec![0u8; 64 * 1024];

    for (rel, path, size, mtime) in &files {
        total_bytes = total_bytes.saturating_add(*size);
        newest_mtime = newest_mtime.max(*mtime);

        hasher.update(&(rel.len() as u32).to_le_bytes());
        hasher.update(rel.as_bytes());
        hasher.update(&size.to_le_bytes());

        let mut f = File::open(path)
            .map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
        loop {
            let n = f.read(&mut buf).map_err(|e| format!("Read error {}: {e}", path.display()))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    }

    Ok(SaveStats {
        blake3: hasher.finalize().to_hex().to_string(),
        file_count: files.len(),
        total_bytes,
        newest_mtime_utc: newest_mtime,
    })
}

pub fn pack_snapshot<F: Fn(f32)>(saves_dir: &Path, out_path: &Path, on_progress: F) -> Result<u64, String> {
    let mut files = Vec::new();
    collect_files(saves_dir, saves_dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let total_bytes: u64 = files.iter().map(|f| f.2).sum::<u64>().max(1);
    let part_path = out_path.with_extension("tar.gz.part");
    if let Some(parent) = part_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let file = File::create(&part_path)
        .map_err(|e| format!("Failed to create archive {}: {e}", part_path.display()))?;
    let gz = GzEncoder::new(file, Compression::new(3));
    let mut builder = tar::Builder::new(gz);

    let mut done_bytes: u64 = 0;
    for (rel, path, size, _) in &files {
        builder
            .append_path_with_name(path, rel)
            .map_err(|e| format!("Archive error for {rel}: {e}"))?;
        done_bytes = done_bytes.saturating_add(*size);
        on_progress((done_bytes as f32 / total_bytes as f32).clamp(0.0, 1.0));
    }

    let gz = builder
        .into_inner()
        .map_err(|e| format!("Finalize tar failed: {e}"))?;
    let mut file = gz
        .finish()
        .map_err(|e| format!("Finalize gzip failed: {e}"))?;
    file.flush().map_err(|e| format!("Flush archive failed: {e}"))?;
    let compressed_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    drop(file);

    let _ = fs::remove_file(out_path);
    fs::rename(&part_path, out_path)
        .map_err(|e| format!("Commit archive failed: {e}"))?;

    Ok(compressed_len)
}

fn safe_relative_path(path: &Path) -> Result<PathBuf, String> {
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            _ => return Err(format!("Unsafe path in archive: {}", path.display())),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("Empty path in archive".to_string());
    }
    Ok(clean)
}

pub fn create_local_backup(saves_dir: &Path, backup_dir: &Path, label: &str) -> Result<Option<PathBuf>, String> {
    let stats = scan_saves(saves_dir)?;
    if stats.file_count == 0 {
        return Ok(None);
    }
    fs::create_dir_all(backup_dir)
        .map_err(|e| format!("Failed to create backup dir: {e}"))?;
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = format!("{label}_{now}_{}.tar.gz", &stats.blake3[..8]);
    let dest = backup_dir.join(name);
    pack_snapshot(saves_dir, &dest, |_| {})?;

    if let Ok(entries) = fs::read_dir(backup_dir) {
        let mut backups: Vec<(u64, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("gz") {
                    let mt = e
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    Some((mt, p))
                } else {
                    None
                }
            })
            .collect();
        backups.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, old) in backups.into_iter().skip(10) {
            let _ = fs::remove_file(old);
        }
    }
    Ok(Some(dest))
}

/// Atomically restores a `.tar.gz` snapshot into `saves_dir`, creating a local safety backup first.
pub fn restore_snapshot<F: Fn(f32)>(
    archive_path: &Path,
    saves_dir: &Path,
    backup_dir: &Path,
    on_progress: F,
) -> Result<SaveStats, String> {
    on_progress(0.05);
    create_local_backup(saves_dir, backup_dir, "pre-restore")?;
    on_progress(0.25);

    let parent = saves_dir
        .parent()
        .ok_or_else(|| "Invalid saves directory path".to_string())?;
    let staging = parent.join("saves.staging");
    let old_dir = parent.join("saves.prev-swap");

    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir_all(&old_dir);
    fs::create_dir_all(&staging)
        .map_err(|e| format!("Failed to create staging dir: {e}"))?;

    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open archive {}: {e}", archive_path.display()))?;
    let gz = GzDecoder::new(file);
    let mut archive = tar::Archive::new(gz);

    let entries = archive
        .entries()
        .map_err(|e| format!("Corrupt tar archive: {e}"))?;
    let mut extracted_count: usize = 0;

    for entry in entries {
        let mut entry = entry.map_err(|e| format!("Corrupt tar entry: {e}"))?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            continue;
        }
        let raw_path = entry
            .path()
            .map_err(|e| format!("Invalid tar path: {e}"))?
            .into_owned();
        let rel = safe_relative_path(&raw_path)?;
        let dst = staging.join(&rel);

        if entry_type.is_dir() {
            fs::create_dir_all(&dst)
                .map_err(|e| format!("Failed to create dir {}: {e}", dst.display()))?;
        } else if entry_type.is_file() {
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p)
                    .map_err(|e| format!("Failed to create dir {}: {e}", p.display()))?;
            }
            let mut out = File::create(&dst)
                .map_err(|e| format!("Failed to write {}: {e}", dst.display()))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Extract error {}: {e}", dst.display()))?;
            extracted_count += 1;
        }
    }

    if extracted_count == 0 {
        let _ = fs::remove_dir_all(&staging);
        return Err("Selected snapshot archive is empty.".to_string());
    }
    on_progress(0.80);

    let had_existing = saves_dir.exists();
    if had_existing {
        fs::rename(saves_dir, &old_dir)
            .map_err(|e| format!("Failed to swap saves directory (files in use?): {e}"))?;
    }
    if let Err(e) = fs::rename(&staging, saves_dir) {
        if had_existing {
            let _ = fs::rename(&old_dir, saves_dir);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Atomic restore failed: {e}"));
    }
    let _ = fs::remove_dir_all(&old_dir);

    on_progress(0.95);
    let stats = scan_saves(saves_dir)?;
    on_progress(1.0);
    Ok(stats)
}
