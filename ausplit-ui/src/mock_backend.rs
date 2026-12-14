// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-a52fc3taj5wy

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use ausplit::{
    normalize_process_name, AppTarget, AudioBackend, AudioDevice, AudioEvent, AudioSession,
    AusplitError, ConnectionType, DeviceState, DeviceVolume, Result,
};
use crossbeam_channel::{unbounded, Receiver, Sender};

pub struct MockAudioBackend {
    devices: Mutex<Vec<AudioDevice>>,
    sessions: Mutex<Vec<AudioSession>>,
    device_volumes: Mutex<HashMap<String, DeviceVolume>>,
    persisted_routes: Mutex<HashMap<String, String>>,
    subscribers: Mutex<Vec<Sender<AudioEvent>>>,
}

impl MockAudioBackend {
    pub fn new() -> Self {
        let devices = vec![
            AudioDevice {
                id: "mock-bt-jbl".into(),
                name: "JBL Flip 6 (Bluetooth)".into(),
                is_default: true,
                state: DeviceState::Active,
                connection_type: ConnectionType::Bluetooth,
            },
            AudioDevice {
                id: "mock-wired-hp".into(),
                name: "Headphones (3.5mm aux)".into(),
                is_default: false,
                state: DeviceState::Active,
                connection_type: ConnectionType::Wired,
            },
            AudioDevice {
                id: "mock-hdmi-mon".into(),
                name: "Monitor Speakers (HDMI)".into(),
                is_default: false,
                state: DeviceState::Unplugged,
                connection_type: ConnectionType::Wired,
            },
            AudioDevice {
                id: "mock-virtual-cable".into(),
                name: "Virtual Cable".into(),
                is_default: false,
                state: DeviceState::Active,
                connection_type: ConnectionType::Virtual,
            },
        ];

        let sessions = vec![
            AudioSession {
                session_id: "mock-sys-0".into(),
                pid: 0,
                process_name: "System Sounds".into(),
                exe_path: None,
                display_name: "System Sounds".into(),
                volume: 1.0,
                muted: false,
                device_id: "mock-bt-jbl".into(),
                is_active: false,
            },
            AudioSession {
                session_id: "mock-chrome-1".into(),
                pid: 4101,
                process_name: "chrome.exe".into(),
                exe_path: Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe".into()),
                display_name: "Chrome".into(),
                volume: 0.62,
                muted: false,
                device_id: "mock-bt-jbl".into(),
                is_active: true,
            },
            AudioSession {
                session_id: "mock-chrome-2".into(),
                pid: 4102,
                process_name: "chrome.exe".into(),
                exe_path: Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe".into()),
                display_name: "Chrome".into(),
                volume: 0.62,
                muted: false,
                device_id: "mock-bt-jbl".into(),
                is_active: true,
            },
            AudioSession {
                session_id: "mock-valorant-1".into(),
                pid: 8820,
                process_name: "Valorant.exe".into(),
                exe_path: Some(r"C:\Riot Games\VALORANT\live\VALORANT.exe".into()),
                display_name: "Valorant".into(),
                volume: 0.85,
                muted: false,
                device_id: "mock-wired-hp".into(),
                is_active: true,
            },
            AudioSession {
                session_id: "mock-spotify-1".into(),
                pid: 5320,
                process_name: "Spotify.exe".into(),
                exe_path: Some(r"C:\Users\User\AppData\Roaming\Spotify\Spotify.exe".into()),
                display_name: "Spotify".into(),
                volume: 0.40,
                muted: true,
                device_id: "mock-bt-jbl".into(),
                is_active: true,
            },
            AudioSession {
                session_id: "mock-discord-1".into(),
                pid: 6710,
                process_name: "Discord.exe".into(),
                exe_path: Some(r"C:\Users\User\AppData\Local\Discord\Discord.exe".into()),
                display_name: "Discord".into(),
                volume: 0.70,
                muted: false,
                device_id: "mock-wired-hp".into(),
                is_active: true,
            },
        ];

        let mut device_volumes = HashMap::new();
        device_volumes.insert(
            "mock-bt-jbl".into(),
            DeviceVolume {
                volume: 0.80,
                muted: false,
            },
        );
        device_volumes.insert(
            "mock-wired-hp".into(),
            DeviceVolume {
                volume: 0.75,
                muted: false,
            },
        );
        device_volumes.insert(
            "mock-virtual-cable".into(),
            DeviceVolume {
                volume: 1.0,
                muted: false,
            },
        );

        Self {
            devices: Mutex::new(devices),
            sessions: Mutex::new(sessions),
            device_volumes: Mutex::new(device_volumes),
            persisted_routes: Mutex::new(HashMap::new()),
            subscribers: Mutex::new(Vec::new()),
        }
    }

