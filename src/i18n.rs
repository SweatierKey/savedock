use std::fs;
use std::path::Path;

use serde::Deserialize;
use windows::Win32::Globalization::GetUserDefaultUILanguage;

static BUILTIN_EN: &str = include_str!("../locales/en.json");
static BUILTIN_IT: &str = include_str!("../locales/it.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Strings {
    pub pill_connected: String,
    pub pill_syncing: String,
    pub pill_conflict: String,
    pub pill_offline: String,
    pub pill_unlinked: String,
    pub device_prefix: String,
    pub security_footer: String,
    pub busy_sync_title: String,
    pub busy_sync_sub: String,
    pub busy_auth_title: String,
    pub busy_auth_sub: String,
    pub busy_restore_title: String,
    pub busy_restore_sub: String,
    pub busy_upload_title: String,
    pub busy_upload_sub: String,
    pub busy_resolve_local_title: String,
    pub busy_resolve_local_sub: String,
    pub ready_synced: String,
    pub ready_linked: String,
    pub ready_downloaded: String,
    pub ready_initial_upload: String,
    pub ready_offline_uploaded: String,
    pub ready_restored: String,
    pub badge_synced: String,
    pub badge_linked: String,
    pub badge_downloaded: String,
    pub badge_initial: String,
    pub badge_uploaded: String,
    pub badge_rollback: String,
    pub col_last_save: String,
    pub col_local_integrity: String,
    pub col_cloud_history: String,
    pub origin_prefix: String,
    pub none: String,
    pub files_word: String,
    pub snapshots_of: String,
    pub hint_press_timeline_gp: String,
    pub hint_press_timeline_kb: String,
    pub countdown_paused: String,
    pub countdown_active: String,
    pub timeline_header: String,
    pub timeline_backup_note: String,
    pub timeline_empty: String,
    pub badge_active: String,
    pub conflict_title: String,
    pub conflict_sub: String,
    pub conflict_cloud_tag: String,
    pub conflict_cloud_title: String,
    pub conflict_local_tag: String,
    pub conflict_local_title: String,
    pub conflict_selected: String,
    pub conflict_date_device: String,
    pub setup_title: String,
    pub setup_found_local: String,
    pub setup_pill_cached: String,
    pub setup_pill_waiting: String,
    pub setup_row1_title: String,
    pub setup_row1_desc: String,
    pub setup_row2_title: String,
    pub setup_row2_desc: String,
    pub setup_row3_ready_title: String,
    pub setup_row3_auto_title: String,
    pub setup_row3_json_desc: String,
    pub setup_row3_cached_desc: String,
    pub setup_row3_wait_desc: String,
    pub error_post_hint: String,
    pub error_auth_hint: String,
    pub error_offline_hint: String,
    pub upload_done_title: String,
    pub upload_done_sub: String,
    pub dock_hint_timeline_gp: String,
    pub dock_hint_timeline_kb: String,
    pub dock_hint_conflict: String,
    pub dock_hint_gp: String,
    pub dock_hint_kb: String,
    pub btn_cancel: String,
    pub btn_exit: String,
    pub btn_back: String,
    pub btn_back_conflict: String,
    pub btn_history_count: String,
    pub btn_history: String,
    pub btn_launch_now: String,
    pub btn_restore_only: String,
    pub btn_restore_launch: String,
    pub btn_launch_this: String,
    pub btn_confirm_cloud: String,
    pub btn_confirm_local: String,
    pub btn_skip_offline: String,
    pub btn_open_gcloud: String,
    pub btn_sign_in: String,
    pub btn_sign_in_personal: String,
    pub btn_close_local_safe: String,
    pub btn_launch_offline: String,
    pub btn_relink_google: String,
    pub btn_retry_upload: String,
    pub btn_retry_sync: String,
    pub btn_close: String,
    pub modal_exit_title: String,
    pub modal_exit_upload: String,
    pub modal_exit_busy: String,
    pub modal_exit_default: String,
    pub modal_exit_yes: String,
    pub modal_restore_title: String,
    pub modal_restore_note: String,
    pub modal_restore_yes_launch: String,
    pub modal_restore_yes_only: String,
    pub profile_pill_prefix: String,
    pub btn_profiles: String,
    pub btn_profiles_count: String,
    pub btn_new_import: String,
    pub btn_edit_profile: String,
    pub btn_delete_profile: String,
    pub btn_use_profile: String,
    pub btn_launch_profile: String,
    pub profiles_header: String,
    pub profiles_backup_note: String,
    pub profile_cloud_only: String,
    pub profile_empty_slot: String,
    pub dock_hint_profiles_gp: String,
    pub dock_hint_profiles_kb: String,
    pub modal_switch_title: String,
    pub modal_switch_note: String,
    pub modal_switch_yes: String,
    pub modal_create_title: String,
    pub modal_create_sub: String,
    pub modal_create_zip: String,
    pub modal_create_folder: String,
    pub modal_create_empty: String,
    pub modal_name_title: String,
    pub modal_name_hint: String,
    pub modal_name_yes: String,
    pub modal_edit_title: String,
    pub modal_edit_yes: String,
    pub modal_delete_title: String,
    pub modal_delete_note: String,
    pub modal_delete_yes: String,
    pub busy_switch_title: String,
    pub busy_switch_sub: String,
    pub busy_import_title: String,
    pub busy_import_sub: String,
    pub dialog_pick_archive: String,
    pub dialog_pick_folder: String,
    pub time_today: String,
    pub time_yesterday: String,
    pub time_unknown: String,
    pub months: Vec<String>,
}

