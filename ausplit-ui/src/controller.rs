// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-kpxzj9sez2ha

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ausplit::audio::windows::WindowsAudioBackend;
use ausplit::{
    match_device_by_name, normalize_process_name, AppState, AppTarget, AudioBackend, AudioDevice,
    AudioEvent, AudioSession, AusplitError, AutoRule, ConnectionType, DeviceState, DeviceVolume,
    Profile, ProfileEntry,
};
use crossbeam_channel::{unbounded, RecvTimeoutError, Sender};
use log::{error, info};
use slint::{ModelRc, SharedString, VecModel, Weak};

use crate::{
    AppCardData, DeviceButtonItem, DeviceCardData, LiveAppCardData, LiveDeviceVolumeRow,
    MainWindow, MiniMixerWindow, ProfileRowData, RuleRowData,
};

pub enum WorkerCommand {
    RefreshAll,
    VolumeEventsCoalesced(Vec<AudioEvent>),
    SearchChanged(String),
    VolumeMoved {
        process_name: String,
        pct: f32,
    },
    VolumeReleased {
        process_name: String,
        pct: f32,
    },
    ToggleMute {
        process_name: String,
        muted: bool,
    },
    RouteApp {
        process_name: String,
        device_index: usize,
    },
    RouteAppById {
        process_name: String,
        device_id: String,
    },
    ApplyProfile(usize),
    SaveCurrentProfile(String),
    SelectProfileEditor(usize),
    CreateNewProfile(String),
    RenameProfile {
        index: usize,
        new_name: String,
    },
    DuplicateProfile(usize),
    DeleteProfile(usize),
    AddProfileRow {
        profile_index: usize,
        process_name: String,
    },
    RemoveProfileRow {
        profile_index: usize,
        row_index: usize,
    },
    ProfileRowDeviceChanged {
        profile_index: usize,
        row_index: usize,
        device_index: usize,
    },
    ProfileRowVolumeChanged {
        profile_index: usize,
        row_index: usize,
        volume_pct: i32,
    },
    ProfileRowToggleMute {
        profile_index: usize,
        row_index: usize,
        muted: bool,
    },
    AddRule {
        process_name: String,
        device_index: usize,
    },
    RuleDeviceChanged {
        id: String,
        device_index: usize,
    },
    RuleToggled {
        id: String,
        enabled: bool,
    },
    RuleDeleted(String),
    ResetAllAppsToDefault,
    HotkeyMuteMusic,
    HotkeyNextProfile,
    SetRestoreOnExit(bool),
    DeviceVolumeMoved {
        device_id: String,
        pct: f32,
    },
    DeviceVolumeReleased {
        device_id: String,
        pct: f32,
    },
    DeviceToggleMute {
        device_id: String,
        muted: bool,
    },
    PollDeviceVolumes,
    RestoreDeviceVolumes,
    PollMeters,
    Shutdown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppSnapshot {
    pub original_device_id: String,
    pub original_volume: f32,
    pub original_muted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceSnapshot {
    pub original_volume: f32,
    pub original_muted: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct LiveAppRaw {
    pub process_name: SharedString,
    pub display_name: SharedString,
    pub volume: i32,
    pub muted: bool,
    pub visible_buttons: Vec<DeviceButtonItem>,
    pub overflow_items: Vec<DeviceButtonItem>,
    pub overflow_label: SharedString,
    pub overflow_selected: bool,
    pub single_device: bool,
}

pub(crate) struct PickerState {
    pub visible_buttons: Vec<DeviceButtonItem>,
    pub overflow_items: Vec<DeviceButtonItem>,
    pub overflow_label: String,
    pub overflow_selected: bool,
    pub single_device: bool,
}

pub(crate) fn ordered_active_devices(devices: &[AudioDevice]) -> Vec<AudioDevice> {
    let mut active: Vec<AudioDevice> = devices
        .iter()
        .filter(|d| d.state == DeviceState::Active)
        .cloned()
        .collect();
    active.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    active
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{head}...")
    }
}

pub(crate) fn compute_device_labels(devices: &[AudioDevice]) -> Vec<String> {
    let parsed: Vec<(&str, Option<&str>)> = devices
        .iter()
        .map(|d| {
            if let Some(open_idx) = d.name.find(" (") {
                let base = d.name[..open_idx].trim();
                let rest = &d.name[open_idx + 2..];
                let inner = rest.strip_suffix(')').unwrap_or(rest).trim();
                (base, if inner.is_empty() { None } else { Some(inner) })
            } else {
                (d.name.trim(), None)
            }
        })
        .collect();

    let mut counts: HashMap<String, usize> = HashMap::new();
    for (base, _) in &parsed {
        *counts.entry(base.to_ascii_lowercase()).or_insert(0) += 1;
    }

    parsed
        .into_iter()
        .map(|(base, inner)| {
            let collides = counts
                .get(&base.to_ascii_lowercase())
                .is_some_and(|&c| c > 1);
            let raw = match (collides, inner) {
                (true, Some(inn)) => format!("{base} · {inn}"),
                _ => base.to_string(),
            };
            truncate_label(&raw, 22)
        })
        .collect()
}

pub(crate) fn build_device_picker_state(
    active_devices: &[AudioDevice],
    selected_device_id: &str,
) -> PickerState {
    if active_devices.is_empty() {
        return PickerState {
            visible_buttons: Vec::new(),
            overflow_items: Vec::new(),
            overflow_label: String::new(),
            overflow_selected: false,
            single_device: false,
        };
    }

    let labels = compute_device_labels(active_devices);
    let effective_selected_id = if active_devices.iter().any(|d| d.id == selected_device_id) {
        selected_device_id
    } else {
        active_devices
            .iter()
            .find(|d| d.is_default)
            .unwrap_or(&active_devices[0])
            .id
            .as_str()
    };

    let visible_count = active_devices.len().min(3);
    let visible_buttons: Vec<DeviceButtonItem> = active_devices[..visible_count]
        .iter()
        .zip(labels[..visible_count].iter())
        .map(|(d, lbl)| DeviceButtonItem {
            id: SharedString::from(d.id.as_str()),
            label: SharedString::from(lbl.as_str()),
            selected: d.id == effective_selected_id,
        })
        .collect();

    let overflow_items: Vec<DeviceButtonItem> = if active_devices.len() > 3 {
        active_devices[3..]
            .iter()
            .zip(labels[3..].iter())
            .map(|(d, lbl)| DeviceButtonItem {
                id: SharedString::from(d.id.as_str()),
                label: SharedString::from(lbl.as_str()),
                selected: d.id == effective_selected_id,
            })
            .collect()
    } else {
        Vec::new()
    };

    let selected_overflow_label = overflow_items
        .iter()
        .find(|item| item.selected)
        .map(|item| item.label.to_string());
    let overflow_selected = selected_overflow_label.is_some();
    let overflow_label =
        selected_overflow_label.unwrap_or_else(|| format!("+{}", overflow_items.len()));

    PickerState {
        visible_buttons,
        overflow_items,
        overflow_label,
        overflow_selected,
        single_device: active_devices.len() == 1,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutingStatus {
    Unknown,
    Yes,
    No,
}

struct WorkerState {
    app_state: AppState,
    ui_weak: Weak<MainWindow>,
    mini_weak: Weak<MiniMixerWindow>,
    devices: Vec<AudioDevice>,
    active_devices: Vec<AudioDevice>,
    sessions: Vec<AudioSession>,
    profiles: Vec<Profile>,
    rules: Vec<AutoRule>,
    selected_profile_editor: usize,
    search_query: String,
    smoothed_peaks: HashMap<String, f32>,
    pending_volumes: HashMap<String, (f32, Instant)>,
    echo_suppress: HashMap<String, Instant>,
    snapshots: HashMap<String, AppSnapshot>,
    device_volumes: HashMap<String, DeviceVolume>,
    pending_device_volumes: HashMap<String, (f32, Instant)>,
    device_drag_guard: HashMap<String, Instant>,
    device_snapshots: HashMap<String, DeviceSnapshot>,
    persisted_routes: HashMap<String, String>,
    pending_route_verifies: Vec<(String, String, Instant)>,
    restore_on_exit_enabled: bool,
    routing_status: RoutingStatus,
}

impl WorkerState {
    fn effective_badge(dev: Option<&AudioDevice>) -> (&'static str, &'static str) {
        let Some(d) = dev else {
            return ("Wired", "wired");
        };
        let lower = d.name.to_ascii_lowercase();
        if lower.contains("virtual")
            || lower.contains("cable")
            || lower.contains("nahimic")
            || lower.contains("mirroring")
        {
            return ("Virtual", "virtual");
        }
        match d.connection_type {
            ConnectionType::Bluetooth => ("Bluetooth", "bluetooth"),
            ConnectionType::Virtual => ("Virtual", "virtual"),
            ConnectionType::Wired | ConnectionType::Unknown => ("Wired", "wired"),
        }
    }

    fn clean_display_name(s: &AudioSession) -> String {
        if !s.display_name.trim().is_empty() && !s.display_name.starts_with("@%SystemRoot%") {
            return s.display_name.clone();
        }
        let stem = s
            .process_name
            .strip_suffix(".exe")
            .or_else(|| s.process_name.strip_suffix(".EXE"))
            .unwrap_or(&s.process_name);
        if stem.is_empty() {
            format!("App (PID {})", s.pid)
        } else {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => stem.to_string(),
            }
        }
    }

    fn refresh_snapshot(&mut self) {
        match self.app_state.list_output_devices() {
            Ok(devs) => {
                self.active_devices = ordered_active_devices(&devs);
                self.devices = devs;
            }
            Err(e) => self.push_toast(format!("Failed to list devices: {e}"), true),
        }

        let now = Instant::now();
        for d in &self.active_devices {
            let dragging = self.pending_device_volumes.contains_key(&d.id)
                || self
                    .device_drag_guard
                    .get(&d.id)
                    .is_some_and(|until| now < *until);
            if !dragging {
                if let Ok(dv) = self.app_state.get_device_volume(&d.id) {
                    self.device_volumes.insert(d.id.clone(), dv);
                }
            }
        }

        match self.app_state.list_audio_sessions() {
            Ok(sess) => self.sessions = sess,
            Err(e) => self.push_toast(format!("Failed to list sessions: {e}"), true),
        }

        self.refresh_persisted_routes();

        if let Ok(profs) = self.app_state.list_profiles() {
            self.profiles = profs;
        }
        if let Ok(rules) = self.app_state.list_rules() {
            self.rules = rules;
        }

        self.push_mixer_to_ui();
        self.push_devices_to_ui();
        self.push_live_setup_to_ui();
        self.push_profiles_to_ui();
        self.push_rules_to_ui();
    }

    fn push_rules_to_ui(&self) {
        let rows: Vec<RuleRowData> = self
            .rules
            .iter()
            .map(|r| {
                let device_index = match_device_by_name(&self.active_devices, &r.device_name)
                    .and_then(|d| self.active_devices.iter().position(|ad| ad.id == d.id))
                    .unwrap_or(0);
                RuleRowData {
                    id: SharedString::from(r.id.as_str()),
                    process_name: SharedString::from(r.process_name.as_str()),
                    device_index: device_index as i32,
                    enabled: r.enabled,
                }
            })
            .collect();

        let mut running: Vec<String> = Vec::new();
        for s in &self.sessions {
            if s.pid != 0
                && !s.process_name.trim().is_empty()
                && !running
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&s.process_name))
            {
                running.push(s.process_name.clone());
            }
        }
        let running_ss: Vec<SharedString> = running.into_iter().map(SharedString::from).collect();

        let ui_weak = self.ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_rules_list(ModelRc::new(VecModel::from(rows)));
                ui.set_running_process_names(ModelRc::new(VecModel::from(running_ss)));
            }
        });
    }

    fn push_profiles_to_ui(&mut self) {
        if self.selected_profile_editor >= self.profiles.len() && !self.profiles.is_empty() {
            self.selected_profile_editor = self.profiles.len() - 1;
        }
        let selected_idx = self.selected_profile_editor;
        let (selected_name, rows) = if let Some(prof) = self.profiles.get(selected_idx) {
            let r: Vec<ProfileRowData> = prof
                .entries
                .iter()
                .map(|e| {
                    let device_index = match_device_by_name(&self.active_devices, &e.device_name)
                        .and_then(|d| self.active_devices.iter().position(|ad| ad.id == d.id))
                        .unwrap_or(0);
                    ProfileRowData {
                        process_name: SharedString::from(e.process_name.as_str()),
                        device_index: device_index as i32,
                        volume: (e.volume.unwrap_or(0.5).clamp(0.0, 1.0) * 100.0).round() as i32,
                        muted: e.muted.unwrap_or(false),
                    }
                })
                .collect();
            (SharedString::from(prof.name.as_str()), r)
        } else {
            (SharedString::from(""), Vec::new())
        };

        let ui_weak = self.ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_profiles_editor_index(selected_idx as i32);
                ui.set_selected_profile_name(selected_name);
                ui.set_profile_rows(ModelRc::new(VecModel::from(rows)));
            }
        });
    }

    fn push_devices_to_ui(&self) {
        let mut device_cards = Vec::with_capacity(self.devices.len());
        for d in &self.devices {
            let (badge_label, badge_kind) = Self::effective_badge(Some(d));
            let is_active = d.state == DeviceState::Active;
            let state_label = match d.state {
                DeviceState::Active => "Active",
                DeviceState::Unplugged => "Unplugged",
                DeviceState::NotPresent => "Not present",
                DeviceState::Disabled => "Disabled",
                DeviceState::Unknown => "Unknown",
            };

            let mut used_apps: Vec<String> = Vec::new();
            for s in &self.sessions {
                if s.pid != 0 && !s.process_name.trim().is_empty() && s.device_id == d.id {
                    let name = Self::clean_display_name(s);
                    if !used_apps.contains(&name) {
                        used_apps.push(name);
                    }
                }
            }
            let used_by = if used_apps.is_empty() {
                "No apps".to_string()
            } else {
                format!("Used by {}", used_apps.join(", "))
            };

            let dv = self
                .device_volumes
                .get(&d.id)
                .copied()
                .unwrap_or(DeviceVolume {
                    volume: 1.0,
                    muted: false,
                });
            device_cards.push(DeviceCardData {
                id: SharedString::from(d.id.as_str()),
                name: SharedString::from(d.name.as_str()),
                badge_label: SharedString::from(badge_label),
                badge_kind: SharedString::from(badge_kind),
                is_default: d.is_default,
                is_active,
                state_label: SharedString::from(state_label),
                used_by: SharedString::from(used_by),
                volume: (dv.volume.clamp(0.0, 1.0) * 100.0).round() as i32,
                muted: dv.muted,
            });
        }

        let ui_weak = self.ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_devices_list(ModelRc::new(VecModel::from(device_cards)));
            }
        });
    }

    fn refresh_persisted_routes(&mut self) {
        let mut seen = std::collections::BTreeSet::new();
        let mut next_routes = HashMap::new();
        for s in &self.sessions {
            if s.pid == 0 || s.process_name.trim().is_empty() {
                continue;
            }
            let key = normalize_process_name(&s.process_name);
            if !seen.insert(key.clone()) {
                continue;
            }
            if let Ok(Some(dev_id)) = self
                .app_state
                .get_app_output_device(&AppTarget::ProcessName(s.process_name.clone()))
            {
                if self.active_devices.iter().any(|d| d.id == dev_id) {
                    next_routes.insert(key, dev_id);
                }
            }
        }
        self.persisted_routes = next_routes;
    }

    fn effective_device_id_for_app<'a>(&'a self, key: &str, rep: &'a AudioSession) -> &'a str {
        if let Some(persisted) = self.persisted_routes.get(key) {
            if self.active_devices.iter().any(|d| d.id == *persisted) {
                return persisted.as_str();
            }
        }
        rep.device_id.as_str()
    }

    pub(crate) fn build_live_setup_data(&self) -> (Vec<LiveAppRaw>, Vec<LiveDeviceVolumeRow>) {
        let mut grouped: BTreeMap<String, Vec<&AudioSession>> = BTreeMap::new();
        for s in &self.sessions {
            if s.pid == 0 || s.process_name.trim().is_empty() {
                continue;
            }
            grouped
                .entry(normalize_process_name(&s.process_name))
                .or_default()
                .push(s);
        }

        let mut app_rows = Vec::with_capacity(grouped.len());
        for (key, group) in grouped {
            let rep = group
                .iter()
                .find(|s| s.is_active)
                .copied()
                .unwrap_or(group[0]);
            let display_name = Self::clean_display_name(rep);
            let effective_dev_id = self.effective_device_id_for_app(&key, rep);
            let picker = build_device_picker_state(&self.active_devices, effective_dev_id);
            app_rows.push(LiveAppRaw {
                process_name: SharedString::from(rep.process_name.as_str()),
                display_name: SharedString::from(display_name),
                volume: (rep.volume.clamp(0.0, 1.0) * 100.0).round() as i32,
                muted: group.iter().all(|s| s.muted),
                visible_buttons: picker.visible_buttons,
                overflow_items: picker.overflow_items,
                overflow_label: SharedString::from(picker.overflow_label),
                overflow_selected: picker.overflow_selected,
                single_device: picker.single_device,
            });
        }

        let device_rows: Vec<LiveDeviceVolumeRow> = self
            .active_devices
            .iter()
            .map(|d| {
                let (badge_label, badge_kind) = Self::effective_badge(Some(d));
                let dv = self
                    .device_volumes
                    .get(&d.id)
                    .copied()
                    .unwrap_or(DeviceVolume {
                        volume: 1.0,
                        muted: false,
                    });
                LiveDeviceVolumeRow {
                    id: SharedString::from(d.id.as_str()),
                    name: SharedString::from(d.name.as_str()),
                    badge_label: SharedString::from(badge_label),
                    badge_kind: SharedString::from(badge_kind),
                    volume: (dv.volume.clamp(0.0, 1.0) * 100.0).round() as i32,
                    muted: dv.muted,
                }
            })
            .collect();

        (app_rows, device_rows)
    }

    fn push_live_setup_to_ui(&self) {
        let (app_raws, device_rows) = self.build_live_setup_data();
        let ui_weak = self.ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let apps: Vec<LiveAppCardData> = app_raws
                    .into_iter()
                    .map(|r| LiveAppCardData {
                        process_name: r.process_name,
                        display_name: r.display_name,
                        volume: r.volume,
                        muted: r.muted,
                        visible_buttons: ModelRc::new(VecModel::from(r.visible_buttons)),
                        overflow_items: ModelRc::new(VecModel::from(r.overflow_items)),
                        overflow_label: r.overflow_label,
                        overflow_selected: r.overflow_selected,
                        single_device: r.single_device,
                    })
                    .collect();
                ui.set_live_apps(ModelRc::new(VecModel::from(apps)));
                ui.set_live_device_rows(ModelRc::new(VecModel::from(device_rows)));
            }
        });
    }

    fn visible_grouped_apps(&self) -> Vec<(String, AppCardData)> {
        let mut grouped: BTreeMap<String, Vec<&AudioSession>> = BTreeMap::new();
        for s in &self.sessions {
            if s.pid == 0 || s.process_name.trim().is_empty() {
                continue;
            }
            let key = normalize_process_name(&s.process_name);
            grouped.entry(key).or_default().push(s);
        }

        let needle = self.search_query.trim().to_ascii_lowercase();
        let mut result = Vec::new();

        for (key, group) in grouped {
            let rep = group
                .iter()
                .find(|s| s.is_active)
                .copied()
                .unwrap_or(group[0]);
            let display_name = Self::clean_display_name(rep);
            if !needle.is_empty()
                && !display_name.to_ascii_lowercase().contains(&needle)
                && !key.contains(&needle)
            {
                continue;
            }

            let effective_dev_id = self.effective_device_id_for_app(&key, rep);
            let device_index = self
                .active_devices
                .iter()
                .position(|d| d.id == effective_dev_id)
                .unwrap_or(0);
            let dev_ref = self
                .active_devices
                .get(device_index)
                .or_else(|| self.devices.iter().find(|d| d.id == effective_dev_id));
            let (badge_label, badge_kind) = Self::effective_badge(dev_ref);

            let volume_pct = (rep.volume.clamp(0.0, 1.0) * 100.0).round() as i32;
            let muted = group.iter().all(|s| s.muted);
            let peak = self.smoothed_peaks.get(&key).copied().unwrap_or(0.0);

            let card = AppCardData {
                process_name: SharedString::from(rep.process_name.as_str()),
                display_name: SharedString::from(display_name),
                badge_label: SharedString::from(badge_label),
                badge_kind: SharedString::from(badge_kind),
                volume: volume_pct,
                muted,
                device_index: device_index as i32,
                peak,
            };
            result.push((key, card));
        }

        result
    }

    fn push_mixer_to_ui(&self) {
        let active_names: Vec<SharedString> = self
            .active_devices
            .iter()
            .map(|d| SharedString::from(d.name.as_str()))
            .collect();
        let profile_names: Vec<SharedString> = self
            .profiles
            .iter()
            .map(|p| SharedString::from(p.name.as_str()))
            .collect();
        let cards: Vec<AppCardData> = self
            .visible_grouped_apps()
            .into_iter()
            .map(|(_, card)| card)
            .collect();

        let active_names_mini = active_names.clone();
        let profile_names_mini = profile_names.clone();
        let cards_mini = cards.clone();

        let ui_weak = self.ui_weak.clone();
        let mini_weak = self.mini_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_active_device_names(ModelRc::new(VecModel::from(active_names)));
                ui.set_profile_names(ModelRc::new(VecModel::from(profile_names)));
                ui.set_mixer_apps(ModelRc::new(VecModel::from(cards)));
            }
            if let Some(mini) = mini_weak.upgrade() {
                mini.set_active_device_names(ModelRc::new(VecModel::from(active_names_mini)));
                mini.set_profile_names(ModelRc::new(VecModel::from(profile_names_mini)));
                mini.set_apps(ModelRc::new(VecModel::from(cards_mini)));
            }
        });
    }

    fn push_toast(&self, msg: String, is_error: bool) {
        let ui_weak = self.ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_toast_is_error(is_error);
                ui.set_toast_text(SharedString::from(msg));
            }
        });
    }

    fn ensure_snapshot(&mut self, process_name: &str) {
        let key = normalize_process_name(process_name);
        if key.is_empty() || key == "system sounds" || self.snapshots.contains_key(&key) {
            return;
        }
        if let Some(sess) = self
            .sessions
            .iter()
            .find(|s| s.pid != 0 && normalize_process_name(&s.process_name) == key)
        {
            self.snapshots.insert(
                key,
                AppSnapshot {
                    original_device_id: sess.device_id.clone(),
                    original_volume: sess.volume.clamp(0.0, 1.0),
                    original_muted: sess.muted,
                },
            );
        }
    }

    pub fn restore_device_volumes(&mut self) {
        let taken = std::mem::take(&mut self.device_snapshots);
        for (device_id, snap) in taken {
            let _ = self
                .app_state
                .set_device_volume(&device_id, snap.original_volume);
            let _ = self
                .app_state
                .set_device_mute(&device_id, snap.original_muted);
            self.device_volumes.insert(
                device_id,
                DeviceVolume {
                    volume: snap.original_volume,
                    muted: snap.original_muted,
                },
            );
        }
    }

    pub fn restore_on_exit(&mut self) {
        if !self.restore_on_exit_enabled {
            return;
        }
        if !self.snapshots.is_empty() {
            let running = self.app_state.list_audio_sessions().unwrap_or_default();
            let taken = std::mem::take(&mut self.snapshots);
            for (key, snap) in taken {
                if key == "system sounds" {
                    continue;
                }
                let Some(live) = running
                    .iter()
                    .find(|s| s.pid != 0 && normalize_process_name(&s.process_name) == key)
                else {
                    continue;
                };
                let target = AppTarget::ProcessName(live.process_name.clone());
                let _ = self.app_state.reset_app_to_default(&target);
                let _ = self.app_state.set_app_volume(&target, snap.original_volume);
                let _ = self.app_state.set_app_mute(&target, snap.original_muted);
            }
        }
        if !self.device_snapshots.is_empty() {
            self.restore_device_volumes();
        }
    }

    fn ensure_device_snapshot(&mut self, device_id: &str) {
        if device_id.is_empty() || self.device_snapshots.contains_key(device_id) {
            return;
        }
        let current = self
            .device_volumes
            .get(device_id)
            .copied()
            .or_else(|| self.app_state.get_device_volume(device_id).ok());
        if let Some(dv) = current {
            self.device_snapshots.insert(
                device_id.to_string(),
                DeviceSnapshot {
                    original_volume: dv.volume.clamp(0.0, 1.0),
                    original_muted: dv.muted,
                },
            );
        }
    }

    fn apply_device_volume(&mut self, device_id: &str, pct: f32) {
        self.ensure_device_snapshot(device_id);
        let clamped = (pct / 100.0).clamp(0.0, 1.0);
        self.device_drag_guard.insert(
            device_id.to_string(),
            Instant::now() + Duration::from_millis(300),
        );
        match self.app_state.set_device_volume(device_id, clamped) {
            Ok(()) => {
                let entry =
                    self.device_volumes
                        .entry(device_id.to_string())
                        .or_insert(DeviceVolume {
                            volume: clamped,
                            muted: false,
                        });
                entry.volume = clamped;
            }
            Err(e) => self.push_toast(format!("Device volume failed: {e}"), true),
        }
    }

    fn apply_device_mute(&mut self, device_id: &str, muted: bool) {
        self.ensure_device_snapshot(device_id);
        match self.app_state.set_device_mute(device_id, muted) {
            Ok(()) => {
                let entry = self
                    .device_volumes
                    .entry(device_id.to_string())
                    .or_insert(DeviceVolume { volume: 1.0, muted });
                entry.muted = muted;
                self.push_devices_to_ui();
                self.push_live_setup_to_ui();
            }
            Err(e) => self.push_toast(format!("Device mute failed: {e}"), true),
        }
    }

    fn poll_device_volumes(&mut self) {
        let now = Instant::now();
        let mut changed = false;
        for d in &self.active_devices {
            let dragging = self.pending_device_volumes.contains_key(&d.id)
                || self
                    .device_drag_guard
                    .get(&d.id)
                    .is_some_and(|until| now < *until);
            if dragging {
                continue;
            }
            if let Ok(dv) = self.app_state.get_device_volume(&d.id) {
                let prev = self.device_volumes.get(&d.id).copied();
                let differs = prev
                    .is_none_or(|p| (p.volume - dv.volume).abs() > 0.005 || p.muted != dv.muted);
                if differs {
                    self.device_volumes.insert(d.id.clone(), dv);
                    changed = true;
                }
            }
        }
        if changed {
            self.push_devices_to_ui();
            self.push_live_setup_to_ui();
        }
    }

    fn apply_volume(&mut self, process_name: &str, pct: f32) {
        self.ensure_snapshot(process_name);
        let clamped = (pct / 100.0).clamp(0.0, 1.0);
        let target = AppTarget::ProcessName(process_name.to_string());
        let key = normalize_process_name(process_name);
        self.echo_suppress
            .insert(key.clone(), Instant::now() + Duration::from_millis(200));

        match self.app_state.set_app_volume(&target, clamped) {
            Ok(()) => {
                for s in &mut self.sessions {
                    if normalize_process_name(&s.process_name) == key {
                        s.volume = clamped;
                    }
                }
            }
            Err(e) => self.push_toast(format!("Volume failed: {e}"), true),
        }
    }

    fn apply_mute(&mut self, process_name: &str, muted: bool) {
        self.ensure_snapshot(process_name);
        let target = AppTarget::ProcessName(process_name.to_string());
        let key = normalize_process_name(process_name);
        self.echo_suppress
            .insert(key.clone(), Instant::now() + Duration::from_millis(200));

        match self.app_state.set_app_mute(&target, muted) {
            Ok(()) => {
                for s in &mut self.sessions {
                    if normalize_process_name(&s.process_name) == key {
                        s.muted = muted;
                    }
                }
                self.push_mixer_to_ui();
                self.push_devices_to_ui();
                self.push_live_setup_to_ui();
            }
            Err(e) => self.push_toast(format!("Mute failed: {e}"), true),
        }
    }

    fn push_routing_status(&self) {
        let label = match self.routing_status {
            RoutingStatus::Unknown => "Unknown",
            RoutingStatus::Yes => "Yes",
            RoutingStatus::No => "No",
        };
        let ui_weak = self.ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_routing_status(SharedString::from(label));
            }
        });
    }

    fn route_app(&mut self, process_name: &str, device_index: usize) {
        let Some(dev) = self.active_devices.get(device_index).cloned() else {
            error!(
                "route_app: invalid device_index {} for '{}'",
                device_index, process_name
            );
            return;
        };
        self.route_app_by_id(process_name, &dev.id);
    }

    fn route_app_by_id(&mut self, process_name: &str, device_id: &str) {
        let dev_name = self
            .active_devices
            .iter()
            .find(|d| d.id == device_id)
            .map(|d| d.name.as_str())
            .unwrap_or("<unknown>");
        info!(
            "Routing target='{}' -> device_id='{}' ({})",
            process_name, device_id, dev_name
        );

        self.ensure_snapshot(process_name);
        let target = AppTarget::ProcessName(process_name.to_string());

        match self.app_state.set_app_output_device(&target, device_id) {
            Ok(()) => {
                info!(
                    "Routing succeeded for target='{}' -> device_id='{}'",
                    process_name, device_id
                );
                self.routing_status = RoutingStatus::Yes;
                self.push_routing_status();
                self.pending_route_verifies.push((
                    process_name.to_string(),
                    device_id.to_string(),
                    Instant::now() + Duration::from_secs(2),
                ));
                self.refresh_snapshot();
            }
            Err(AusplitError::RoutingUnavailable(msg)) => {
                error!(
                    "Routing unavailable for target='{}' -> '{}': {}",
                    process_name, device_id, msg
                );
                self.routing_status = RoutingStatus::No;
                self.push_routing_status();
                self.push_toast(format!("Routing unavailable: {msg}"), true);
                self.refresh_snapshot();
            }
            Err(e) => {
                error!(
                    "Routing failed for target='{}' -> '{}': {}",
                    process_name, device_id, e
                );
                self.push_toast(format!("Routing failed: {e}"), true);
                self.refresh_snapshot();
            }
        }
    }

    fn verify_pending_routes(&mut self, now: Instant) {
        let mut remaining = Vec::new();
        let mut to_check = Vec::new();
        for item in self.pending_route_verifies.drain(..) {
            if now >= item.2 {
                to_check.push((item.0, item.1));
            } else {
                remaining.push(item);
            }
        }
        self.pending_route_verifies = remaining;
        if to_check.is_empty() {
            return;
        }
        if let Ok(latest) = self.app_state.list_audio_sessions() {
            self.sessions = latest;
            self.push_mixer_to_ui();
            self.push_devices_to_ui();
            self.push_live_setup_to_ui();
        }
        for (proc_name, expected_id) in to_check {
            let needle = normalize_process_name(&proc_name);
            let moved = self.sessions.iter().any(|s| {
                s.pid != 0
                    && normalize_process_name(&s.process_name) == needle
                    && s.device_id == expected_id
            });
            if !moved {
                self.push_toast(
                    "Moved. If you still hear it on the old device, pause and play in the app once.".into(),
                    false,
                );
            }
        }
    }

    fn poll_meters(&mut self) {
        let visible = self.visible_grouped_apps();
        if visible.is_empty() {
            return;
        }

        let mut updated_peaks: Vec<(String, f32)> = Vec::with_capacity(visible.len());
        for (key, card) in visible {
            let target = AppTarget::ProcessName(card.process_name.to_string());
            let raw = self.app_state.get_app_peak_level(&target).unwrap_or(0.0);
            let prev = self.smoothed_peaks.get(&key).copied().unwrap_or(0.0);
            let alpha = if raw > prev { 0.65 } else { 0.20 };
            let smoothed = (prev + alpha * (raw - prev)).clamp(0.0, 1.0);
            let snapped = if smoothed < 0.005 { 0.0 } else { smoothed };
            self.smoothed_peaks.insert(key, snapped);
            updated_peaks.push((card.process_name.to_string(), snapped));
        }

        let ui_weak = self.ui_weak.clone();
        let mini_weak = self.mini_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let model = ui.get_mixer_apps();
                for row in 0..slint::Model::row_count(&model) {
                    if let Some(mut item) = slint::Model::row_data(&model, row) {
                        if let Some((_, p)) = updated_peaks
                            .iter()
                            .find(|(name, _)| *name == item.process_name.as_str())
                        {
                            if (item.peak - *p).abs() > 0.002 {
                                item.peak = *p;
                                slint::Model::set_row_data(&model, row, item);
                            }
                        }
                    }
                }
            }
            if let Some(mini) = mini_weak.upgrade() {
                if mini.get_is_open() {
                    let model = mini.get_apps();
                    for row in 0..slint::Model::row_count(&model) {
                        if let Some(mut item) = slint::Model::row_data(&model, row) {
                            if let Some((_, p)) = updated_peaks
                                .iter()
                                .find(|(name, _)| *name == item.process_name.as_str())
                            {
                                if (item.peak - *p).abs() > 0.002 {
                                    item.peak = *p;
                                    slint::Model::set_row_data(&model, row, item);
                                }
                            }
                        }
                    }
                }
            }
        });
    }
}

