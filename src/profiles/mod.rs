// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-me7ra9tnd6na

pub mod rules;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use log::warn;
use serde::{Deserialize, Serialize};

use crate::audio::{
    match_device_by_name, normalize_process_name, AppTarget, AudioBackend, DeviceState,
};
use crate::error::{AusplitError, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub process_name: String,
    pub device_name: String,
    pub device_id: Option<String>,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub entries: Vec<ProfileEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct ProfileManager {
    profiles: Vec<Profile>,
}

impl ProfileManager {
    /// Creates a `ProfileManager` seeded with default `Gaming`, `Streaming`, and `Chill` presets
    /// if the provided list is empty.
    pub fn new(mut profiles: Vec<Profile>) -> Self {
        for preset in ["Gaming", "Streaming", "Chill"] {
            if !profiles.iter().any(|p| p.name.eq_ignore_ascii_case(preset)) {
                profiles.push(Profile {
                    name: preset.to_string(),
                    entries: Vec::new(),
                });
            }
        }
        Self { profiles }
    }

    pub fn list_profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn get_profile(&self, name: &str) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
    }

    pub fn upsert_profile(&mut self, profile: Profile) {
        if let Some(existing) = self
            .profiles
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&profile.name))
        {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
    }

    pub fn remove_profile(&mut self, name: &str) -> bool {
        let len_before = self.profiles.len();
        self.profiles
            .retain(|p| !p.name.eq_ignore_ascii_case(name.trim()));
        self.profiles.len() != len_before
    }

    /// Captures all currently active/present audio sessions (excluding System Sounds `pid == 0`)
    /// into a named profile, recording each process's current device name, ID, volume, and mute.
    pub fn capture_current_as_profile(
        &mut self,
        name: &str,
        backend: &dyn AudioBackend,
    ) -> Result<Profile> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AusplitError::InvalidArgument(
                "profile name cannot be empty".to_string(),
            ));
        }

        let devices = backend.list_output_devices()?;
        let sessions = backend.list_audio_sessions()?;

        let mut by_proc: BTreeMap<String, ProfileEntry> = BTreeMap::new();
        for s in sessions {
            if s.pid == 0 {
                continue;
            }
            let key = normalize_process_name(&s.process_name);
            let device_name = devices
                .iter()
                .find(|d| d.id == s.device_id)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| s.device_id.clone());

            by_proc.entry(key).or_insert(ProfileEntry {
                process_name: s.process_name,
                device_name,
                device_id: Some(s.device_id),
                volume: Some(s.volume),
                muted: Some(s.muted),
            });
        }

        let profile = Profile {
            name: trimmed.to_string(),
            entries: by_proc.into_values().collect(),
        };
        self.upsert_profile(profile.clone());
        Ok(profile)
    }

    /// Applies a named profile. Devices are matched by name first (so Bluetooth reconnects with
    /// new endpoint IDs still resolve), falling back to stored `device_id`.
    /// If routing is unavailable on this OS build, volume and mute are still applied.
    pub fn apply_profile(&self, name: &str, backend: &dyn AudioBackend) -> Result<()> {
        let profile = self
            .get_profile(name)
            .ok_or_else(|| AusplitError::ProfileNotFound(name.to_string()))?;

        let devices = backend.list_output_devices()?;

        for entry in &profile.entries {
            let target = AppTarget::ProcessName(entry.process_name.clone());

            let matched_device = match_device_by_name(&devices, &entry.device_name).or_else(|| {
                entry.device_id.as_deref().and_then(|id| {
                    devices
                        .iter()
                        .find(|d| d.id == id && d.state == DeviceState::Active)
                })
            });

            if let Some(dev) = matched_device {
                match backend.set_app_output_device(&target, &dev.id) {
                    Ok(()) => {}
                    Err(AusplitError::RoutingUnavailable(msg)) => {
                        warn!(
                            "Routing unavailable while applying profile '{}' for {}: {msg}",
                            profile.name, entry.process_name
                        );
                    }
                    Err(AusplitError::SessionNotFound(_)) => {
                        warn!(
                            "Process '{}' has no active audio session while applying profile '{}'",
                            entry.process_name, profile.name
                        );
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            } else {
                warn!(
                    "Target device '{}' not found for '{}' in profile '{}'",
                    entry.device_name, entry.process_name, profile.name
                );
            }

            if let Some(vol) = entry.volume {
                if let Err(AusplitError::SessionNotFound(_)) = backend.set_app_volume(&target, vol)
                {
                    continue;
                }
            }
            if let Some(muted) = entry.muted {
                let _ = backend.set_app_mute(&target, muted);
            }
        }

        Ok(())
    }

    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                AusplitError::ConfigIo(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        let json = serde_json::to_string_pretty(&self.profiles)
            .map_err(|e| AusplitError::ConfigIo(format!("failed to serialize profiles: {e}")))?;
        fs::write(path, json)
            .map_err(|e| AusplitError::ConfigIo(format!("failed to write {}: {e}", path.display())))
    }

    pub fn load_from_file(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::new(Vec::new()));
        }
        let json = fs::read_to_string(path).map_err(|e| {
            AusplitError::ConfigIo(format!("failed to read {}: {e}", path.display()))
        })?;
        let profiles: Vec<Profile> = serde_json::from_str(&json)
            .map_err(|e| AusplitError::ConfigIo(format!("failed to parse profiles: {e}")))?;
        Ok(Self::new(profiles))
    }
}