    #[cfg(test)]
    pub fn remove_process_for_test(&self, process_name: &str) {
        let needle = normalize_process_name(process_name);
        if let Ok(mut sess) = self.sessions.lock() {
            sess.retain(|s| normalize_process_name(&s.process_name) != needle);
        }
    }

    fn matches_target(session: &AudioSession, target: &AppTarget) -> bool {
        match target {
            AppTarget::Pid(pid) => session.pid == *pid,
            AppTarget::ProcessName(name) => {
                normalize_process_name(&session.process_name) == normalize_process_name(name)
            }
        }
    }

    fn emit(&self, event: AudioEvent) {
        if let Ok(mut subs) = self.subscribers.lock() {
            subs.retain(|tx| tx.send(event.clone()).is_ok());
        }
    }
}

// ausplit-canary: ausplit-a78bpn7j3945
impl Default for MockAudioBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioBackend for MockAudioBackend {
    fn list_output_devices(&self) -> Result<Vec<AudioDevice>> {
        self.devices
            .lock()
            .map(|d| d.clone())
            .map_err(|_| AusplitError::ComError("mock devices lock poisoned".into()))
    }

    fn list_audio_sessions(&self) -> Result<Vec<AudioSession>> {
        self.sessions
            .lock()
            .map(|s| s.clone())
            .map_err(|_| AusplitError::ComError("mock sessions lock poisoned".into()))
    }