// ausplit-canary: ausplit-z2vc2ewtnda5
pub struct Controller {
    cmd_tx: Sender<WorkerCommand>,
    worker: Option<JoinHandle<()>>,
}

impl Controller {
    pub fn start(
        use_mock: bool,
        config_path: Option<PathBuf>,
        restore_on_exit_enabled: bool,
        ui_weak: Weak<MainWindow>,
        mini_weak: Weak<MiniMixerWindow>,
    ) -> Result<Self, String> {
        let (cmd_tx, cmd_rx) = unbounded::<WorkerCommand>();
        let cmd_tx_for_bridge = cmd_tx.clone();
        let (init_tx, init_rx) = unbounded::<Result<(), String>>();

        let worker = thread::Builder::new()
            .name("ausplit-backend-worker".into())
            .spawn(move || {
                let backend: Arc<dyn AudioBackend> = if use_mock {
                    Arc::new(crate::mock_backend::MockAudioBackend::new())
                } else {
                    match WindowsAudioBackend::new() {
                        Ok(b) => Arc::new(b),
                        Err(e) => {
                            let _ = init_tx.send(Err(format!("Audio backend init failed: {e}")));
                            return;
                        }
                    }
                };

                let app_state = match config_path {
                    Some(path) => AppState::with_config_path(backend, path),
                    None => AppState::new(backend),
                };

                let app_state = match app_state {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = init_tx.send(Err(format!("AppState init failed: {e}")));
                        return;
                    }
                };

                // Startup worker-thread COM/backend self-check.
                match (
                    app_state.list_output_devices(),
                    app_state.list_audio_sessions(),
                ) {
                    (Ok(devs), Ok(sess)) => {
                        info!(
                            "Worker self-check passed: {} output devices, {} sessions",
                            devs.len(),
                            sess.len()
                        );
                        let _ = init_tx.send(Ok(()));
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        let _ = init_tx.send(Err(format!("Worker self-check failed: {e}")));
                        return;
                    }
                }

                let mut ws = WorkerState {
                    app_state,
                    ui_weak,
                    mini_weak,
                    devices: Vec::new(),
                    active_devices: Vec::new(),
                    sessions: Vec::new(),
                    profiles: Vec::new(),
                    rules: Vec::new(),
                    selected_profile_editor: 0,
                    search_query: String::new(),
                    smoothed_peaks: HashMap::new(),
                    pending_volumes: HashMap::new(),
                    echo_suppress: HashMap::new(),
                    snapshots: HashMap::new(),
                    device_volumes: HashMap::new(),
                    pending_device_volumes: HashMap::new(),
                    device_drag_guard: HashMap::new(),
                    device_snapshots: HashMap::new(),
                    persisted_routes: HashMap::new(),
                    pending_route_verifies: Vec::new(),
                    restore_on_exit_enabled,
                    routing_status: RoutingStatus::Unknown,
                };
                ws.refresh_snapshot();

                let _event_bridge = ws
                    .app_state
                    .subscribe()
                    .ok()
                    .map(|rx| crate::events::EventBridge::start(rx, cmd_tx_for_bridge));

                loop {
                    // Flush any trailing-edge debounced slider values whose deadline elapsed.
                    let now = Instant::now();
                    let due: Vec<(String, f32)> = ws
                        .pending_volumes
                        .iter()
                        .filter_map(|(proc_name, (pct, deadline))| {
                            if now >= *deadline {
                                Some((proc_name.clone(), *pct))
                            } else {
                                None
                            }
                        })
                        .collect();
                    for (proc_name, pct) in due {
                        ws.pending_volumes.remove(&proc_name);
                        ws.apply_volume(&proc_name, pct);
                    }

                    let due_dev: Vec<(String, f32)> = ws
                        .pending_device_volumes
                        .iter()
                        .filter_map(|(dev_id, (pct, deadline))| {
                            if now >= *deadline {
                                Some((dev_id.clone(), *pct))
                            } else {
                                None
                            }
                        })
                        .collect();
                    for (dev_id, pct) in due_dev {
                        ws.pending_device_volumes.remove(&dev_id);
                        ws.apply_device_volume(&dev_id, pct);
                    }
                    ws.verify_pending_routes(now);

                    let cmd_res = if ws.pending_volumes.is_empty()
                        && ws.pending_device_volumes.is_empty()
                        && ws.pending_route_verifies.is_empty()
                    {
                        cmd_rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    } else {
                        cmd_rx.recv_timeout(Duration::from_millis(15))
                    };

                    match cmd_res {
                        Ok(WorkerCommand::RefreshAll) => ws.refresh_snapshot(),
                        Ok(WorkerCommand::VolumeEventsCoalesced(events)) => {
                            let now = Instant::now();
                            let mut changed = false;
                            for ev in events {
                                if let AudioEvent::VolumeChanged {
                                    session_id,
                                    pid,
                                    volume,
                                    muted,
                                } = ev
                                {
                                    for s in &mut ws.sessions {
                                        if s.session_id == session_id || (pid != 0 && s.pid == pid)
                                        {
                                            let key = normalize_process_name(&s.process_name);
                                            if ws
                                                .echo_suppress
                                                .get(&key)
                                                .is_some_and(|until| now < *until)
                                            {
                                                continue;
                                            }
                                            s.volume = volume.clamp(0.0, 1.0);
                                            s.muted = muted;
                                            changed = true;
                                        }
                                    }
                                }
                            }
                            if changed {
                                ws.push_mixer_to_ui();
                            }
                        }
                        Ok(WorkerCommand::SearchChanged(q)) => {
                            ws.search_query = q;
                            ws.push_mixer_to_ui();
                        }
                        Ok(WorkerCommand::VolumeMoved { process_name, pct }) => {
                            ws.pending_volumes.insert(
                                process_name,
                                (pct, Instant::now() + Duration::from_millis(50)),
                            );
                        }
                        Ok(WorkerCommand::VolumeReleased { process_name, pct }) => {
                            ws.pending_volumes.remove(&process_name);
                            ws.apply_volume(&process_name, pct);
                        }
                        Ok(WorkerCommand::ToggleMute {
                            process_name,
                            muted,
                        }) => {
                            ws.apply_mute(&process_name, muted);
                        }
                        Ok(WorkerCommand::RouteApp {
                            process_name,
                            device_index,
                        }) => {
                            ws.route_app(&process_name, device_index);
                        }
                        Ok(WorkerCommand::RouteAppById {
                            process_name,
                            device_id,
                        }) => {
                            ws.route_app_by_id(&process_name, &device_id);
                        }
                        Ok(WorkerCommand::ApplyProfile(idx)) => {
                            if let Some(prof) = ws.profiles.get(idx).cloned() {
                                for entry in &prof.entries {
                                    ws.ensure_snapshot(&entry.process_name);
                                }
                                match ws.app_state.apply_profile(&prof.name) {
                                    Ok(()) => {
                                        ws.refresh_snapshot();
                                        ws.push_toast(
                                            format!("Applied profile '{}'", prof.name),
                                            false,
                                        );
                                    }
                                    Err(e) => ws.push_toast(
                                        format!("Failed to apply '{}': {e}", prof.name),
                                        true,
                                    ),
                                }
                            }
                        }
                        Ok(WorkerCommand::SaveCurrentProfile(name)) => {
                            let trimmed = name.trim().to_string();
                            if trimmed.is_empty() {
                                ws.push_toast("Profile name cannot be empty".into(), true);
                            } else {
                                match ws.app_state.capture_current_as_profile(&trimmed) {
                                    Ok(_) => {
                                        ws.refresh_snapshot();
                                        ws.push_toast(format!("Saved profile '{trimmed}'"), false);
                                    }
                                    Err(e) => ws.push_toast(
                                        format!("Failed to save '{trimmed}': {e}"),
                                        true,
                                    ),
                                }
                            }
                        }
                        Ok(WorkerCommand::SelectProfileEditor(idx)) => {
                            ws.selected_profile_editor = idx;
                            ws.push_profiles_to_ui();
                        }
                        Ok(WorkerCommand::CreateNewProfile(name)) => {
                            let trimmed = name.trim().to_string();
                            if trimmed.is_empty() {
                                ws.push_toast("Profile name cannot be empty".into(), true);
                            } else {
                                let prof = Profile {
                                    name: trimmed.clone(),
                                    entries: Vec::new(),
                                };
                                match ws.app_state.upsert_profile(prof) {
                                    Ok(()) => {
                                        ws.refresh_snapshot();
                                        if let Some(pos) = ws
                                            .profiles
                                            .iter()
                                            .position(|p| p.name.eq_ignore_ascii_case(&trimmed))
                                        {
                                            ws.selected_profile_editor = pos;
                                            ws.push_profiles_to_ui();
                                        }
                                        ws.push_toast(
                                            format!("Created profile '{trimmed}'"),
                                            false,
                                        );
                                    }
                                    Err(e) => ws
                                        .push_toast(format!("Failed to create profile: {e}"), true),
                                }
                            }
                        }
                        Ok(WorkerCommand::RenameProfile { index, new_name }) => {
                            let trimmed = new_name.trim().to_string();
                            if trimmed.is_empty() {
                                ws.push_toast("Profile name cannot be empty".into(), true);
                            } else if let Some(old) = ws.profiles.get(index).cloned() {
                                if !old.name.eq_ignore_ascii_case(&trimmed) {
                                    let updated = Profile {
                                        name: trimmed.clone(),
                                        entries: old.entries,
                                    };
                                    if let Err(e) = ws.app_state.upsert_profile(updated) {
                                        ws.push_toast(format!("Rename failed: {e}"), true);
                                    } else {
                                        let _ = ws.app_state.delete_profile(&old.name);
                                        ws.refresh_snapshot();
                                        if let Some(pos) = ws
                                            .profiles
                                            .iter()
                                            .position(|p| p.name.eq_ignore_ascii_case(&trimmed))
                                        {
                                            ws.selected_profile_editor = pos;
                                            ws.push_profiles_to_ui();
                                        }
                                        ws.push_toast(format!("Renamed to '{trimmed}'"), false);
                                    }
                                }
                            }
                        }
                        Ok(WorkerCommand::DuplicateProfile(idx)) => {
                            if let Some(orig) = ws.profiles.get(idx).cloned() {
                                let copy_name = format!("{} Copy", orig.name);
                                let copy = Profile {
                                    name: copy_name.clone(),
                                    entries: orig.entries,
                                };
                                match ws.app_state.upsert_profile(copy) {
                                    Ok(()) => {
                                        ws.refresh_snapshot();
                                        if let Some(pos) = ws
                                            .profiles
                                            .iter()
                                            .position(|p| p.name.eq_ignore_ascii_case(&copy_name))
                                        {
                                            ws.selected_profile_editor = pos;
                                            ws.push_profiles_to_ui();
                                        }
                                        ws.push_toast(format!("Duplicated '{copy_name}'"), false);
                                    }
                                    Err(e) => ws.push_toast(format!("Duplicate failed: {e}"), true),
                                }
                            }
                        }
                        Ok(WorkerCommand::DeleteProfile(idx)) => {
                            if let Some(prof) = ws.profiles.get(idx).cloned() {
                                match ws.app_state.delete_profile(&prof.name) {
                                    Ok(_) => {
                                        ws.refresh_snapshot();
                                        ws.push_toast(
                                            format!("Deleted profile '{}'", prof.name),
                                            false,
                                        );
                                    }
                                    Err(e) => ws.push_toast(format!("Delete failed: {e}"), true),
                                }
                            }
                        }
                        Ok(WorkerCommand::AddProfileRow {
                            profile_index,
                            process_name,
                        }) => {
                            let proc_trimmed = process_name.trim().to_string();
                            if proc_trimmed.is_empty() {
                                ws.push_toast("Process name cannot be empty".into(), true);
                            } else if let Some(mut prof) = ws.profiles.get(profile_index).cloned() {
                                let needle = normalize_process_name(&proc_trimmed);
                                let current_sess = ws
                                    .sessions
                                    .iter()
                                    .find(|s| normalize_process_name(&s.process_name) == needle);
                                let (device_name, device_id, volume, muted) = match current_sess {
                                    Some(s) => {
                                        let dname = ws
                                            .devices
                                            .iter()
                                            .find(|d| d.id == s.device_id)
                                            .map(|d| d.name.clone())
                                            .unwrap_or_default();
                                        (
                                            dname,
                                            Some(s.device_id.clone()),
                                            Some(s.volume.clamp(0.0, 1.0)),
                                            Some(s.muted),
                                        )
                                    }
                                    None => {
                                        let fallback = ws.active_devices.first();
                                        (
                                            fallback.map(|d| d.name.clone()).unwrap_or_default(),
                                            fallback.map(|d| d.id.clone()),
                                            Some(0.5),
                                            Some(false),
                                        )
                                    }
                                };
                                prof.entries.push(ProfileEntry {
                                    process_name: proc_trimmed,
                                    device_name,
                                    device_id,
                                    volume,
                                    muted,
                                });
                                if let Err(e) = ws.app_state.upsert_profile(prof) {
                                    ws.push_toast(format!("Save failed: {e}"), true);
                                } else {
                                    ws.refresh_snapshot();
                                }
                            }
                        }
                        Ok(WorkerCommand::RemoveProfileRow {
                            profile_index,
                            row_index,
                        }) => {
                            if let Some(mut prof) = ws.profiles.get(profile_index).cloned() {
                                if row_index < prof.entries.len() {
                                    prof.entries.remove(row_index);
                                    if let Err(e) = ws.app_state.upsert_profile(prof) {
                                        ws.push_toast(format!("Save failed: {e}"), true);
                                    } else {
                                        ws.refresh_snapshot();
                                    }
                                }
                            }
                        }
                        Ok(WorkerCommand::ProfileRowDeviceChanged {
                            profile_index,
                            row_index,
                            device_index,
                        }) => {
                            if let (Some(mut prof), Some(dev)) = (
                                ws.profiles.get(profile_index).cloned(),
                                ws.active_devices.get(device_index).cloned(),
                            ) {
                                if let Some(entry) = prof.entries.get_mut(row_index) {
                                    entry.device_name = dev.name;
                                    entry.device_id = Some(dev.id);
                                    if let Err(e) = ws.app_state.upsert_profile(prof) {
                                        ws.push_toast(format!("Save failed: {e}"), true);
                                    } else {
                                        ws.refresh_snapshot();
                                    }
                                }
                            }
                        }
                        Ok(WorkerCommand::ProfileRowVolumeChanged {
                            profile_index,
                            row_index,
                            volume_pct,
                        }) => {
                            if let Some(mut prof) = ws.profiles.get(profile_index).cloned() {
                                if let Some(entry) = prof.entries.get_mut(row_index) {
                                    entry.volume =
                                        Some((volume_pct as f32 / 100.0).clamp(0.0, 1.0));
                                    if let Err(e) = ws.app_state.upsert_profile(prof) {
                                        ws.push_toast(format!("Save failed: {e}"), true);
                                    } else {
                                        ws.refresh_snapshot();
                                    }
                                }
                            }
                        }
                        Ok(WorkerCommand::ProfileRowToggleMute {
                            profile_index,
                            row_index,
                            muted,
                        }) => {
                            if let Some(mut prof) = ws.profiles.get(profile_index).cloned() {
                                if let Some(entry) = prof.entries.get_mut(row_index) {
                                    entry.muted = Some(muted);
                                    if let Err(e) = ws.app_state.upsert_profile(prof) {
                                        ws.push_toast(format!("Save failed: {e}"), true);
                                    } else {
                                        ws.refresh_snapshot();
                                    }
                                }
                            }
                        }
                        Ok(WorkerCommand::AddRule {
                            process_name,
                            device_index,
                        }) => {
                            let trimmed = process_name.trim().to_string();
                            if trimmed.is_empty() {
                                ws.push_toast("Process name cannot be empty".into(), true);
                            } else if let Some(dev) = ws.active_devices.get(device_index).cloned() {
                                let rule = AutoRule {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    process_name: trimmed,
                                    device_name: dev.name,
                                    device_id: Some(dev.id),
                                    enabled: true,
                                };
                                if let Err(e) = ws.app_state.add_rule(rule) {
                                    ws.push_toast(format!("Failed to add rule: {e}"), true);
                                } else {
                                    ws.refresh_snapshot();
                                }
                            } else {
                                ws.push_toast("No active output device selected".into(), true);
                            }
                        }
                        Ok(WorkerCommand::RuleDeviceChanged { id, device_index }) => {
                            if let (Some(mut rule), Some(dev)) = (
                                ws.rules.iter().find(|r| r.id == id).cloned(),
                                ws.active_devices.get(device_index).cloned(),
                            ) {
                                rule.device_name = dev.name;
                                rule.device_id = Some(dev.id);
                                if let Err(e) = ws.app_state.add_rule(rule) {
                                    ws.push_toast(format!("Failed to update rule: {e}"), true);
                                } else {
                                    ws.refresh_snapshot();
                                }
                            }
                        }
                        Ok(WorkerCommand::RuleToggled { id, enabled }) => {
                            if let Some(mut rule) = ws.rules.iter().find(|r| r.id == id).cloned() {
                                rule.enabled = enabled;
                                if let Err(e) = ws.app_state.add_rule(rule) {
                                    ws.push_toast(format!("Failed to toggle rule: {e}"), true);
                                } else {
                                    ws.refresh_snapshot();
                                }
                            }
                        }
                        Ok(WorkerCommand::RuleDeleted(id)) => {
                            if let Err(e) = ws.app_state.remove_rule(&id) {
                                ws.push_toast(format!("Failed to delete rule: {e}"), true);
                            } else {
                                ws.refresh_snapshot();
                            }
                        }
                        Ok(WorkerCommand::ResetAllAppsToDefault) => {
                            let mut seen = std::collections::BTreeSet::new();
                            let mut targets = Vec::new();
                            for s in &ws.sessions {
                                if s.pid == 0 || s.process_name.trim().is_empty() {
                                    continue;
                                }
                                let key = normalize_process_name(&s.process_name);
                                if seen.insert(key) {
                                    targets.push(s.process_name.clone());
                                }
                            }
                            let mut count = 0usize;
                            for proc_name in targets {
                                match ws
                                    .app_state
                                    .reset_app_to_default(&AppTarget::ProcessName(proc_name))
                                {
                                    Ok(()) => {
                                        ws.routing_status = RoutingStatus::Yes;
                                        count += 1;
                                    }
                                    Err(AusplitError::RoutingUnavailable(msg)) => {
                                        ws.routing_status = RoutingStatus::No;
                                        ws.push_routing_status();
                                        ws.push_toast(format!("Routing unavailable: {msg}"), true);
                                        break;
                                    }
                                    Err(_) => {}
                                }
                            }
                            ws.snapshots.clear();
                            ws.push_routing_status();
                            ws.refresh_snapshot();
                            if count > 0 {
                                ws.push_toast(
                                    format!("Reset {count} app(s) to default device"),
                                    false,
                                );
                            }
                        }
                        Ok(WorkerCommand::HotkeyMuteMusic) => {
                            const MUSIC_APPS: &[&str] = &[
                                "spotify",
                                "musicbee",
                                "foobar2000",
                                "vlc",
                                "tidal",
                                "applemusic",
                                "chrome",
                            ];
                            let mut toggled = false;
                            for candidate in MUSIC_APPS {
                                let matching: Vec<&AudioSession> = ws
                                    .sessions
                                    .iter()
                                    .filter(|s| {
                                        s.pid != 0
                                            && normalize_process_name(&s.process_name) == *candidate
                                    })
                                    .collect();
                                if !matching.is_empty() {
                                    let next_mute = !matching.iter().all(|s| s.muted);
                                    let pname = matching[0].process_name.clone();
                                    ws.apply_mute(&pname, next_mute);
                                    ws.push_toast(
                                        format!(
                                            "{} {}",
                                            pname,
                                            if next_mute { "muted" } else { "unmuted" }
                                        ),
                                        false,
                                    );
                                    toggled = true;
                                    break;
                                }
                            }
                            if !toggled {
                                ws.push_toast("No music app running".into(), false);
                            }
                        }
                        Ok(WorkerCommand::HotkeyNextProfile) => {
                            if !ws.profiles.is_empty() {
                                let ui_weak = ws.ui_weak.clone();
                                let prof_names: Vec<String> =
                                    ws.profiles.iter().map(|p| p.name.clone()).collect();
                                let cur = ws.selected_profile_editor;
                                let next = (cur + 1) % prof_names.len();
                                let name = prof_names[next].clone();
                                ws.selected_profile_editor = next;
                                match ws.app_state.apply_profile(&name) {
                                    Ok(()) => {
                                        ws.refresh_snapshot();
                                        let _ = slint::invoke_from_event_loop(move || {
                                            if let Some(ui) = ui_weak.upgrade() {
                                                ui.set_selected_profile_index(next as i32);
                                            }
                                        });
                                        ws.push_toast(format!("Switched to '{name}'"), false);
                                    }
                                    Err(e) => {
                                        ws.push_toast(format!("Profile switch failed: {e}"), true)
                                    }
                                }
                            }
                        }
                        Ok(WorkerCommand::SetRestoreOnExit(enabled)) => {
                            ws.restore_on_exit_enabled = enabled;
                        }
                        Ok(WorkerCommand::DeviceVolumeMoved { device_id, pct }) => {
                            ws.device_drag_guard.insert(
                                device_id.clone(),
                                Instant::now() + Duration::from_millis(300),
                            );
                            ws.pending_device_volumes.insert(
                                device_id,
                                (pct, Instant::now() + Duration::from_millis(50)),
                            );
                        }
                        Ok(WorkerCommand::DeviceVolumeReleased { device_id, pct }) => {
                            ws.pending_device_volumes.remove(&device_id);
                            ws.apply_device_volume(&device_id, pct);
                        }
                        Ok(WorkerCommand::DeviceToggleMute { device_id, muted }) => {
                            ws.apply_device_mute(&device_id, muted);
                        }
                        Ok(WorkerCommand::PollDeviceVolumes) => ws.poll_device_volumes(),
                        Ok(WorkerCommand::RestoreDeviceVolumes) => {
                            let count = ws.device_snapshots.len();
                            ws.restore_device_volumes();
                            ws.refresh_snapshot();
                            if count > 0 {
                                ws.push_toast(
                                    format!("Restored volume for {count} device(s)"),
                                    false,
                                );
                            } else {
                                ws.push_toast("No device volumes were modified".into(), false);
                            }
                        }
                        Ok(WorkerCommand::PollMeters) => ws.poll_meters(),
                        Ok(WorkerCommand::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                            ws.restore_on_exit();
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn backend worker: {e}"))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                cmd_tx,
                worker: Some(worker),
            }),
            Ok(Err(e)) => {
                error!("{e}");
                let _ = worker.join();
                Err(e)
            }
            Err(e) => {
                let _ = worker.join();
                Err(format!("Worker initialization channel failed: {e}"))
            }
        }
    }

    pub fn sender(&self) -> Sender<WorkerCommand> {
        self.cmd_tx.clone()
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(WorkerCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use ausplit::{
        normalize_process_name, AppState, AudioBackend, AudioDevice, AudioEvent, AudioSession,
        AusplitError, ConnectionType, DeviceState, Profile, ProfileEntry,
    };
    use slint::Weak;

    use super::{
        build_device_picker_state, compute_device_labels, ordered_active_devices, RoutingStatus,
        WorkerState,
    };
    use crate::mock_backend::MockAudioBackend;

    fn make_test_worker(mock: Arc<MockAudioBackend>, restore_enabled: bool) -> WorkerState {
        let cfg = std::env::temp_dir().join(format!(
            "ausplit-ui-ctrl-test-{}.json",
            uuid::Uuid::new_v4()
        ));
        let app_state = AppState::with_config_path(mock, cfg).expect("app_state");
        let devices = app_state.list_output_devices().expect("devices");
        let active_devices: Vec<_> = devices
            .iter()
            .filter(|d| d.state == ausplit::DeviceState::Active)
            .cloned()
            .collect();
        let mut device_volumes = HashMap::new();
        for d in &active_devices {
            if let Ok(dv) = app_state.get_device_volume(&d.id) {
                device_volumes.insert(d.id.clone(), dv);
            }
        }
        let sessions = app_state.list_audio_sessions().expect("sessions");

        WorkerState {
            app_state,
            ui_weak: Weak::default(),
            mini_weak: Weak::default(),
            devices,
            active_devices,
            sessions,
            profiles: Vec::new(),
            rules: Vec::new(),
            selected_profile_editor: 0,
            search_query: String::new(),
            smoothed_peaks: HashMap::new(),
            pending_volumes: HashMap::new(),
            echo_suppress: HashMap::new(),
            snapshots: HashMap::new(),
            device_volumes,
            pending_device_volumes: HashMap::new(),
            device_drag_guard: HashMap::new(),
            device_snapshots: HashMap::new(),
            persisted_routes: HashMap::new(),
            pending_route_verifies: Vec::new(),
            restore_on_exit_enabled: restore_enabled,
            routing_status: RoutingStatus::Unknown,
        }
    }

    #[test]
    fn restore_on_exit_restores_route_volume_and_mute_on_mock_backend() {
        let mock = Arc::new(MockAudioBackend::new());
        let mut ws = make_test_worker(Arc::clone(&mock), true);

        // Original Valorant.exe: device mock-wired-hp, volume 0.85, muted false
        ws.route_app("Valorant.exe", 0); // route to mock-bt-jbl
        ws.apply_volume("Valorant.exe", 35.0);
        ws.apply_mute("Valorant.exe", true);

        let changed = mock
            .list_audio_sessions()
            .expect("sessions")
            .into_iter()
            .find(|s| normalize_process_name(&s.process_name) == "valorant")
            .expect("valorant present");
        assert_eq!(changed.device_id, "mock-bt-jbl");
        assert!((changed.volume - 0.35).abs() < 0.001);
        assert!(changed.muted);

        ws.restore_on_exit();

        let restored = mock
            .list_audio_sessions()
            .expect("sessions")
            .into_iter()
            .find(|s| normalize_process_name(&s.process_name) == "valorant")
            .expect("valorant still present");
        assert_eq!(restored.device_id, "mock-bt-jbl"); // mock system default
        assert!((restored.volume - 0.85).abs() < 0.001);
        assert!(!restored.muted);
    }

    #[test]
    fn restore_on_exit_skips_disappeared_app_without_error() {
        let mock = Arc::new(MockAudioBackend::new());
        let mut ws = make_test_worker(Arc::clone(&mock), true);

        ws.apply_volume("Discord.exe", 20.0);
        mock.remove_process_for_test("Discord.exe");

        // Must not panic or fail when Discord.exe is no longer running.
        ws.restore_on_exit();
        assert!(ws.snapshots.is_empty());
    }

    #[test]
    fn device_volume_snapshot_and_restore_on_exit() {
        let mock = Arc::new(MockAudioBackend::new());
        let mut ws = make_test_worker(Arc::clone(&mock), true);

        // Original mock-wired-hp volume is 0.75, muted false
        ws.apply_device_volume("mock-wired-hp", 25.0);
        ws.apply_device_mute("mock-wired-hp", true);

        let changed = mock.get_device_volume("mock-wired-hp").expect("dv");
        assert!((changed.volume - 0.25).abs() < 0.001);
        assert!(changed.muted);

        ws.restore_on_exit();

        let restored = mock.get_device_volume("mock-wired-hp").expect("dv");
        assert!((restored.volume - 0.75).abs() < 0.001);
        assert!(!restored.muted);
    }

    #[test]
    fn applying_profile_does_not_change_device_volume_or_mute() {
        let mock = Arc::new(MockAudioBackend::new());
        let ws = make_test_worker(Arc::clone(&mock), true);

        let before_bt = mock.get_device_volume("mock-bt-jbl").expect("bt");
        let before_hp = mock.get_device_volume("mock-wired-hp").expect("hp");

        ws.app_state
            .upsert_profile(Profile {
                name: "TestProf".into(),
                entries: vec![ProfileEntry {
                    process_name: "Valorant.exe".into(),
                    device_name: "JBL Flip 6 (Bluetooth)".into(),
                    device_id: None,
                    volume: Some(0.5),
                    muted: Some(false),
                }],
            })
            .expect("upsert");
        ws.app_state.apply_profile("TestProf").expect("apply");

        let after_bt = mock.get_device_volume("mock-bt-jbl").expect("bt");
        let after_hp = mock.get_device_volume("mock-wired-hp").expect("hp");
        assert_eq!(before_bt, after_bt);
        assert_eq!(before_hp, after_hp);
        assert!(ws.device_snapshots.is_empty());
    }

    #[test]
    fn live_setup_groups_sessions_by_device_with_default_first() {
        let mock = Arc::new(MockAudioBackend::new());
        let ws = make_test_worker(Arc::clone(&mock), true);

        let (app_rows, dev_rows) = ws.build_live_setup_data();
        assert_eq!(dev_rows.len(), 3);
        assert_eq!(dev_rows[0].id.as_str(), "mock-bt-jbl");
        assert_eq!(app_rows.len(), 4);
    }

    fn make_dev(id: &str, name: &str, is_default: bool, state: DeviceState) -> AudioDevice {
        AudioDevice {
            id: id.into(),
            name: name.into(),
            is_default,
            state,
            connection_type: ConnectionType::Wired,
        }
    }

    #[test]
    fn device_picker_button_counts_for_0_1_2_3_and_5_devices() {
        // 0 devices
        let p0 = build_device_picker_state(&[], "");
        assert_eq!(p0.visible_buttons.len(), 0);
        assert_eq!(p0.overflow_items.len(), 0);
        assert!(!p0.single_device);

        // 1 device
        let d1 = vec![make_dev(
            "1",
            "Headphones (Realtek)",
            true,
            DeviceState::Active,
        )];
        let p1 = build_device_picker_state(&d1, "1");
        assert_eq!(p1.visible_buttons.len(), 1);
        assert!(p1.visible_buttons[0].selected);
        assert!(p1.single_device);
        assert_eq!(p1.overflow_items.len(), 0);

        // 2 devices
        let d2 = vec![
            make_dev("1", "Headphones (Realtek)", true, DeviceState::Active),
            make_dev("2", "Speakers (Realtek)", false, DeviceState::Active),
        ];
        let p2 = build_device_picker_state(&d2, "2");
        assert_eq!(p2.visible_buttons.len(), 2);
        assert!(!p2.single_device);
        assert!(p2.visible_buttons[1].selected);
        assert_eq!(p2.overflow_items.len(), 0);

        // 3 devices
        let d3 = vec![
            make_dev("1", "Headphones (Realtek)", true, DeviceState::Active),
            make_dev("2", "Speakers (Realtek)", false, DeviceState::Active),
            make_dev("3", "Virtual Cable", false, DeviceState::Active),
        ];
        let p3 = build_device_picker_state(&d3, "3");
        assert_eq!(p3.visible_buttons.len(), 3);
        assert_eq!(p3.overflow_items.len(), 0);

        // 5 devices -> 3 visible + 2 in overflow
        let d5 = vec![
            make_dev("1", "Headphones (Realtek)", true, DeviceState::Active),
            make_dev("2", "Speakers (Realtek)", false, DeviceState::Active),
            make_dev("3", "Soundbar (Bluetooth)", false, DeviceState::Active),
            make_dev("4", "Monitor Speakers (HDMI)", false, DeviceState::Active),
            make_dev("5", "Virtual Cable", false, DeviceState::Active),
        ];
        let p5 = build_device_picker_state(&d5, "1");
        assert_eq!(p5.visible_buttons.len(), 3);
        assert_eq!(p5.overflow_items.len(), 2);
        assert_eq!(p5.overflow_label, "+2");
        assert!(!p5.overflow_selected);

        // Selected device in overflow -> overflow button becomes selected with short name
        let p5_ov = build_device_picker_state(&d5, "4");
        assert!(p5_ov.overflow_selected);
        assert_eq!(p5_ov.overflow_label, "Monitor Speakers");
        assert!(p5_ov.overflow_items[0].selected);
    }

    #[test]
    fn device_labels_handle_collisions_and_truncation() {
        let devs = vec![
            make_dev("1", "Headphones (Realtek)", true, DeviceState::Active),
            make_dev(
                "2",
                "Headphones (Bluetooth Speaker)",
                false,
                DeviceState::Active,
            ),
            make_dev("3", "Speakers (Realtek)", false, DeviceState::Active),
        ];
        let labels = compute_device_labels(&devs);
        assert_eq!(labels[0], "Headphones · Realtek");
        assert_eq!(labels[1], "Headphones · Blueto...");
        assert_eq!(labels[2], "Speakers");
        assert!(labels[1].chars().count() <= 22);
    }

    #[test]
    fn device_removed_event_falls_back_to_default_device() {
        let devs = ordered_active_devices(&[
            make_dev("1", "Speakers (Realtek)", true, DeviceState::Active),
            make_dev("2", "Headphones (BT)", false, DeviceState::Unplugged),
        ]);
        let picker = build_device_picker_state(&devs, "2");
        assert_eq!(picker.visible_buttons.len(), 1);
        assert!(picker.visible_buttons[0].selected);
        assert_eq!(picker.visible_buttons[0].id.as_str(), "1");
    }

    struct FailingRouteBackend {
        inner: MockAudioBackend,
    }

    impl AudioBackend for FailingRouteBackend {
        fn list_output_devices(&self) -> ausplit::Result<Vec<AudioDevice>> {
            self.inner.list_output_devices()
        }
        fn list_audio_sessions(&self) -> ausplit::Result<Vec<AudioSession>> {
            self.inner.list_audio_sessions()
        }
        fn set_app_output_device(
            &self,
            _target: &ausplit::AppTarget,
            _device_id: &str,
        ) -> ausplit::Result<()> {
            Err(AusplitError::RoutingUnavailable("test failure".into()))
        }
        fn reset_app_to_default(&self, target: &ausplit::AppTarget) -> ausplit::Result<()> {
            self.inner.reset_app_to_default(target)
        }
        fn set_app_volume(&self, target: &ausplit::AppTarget, volume: f32) -> ausplit::Result<()> {
            self.inner.set_app_volume(target, volume)
        }
        fn set_app_mute(&self, target: &ausplit::AppTarget, muted: bool) -> ausplit::Result<()> {
            self.inner.set_app_mute(target, muted)
        }
        fn get_app_peak_level(&self, target: &ausplit::AppTarget) -> ausplit::Result<f32> {
            self.inner.get_app_peak_level(target)
        }
        fn get_device_volume(&self, device_id: &str) -> ausplit::Result<ausplit::DeviceVolume> {
            self.inner.get_device_volume(device_id)
        }
        fn set_device_volume(&self, device_id: &str, volume: f32) -> ausplit::Result<()> {
            self.inner.set_device_volume(device_id, volume)
        }
        fn set_device_mute(&self, device_id: &str, muted: bool) -> ausplit::Result<()> {
            self.inner.set_device_mute(device_id, muted)
        }
        fn subscribe(&self) -> ausplit::Result<crossbeam_channel::Receiver<AudioEvent>> {
            self.inner.subscribe()
        }
    }

    #[test]
    fn route_failure_reverts_selection_to_backend_device() {
        let cfg = std::env::temp_dir().join(format!(
            "ausplit-ui-fail-route-{}.json",
            uuid::Uuid::new_v4()
        ));
        let backend = Arc::new(FailingRouteBackend {
            inner: MockAudioBackend::new(),
        });
        let app_state = AppState::with_config_path(backend, cfg).expect("app_state");
        let devices = app_state.list_output_devices().expect("devices");
        let active_devices = ordered_active_devices(&devices);
        let sessions = app_state.list_audio_sessions().expect("sessions");

        let mut ws = WorkerState {
            app_state,
            ui_weak: Weak::default(),
            mini_weak: Weak::default(),
            devices,
            active_devices,
            sessions,
            profiles: Vec::new(),
            rules: Vec::new(),
            selected_profile_editor: 0,
            search_query: String::new(),
            smoothed_peaks: HashMap::new(),
            pending_volumes: HashMap::new(),
            echo_suppress: HashMap::new(),
            snapshots: HashMap::new(),
            device_volumes: HashMap::new(),
            pending_device_volumes: HashMap::new(),
            device_drag_guard: HashMap::new(),
            device_snapshots: HashMap::new(),
            persisted_routes: HashMap::new(),
            pending_route_verifies: Vec::new(),
            restore_on_exit_enabled: true,
            routing_status: RoutingStatus::Unknown,
        };

        // Try routing Valorant.exe (originally on mock-wired-hp) to mock-bt-jbl
        ws.route_app_by_id("Valorant.exe", "mock-bt-jbl");
        assert_eq!(ws.routing_status, RoutingStatus::No);
        let (rows, _) = ws.build_live_setup_data();
        let val = rows
            .iter()
            .find(|r| r.process_name.as_str() == "Valorant.exe")
            .expect("valorant row");
        // Selection must remain on mock-wired-hp
        assert!(val
            .visible_buttons
            .iter()
            .any(|b| b.id.as_str() == "mock-wired-hp" && b.selected));
    }

    #[test]
    fn route_updates_selected_device_even_when_old_session_lingers() {
        // Simulates Chromium keeping an old session on dev-1 after SetPersistedDefaultAudioEndpoint
        // routes the process to dev-2.
        struct LingeringSessionBackend {
            devices: Vec<AudioDevice>,
            persisted: std::sync::Mutex<HashMap<String, String>>,
        }

        impl AudioBackend for LingeringSessionBackend {
            fn list_output_devices(&self) -> ausplit::Result<Vec<AudioDevice>> {
                Ok(self.devices.clone())
            }
            fn list_audio_sessions(&self) -> ausplit::Result<Vec<AudioSession>> {
                Ok(vec![AudioSession {
                    session_id: "s-brave-old".into(),
                    pid: 9001,
                    process_name: "brave.exe".into(),
                    exe_path: None,
                    display_name: "Brave".into(),
                    volume: 1.0,
                    muted: false,
                    device_id: "dev-1".into(), // still reports old device!
                    is_active: true,
                }])
            }
            fn set_app_output_device(
                &self,
                target: &ausplit::AppTarget,
                device_id: &str,
            ) -> ausplit::Result<()> {
                if let ausplit::AppTarget::ProcessName(n) = target {
                    if let Ok(mut p) = self.persisted.lock() {
                        p.insert(normalize_process_name(n), device_id.to_string());
                    }
                }
                Ok(())
            }
            fn reset_app_to_default(&self, _target: &ausplit::AppTarget) -> ausplit::Result<()> {
                Ok(())
            }
            fn get_app_output_device(
                &self,
                target: &ausplit::AppTarget,
            ) -> ausplit::Result<Option<String>> {
                if let ausplit::AppTarget::ProcessName(n) = target {
                    if let Ok(p) = self.persisted.lock() {
                        return Ok(p.get(&normalize_process_name(n)).cloned());
                    }
                }
                Ok(None)
            }
            fn set_app_volume(&self, _t: &ausplit::AppTarget, _v: f32) -> ausplit::Result<()> {
                Ok(())
            }
            fn set_app_mute(&self, _t: &ausplit::AppTarget, _m: bool) -> ausplit::Result<()> {
                Ok(())
            }
            fn get_app_peak_level(&self, _t: &ausplit::AppTarget) -> ausplit::Result<f32> {
                Ok(0.0)
            }
            fn get_device_volume(&self, _id: &str) -> ausplit::Result<ausplit::DeviceVolume> {
                Ok(ausplit::DeviceVolume {
                    volume: 1.0,
                    muted: false,
                })
            }
            fn set_device_volume(&self, _id: &str, _v: f32) -> ausplit::Result<()> {
                Ok(())
            }
            fn set_device_mute(&self, _id: &str, _m: bool) -> ausplit::Result<()> {
                Ok(())
            }
            fn subscribe(&self) -> ausplit::Result<crossbeam_channel::Receiver<AudioEvent>> {
                let (_tx, rx) = crossbeam_channel::unbounded();
                Ok(rx)
            }
        }

        let cfg =
            std::env::temp_dir().join(format!("ausplit-ui-linger-{}.json", uuid::Uuid::new_v4()));
        let backend = Arc::new(LingeringSessionBackend {
            devices: vec![
                make_dev("dev-1", "Headphones (Realtek)", true, DeviceState::Active),
                make_dev("dev-2", "Speakers (Realtek)", false, DeviceState::Active),
            ],
            persisted: std::sync::Mutex::new(HashMap::new()),
        });
        let app_state = AppState::with_config_path(backend, cfg).expect("app_state");
        let devices = app_state.list_output_devices().expect("devices");
        let active_devices = ordered_active_devices(&devices);
        let sessions = app_state.list_audio_sessions().expect("sessions");

        let mut ws = WorkerState {
            app_state,
            ui_weak: Weak::default(),
            mini_weak: Weak::default(),
            devices,
            active_devices,
            sessions,
            profiles: Vec::new(),
            rules: Vec::new(),
            selected_profile_editor: 0,
            search_query: String::new(),
            smoothed_peaks: HashMap::new(),
            pending_volumes: HashMap::new(),
            echo_suppress: HashMap::new(),
            snapshots: HashMap::new(),
            device_volumes: HashMap::new(),
            pending_device_volumes: HashMap::new(),
            device_drag_guard: HashMap::new(),
            device_snapshots: HashMap::new(),
            persisted_routes: HashMap::new(),
            pending_route_verifies: Vec::new(),
            restore_on_exit_enabled: true,
            routing_status: RoutingStatus::Unknown,
        };

        ws.route_app_by_id("brave.exe", "dev-2");
        let (rows, _) = ws.build_live_setup_data();
        let brave = rows
            .iter()
            .find(|r| r.process_name.as_str() == "brave.exe")
            .expect("brave row");
        assert!(brave
            .visible_buttons
            .iter()
            .any(|b| b.id.as_str() == "dev-2" && b.selected));
    }

    #[test]
    fn build_live_setup_prefers_active_session_over_inactive() {
        let mock = Arc::new(MockAudioBackend::new());
        let mut ws = make_test_worker(Arc::clone(&mock), true);
        ws.sessions = vec![
            AudioSession {
                session_id: "s-inactive".into(),
                pid: 100,
                process_name: "brave.exe".into(),
                exe_path: None,
                display_name: "Brave".into(),
                volume: 1.0,
                muted: false,
                device_id: "mock-bt-jbl".into(),
                is_active: false,
            },
            AudioSession {
                session_id: "s-active".into(),
                pid: 101,
                process_name: "brave.exe".into(),
                exe_path: None,
                display_name: "Brave".into(),
                volume: 1.0,
                muted: false,
                device_id: "mock-wired-hp".into(),
                is_active: true,
            },
        ];

        let (rows, _) = ws.build_live_setup_data();
        let brave = rows
            .iter()
            .find(|r| r.process_name.as_str() == "brave.exe")
            .expect("brave row");
        assert!(brave
            .visible_buttons
            .iter()
            .any(|b| b.id.as_str() == "mock-wired-hp" && b.selected));
    }
}
