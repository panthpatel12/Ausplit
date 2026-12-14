// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-r22mgdav9czr

pub mod devices;
pub mod events;
pub mod routing;
pub mod sessions;
pub mod volume;

use std::collections::BTreeSet;
use std::sync::Mutex;

use crossbeam_channel::Receiver;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use crate::audio::backend::{
    normalize_process_name, AppTarget, AudioBackend, AudioDevice, AudioEvent, AudioSession,
    DeviceVolume,
};
use crate::error::{AusplitError, Result};

/// RAII guard for COM initialization on the current thread.
pub(crate) struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    pub(crate) fn new() -> Result<Self> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            if hr.is_ok() {
                Ok(Self {
                    should_uninit: true,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                // Thread already initialized COM in another apartment model (e.g. STA).
                Ok(Self {
                    should_uninit: false,
                })
            } else {
                Err(AusplitError::ComError(format!(
                    "CoInitializeEx failed: {hr:?}"
                )))
            }
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub(crate) fn map_win_err(context: &str, err: &windows::core::Error) -> AusplitError {
    AusplitError::ComError(format!("{context}: {} ({:?})", err.message(), err.code()))
}

pub struct WindowsAudioBackend {
    _com_guard: ComGuard,
    watcher: Mutex<Option<events::EventWatcher>>,
}

impl WindowsAudioBackend {
    pub fn new() -> Result<Self> {
        let _com_guard = ComGuard::new()?;
        Ok(Self {
            _com_guard,
            watcher: Mutex::new(None),
        })
    }

    fn resolve_target_pids(&self, target: &AppTarget) -> Result<Vec<u32>> {
        match target {
            AppTarget::Pid(pid) => Ok(vec![*pid]),
            AppTarget::ProcessName(name) => {
                let needle = normalize_process_name(name);
                let sessions = sessions::list_audio_sessions()?;
                let pids: BTreeSet<u32> = sessions
                    .into_iter()
                    .filter(|s| normalize_process_name(&s.process_name) == needle)
                    .map(|s| s.pid)
                    .collect();
                if pids.is_empty() {
                    return Err(AusplitError::SessionNotFound(name.clone()));
                }
                Ok(pids.into_iter().collect())
            }
        }
    }
}

impl AudioBackend for WindowsAudioBackend {
    fn list_output_devices(&self) -> Result<Vec<AudioDevice>> {
        let _guard = ComGuard::new()?;
        devices::list_output_devices()
    }

    fn list_audio_sessions(&self) -> Result<Vec<AudioSession>> {
        let _guard = ComGuard::new()?;
        sessions::list_audio_sessions()
    }

    fn set_app_output_device(&self, target: &AppTarget, device_id: &str) -> Result<()> {
        let _guard = ComGuard::new()?;
        let devs = devices::list_output_devices()?;
        if !devs.iter().any(|d| d.id == device_id) {
            return Err(AusplitError::DeviceNotFound(device_id.to_string()));
        }
        let pids = self.resolve_target_pids(target)?;
        for pid in pids {
            routing::set_process_output_device(pid, device_id)?;
        }
        Ok(())
    }

    fn reset_app_to_default(&self, target: &AppTarget) -> Result<()> {
        let _guard = ComGuard::new()?;
        let pids = self.resolve_target_pids(target)?;
        for pid in pids {
            routing::reset_process_to_default(pid)?;
        }
        Ok(())
    }

    fn get_app_output_device(&self, target: &AppTarget) -> Result<Option<String>> {
        let _guard = ComGuard::new()?;
        let pids = self.resolve_target_pids(target)?;
        for pid in pids {
            if pid == 0 {
                continue;
            }
            if let Some(id) = routing::get_process_output_device(pid)? {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    fn set_app_volume(&self, target: &AppTarget, volume: f32) -> Result<()> {
        let _guard = ComGuard::new()?;
        volume::set_app_volume(target, volume)
    }

    fn set_app_mute(&self, target: &AppTarget, muted: bool) -> Result<()> {
        let _guard = ComGuard::new()?;
        volume::set_app_mute(target, muted)
    }

    fn get_app_peak_level(&self, target: &AppTarget) -> Result<f32> {
        let _guard = ComGuard::new()?;
        volume::get_app_peak_level(target)
    }

    fn get_device_volume(&self, device_id: &str) -> Result<DeviceVolume> {
        let _guard = ComGuard::new()?;
        volume::get_device_volume(device_id)
    }

    fn set_device_volume(&self, device_id: &str, volume: f32) -> Result<()> {
        let _guard = ComGuard::new()?;
        volume::set_device_volume(device_id, volume)
    }

    fn set_device_mute(&self, device_id: &str, muted: bool) -> Result<()> {
        let _guard = ComGuard::new()?;
        volume::set_device_mute(device_id, muted)
    }

    fn subscribe(&self) -> Result<Receiver<AudioEvent>> {
        let _guard = ComGuard::new()?;
        let mut guard = self
            .watcher
            .lock()
            .map_err(|_| AusplitError::ComError("event watcher mutex poisoned".to_string()))?;
        if guard.is_none() {
            *guard = Some(events::EventWatcher::new()?);
        }
        guard
            .as_ref()
            .map(|w| w.subscribe())
            .ok_or_else(|| AusplitError::ComError("failed to initialize event watcher".to_string()))
    }
}
