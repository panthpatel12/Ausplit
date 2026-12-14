// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-tth3hr4p7xaa

pub mod app_state;
pub mod audio;
pub mod config;
pub mod error;
pub mod profiles;

pub use app_state::AppState;
pub use audio::{
    match_device_by_name, normalize_process_name, AppTarget, AudioBackend, AudioDevice, AudioEvent,
    AudioSession, ConnectionType, DeviceState, DeviceVolume,
};
pub use config::{default_config_path, load_config, save_config, AppConfig};
pub use error::{AusplitError, Result};
pub use profiles::rules::{AutoRule, RuleEngine};
pub use profiles::{Profile, ProfileEntry, ProfileManager};