impl Default for Strings {
    fn default() -> Self {
        serde_json::from_str(BUILTIN_EN).expect("valid built-in en.json")
    }
}

impl Strings {
    pub fn detect_system_lang() -> String {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        let primary = lang_id & 0x03FF;
        match primary {
            0x10 => "it".to_string(),
            0x0C => "fr".to_string(),
            0x07 => "de".to_string(),
            0x0A => "es".to_string(),
            0x16 => "pt".to_string(),
            0x15 => "pl".to_string(),
            0x19 => "ru".to_string(),
            0x11 => "ja".to_string(),
            0x12 => "ko".to_string(),
            0x04 => "zh".to_string(),
            _ => "en".to_string(),
        }
    }

    fn from_json_with_en_fallback(raw: &str) -> Option<Self> {
        let mut base = serde_json::from_str::<serde_json::Value>(BUILTIN_EN).ok()?;
        let overlay = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}')).ok()?;
        if let (Some(base_obj), Some(over_obj)) = (base.as_object_mut(), overlay.as_object()) {
            for (k, v) in over_obj {
                base_obj.insert(k.clone(), v.clone());
            }
        }
        serde_json::from_value(base).ok()
    }

    pub fn load(lang_setting: &str, locales_dir: &Path) -> Self {
        let code = if lang_setting.trim().is_empty() || lang_setting.eq_ignore_ascii_case("auto") {
            Self::detect_system_lang()
        } else {
            lang_setting
                .trim()
                .split(['-', '_'])
                .next()
                .unwrap_or("en")
                .to_ascii_lowercase()
        };

        // 1. Try external override JSON in locales_dir/<code>.json (merged onto built-in en.json)
        let ext_path = locales_dir.join(format!("{code}.json"));
        if let Ok(raw) = fs::read_to_string(&ext_path) {
            if let Some(parsed) = Self::from_json_with_en_fallback(&raw) {
                return parsed;
            }
        }

        // 2. Built-in fallback
        match code.as_str() {
            "it" => Self::from_json_with_en_fallback(BUILTIN_IT).unwrap_or_default(),
            _ => Self::default(),
        }
    }

    pub fn fmt(template: &str, vars: &[(&str, &str)]) -> String {
        let mut out = template.to_string();
        for (k, v) in vars {
            let needle = format!("{{{k}}}");
            out = out.replace(&needle, v);
        }
        out
    }
}