    fn set_app_output_device(&self, target: &AppTarget, device_id: &str) -> Result<()> {
        let devs = self.list_output_devices()?;
        if !devs.iter().any(|d| d.id == device_id) {
            return Err(AusplitError::DeviceNotFound(device_id.to_string()));
        }
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AusplitError::ComError("mock sessions lock poisoned".into()))?;
        let mut matched = false;
        for s in sessions.iter_mut() {
            if Self::matches_target(s, target) {
                s.device_id = device_id.to_string();
                matched = true;
            }
        }
        if !matched {
            return Err(AusplitError::SessionNotFound(format!("{target:?}")));
        }
        if let AppTarget::ProcessName(name) = target {
            if let Ok(mut routes) = self.persisted_routes.lock() {
                routes.insert(normalize_process_name(name), device_id.to_string());
            }
        }
        Ok(())
    }

    fn reset_app_to_default(&self, target: &AppTarget) -> Result<()> {
        if let AppTarget::ProcessName(name) = target {
            if let Ok(mut routes) = self.persisted_routes.lock() {
                routes.remove(&normalize_process_name(name));
            }
        }
        let default_id = self
            .list_output_devices()?
            .into_iter()
            .find(|d| d.is_default)
            .map(|d| d.id)
            .unwrap_or_else(|| "mock-bt-jbl".to_string());
        self.set_app_output_device(target, &default_id)
    }

    fn get_app_output_device(&self, target: &AppTarget) -> Result<Option<String>> {
        if let AppTarget::ProcessName(name) = target {
            if let Ok(routes) = self.persisted_routes.lock() {
                return Ok(routes.get(&normalize_process_name(name)).cloned());
            }
        }
        Ok(None)
    }

    fn set_app_volume(&self, target: &AppTarget, volume: f32) -> Result<()> {
        if volume.is_nan() || !(0.0..=1.0).contains(&volume) {
            return Err(AusplitError::InvalidArgument(format!(
                "volume out of range: {volume}"
            )));
        }
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AusplitError::ComError("mock sessions lock poisoned".into()))?;
        let mut events = Vec::new();
        for s in sessions.iter_mut() {
            if Self::matches_target(s, target) {
                s.volume = volume;
                events.push(AudioEvent::VolumeChanged {
                    session_id: s.session_id.clone(),
                    pid: s.pid,
                    volume: s.volume,
                    muted: s.muted,
                });
            }
        }
        drop(sessions);
        if events.is_empty() {
            return Err(AusplitError::SessionNotFound(format!("{target:?}")));
        }
        for ev in events {
            self.emit(ev);
        }
        Ok(())
    }

    fn set_app_mute(&self, target: &AppTarget, muted: bool) -> Result<()> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AusplitError::ComError("mock sessions lock poisoned".into()))?;
        let mut events = Vec::new();
        for s in sessions.iter_mut() {
            if Self::matches_target(s, target) {
                s.muted = muted;
                events.push(AudioEvent::VolumeChanged {
                    session_id: s.session_id.clone(),
                    pid: s.pid,
                    volume: s.volume,
                    muted: s.muted,
                });
            }
        }
        drop(sessions);
        if events.is_empty() {
            return Err(AusplitError::SessionNotFound(format!("{target:?}")));
        }
        for ev in events {
            self.emit(ev);
        }
        Ok(())
    }

    fn get_app_peak_level(&self, target: &AppTarget) -> Result<f32> {
        let sessions = self.list_audio_sessions()?;
        let matching: Vec<&AudioSession> = sessions
            .iter()
            .filter(|s| Self::matches_target(s, target))
            .collect();
        if matching.is_empty() {
            return Err(AusplitError::SessionNotFound(format!("{target:?}")));
        }
        if matching.iter().all(|s| s.muted || !s.is_active) {
            return Ok(0.0);
        }

        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as f32)
            .unwrap_or(0.0);
        let seed = (matching[0].pid % 17) as f32 * 0.37;
        let wave = ((millis / 220.0 + seed).sin() * 0.5 + 0.5) * 0.65 + 0.15;
        let vol = matching[0].volume;
        Ok((wave * vol).clamp(0.0, 1.0))
    }

    fn get_device_volume(&self, device_id: &str) -> Result<DeviceVolume> {
        let devs = self.list_output_devices()?;
        if !devs.iter().any(|d| d.id == device_id) {
            return Err(AusplitError::DeviceNotFound(device_id.to_string()));
        }
        let map = self
            .device_volumes
            .lock()
            .map_err(|_| AusplitError::ComError("mock device_volumes lock poisoned".into()))?;
        Ok(map.get(device_id).copied().unwrap_or(DeviceVolume {
            volume: 1.0,
            muted: false,
        }))
    }

    fn set_device_volume(&self, device_id: &str, volume: f32) -> Result<()> {
        if volume.is_nan() {
            return Err(AusplitError::InvalidArgument("volume cannot be NaN".into()));
        }
        let devs = self.list_output_devices()?;
        if !devs.iter().any(|d| d.id == device_id) {
            return Err(AusplitError::DeviceNotFound(device_id.to_string()));
        }
        let mut map = self
            .device_volumes
            .lock()
            .map_err(|_| AusplitError::ComError("mock device_volumes lock poisoned".into()))?;
        let entry = map.entry(device_id.to_string()).or_insert(DeviceVolume {
            volume: 1.0,
            muted: false,
        });
        entry.volume = volume.clamp(0.0, 1.0);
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
            .map_err(|_| AusplitError::ComError("mock device_volumes lock poisoned".into()))?;
        let entry = map.entry(device_id.to_string()).or_insert(DeviceVolume {
            volume: 1.0,
            muted: false,
        });
        entry.muted = muted;
        Ok(())
    }

    fn subscribe(&self) -> Result<Receiver<AudioEvent>> {
        let (tx, rx) = unbounded();
        let mut subs = self
            .subscribers
            .lock()
            .map_err(|_| AusplitError::ComError("mock subscribers lock poisoned".into()))?;
        subs.push(tx);
        Ok(rx)
    }
}
