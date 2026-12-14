// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-ey9rjks666ju

use std::fs;
use std::path::{Path, PathBuf};

use log::warn;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentPreset {
    Cyan,
    Purple,
    Green,
    Orange,
}

impl AccentPreset {
    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Purple,
            2 => Self::Green,
            3 => Self::Orange,
            _ => Self::Cyan,
        }
    }

    pub fn to_index(self) -> i32 {
        match self {
            Self::Cyan => 0,
            Self::Purple => 1,
            Self::Green => 2,
            Self::Orange => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    pub accent: AccentPreset,
    pub start_with_windows: bool,
    pub minimize_to_tray: bool,
    pub show_level_meters: bool,
    pub restore_on_exit: bool,
    pub hotkey_mute_music: String,
    pub hotkey_next_profile: String,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            accent: AccentPreset::Cyan,
            start_with_windows: false,
            minimize_to_tray: true,
            show_level_meters: true,
            restore_on_exit: true,
            hotkey_mute_music: "Ctrl + Alt + M".to_string(),
            hotkey_next_profile: "Ctrl + Alt + P".to_string(),
        }
    }
}

pub fn default_ui_settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Ausplit").join("ui-settings.json")
}

/// Loads `ui-settings.json`. If the file is missing, returns defaults.
/// If the JSON is corrupt, copies it to `.bak` and falls back to defaults without crashing.
pub fn load_ui_settings(path: &Path) -> UiSettings {
    if !path.exists() {
        return UiSettings::default();
    }
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            warn!("Failed to read {}: {e}; using defaults", path.display());
            return UiSettings::default();
        }
    };

    match serde_json::from_str::<UiSettings>(&raw) {
        Ok(s) => s,
        Err(e) => {
            warn!(
                "Corrupt UI settings in {}: {e}; backing up to .bak and using defaults",
                path.display()
            );
            let bak = path.with_extension("json.bak");
            let _ = fs::copy(path, bak);
            UiSettings::default()
        }
    }
}

/// Atomically writes `ui-settings.json` (temp file + rename).
pub fn save_ui_settings(path: &Path, settings: &UiSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize UI settings: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("Failed to write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("Failed to rename {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{load_ui_settings, save_ui_settings, AccentPreset, UiSettings};
    use std::fs;

    #[test]
    fn corrupt_settings_creates_bak_and_returns_defaults() {
        let dir = std::env::temp_dir().join("ausplit_ui_settings_test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("ui-settings.json");
        let bak = dir.join("ui-settings.json.bak");
        let _ = fs::remove_file(&bak);

        fs::write(&path, "{ invalid json !!!").expect("write");
        let loaded = load_ui_settings(&path);
        assert_eq!(loaded, UiSettings::default());
        assert!(bak.exists());

        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(&bak);
    }

    #[test]
    fn atomic_save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join("ausplit_ui_settings_roundtrip");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("ui-settings.json");

        let s = UiSettings {
            accent: AccentPreset::Purple,
            start_with_windows: false,
            minimize_to_tray: false,
            show_level_meters: false,
            restore_on_exit: false,
            hotkey_mute_music: "Ctrl + Shift + M".into(),
            hotkey_next_profile: "Ctrl + Alt + N".into(),
        };
        save_ui_settings(&path, &s).expect("save");
        let loaded = load_ui_settings(&path);
        assert_eq!(loaded, s);

        let _ = fs::remove_file(&path);
    }
}
