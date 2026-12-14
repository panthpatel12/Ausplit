// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-v6hfktmuaawk

pub mod backend;
#[cfg(windows)]
pub mod windows;

pub use backend::{
    match_device_by_name, normalize_process_name, AppTarget, AudioBackend, AudioDevice, AudioEvent,
    AudioSession, ConnectionType, DeviceState, DeviceVolume,
};
