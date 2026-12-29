use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde::Deserialize;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

use crate::profiles::{self, ProfileEntry};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct RawConfig {
    app: RawApp,
    launch: RawLaunch,
    theme: RawTheme,
    i18n: RawI18n,
    profiles: RawProfiles,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct RawProfiles {
    enabled: bool,
    dir: String,
    active_file: String,
    list: Vec<RawProfileItem>,
}

impl Default for RawProfiles {
    fn default() -> Self {
        Self {
            enabled: true,
            dir: "./profiles".to_string(),
            active_file: "./active-profile.json".to_string(),
            list: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct RawProfileItem {
    id: String,
    name: String,
    description: String,
    color: String,
    remote_prefix: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct RawApp {
    id: String,
    title: String,
    subtitle: String,
    badge: String,
    saves_dir: String,
    backup_dir: String,
    logs_dir: String,
    state_file: String,
    rclone_path: String,
    vault_dir: String,
    dpapi_entropy: String,
    remote_prefix: Option<String>,
    device_name: String,
    cloud_sync: bool,
    max_snapshots: usize,
    auto_launch_secs: f32,
}

impl Default for RawApp {
    fn default() -> Self {
        Self {
            id: "default".to_string(),
            title: "SaveDock".to_string(),
            subtitle: "Encrypted Cloud Save Sync".to_string(),
            badge: String::new(),
            saves_dir: "./saves".to_string(),
            backup_dir: "./saves-backup".to_string(),
            logs_dir: "./logs".to_string(),
            state_file: "./savedock-state.json".to_string(),
            rclone_path: "./tools/rclone.exe".to_string(),
            vault_dir: String::new(),
            dpapi_entropy: "SaveDock.GDriveVault.v1.DPAPI".to_string(),
            remote_prefix: None,
            device_name: String::new(),
            cloud_sync: true,
            max_snapshots: 30,
            auto_launch_secs: 3.2,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct RawLaunch {
    executable: String,
    args: Vec<String>,
    working_dir: String,
    env_file: String,
    env: BTreeMap<String, String>,
    path_env: BTreeMap<String, String>,
    required_files: Vec<String>,
    log_file: String,
    previous_log_file: String,
    hide_console: bool,
    pass_extra_args: bool,
}

impl Default for RawLaunch {
    fn default() -> Self {
        Self {
            executable: String::new(),
            args: Vec::new(),
            working_dir: ".".to_string(),
            env_file: String::new(),
            env: BTreeMap::new(),
            path_env: BTreeMap::new(),
            required_files: Vec::new(),
            log_file: "./logs/latest.log".to_string(),
            previous_log_file: "./logs/previous.log".to_string(),
            hide_console: true,
            pass_extra_args: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct RawTheme {
    dir: String,
    hero: String,
    logo: String,
    icon: String,
    palette: RawPalette,
}

impl Default for RawTheme {
    fn default() -> Self {
        Self {
            dir: "./theme".to_string(),
            hero: "hero.png".to_string(),
            logo: "logo.png".to_string(),
            icon: "icon.ico".to_string(),
            palette: RawPalette::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct RawPalette {
    bg: String,
    surface: String,
    surface_hi: String,
    dock: String,
    accent_primary: String,
    accent_secondary: String,
    accent_tertiary: String,
    accent_success: String,
    accent_warning: String,
    accent_danger: String,
}

impl Default for RawPalette {
    fn default() -> Self {
        Self {
            bg: "#0D0816".to_string(),
            surface: "#170F26".to_string(),
            surface_hi: "#221638".to_string(),
            dock: "#110A1D".to_string(),
            accent_primary: "#E84797".to_string(),
            accent_secondary: "#FF8A5B".to_string(),
            accent_tertiary: "#6C5CE7".to_string(),
            accent_success: "#5EEAD4".to_string(),
            accent_warning: "#FBBF24".to_string(),
            accent_danger: "#FB7185".to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct RawI18n {
    language: String,
    locales_dir: String,
}

impl Default for RawI18n {
    fn default() -> Self {
        Self {
            language: "auto".to_string(),
            locales_dir: "./locales".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg: D2D1_COLOR_F,
    pub surface: D2D1_COLOR_F,
    pub surface_hi: D2D1_COLOR_F,
    pub dock: D2D1_COLOR_F,
    pub accent_primary: D2D1_COLOR_F,
    pub accent_secondary: D2D1_COLOR_F,
    pub accent_tertiary: D2D1_COLOR_F,
    pub accent_success: D2D1_COLOR_F,
    pub accent_warning: D2D1_COLOR_F,
    pub accent_danger: D2D1_COLOR_F,
}

#[derive(Debug, Clone)]
pub struct ThemeConfig {
    pub hero_path: Option<PathBuf>,
    pub logo_path: Option<PathBuf>,
    pub icon_path: Option<PathBuf>,
    pub palette: ThemePalette,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub root: PathBuf,
    pub app_id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub saves_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub state_file: PathBuf,
    pub rclone_exe: PathBuf,
    pub vault_dir: PathBuf,
    pub dpapi_entropy: String,
    pub base_remote_prefix: String,
    pub remote_prefix: String,
    pub profiles_enabled: bool,
    pub profiles_dir: PathBuf,
    pub active_profile_file: PathBuf,
    pub default_profile_id: String,
    pub configured_profiles: Vec<ProfileEntry>,
    pub active_profile_id: String,
    pub active_profile_name: String,
    pub active_profile_color: String,
    pub device_name: String,
    pub cloud_sync_enabled: bool,
    pub max_cloud_snapshots: usize,
    pub auto_launch_secs: f32,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    pub env_vars: BTreeMap<String, String>,
    pub required_files: Vec<PathBuf>,
    pub log_file: Option<PathBuf>,
    pub previous_log_file: Option<PathBuf>,
    pub hide_console: bool,
    pub pass_extra_args: bool,
    pub extra_args: Vec<String>,
    pub theme: ThemeConfig,
    pub language: String,
    pub locales_dir: PathBuf,
}

pub fn parse_hex_color(s: &str, alpha: f32, fallback: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let h = s.trim().trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return D2D1_COLOR_F {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: alpha,
            };
        }
    }
    fallback
}

fn expand_vars(s: &str, root: &Path, env_map: &BTreeMap<String, String>) -> String {
    let mut out = s.replace("{root}", &root.to_string_lossy());
    // Expand %LOCALAPPDATA% / %APPDATA% / %USERPROFILE%
    for var in ["LOCALAPPDATA", "APPDATA", "USERPROFILE"] {
        let token = format!("%{var}%");
        if out.contains(&token) {
            if let Ok(val) = std::env::var(var) {
                out = out.replace(&token, &val);
            }
        }
    }
    // Expand {env:KEY} or {env:KEY|default}
    while let Some(start) = out.find("{env:") {
        let Some(end_rel) = out[start..].find('}') else { break };
        let end = start + end_rel;
        let inner = &out[start + 5..end];
        let (key, default_val) = match inner.split_once('|') {
            Some((k, d)) => (k.trim(), d),
            None => (inner.trim(), ""),
        };
        let replacement = env_map
            .get(key)
            .cloned()
            .or_else(|| std::env::var(key).ok())
            .unwrap_or_else(|| default_val.to_string());
        out.replace_range(start..=end, &replacement);
    }
    out
}

fn resolve_path(root: &Path, raw: &str, env_map: &BTreeMap<String, String>) -> PathBuf {
    let expanded = expand_vars(raw.trim(), root, env_map);
    let p = PathBuf::from(expanded);
    if p.is_absolute() { p } else { root.join(p) }
}

fn parse_env_file(path: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(raw) = fs::read_to_string(path) else { return map };
    for line in raw.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), val.to_string());
            }
        }
    }
    map
}

impl AppConfig {
    pub fn load(config_override: Option<PathBuf>, extra_args: Vec<String>) -> Result<Self, String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate executable path: {e}"))?;
        let root = exe
            .parent()
            .ok_or_else(|| "Invalid executable directory".to_string())?
            .to_path_buf();
        let _ = std::env::set_current_dir(&root);

        let cfg_path = config_override.unwrap_or_else(|| root.join("savedock.json"));
        let raw: RawConfig = if cfg_path.is_file() {
            let txt = fs::read_to_string(&cfg_path)
                .map_err(|e| format!("Failed to read {}: {e}", cfg_path.display()))?;
            serde_json::from_str(txt.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("Invalid JSON in {}: {e}", cfg_path.display()))?
        } else {
            RawConfig::default()
        };

        // Load optional .env file first so {env:...} expansions can reference it
        let mut env_vars = BTreeMap::new();
        if !raw.launch.env_file.trim().is_empty() {
            let env_path = resolve_path(&root, &raw.launch.env_file, &env_vars);
            for (k, v) in parse_env_file(&env_path) {
                env_vars.insert(k, v);
            }
        }
        for (k, v) in &raw.launch.env {
            let expanded = expand_vars(v, &root, &env_vars);
            env_vars.insert(k.clone(), expanded);
        }
        for (k, v) in &raw.launch.path_env {
            let p = resolve_path(&root, v, &env_vars);
            env_vars.insert(k.clone(), p.to_string_lossy().into_owned());
        }

        // Allow env-file overrides for cloud sync / device name / snapshot limit
        let mut cloud_sync_enabled = raw.app.cloud_sync;
        let mut max_cloud_snapshots = raw.app.max_snapshots.clamp(5, 100);
        let mut device_name = raw.app.device_name.trim().to_string();

        if let Some(v) = env_vars.remove("SAVEDOCK_CLOUD_SYNC") {
            cloud_sync_enabled = !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no");
        }
        if let Some(v) = env_vars.remove("SAVEDOCK_DEVICE_NAME") {
            if !v.trim().is_empty() {
                device_name = v.trim().to_string();
            }
        }
        if let Some(v) = env_vars.remove("SAVEDOCK_MAX_SNAPSHOTS") {
            if let Ok(n) = v.parse::<usize>() {
                max_cloud_snapshots = n.clamp(5, 100);
            }
        }

        if device_name.is_empty() {
            device_name = std::env::var("COMPUTERNAME")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "PC".to_string());
        }
        let device_name: String = device_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_uppercase() } else { '-' })
            .take(24)
            .collect();
        let device_name = if device_name.is_empty() { "PC".to_string() } else { device_name };

        let saves_dir = resolve_path(&root, &raw.app.saves_dir, &env_vars);
        let backup_dir = resolve_path(&root, &raw.app.backup_dir, &env_vars);
        let logs_dir = resolve_path(&root, &raw.app.logs_dir, &env_vars);
        let state_file = resolve_path(&root, &raw.app.state_file, &env_vars);
        let rclone_exe = resolve_path(&root, &raw.app.rclone_path, &env_vars);

        for d in [&saves_dir, &backup_dir, &logs_dir] {
            let _ = fs::create_dir_all(d);
        }

        let vault_dir = if !raw.app.vault_dir.trim().is_empty() {
            resolve_path(&root, &raw.app.vault_dir, &env_vars)
        } else {
            let local_app = std::env::var_os("LOCALAPPDATA")
                .ok_or_else(|| "LOCALAPPDATA environment variable is missing".to_string())?;
            PathBuf::from(local_app).join("SaveDock").join("vault")
        };

        let app_id: String = raw
            .app
            .id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' })
            .take(40)
            .collect();
        let app_id = if app_id.is_empty() { "default".to_string() } else { app_id };

        let remote_prefix = match raw.app.remote_prefix {
            Some(p) => p.trim().trim_matches('/').to_string(),
            None => app_id.clone(),
        };

        let executable = if raw.launch.executable.trim().is_empty() {
            PathBuf::new()
        } else {
            resolve_path(&root, &raw.launch.executable, &env_vars)
        };
        let args: Vec<String> = raw
            .launch
            .args
            .iter()
            .map(|a| expand_vars(a, &root, &env_vars))
            .collect();
        let working_dir = resolve_path(&root, &raw.launch.working_dir, &env_vars);
        let required_files: Vec<PathBuf> = raw
            .launch
            .required_files
            .iter()
            .map(|f| resolve_path(&root, f, &env_vars))
            .collect();

        let log_file = (!raw.launch.log_file.trim().is_empty())
            .then(|| resolve_path(&root, &raw.launch.log_file, &env_vars));
        let previous_log_file = (!raw.launch.previous_log_file.trim().is_empty())
            .then(|| resolve_path(&root, &raw.launch.previous_log_file, &env_vars));

        // Optional runtime theme assets (fallback to built-in procedural theme & free icon when absent)
        let theme_dir = resolve_path(&root, &raw.theme.dir, &env_vars);
        let resolve_theme_file = |name: &str| -> Option<PathBuf> {
            if name.trim().is_empty() {
                return None;
            }
            let p = PathBuf::from(expand_vars(name.trim(), &root, &env_vars));
            let full = if p.is_absolute() { p } else { theme_dir.join(p) };
            full.is_file().then_some(full)
        };

        let hero_path = resolve_theme_file(&raw.theme.hero);
        let logo_path = resolve_theme_file(&raw.theme.logo);
        let icon_path = resolve_theme_file(&raw.theme.icon);

        let pal = &raw.theme.palette;
        let palette = ThemePalette {
            bg: parse_hex_color(&pal.bg, 1.0, D2D1_COLOR_F { r: 0.051, g: 0.031, b: 0.086, a: 1.0 }),
            surface: parse_hex_color(&pal.surface, 0.92, D2D1_COLOR_F { r: 0.09, g: 0.059, b: 0.149, a: 0.92 }),
            surface_hi: parse_hex_color(&pal.surface_hi, 0.96, D2D1_COLOR_F { r: 0.133, g: 0.086, b: 0.22, a: 0.96 }),
            dock: parse_hex_color(&pal.dock, 0.97, D2D1_COLOR_F { r: 0.067, g: 0.039, b: 0.114, a: 0.97 }),
            accent_primary: parse_hex_color(&pal.accent_primary, 1.0, D2D1_COLOR_F { r: 0.91, g: 0.278, b: 0.592, a: 1.0 }),
            accent_secondary: parse_hex_color(&pal.accent_secondary, 1.0, D2D1_COLOR_F { r: 1.0, g: 0.541, b: 0.357, a: 1.0 }),
            accent_tertiary: parse_hex_color(&pal.accent_tertiary, 1.0, D2D1_COLOR_F { r: 0.424, g: 0.361, b: 0.906, a: 1.0 }),
            accent_success: parse_hex_color(&pal.accent_success, 1.0, D2D1_COLOR_F { r: 0.369, g: 0.918, b: 0.831, a: 1.0 }),
            accent_warning: parse_hex_color(&pal.accent_warning, 1.0, D2D1_COLOR_F { r: 0.984, g: 0.749, b: 0.141, a: 1.0 }),
            accent_danger: parse_hex_color(&pal.accent_danger, 1.0, D2D1_COLOR_F { r: 0.984, g: 0.443, b: 0.522, a: 1.0 }),
        };

        let badge = expand_vars(&raw.app.badge, &root, &env_vars).to_ascii_uppercase();
        let subtitle = expand_vars(&raw.app.subtitle, &root, &env_vars);
        let locales_dir = resolve_path(&root, &raw.i18n.locales_dir, &env_vars);
        let profiles_dir = resolve_path(&root, &raw.profiles.dir, &env_vars);
        let active_profile_file = resolve_path(&root, &raw.profiles.active_file, &env_vars);

        let mut configured_profiles: Vec<ProfileEntry> = Vec::new();
        for (i, item) in raw.profiles.list.iter().enumerate() {
            let id = profiles::sanitize_profile_id(if item.id.trim().is_empty() {
                &item.name
            } else {
                &item.id
            });
            let name = if item.name.trim().is_empty() {
                id.clone()
            } else {
                item.name.trim().to_string()
            };
            let color = if item.color.trim().is_empty() {
                profiles::DEFAULT_PROFILE_COLORS[i % profiles::DEFAULT_PROFILE_COLORS.len()].to_string()
            } else {
                item.color.trim().to_string()
            };
            configured_profiles.push(ProfileEntry {
                id,
                name,
                description: item.description.trim().to_string(),
                color,
                remote_prefix: item.remote_prefix.clone(),
                created_utc: 0,
                builtin: true,
            });
        }
        let default_profile_id = configured_profiles
            .first()
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "main".to_string());

        let mut cfg = Self {
            root,
            app_id,
            title: raw.app.title,
            subtitle,
            badge,
            saves_dir,
            backup_dir,
            logs_dir,
            state_file,
            rclone_exe,
            vault_dir,
            dpapi_entropy: raw.app.dpapi_entropy,
            base_remote_prefix: remote_prefix.clone(),
            remote_prefix,
            profiles_enabled: raw.profiles.enabled,
            profiles_dir,
            active_profile_file,
            default_profile_id: default_profile_id.clone(),
            configured_profiles,
            active_profile_id: default_profile_id,
            active_profile_name: "Main".to_string(),
            active_profile_color: profiles::DEFAULT_PROFILE_COLORS[0].to_string(),
            device_name,
            cloud_sync_enabled,
            max_cloud_snapshots,
            auto_launch_secs: raw.app.auto_launch_secs.clamp(0.5, 15.0),
            executable,
            args,
            working_dir,
            env_vars,
            required_files,
            log_file,
            previous_log_file,
            hide_console: raw.launch.hide_console,
            pass_extra_args: raw.launch.pass_extra_args,
            extra_args,
            theme: ThemeConfig {
                hero_path,
                logo_path,
                icon_path,
                palette,
            },
            language: raw.i18n.language,
            locales_dir,
        };
        profiles::init_active_profile(&mut cfg);
        Ok(cfg)
    }

    pub fn validate_target(&self) -> Result<(), String> {
        if self.executable.as_os_str().is_empty() || !self.executable.is_file() {
            return Err(format!(
                "Target executable not found: {}\nCheck launch.executable in savedock.json.",
                self.executable.display()
            ));
        }
        for req in &self.required_files {
            if !req.exists() {
                return Err(format!("Required file not found: {}", req.display()));
            }
        }
        Ok(())
    }

    pub fn spawn_target(&self) -> Result<Child, String> {
        self.validate_target()?;

        let mut cmd = Command::new(&self.executable);
        cmd.current_dir(&self.working_dir);
        for a in &self.args {
            cmd.arg(a);
        }
        if self.pass_extra_args {
            for a in &self.extra_args {
                cmd.arg(a);
            }
        }
        for (k, v) in &self.env_vars {
            cmd.env(k, v);
        }

        if let Some(ref log_latest) = self.log_file {
            ensure_parent(log_latest)?;
            if let Some(ref log_prev) = self.previous_log_file {
                if log_latest.exists() {
                    let _ = fs::remove_file(log_prev);
                    let _ = fs::rename(log_latest, log_prev);
                }
            }
            let log_out = File::create(log_latest)
                .map_err(|e| format!("Failed to open log file {}: {e}", log_latest.display()))?;
            let log_err = log_out
                .try_clone()
                .map_err(|e| format!("Failed to clone log handle: {e}"))?;
            cmd.stdin(Stdio::null())
                .stdout(Stdio::from(log_out))
                .stderr(Stdio::from(log_err));
        }

        if self.hide_console {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        cmd.spawn()
            .map_err(|e| format!("Failed to launch {}: {e}", self.executable.display()))
    }

    pub fn log_sync_line(&self, msg: &str) {
        use std::io::Write;
        let path = self.logs_dir.join("cloud-sync.log");
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(f, "[{now}] {msg}");
        }
    }
}

pub fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| format!("Failed to create {}: {e}", p.display()))?;
    }
    Ok(())
}
