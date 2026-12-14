// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-2hhqvkmghxxu

use crossbeam_channel::Receiver;
use serde::{Deserialize, Serialize};

use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceState {
    Active,
    Disabled,
    NotPresent,
    Unplugged,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionType {
    Bluetooth,
    Wired,
    Virtual,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub state: DeviceState,
    pub connection_type: ConnectionType,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DeviceVolume {
    pub volume: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioSession {
    pub session_id: String,
    pub pid: u32,
    pub process_name: String,
    pub exe_path: Option<String>,
    pub display_name: String,
    pub volume: f32,
    pub muted: bool,
    pub device_id: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTarget {
    Pid(u32),
    ProcessName(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AudioEvent {
    DeviceAdded(AudioDevice),
    DeviceRemoved(String),
    DefaultChanged(String),
    SessionStarted(AudioSession),
    SessionEnded {
        session_id: String,
        pid: u32,
    },
    VolumeChanged {
        session_id: String,
        pid: u32,
        volume: f32,
        muted: bool,
    },
}

pub trait AudioBackend: Send + Sync {
    fn list_output_devices(&self) -> Result<Vec<AudioDevice>>;
    fn list_audio_sessions(&self) -> Result<Vec<AudioSession>>;
    fn set_app_output_device(&self, target: &AppTarget, device_id: &str) -> Result<()>;
    fn reset_app_to_default(&self, target: &AppTarget) -> Result<()>;
    fn get_app_output_device(&self, _target: &AppTarget) -> Result<Option<String>> {
        Ok(None)
    }
    fn set_app_volume(&self, target: &AppTarget, volume: f32) -> Result<()>;
    fn set_app_mute(&self, target: &AppTarget, muted: bool) -> Result<()>;
    fn get_app_peak_level(&self, target: &AppTarget) -> Result<f32>;
    fn get_device_volume(&self, device_id: &str) -> Result<DeviceVolume>;
    fn set_device_volume(&self, device_id: &str, volume: f32) -> Result<()>;
    fn set_device_mute(&self, device_id: &str, muted: bool) -> Result<()>;
    fn subscribe(&self) -> Result<Receiver<AudioEvent>>;
}

/// Normalize a process name for case-insensitive matching (strips optional `.exe` suffix).
pub fn normalize_process_name(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

/// Match a device by name: exact case-insensitive match first, then unique substring match.
pub fn match_device_by_name<'a>(
    devices: &'a [AudioDevice],
    query: &str,
) -> Option<&'a AudioDevice> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }

    if let Some(exact) = devices.iter().find(|d| d.name.to_ascii_lowercase() == q) {
        return Some(exact);
    }

    let mut matches = devices
        .iter()
        .filter(|d| d.name.to_ascii_lowercase().contains(&q));
    let first = matches.next()?;
    if matches.next().is_some() {
        // Prefer an active device if multiple match, otherwise return the first match.
        return devices
            .iter()
            .find(|d| d.state == DeviceState::Active && d.name.to_ascii_lowercase().contains(&q))
            .or(Some(first));
    }
    Some(first)
}
