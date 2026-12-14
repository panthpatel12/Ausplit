// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-bpe3kc5anv58

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use crossbeam_channel::{unbounded, Receiver, Sender};
use log::warn;

use crate::audio::{AppTarget, AudioBackend, AudioDevice, AudioEvent, AudioSession, DeviceVolume};
use crate::config::{default_config_path, load_config, save_config, AppConfig};
use crate::error::{AusplitError, Result};
use crate::profiles::rules::{AutoRule, RuleEngine};
use crate::profiles::{Profile, ProfileManager};

pub struct AppState {
    backend: Arc<dyn AudioBackend>,
    config_path: PathBuf,
    profiles: Arc<Mutex<ProfileManager>>,
    rules: Arc<Mutex<RuleEngine>>,
    subscribers: Arc<Mutex<Vec<Sender<AudioEvent>>>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl AppState {
    pub fn new(backend: Arc<dyn AudioBackend>) -> Result<Self> {
        Self::with_config_path(backend, default_config_path())
    }

    pub fn with_config_path(backend: Arc<dyn AudioBackend>, config_path: PathBuf) -> Result<Self> {
        let cfg = load_config(&config_path)?;
        let profiles = Arc::new(Mutex::new(ProfileManager::new(cfg.profiles)));
        let rules = Arc::new(Mutex::new(RuleEngine::new(cfg.rules)));
        let subscribers: Arc<Mutex<Vec<Sender<AudioEvent>>>> = Arc::new(Mutex::new(Vec::new()));
        let stop_flag = Arc::new(AtomicBool::new(false));

        // Apply auto-rules to sessions that are already active at startup.
        if let Ok(engine) = rules.lock() {
            if let Err(e) = engine.apply_startup_rules(backend.as_ref()) {
                warn!("Failed to apply startup rules: {e}");
            }
        }

        let rx = backend.subscribe()?;
        let worker_backend = Arc::clone(&backend);
        let worker_rules = Arc::clone(&rules);
        let worker_subs = Arc::clone(&subscribers);
        let worker_stop = Arc::clone(&stop_flag);

        let worker = thread::spawn(move || {
            while !worker_stop.load(Ordering::Relaxed) {
                match rx.recv_timeout(std::time::Duration::from_millis(250)) {
                    Ok(event) => {
                        if let Ok(engine) = worker_rules.lock() {
                            if let Err(e) = engine.handle_event(&event, worker_backend.as_ref()) {
                                warn!("Auto-rule error: {e}");
                            }
                        }
                        if let Ok(mut subs) = worker_subs.lock() {
                            subs.retain(|tx| tx.send(event.clone()).is_ok());
                        }
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Ok(Self {
            backend,
            config_path,
            profiles,
            rules,
            subscribers,
            stop_flag,
            worker: Some(worker),
        })
    }

    pub fn list_output_devices(&self) -> Result<Vec<AudioDevice>> {
        self.backend.list_output_devices()
    }

    pub fn list_audio_sessions(&self) -> Result<Vec<AudioSession>> {
        self.backend.list_audio_sessions()
    }

    pub fn set_app_output_device(&self, target: &AppTarget, device_id: &str) -> Result<()> {
        self.backend.set_app_output_device(target, device_id)
    }

    pub fn reset_app_to_default(&self, target: &AppTarget) -> Result<()> {
        self.backend.reset_app_to_default(target)
    }

    pub fn get_app_output_device(&self, target: &AppTarget) -> Result<Option<String>> {
        self.backend.get_app_output_device(target)
    }

    pub fn set_app_volume(&self, target: &AppTarget, volume: f32) -> Result<()> {
        self.backend.set_app_volume(target, volume)
    }

    pub fn set_app_mute(&self, target: &AppTarget, muted: bool) -> Result<()> {
        self.backend.set_app_mute(target, muted)
    }

    pub fn get_app_peak_level(&self, target: &AppTarget) -> Result<f32> {
        self.backend.get_app_peak_level(target)
    }

    pub fn get_device_volume(&self, device_id: &str) -> Result<DeviceVolume> {
        self.backend.get_device_volume(device_id)
    }

    pub fn set_device_volume(&self, device_id: &str, volume: f32) -> Result<()> {
        self.backend.set_device_volume(device_id, volume)
    }

    pub fn set_device_mute(&self, device_id: &str, muted: bool) -> Result<()> {
        self.backend.set_device_mute(device_id, muted)
    }

    pub fn subscribe(&self) -> Result<Receiver<AudioEvent>> {
        let (tx, rx) = unbounded();
        let mut subs = self
            .subscribers
            .lock()
            .map_err(|_| AusplitError::ComError("subscribers mutex poisoned".into()))?;
        subs.push(tx);
        Ok(rx)
    }

    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        let mgr = self
            .profiles
            .lock()
            .map_err(|_| AusplitError::ComError("profiles mutex poisoned".into()))?;
        Ok(mgr.list_profiles().to_vec())
    }

    pub fn apply_profile(&self, name: &str) -> Result<()> {
        let mgr = self
            .profiles
            .lock()
            .map_err(|_| AusplitError::ComError("profiles mutex poisoned".into()))?;
        mgr.apply_profile(name, self.backend.as_ref())
    }

    pub fn capture_current_as_profile(&self, name: &str) -> Result<Profile> {
        let profile = {
            let mut mgr = self
                .profiles
                .lock()
                .map_err(|_| AusplitError::ComError("profiles mutex poisoned".into()))?;
            mgr.capture_current_as_profile(name, self.backend.as_ref())?
        };
        self.save_state()?;
        Ok(profile)
    }

    pub fn upsert_profile(&self, profile: Profile) -> Result<()> {
        {
            let mut mgr = self
                .profiles
                .lock()
                .map_err(|_| AusplitError::ComError("profiles mutex poisoned".into()))?;
            mgr.upsert_profile(profile);
        }
        self.save_state()
    }

    pub fn delete_profile(&self, name: &str) -> Result<bool> {
        let removed = {
            let mut mgr = self
                .profiles
                .lock()
                .map_err(|_| AusplitError::ComError("profiles mutex poisoned".into()))?;
            mgr.remove_profile(name)
        };
        if removed {
            self.save_state()?;
        }
        Ok(removed)
    }

    pub fn list_rules(&self) -> Result<Vec<AutoRule>> {
        let engine = self
            .rules
            .lock()
            .map_err(|_| AusplitError::ComError("rules mutex poisoned".into()))?;
        Ok(engine.list_rules().to_vec())
    }

    pub fn add_rule(&self, rule: AutoRule) -> Result<()> {
        {
            let mut engine = self
                .rules
                .lock()
                .map_err(|_| AusplitError::ComError("rules mutex poisoned".into()))?;
            engine.add_rule(rule);
        }
        self.save_state()
    }

    pub fn remove_rule(&self, id: &str) -> Result<bool> {
        let removed = {
            let mut engine = self
                .rules
                .lock()
                .map_err(|_| AusplitError::ComError("rules mutex poisoned".into()))?;
            engine.remove_rule(id)
        };
        if removed {
            self.save_state()?;
        }
        Ok(removed)
    }

    pub fn save_state(&self) -> Result<()> {
        let profiles = self
            .profiles
            .lock()
            .map_err(|_| AusplitError::ComError("profiles mutex poisoned".into()))?
            .list_profiles()
            .to_vec();
        let rules = self
            .rules
            .lock()
            .map_err(|_| AusplitError::ComError("rules mutex poisoned".into()))?
            .list_rules()
            .to_vec();
        save_config(&self.config_path, &AppConfig { profiles, rules })
    }
}

// ausplit-canary: ausplit-uts6d2tm45x6
impl Drop for AppState {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crossbeam_channel::{unbounded, Receiver};

    use super::AppState;
    use crate::audio::{
        AppTarget, AudioBackend, AudioDevice, AudioEvent, AudioSession, DeviceVolume,
    };
    use crate::config::load_config;
    use crate::error::Result;
    use crate::profiles::{Profile, ProfileEntry};

    struct DummyBackend;

    impl AudioBackend for DummyBackend {
        fn list_output_devices(&self) -> Result<Vec<AudioDevice>> {
            Ok(Vec::new())
        }
        fn list_audio_sessions(&self) -> Result<Vec<AudioSession>> {
            Ok(Vec::new())
        }
        fn set_app_output_device(&self, _target: &AppTarget, _device_id: &str) -> Result<()> {
            Ok(())
        }
        fn reset_app_to_default(&self, _target: &AppTarget) -> Result<()> {
            Ok(())
        }
        fn set_app_volume(&self, _target: &AppTarget, _volume: f32) -> Result<()> {
            Ok(())
        }
        fn set_app_mute(&self, _target: &AppTarget, _muted: bool) -> Result<()> {
            Ok(())
        }
        fn get_app_peak_level(&self, _target: &AppTarget) -> Result<f32> {
            Ok(0.0)
        }
        fn get_device_volume(&self, _device_id: &str) -> Result<DeviceVolume> {
            Ok(DeviceVolume {
                volume: 1.0,
                muted: false,
            })
        }
        fn set_device_volume(&self, _device_id: &str, _volume: f32) -> Result<()> {
            Ok(())
        }
        fn set_device_mute(&self, _device_id: &str, _muted: bool) -> Result<()> {
            Ok(())
        }
        fn subscribe(&self) -> Result<Receiver<AudioEvent>> {
            let (_tx, rx) = unbounded();
            Ok(rx)
        }
    }

    #[test]
    fn upsert_and_delete_profile_persist_to_config() {
        let dir = std::env::temp_dir().join("ausplit_appstate_profile_test");
        let _ = std::fs::create_dir_all(&dir);
        let cfg_path = dir.join("config.json");
        let _ = std::fs::remove_file(&cfg_path);

        let state = AppState::with_config_path(Arc::new(DummyBackend), cfg_path.clone())
            .expect("appstate init");

        state
            .upsert_profile(Profile {
                name: "Custom".into(),
                entries: vec![ProfileEntry {
                    process_name: "chrome.exe".into(),
                    device_name: "Speakers".into(),
                    device_id: None,
                    volume: Some(0.5),
                    muted: Some(false),
                }],
            })
            .expect("upsert ok");

        let loaded = load_config(&cfg_path).expect("load ok");
        assert!(loaded.profiles.iter().any(|p| p.name == "Custom"));

        assert!(state.delete_profile("Custom").expect("delete ok"));
        assert!(!state.delete_profile("MissingProfile").expect("missing ok"));

        let loaded_after = load_config(&cfg_path).expect("load after ok");
        assert!(!loaded_after.profiles.iter().any(|p| p.name == "Custom"));

        let _ = std::fs::remove_file(&cfg_path);
    }
}
