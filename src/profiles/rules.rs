// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-pt5k6bzu3zc6

use log::{info, warn};
use serde::{Deserialize, Serialize};

use crate::audio::{
    match_device_by_name, normalize_process_name, AppTarget, AudioBackend, AudioDevice, AudioEvent,
    DeviceState,
};
use crate::error::{AusplitError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoRule {
    pub id: String,
    pub process_name: String,
    pub device_name: String,
    pub device_id: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RuleEngine {
    rules: Vec<AutoRule>,
}

impl RuleEngine {
    pub fn new(rules: Vec<AutoRule>) -> Self {
        Self { rules }
    }

    pub fn list_rules(&self) -> &[AutoRule] {
        &self.rules
    }

    pub fn add_rule(&mut self, rule: AutoRule) {
        if let Some(existing) = self.rules.iter_mut().find(|r| r.id == rule.id) {
            *existing = rule;
        } else {
            self.rules.push(rule);
        }
    }

    pub fn remove_rule(&mut self, id: &str) -> bool {
        let len_before = self.rules.len();
        self.rules.retain(|r| r.id != id);
        self.rules.len() != len_before
    }

    fn resolve_rule_device<'a>(
        rule: &AutoRule,
        devices: &'a [AudioDevice],
    ) -> Option<&'a AudioDevice> {
        match_device_by_name(devices, &rule.device_name).or_else(|| {
            rule.device_id.as_deref().and_then(|id| {
                devices
                    .iter()
                    .find(|d| d.id == id && d.state == DeviceState::Active)
            })
        })
    }

    fn apply_route_safe(
        backend: &dyn AudioBackend,
        target: &AppTarget,
        device_id: &str,
        context: &str,
    ) -> Result<()> {
        match backend.set_app_output_device(target, device_id) {
            Ok(()) => Ok(()),
            Err(AusplitError::RoutingUnavailable(msg)) => {
                warn!("Routing unavailable during {context}: {msg}");
                Ok(())
            }
            Err(AusplitError::SessionNotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Applies all enabled auto-rules to sessions that are already active at startup.
    pub fn apply_startup_rules(&self, backend: &dyn AudioBackend) -> Result<()> {
        if self.rules.iter().all(|r| !r.enabled) {
            return Ok(());
        }

        let devices = backend.list_output_devices()?;
        let sessions = backend.list_audio_sessions()?;

        for rule in self.rules.iter().filter(|r| r.enabled) {
            let Some(dev) = Self::resolve_rule_device(rule, &devices) else {
                continue;
            };
            let needle = normalize_process_name(&rule.process_name);
            for sess in sessions
                .iter()
                .filter(|s| s.pid != 0 && normalize_process_name(&s.process_name) == needle)
            {
                info!(
                    "Startup rule '{}': routing {} (pid {}) -> {}",
                    rule.id, sess.process_name, sess.pid, dev.name
                );
                Self::apply_route_safe(
                    backend,
                    &AppTarget::Pid(sess.pid),
                    &dev.id,
                    "startup rule",
                )?;
            }
        }

        Ok(())
    }

    /// Reacts to live `AudioEvent`s:
    /// - `SessionStarted`: routes the new session if an enabled rule matches its process name.
    /// - `DeviceAdded`: reapplies matching rules when a device reconnects (matching by name).
    pub fn handle_event(&self, event: &AudioEvent, backend: &dyn AudioBackend) -> Result<()> {
        match event {
            AudioEvent::SessionStarted(sess) => {
                if sess.pid == 0 {
                    return Ok(());
                }
                let proc_norm = normalize_process_name(&sess.process_name);
                let matching: Vec<&AutoRule> = self
                    .rules
                    .iter()
                    .filter(|r| r.enabled && normalize_process_name(&r.process_name) == proc_norm)
                    .collect();
                if matching.is_empty() {
                    return Ok(());
                }

                let devices = backend.list_output_devices()?;
                for rule in matching {
                    if let Some(dev) = Self::resolve_rule_device(rule, &devices) {
                        info!(
                            "Auto-rule '{}': routing new session {} (pid {}) -> {}",
                            rule.id, sess.process_name, sess.pid, dev.name
                        );
                        Self::apply_route_safe(
                            backend,
                            &AppTarget::Pid(sess.pid),
                            &dev.id,
                            "SessionStarted rule",
                        )?;
                    }
                }
            }
            AudioEvent::DeviceAdded(dev) => {
                let dev_lower = dev.name.to_ascii_lowercase();
                let matching: Vec<&AutoRule> = self
                    .rules
                    .iter()
                    .filter(|r| {
                        r.enabled && dev_lower.contains(&r.device_name.trim().to_ascii_lowercase())
                    })
                    .collect();
                if matching.is_empty() {
                    return Ok(());
                }

                let sessions = backend.list_audio_sessions()?;
                for rule in matching {
                    let needle = normalize_process_name(&rule.process_name);
                    for sess in sessions
                        .iter()
                        .filter(|s| s.pid != 0 && normalize_process_name(&s.process_name) == needle)
                    {
                        info!(
                            "Device reconnect '{}': reapplying rule '{}' for {} (pid {}) -> {}",
                            dev.name, rule.id, sess.process_name, sess.pid, dev.id
                        );
                        Self::apply_route_safe(
                            backend,
                            &AppTarget::Pid(sess.pid),
                            &dev.id,
                            "DeviceAdded rule",
                        )?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ausplit-canary: ausplit-4ufshcmj2yuy
#[cfg(test)]
mod tests {
    use super::{AutoRule, RuleEngine};
    use crate::audio::{AudioDevice, AudioEvent, AudioSession, ConnectionType, DeviceState};
    use crate::profiles::test_support::MockAudioBackend;

    #[test]
    fn applies_startup_rules_to_already_active_sessions() {
        let backend = MockAudioBackend::default();
        if let Ok(mut devs) = backend.devices.lock() {
            devs.push(AudioDevice {
                id: "bt-1".into(),
                name: "Bluetooth Speaker".into(),
                is_default: false,
                state: DeviceState::Active,
                connection_type: ConnectionType::Bluetooth,
            });
        }
        if let Ok(mut sess) = backend.sessions.lock() {
            sess.push(AudioSession {
                session_id: "s1".into(),
                pid: 555,
                process_name: "chrome.exe".into(),
                exe_path: None,
                display_name: "Chrome".into(),
                volume: 1.0,
                muted: false,
                device_id: "default-1".into(),
                is_active: true,
            });
        }

        let engine = RuleEngine::new(vec![AutoRule {
            id: "r1".into(),
            process_name: "chrome".into(),
            device_name: "Bluetooth Speaker".into(),
            device_id: None,
            enabled: true,
        }]);

        engine.apply_startup_rules(&backend).expect("startup ok");
        let calls = backend.routed_calls.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0], ("Pid(555)".to_string(), "bt-1".to_string()));
    }

    #[test]
    fn reapplies_route_when_bluetooth_device_reconnects_with_new_id() {
        let backend = MockAudioBackend::default();
        if let Ok(mut sess) = backend.sessions.lock() {
            sess.push(AudioSession {
                session_id: "s1".into(),
                pid: 777,
                process_name: "chrome.exe".into(),
                exe_path: None,
                display_name: "Chrome".into(),
                volume: 1.0,
                muted: false,
                device_id: "old-bt-id".into(),
                is_active: true,
            });
        }

        let engine = RuleEngine::new(vec![AutoRule {
            id: "r1".into(),
            process_name: "chrome.exe".into(),
            device_name: "Bluetooth Speaker".into(),
            device_id: Some("old-bt-id".into()),
            enabled: true,
        }]);

        let reconnected = AudioDevice {
            id: "new-bt-id-42".into(),
            name: "Headphones (Bluetooth Speaker)".into(),
            is_default: false,
            state: DeviceState::Active,
            connection_type: ConnectionType::Bluetooth,
        };

        engine
            .handle_event(&AudioEvent::DeviceAdded(reconnected), &backend)
            .expect("reconnect ok");

        let calls = backend.routed_calls.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0],
            ("Pid(777)".to_string(), "new-bt-id-42".to_string())
        );
    }
}
