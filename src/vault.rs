use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
    CryptProtectData, CryptUnprotectData,
};
use windows::core::PCWSTR;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const REMOTE_NAME: &str = "gdrive_saves";

/// Passphrase buffer that scrubs itself from RAM on drop.
pub struct SecretString {
    bytes: Vec<u8>,
}

impl SecretString {
    pub fn from_string(s: String) -> Self {
        Self { bytes: s.into_bytes() }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes).unwrap_or("")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        for b in &mut self.bytes {
            unsafe {
                std::ptr::write_volatile(b, 0);
            }
        }
    }
}

pub struct RcloneOutput {
    pub success: bool,
    #[allow(dead_code)]
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthAppCreds {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Clone)]
pub struct DetectedOAuthJson {
    pub path: PathBuf,
    pub filename: String,
    pub creds: OAuthAppCreds,
}

#[derive(Debug, Clone)]
pub struct Vault {
    pub vault_dir: PathBuf,
    pub key_file: PathBuf,
    pub conf_file: PathBuf,
    pub oauth_app_file: PathBuf,
    pub entropy: Vec<u8>,
}

impl Vault {
    pub fn new(vault_dir: PathBuf, entropy: &str) -> Result<Self, String> {
        fs::create_dir_all(&vault_dir)
            .map_err(|e| format!("Failed to create vault directory {}: {e}", vault_dir.display()))?;
        Ok(Self {
            key_file: vault_dir.join("key.dpapi"),
            conf_file: vault_dir.join("rclone.conf"),
            oauth_app_file: vault_dir.join("oauth-app.dpapi"),
            vault_dir,
            entropy: entropy.as_bytes().to_vec(),
        })
    }

    pub fn has_files(&self) -> bool {
        self.key_file.is_file() && self.conf_file.is_file()
    }

    pub fn has_cached_oauth_app(&self) -> bool {
        self.oauth_app_file.is_file()
    }

    pub fn save_oauth_app(&self, creds: &OAuthAppCreds) -> Result<(), String> {
        let json = serde_json::to_vec(creds).map_err(|e| format!("Serialize OAuth app: {e}"))?;
        let sealed = self.dpapi_protect(&json)?;
        let part = self.vault_dir.join("oauth-app.dpapi.part");
        fs::write(&part, &sealed).map_err(|e| format!("Write oauth-app.dpapi: {e}"))?;
        let _ = fs::remove_file(&self.oauth_app_file);
        fs::rename(&part, &self.oauth_app_file)
            .map_err(|e| format!("Commit oauth-app.dpapi: {e}"))?;
        Ok(())
    }

    pub fn load_oauth_app(&self) -> Option<OAuthAppCreds> {
        let cipher = fs::read(&self.oauth_app_file).ok()?;
        let secret = self.dpapi_unprotect(&cipher).ok()?;
        serde_json::from_str::<OAuthAppCreds>(secret.as_str()).ok()
    }

