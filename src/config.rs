// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-24dcesxkdb28

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AusplitError, Result};
use crate::profiles::rules::AutoRule;
use crate::profiles::Profile;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppConfig {
    pub profiles: Vec<Profile>,
    pub rules: Vec<AutoRule>,
}

/// Returns `%APPDATA%\Ausplit\config.json` (or `./Ausplit/config.json` if `APPDATA` is unset).
pub fn default_config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Ausplit").join("config.json")
}

pub fn load_config(path: &Path) -> Result<AppConfig> {
    if !path.exists() {
        return Ok(AppConfig::default());
    }
    let contents = fs::read_to_string(path)
        .map_err(|e| AusplitError::ConfigIo(format!("failed to read {}: {e}", path.display())))?;
    serde_json::from_str(&contents)
        .map_err(|e| AusplitError::ConfigIo(format!("failed to parse {}: {e}", path.display())))
}

pub fn save_config(path: &Path, config: &AppConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            AusplitError::ConfigIo(format!("failed to create {}: {e}", parent.display()))
        })?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| AusplitError::ConfigIo(format!("failed to serialize config: {e}")))?;
    fs::write(path, json)
        .map_err(|e| AusplitError::ConfigIo(format!("failed to write {}: {e}", path.display())))
}
