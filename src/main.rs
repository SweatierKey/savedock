#![windows_subsystem = "windows"]

mod archive;
mod config;
mod i18n;
mod input;
mod profiles;
mod sync;
mod ui;
mod vault;

use std::path::PathBuf;

use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
use windows::core::{HSTRING, PCWSTR};

use crate::config::AppConfig;
use crate::i18n::Strings;
use crate::ui::LauncherResult;
use crate::vault::Vault;

fn show_fatal(title: &str, msg: &str) {
    let wtitle = HSTRING::from(title);
    let wmsg = HSTRING::from(msg);
    unsafe {
        MessageBoxW(None, PCWSTR(wmsg.as_ptr()), PCWSTR(wtitle.as_ptr()), MB_ICONERROR);
    }
}

fn main() {
    let mut force_setup = false;
    let mut preview_mode = false;
    let mut disable_sync = false;
    let mut self_test = false;
    let mut config_override: Option<PathBuf> = None;
    let mut extra_args = Vec::new();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--setup-cloud" => force_setup = true,
            "--preview" => preview_mode = true,
            "--no-sync" => disable_sync = true,
            "--self-test" => self_test = true,
            "--config" => {
                if let Some(p) = args.next() {
                    config_override = Some(PathBuf::from(p));
                }
            }
            _ => extra_args.push(arg),
        }
    }

    let cfg = match AppConfig::load(config_override, extra_args) {
        Ok(c) => c,
        Err(e) => {
            show_fatal("SaveDock", &e);
            std::process::exit(1);
        }
    };

    let vault = match Vault::new(cfg.vault_dir.clone(), &cfg.dpapi_entropy) {
        Ok(v) => v,
        Err(e) => {
            show_fatal(&cfg.title, &e);
            std::process::exit(3);
        }
    };

    if self_test {
        let mut report = String::new();
        let i18n_check = Strings::load(&cfg.language, &cfg.locales_dir);
        let prof_count = profiles::merged_profiles(&cfg, &[]).len();
        report.push_str(&format!(
            "APP_ID={}\nDEVICE={}\nREMOTE_PREFIX={}\nPROFILE={} ({})\nPROFILES_COUNT={}\nI18N_OK: active={}\n",
            cfg.app_id,
            cfg.device_name,
            cfg.remote_prefix,
            cfg.active_profile_id,
            cfg.active_profile_name,
            prof_count,
            i18n_check.badge_active
        ));
        match vault.self_test_dpapi() {
            Ok(()) => report.push_str("DPAPI_OK\n"),
            Err(e) => {
                report.push_str(&format!("DPAPI_ERR: {e}\n"));
                let _ = std::fs::write(cfg.logs_dir.join("self-test.txt"), &report);
                std::process::exit(11);
            }
        }
        match archive::scan_saves(&cfg.saves_dir) {
            Ok(s) => report.push_str(&format!(
                "SAVES_OK: files={} bytes={} blake3={}\n",
                s.file_count, s.total_bytes, s.blake3
            )),
            Err(e) => {
                report.push_str(&format!("SAVES_ERR: {e}\n"));
                let _ = std::fs::write(cfg.logs_dir.join("self-test.txt"), &report);
                std::process::exit(12);
            }
        }
        let _ = std::fs::write(cfg.logs_dir.join("self-test.txt"), &report);
        std::process::exit(0);
    }

    if !preview_mode {
        if let Err(e) = cfg.validate_target() {
            show_fatal(&cfg.title, &e);
            std::process::exit(2);
        }
    }

    if !preview_mode && (disable_sync || !cfg.cloud_sync_enabled) {
        match cfg.spawn_target() {
            Ok(mut child) => {
                let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
                std::process::exit(code);
            }
            Err(e) => {
                show_fatal(&cfg.title, &e);
                std::process::exit(4);
            }
        }
    }

    let strings = Strings::load(&cfg.language, &cfg.locales_dir);
    let pre = match ui::run_prelaunch_ui(cfg.clone(), strings.clone(), vault.clone(), force_setup, preview_mode) {
        Ok(r) => r,
        Err(e) => {
            cfg.log_sync_line(&format!("UI ERROR: {e}"));
            show_fatal(&cfg.title, &format!("Launcher UI error:\n{e}"));
            std::process::exit(5);
        }
    };

    if preview_mode {
        std::process::exit(0);
    }

    let LauncherResult::LaunchTarget {
        active_cfg,
        prelaunch_blake3,
        history,
        cloud_active,
    } = pre
    else {
        std::process::exit(0);
    };

    // Direct2D window & GPU resources are completely released before target launches (0 MB VRAM).
    let mut child = match active_cfg.spawn_target() {
        Ok(c) => c,
        Err(e) => {
            show_fatal(&active_cfg.title, &e);
            std::process::exit(4);
        }
    };

    let exit_code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);

    // Post-session cloud upload: uses `active_cfg` so saves always upload to the active profile!
    if cloud_active {
        if let Ok(post_stats) = archive::scan_saves(&active_cfg.saves_dir) {
            if post_stats.file_count > 0 && post_stats.blake3 != prelaunch_blake3 {
                let _ = ui::run_postgame_upload_ui(active_cfg, strings, vault, history);
            }
        }
    }

    std::process::exit(exit_code);
}