    /// Scans Downloads (via USERPROFILE, LOCALAPPDATA\..\..\Downloads, HOMEDRIVE+HOMEPATH) and `app_root`
    /// for a Google Desktop OAuth JSON (`client_secret_*.json`).
    pub fn detect_oauth_json(app_root: &Path) -> Option<DetectedOAuthJson> {
        let mut search_dirs: Vec<PathBuf> = Vec::new();
        let mut push_unique = |p: PathBuf| {
            let ps = p.to_string_lossy().to_ascii_lowercase();
            if !search_dirs.iter().any(|x| x.to_string_lossy().to_ascii_lowercase() == ps) {
                search_dirs.push(p);
            }
        };
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            push_unique(PathBuf::from(profile).join("Downloads"));
        }
        if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
            if let Some(user_dir) = PathBuf::from(local_app).parent().and_then(|p| p.parent()) {
                push_unique(user_dir.join("Downloads"));
            }
        }
        if let (Some(drive), Some(hpath)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH")) {
            let mut combined = drive;
            combined.push(hpath);
            push_unique(PathBuf::from(combined).join("Downloads"));
        }
        push_unique(app_root.to_path_buf());

        let mut candidates: Vec<(u64, PathBuf)> = Vec::new();
        for dir in search_dirs {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
                let lo = name.to_ascii_lowercase();
                if lo.ends_with(".json")
                    && (lo.starts_with("client_secret") || lo.contains("oauth") || lo.contains("google"))
                {
                    let mt = entry
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    candidates.push((mt, p));
                }
            }
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, path) in candidates {
            if let Some(creds) = Self::parse_google_oauth_json(&path) {
                let filename = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("client_secret.json")
                    .to_string();
                return Some(DetectedOAuthJson { path, filename, creds });
            }
        }
        None
    }

    fn parse_google_oauth_json(path: &Path) -> Option<OAuthAppCreds> {
        let raw = fs::read_to_string(path).ok()?;
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let block = val.get("installed").or_else(|| val.get("web"))?;
        let cid = block.get("client_id")?.as_str()?.trim();
        let csec = block.get("client_secret")?.as_str()?.trim();
        if cid.is_empty() || csec.is_empty() || !cid.contains(".apps.googleusercontent.com") {
            return None;
        }
        Some(OAuthAppCreds {
            client_id: cid.to_string(),
            client_secret: csec.to_string(),
        })
    }

    fn shred_and_remove(path: &Path) {
        if let Ok(meta) = fs::metadata(path) {
            let len = meta.len().min(1024 * 1024) as usize;
            if len > 0 {
                let zeros = vec![0u8; len];
                let _ = fs::write(path, &zeros);
            }
        }
        let _ = fs::remove_file(path);
    }

    fn generate_passphrase() -> Result<SecretString, String> {
        let mut raw = [0u8; 32];
        unsafe {
            let status = BCryptGenRandom(None, &mut raw, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
            if status.is_err() {
                return Err(format!("BCryptGenRandom failed: {status:?}"));
            }
        }
        let mut hex = String::with_capacity(64);
        for b in raw {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        for b in &mut raw {
            unsafe {
                std::ptr::write_volatile(b, 0);
            }
        }
        Ok(SecretString::from_string(hex))
    }

    fn dpapi_protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let entropy_blob = CRYPT_INTEGER_BLOB {
            cbData: self.entropy.len() as u32,
            pbData: self.entropy.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptProtectData(
                &in_blob,
                PCWSTR::null(),
                Some(&entropy_blob),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
            .map_err(|e| format!("DPAPI CryptProtectData failed: {e}"))?;
            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let result = slice.to_vec();
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as _)));
            Ok(result)
        }
    }

    fn dpapi_unprotect(&self, cipher: &[u8]) -> Result<SecretString, String> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let entropy_blob = CRYPT_INTEGER_BLOB {
            cbData: self.entropy.len() as u32,
            pbData: self.entropy.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptUnprotectData(
                &in_blob,
                None,
                Some(&entropy_blob),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
            .map_err(|e| format!("DPAPI CryptUnprotectData failed: {e}"))?;
            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let s = String::from_utf8(slice.to_vec())
                .map_err(|_| "Corrupted DPAPI key payload".to_string());
            for i in 0..out_blob.cbData as usize {
                std::ptr::write_volatile(out_blob.pbData.add(i), 0);
            }
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as _)));
            s.map(SecretString::from_string)
        }
    }

    pub fn self_test_dpapi(&self) -> Result<(), String> {
        let pass = Self::generate_passphrase()?;
        let sealed = self.dpapi_protect(pass.as_str().as_bytes())?;
        let unsealed = self.dpapi_unprotect(&sealed)?;
        if unsealed.as_str() != pass.as_str() {
            return Err("DPAPI round-trip mismatch".to_string());
        }
        Ok(())
    }

    pub fn load_passphrase(&self) -> Result<SecretString, String> {
        let cipher = fs::read(&self.key_file)
            .map_err(|e| format!("Failed to read key.dpapi: {e}"))?;
        self.dpapi_unprotect(&cipher)
    }

    pub fn is_configured(&self, rclone_exe: &Path) -> bool {
        if !self.has_files() || !rclone_exe.is_file() {
            return false;
        }
        let Ok(head) = fs::read_to_string(&self.conf_file) else {
            return false;
        };
        if !head.contains("RCLONE_ENCRYPT_V0:") {
            return false;
        }
        match self.run_rclone(rclone_exe, &["config", "dump"], 10) {
            Ok(out) if out.success => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&out.stdout) {
                    val.get(REMOTE_NAME)
                        .and_then(|r| r.get("token"))
                        .and_then(|t| t.as_str())
                        .is_some_and(|t| t.contains("access_token"))
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Runs interactive OAuth in the user's browser with strict `scope=drive.appfolder`.
    /// Encrypts `rclone.conf` BEFORE writing any OAuth token, seals the 256-bit key with DPAPI,
    /// and securely shreds any imported plaintext `client_secret_*.json` on success.
    pub fn authorize_google_drive(&self, rclone_exe: &Path, app_root: &Path) -> Result<(), String> {
        if !rclone_exe.is_file() {
            return Err(format!("rclone executable not found: {}", rclone_exe.display()));
        }
        fs::create_dir_all(&self.vault_dir)
            .map_err(|e| format!("Failed to create vault directory: {e}"))?;

        let detected_json = Self::detect_oauth_json(app_root);
        let oauth_creds = detected_json
            .as_ref()
            .map(|d| d.creds.clone())
            .or_else(|| self.load_oauth_app());

        let pass = Self::generate_passphrase()?;
        let sealed = self.dpapi_protect(pass.as_str().as_bytes())?;

        let key_part = self.vault_dir.join("key.dpapi.part");
        fs::write(&key_part, &sealed).map_err(|e| format!("Write key.dpapi failed: {e}"))?;
        let _ = fs::remove_file(&self.key_file);
        fs::rename(&key_part, &self.key_file)
            .map_err(|e| format!("Commit key.dpapi failed: {e}"))?;

        let _ = fs::remove_file(&self.conf_file);
        fs::write(&self.conf_file, b"").map_err(|e| format!("Init rclone.conf failed: {e}"))?;

        let mut enc_child = Command::new(rclone_exe)
            .args(["config", "encryption", "set"])
            .env("RCLONE_CONFIG", &self.conf_file)
            .env_remove("RCLONE_CONFIG_PASS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to spawn rclone encryption set: {e}"))?;

        if let Some(mut stdin) = enc_child.stdin.take() {
            let input = format!("{}\n{}\n", pass.as_str(), pass.as_str());
            let _ = stdin.write_all(input.as_bytes());
        }
        let enc_out = enc_child
            .wait_with_output()
            .map_err(|e| format!("rclone encryption set failed: {e}"))?;
        if !enc_out.status.success() {
            let err = String::from_utf8_lossy(&enc_out.stderr);
            return Err(format!("Config encryption failed: {}", err.trim()));
        }

        let conf_txt = fs::read_to_string(&self.conf_file).unwrap_or_default();
        if !conf_txt.contains("RCLONE_ENCRYPT_V0:") {
            return Err("Config encryption verification failed (missing header).".to_string());
        }

        let mut owned_args: Vec<String> = vec![
            "config".into(),
            "create".into(),
            REMOTE_NAME.into(),
            "drive".into(),
            "scope=drive.appfolder".into(),
            "config_is_local=true".into(),
            "config_change_team_drive=false".into(),
        ];
        if let Some(ref c) = oauth_creds {
            owned_args.push(format!("client_id={}", c.client_id));
            owned_args.push(format!("client_secret={}", c.client_secret));
        }
        let arg_refs: Vec<&str> = owned_args.iter().map(|s| s.as_str()).collect();

        let out = self.run_rclone_with_pass(rclone_exe, &pass, &arg_refs, 180)?;
        if !out.success {
            let _ = fs::remove_file(&self.conf_file);
            let detail = sanitize_err(&out.stderr, &out.stdout);
            return Err(format!("Google Drive authorization cancelled or failed: {detail}"));
        }

        let conf_after = fs::read_to_string(&self.conf_file).unwrap_or_default();
        if !conf_after.contains("RCLONE_ENCRYPT_V0:") {
            let _ = fs::remove_file(&self.conf_file);
            return Err("Security check failed: rclone.conf was not encrypted; removed.".to_string());
        }

        let probe = self.run_rclone_with_pass(rclone_exe, &pass, &["lsf", &format!("{REMOTE_NAME}:")], 25)?;
        if !probe.success {
            let _ = fs::remove_file(&self.conf_file);
            let detail = sanitize_err(&probe.stderr, &probe.stdout);
            return Err(format!("Google Drive appDataFolder probe failed: {detail}"));
        }

        if let Some(ref c) = oauth_creds {
            let _ = self.save_oauth_app(c);
        }
        if let Some(det) = detected_json {
            Self::shred_and_remove(&det.path);
        }

        Ok(())
    }

    pub fn run_rclone(&self, rclone_exe: &Path, args: &[&str], timeout_secs: u64) -> Result<RcloneOutput, String> {
        let pass = self.load_passphrase()?;
        self.run_rclone_with_pass(rclone_exe, &pass, args, timeout_secs)
    }

    fn run_rclone_with_pass(
        &self,
        rclone_exe: &Path,
        pass: &SecretString,
        args: &[&str],
        timeout_secs: u64,
    ) -> Result<RcloneOutput, String> {
        let mut cmd = Command::new(rclone_exe);
        cmd.args(args)
            .args(["--contimeout", "12s", "--timeout", "30s", "--retries", "2", "--low-level-retries", "3"])
            .env("RCLONE_CONFIG", &self.conf_file)
            .env("RCLONE_CONFIG_PASS", pass.as_str())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn rclone: {e}"))?;

        let stdout_handle = child.stdout.take().map(|mut s| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = std::io::Read::read_to_end(&mut s, &mut buf);
                String::from_utf8_lossy(&buf).into_owned()
            })
        });
        let stderr_handle = child.stderr.take().map(|mut s| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = std::io::Read::read_to_end(&mut s, &mut buf);
                String::from_utf8_lossy(&buf).into_owned()
            })
        });

        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!("Cloud operation timed out ({timeout_secs}s)."));
                    }
                    std::thread::sleep(Duration::from_millis(35));
                }
                Err(e) => return Err(format!("Failed waiting for rclone: {e}")),
            }
        };

        let stdout = stdout_handle.and_then(|h| h.join().ok()).unwrap_or_default();
        let stderr = stderr_handle.and_then(|h| h.join().ok()).unwrap_or_default();

        Ok(RcloneOutput {
            success: status.success(),
            status_code: status.code().unwrap_or(-1),
            stdout,
            stderr,
        })
    }
}

pub fn sanitize_err(stderr: &str, stdout: &str) -> String {
    let raw = if !stderr.trim().is_empty() { stderr } else { stdout };
    let line = raw
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Unknown error")
        .trim();
    if line.len() > 220 {
        format!("{}…", &line[..220])
    } else {
        line.to_string()
    }
}