// ausplit-canary: ausplit-we74q9pvdbpn
#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use crossbeam_channel::{unbounded, Receiver};

    use crate::audio::{
        normalize_process_name, AppTarget, AudioBackend, AudioDevice, AudioEvent, AudioSession,
        DeviceVolume,
    };
    use crate::error::{AusplitError, Result};

    #[derive(Default, Clone)]
    pub struct MockAudioBackend {
        pub devices: Arc<Mutex<Vec<AudioDevice>>>,
        pub sessions: Arc<Mutex<Vec<AudioSession>>>,
        pub device_volumes: Arc<Mutex<HashMap<String, DeviceVolume>>>,
        pub routed_calls: Arc<Mutex<Vec<(String, String)>>>,
        pub volume_calls: Arc<Mutex<Vec<(String, f32)>>>,
        pub mute_calls: Arc<Mutex<Vec<(String, bool)>>>,
        pub routing_unavailable: bool,
    }

    impl AudioBackend for MockAudioBackend {
        fn list_output_devices(&self) -> Result<Vec<AudioDevice>> {
            Ok(self.devices.lock().map(|g| g.clone()).unwrap_or_default())
        }

        fn list_audio_sessions(&self) -> Result<Vec<AudioSession>> {
            Ok(self.sessions.lock().map(|g| g.clone()).unwrap_or_default())
        }

        fn set_app_output_device(&self, target: &AppTarget, device_id: &str) -> Result<()> {
            if self.routing_unavailable {
                return Err(AusplitError::RoutingUnavailable("mock unavailable".into()));
            }
            self.routed_calls
                .lock()
                .map(|mut g| g.push((format!("{target:?}"), device_id.to_string())))
                .map_err(|_| AusplitError::ComError("lock".into()))?;
            Ok(())
        }

        fn reset_app_to_default(&self, _target: &AppTarget) -> Result<()> {
            Ok(())
        }

        fn set_app_volume(&self, target: &AppTarget, volume: f32) -> Result<()> {
            self.volume_calls
                .lock()
                .map(|mut g| g.push((format!("{target:?}"), volume)))
                .map_err(|_| AusplitError::ComError("lock".into()))?;
            Ok(())
        }

        fn set_app_mute(&self, target: &AppTarget, muted: bool) -> Result<()> {
            self.mute_calls
                .lock()
                .map(|mut g| g.push((format!("{target:?}"), muted)))
                .map_err(|_| AusplitError::ComError("lock".into()))?;
            Ok(())
        }

        fn get_app_peak_level(&self, target: &AppTarget) -> Result<f32> {
            let sessions = self.list_audio_sessions()?;
            let found = sessions.iter().any(|s| match target {
                AppTarget::Pid(p) => s.pid == *p,
                AppTarget::ProcessName(n) => {
                    normalize_process_name(&s.process_name) == normalize_process_name(n)
                }
            });
            if found {
                Ok(0.42)
            } else {
                Err(AusplitError::SessionNotFound(format!("{target:?}")))
            }
        }

        fn get_device_volume(&self, device_id: &str) -> Result<DeviceVolume> {
            let devs = self.list_output_devices()?;
            if !devs.iter().any(|d| d.id == device_id) {
                return Err(AusplitError::DeviceNotFound(device_id.to_string()));
            }
            let map = self
                .device_volumes
                .lock()
                .map_err(|_| AusplitError::ComError("lock".into()))?;
            Ok(map.get(device_id).copied().unwrap_or(DeviceVolume {
                volume: 1.0,
                muted: false,
            }))
        }

        fn set_device_volume(&self, device_id: &str, volume: f32) -> Result<()> {
            let devs = self.list_output_devices()?;
            if !devs.iter().any(|d| d.id == device_id) {
                return Err(AusplitError::DeviceNotFound(device_id.to_string()));
            }
            let clamped = volume.clamp(0.0, 1.0);
            let mut map = self
                .device_volumes
                .lock()
                .map_err(|_| AusplitError::ComError("lock".into()))?;
            let entry = map.entry(device_id.to_string()).or_insert(DeviceVolume {
                volume: 1.0,
                muted: false,
            });
            entry.volume = clamped;
            Ok(())
        }

        fn set_device_mute(&self, device_id: &str, muted: bool) -> Result<()> {
            let devs = self.list_output_devices()?;
            if !devs.iter().any(|d| d.id == device_id) {
                return Err(AusplitError::DeviceNotFound(device_id.to_string()));
            }
            let mut map = self
                .device_volumes
                .lock()
                .map_err(|_| AusplitError::ComError("lock".into()))?;
            let entry = map.entry(device_id.to_string()).or_insert(DeviceVolume {
                volume: 1.0,
                muted: false,
            });
            entry.muted = muted;
            Ok(())
        }

        fn subscribe(&self) -> Result<Receiver<AudioEvent>> {
            let (_tx, rx) = unbounded();
            Ok(rx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::MockAudioBackend;
    use super::{Profile, ProfileEntry, ProfileManager};
    use crate::audio::{AudioDevice, AudioSession, ConnectionType, DeviceState};

    #[test]
    fn seeds_default_presets_and_applies_by_device_name_after_id_change() {
        let backend = MockAudioBackend::default();
        if let Ok(mut devs) = backend.devices.lock() {
            devs.push(AudioDevice {
                id: "new-bt-id-999".into(),
                name: "Bluetooth Speaker".into(),
                is_default: false,
                state: DeviceState::Active,
                connection_type: ConnectionType::Bluetooth,
            });
        }
        if let Ok(mut sess) = backend.sessions.lock() {
            sess.push(AudioSession {
                session_id: "s1".into(),
                pid: 1234,
                process_name: "chrome.exe".into(),
                exe_path: None,
                display_name: "Chrome".into(),
                volume: 0.8,
                muted: false,
                device_id: "old-id".into(),
                is_active: true,
            });
        }

        let mut mgr = ProfileManager::new(Vec::new());
        assert!(mgr.get_profile("Gaming").is_some());
        assert!(mgr.get_profile("Streaming").is_some());
        assert!(mgr.get_profile("Chill").is_some());

        mgr.upsert_profile(Profile {
            name: "Chill".into(),
            entries: vec![ProfileEntry {
                process_name: "chrome.exe".into(),
                device_name: "Bluetooth Speaker".into(),
                device_id: Some("old-bt-id-111".into()),
                volume: Some(0.5),
                muted: Some(false),
            }],
        });

        mgr.apply_profile("Chill", &backend).expect("apply ok");
        let routes = backend.routed_calls.lock().expect("lock");
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].1, "new-bt-id-999");

        let vols = backend.volume_calls.lock().expect("lock");
        assert_eq!(vols.len(), 1);
        assert!((vols[0].1 - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn captures_current_sessions_as_profile() {
        let backend = MockAudioBackend::default();
        if let Ok(mut devs) = backend.devices.lock() {
            devs.push(AudioDevice {
                id: "dev-1".into(),
                name: "Headphones".into(),
                is_default: true,
                state: DeviceState::Active,
                connection_type: ConnectionType::Wired,
            });
        }
        if let Ok(mut sess) = backend.sessions.lock() {
            sess.push(AudioSession {
                session_id: "s0".into(),
                pid: 0,
                process_name: "System Sounds".into(),
                exe_path: None,
                display_name: "System Sounds".into(),
                volume: 1.0,
                muted: false,
                device_id: "dev-1".into(),
                is_active: false,
            });
            sess.push(AudioSession {
                session_id: "s1".into(),
                pid: 42,
                process_name: "spotify.exe".into(),
                exe_path: None,
                display_name: "Spotify".into(),
                volume: 0.6,
                muted: true,
                device_id: "dev-1".into(),
                is_active: true,
            });
        }

        let mut mgr = ProfileManager::new(Vec::new());
        let saved = mgr
            .capture_current_as_profile("MyMix", &backend)
            .expect("capture ok");
        assert_eq!(saved.entries.len(), 1);
        assert_eq!(saved.entries[0].process_name, "spotify.exe");
        assert_eq!(saved.entries[0].device_name, "Headphones");
        assert_eq!(saved.entries[0].muted, Some(true));
    }

    #[test]
    fn continues_volume_and_mute_when_routing_unavailable() {
        let backend = MockAudioBackend {
            routing_unavailable: true,
            ..Default::default()
        };
        if let Ok(mut devs) = backend.devices.lock() {
            devs.push(AudioDevice {
                id: "dev-1".into(),
                name: "Speakers".into(),
                is_default: true,
                state: DeviceState::Active,
                connection_type: ConnectionType::Wired,
            });
        }

        let mut mgr = ProfileManager::new(Vec::new());
        mgr.upsert_profile(Profile {
            name: "Gaming".into(),
            entries: vec![ProfileEntry {
                process_name: "game.exe".into(),
                device_name: "Speakers".into(),
                device_id: None,
                volume: Some(0.9),
                muted: Some(false),
            }],
        });

        mgr.apply_profile("Gaming", &backend).expect("still ok");
        assert_eq!(backend.volume_calls.lock().expect("lock").len(), 1);
        assert_eq!(backend.mute_calls.lock().expect("lock").len(), 1);
    }

    #[test]
    fn remove_profile_removes_existing_and_returns_false_for_missing() {
        let mut mgr = ProfileManager::new(Vec::new());
        assert!(mgr.remove_profile("Gaming"));
        assert!(mgr.get_profile("Gaming").is_none());
        assert!(!mgr.remove_profile("DoesNotExist"));
    }

    #[test]
    fn device_volume_clamping_unknown_device_and_mute_toggle() {
        use crate::audio::AudioBackend;
        use crate::error::AusplitError;

        let backend = MockAudioBackend::default();
        if let Ok(mut devs) = backend.devices.lock() {
            devs.push(AudioDevice {
                id: "dev-1".into(),
                name: "Speakers".into(),
                is_default: true,
                state: DeviceState::Active,
                connection_type: ConnectionType::Wired,
            });
        }

        // Clamping
        backend.set_device_volume("dev-1", 1.5).expect("clamp high");
        assert!(
            (backend.get_device_volume("dev-1").expect("get").volume - 1.0).abs() < f32::EPSILON
        );
        backend.set_device_volume("dev-1", -0.4).expect("clamp low");
        assert!(
            (backend.get_device_volume("dev-1").expect("get").volume - 0.0).abs() < f32::EPSILON
        );

        // Mute toggle
        backend.set_device_mute("dev-1", true).expect("mute");
        assert!(backend.get_device_volume("dev-1").expect("get").muted);
        backend.set_device_mute("dev-1", false).expect("unmute");
        assert!(!backend.get_device_volume("dev-1").expect("get").muted);

        // Unknown device -> DeviceNotFound
        assert!(matches!(
            backend.get_device_volume("missing"),
            Err(AusplitError::DeviceNotFound(_))
        ));
        assert!(matches!(
            backend.set_device_volume("missing", 0.5),
            Err(AusplitError::DeviceNotFound(_))
        ));
        assert!(matches!(
            backend.set_device_mute("missing", true),
            Err(AusplitError::DeviceNotFound(_))
        ));
    }
}
