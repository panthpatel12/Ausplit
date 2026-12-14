// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-rty34rfbwatr

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod controller;
mod events;
mod hotkeys;
mod mock_backend;
mod tray;
mod ui_settings;

use std::cell::RefCell;
use std::env;
use std::process;
use std::rc::Rc;
use std::time::Duration;

use controller::{Controller, WorkerCommand};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use log::{error, warn};
use single_instance::SingleInstance;
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};
use ui_settings::{default_ui_settings_path, load_ui_settings, save_ui_settings, AccentPreset};
use windows_sys::Win32::System::Console::{
    SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_CLOSE_EVENT, CTRL_C_EVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

slint::include_modules!();

fn apply_accent_to_theme(window: &MainWindow, preset: AccentPreset) {
    let theme = window.global::<Theme>();
    let color = match preset {
        AccentPreset::Cyan => theme.get_accent_cyan(),
        AccentPreset::Purple => theme.get_accent_purple(),
        AccentPreset::Green => theme.get_accent_green(),
        AccentPreset::Orange => theme.get_accent_orange(),
    };
    theme.set_accent(color);
}

fn apply_accent_to_mini(mini: &MiniMixerWindow, preset: AccentPreset) {
    let theme = mini.global::<Theme>();
    let color = match preset {
        AccentPreset::Cyan => theme.get_accent_cyan(),
        AccentPreset::Purple => theme.get_accent_purple(),
        AccentPreset::Green => theme.get_accent_green(),
        AccentPreset::Orange => theme.get_accent_orange(),
    };
    theme.set_accent(color);
}

unsafe extern "system" fn console_ctrl_handler(ctrl_type: u32) -> i32 {
    if ctrl_type == CTRL_C_EVENT || ctrl_type == CTRL_BREAK_EVENT || ctrl_type == CTRL_CLOSE_EVENT {
        let _ = slint::invoke_from_event_loop(|| {
            let _ = slint::quit_event_loop();
        });
        return 1;
    }
    0
}

fn bring_existing_window_to_front() {
    let title: Vec<u16> = "Ausplit\0".encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let use_mock = env::args().any(|a| a == "--mock");
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(console_ctrl_handler), 1);
    }
    let _instance_guard = if use_mock {
        None
    } else {
        match SingleInstance::new("AusplitSingleInstanceMutex") {
            Ok(inst) if !inst.is_single() => {
                bring_existing_window_to_front();
                process::exit(0);
            }
            Ok(inst) => Some(inst),
            Err(e) => {
                warn!("Single-instance guard unavailable (continuing): {e}");
                None
            }
        }
    };
    let config_path = if use_mock {
        Some(env::temp_dir().join("ausplit-mock-config.json"))
    } else {
        None
    };

    let window = match MainWindow::new() {
        Ok(w) => w,
        Err(e) => {
            error!("Failed to create MainWindow: {e}");
            process::exit(1);
        }
    };

    let mini_window = match MiniMixerWindow::new() {
        Ok(m) => m,
        Err(e) => {
            error!("Failed to create MiniMixerWindow: {e}");
            process::exit(1);
        }
    };

    let app_icon_rgba = tray::generate_icon_rgba(32);
    let app_icon = slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
        &app_icon_rgba,
        32,
        32,
    ));
    window.set_app_icon(app_icon.clone());
    mini_window.set_app_icon(app_icon);
    window.set_app_version(env!("CARGO_PKG_VERSION").into());
    window.set_backend_mode_label(if use_mock { "Mock" } else { "Windows" }.into());

    let settings_path = if use_mock {
        env::temp_dir().join("ausplit-mock-ui-settings.json")
    } else {
        default_ui_settings_path()
    };
    let settings = Rc::new(RefCell::new(load_ui_settings(&settings_path)));
    {
        let s = settings.borrow();
        let (auto_ok, auto_note) = autostart::is_autostart_supported(use_mock);
        window.set_autostart_supported(auto_ok);
        window.set_autostart_note(auto_note.into());
        window.set_start_with_windows(if auto_ok { s.start_with_windows } else { false });
        window.set_minimize_to_tray(s.minimize_to_tray);
        window.set_show_level_meters(s.show_level_meters);
        window.set_restore_on_exit(s.restore_on_exit);
        mini_window.set_show_meters(s.show_level_meters);
        window.set_accent_index(s.accent.to_index());
        window.set_hotkey_mute_music(s.hotkey_mute_music.clone().into());
        window.set_hotkey_next_profile(s.hotkey_next_profile.clone().into());
        apply_accent_to_theme(&window, s.accent);
        apply_accent_to_mini(&mini_window, s.accent);
    }

    let hotkey_mgr = Rc::new(RefCell::new(hotkeys::HotkeyManager::new().ok()));
    if let Some(mgr) = hotkey_mgr.borrow_mut().as_mut() {
        let s = settings.borrow();
        if let Err(err) = mgr.register_pair(&s.hotkey_mute_music, &s.hotkey_next_profile) {
            window.set_toast_is_error(true);
            window.set_toast_text(format!("Hotkey warning: {err}").into());
        }
    }

    let restore_enabled = settings.borrow().restore_on_exit;
    let mut ctrl = match Controller::start(
        use_mock,
        config_path,
        restore_enabled,
        window.as_weak(),
        mini_window.as_weak(),
    ) {
        Ok(c) => c,
        Err(e) => {
            error!("Startup failed: {e}");
            process::exit(1);
        }
    };

    // Wire Mixer callbacks
    let tx_weak = window.as_weak();
    let _toast_timer = {
        let t = Timer::default();
        let w = tx_weak.clone();
        t.start(TimerMode::Repeated, Duration::from_secs(4), move || {
            if let Some(ui) = w.upgrade() {
                if !ui.get_toast_text().is_empty() {
                    ui.set_toast_text("".into());
                }
            }
        });
        t
    };

    // Use a lightweight cloneable Sender via Controller::sender()
    let sender = ctrl.sender();
    {
        let s = sender.clone();
        window.on_poll_meters(move || {
            let _ = s.send(WorkerCommand::PollMeters);
        });
    }
    {
        let s = sender.clone();
        window.on_poll_device_volumes(move || {
            let _ = s.send(WorkerCommand::PollDeviceVolumes);
        });
    }
    {
        let s = sender.clone();
        window.on_device_volume_moved(move |id, v| {
            let _ = s.send(WorkerCommand::DeviceVolumeMoved {
                device_id: id.to_string(),
                pct: v,
            });
        });
    }
    {
        let s = sender.clone();
        window.on_device_volume_released(move |id, v| {
            let _ = s.send(WorkerCommand::DeviceVolumeReleased {
                device_id: id.to_string(),
                pct: v,
            });
        });
    }
    {
        let s = sender.clone();
        window.on_device_toggle_mute(move |id, muted| {
            let _ = s.send(WorkerCommand::DeviceToggleMute {
                device_id: id.to_string(),
                muted,
            });
        });
    }
    {
        let s = sender.clone();
        window.on_restore_device_volumes_confirmed(move || {
            let _ = s.send(WorkerCommand::RestoreDeviceVolumes);
        });
    }
    {
        let s = sender.clone();
        window.on_mixer_search_changed(move |q| {
            let _ = s.send(WorkerCommand::SearchChanged(q.to_string()));
        });
    }
    {
        let s = sender.clone();
        window.on_app_volume_moved(move |p, v| {
            let _ = s.send(WorkerCommand::VolumeMoved {
                process_name: p.to_string(),
                pct: v,
            });
        });
    }
    {
        let s = sender.clone();
        window.on_app_volume_released(move |p, v| {
            let _ = s.send(WorkerCommand::VolumeReleased {
                process_name: p.to_string(),
                pct: v,
            });
        });
    }
    {
        let s = sender.clone();
        window.on_app_toggle_mute(move |p, muted| {
            let _ = s.send(WorkerCommand::ToggleMute {
                process_name: p.to_string(),
                muted,
            });
        });
    }
    {
        let s = sender.clone();
        window.on_app_device_selected(move |p, idx| {
            if idx >= 0 {
                let _ = s.send(WorkerCommand::RouteApp {
                    process_name: p.to_string(),
                    device_index: idx as usize,
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_app_device_picked(move |p, dev_id| {
            let _ = s.send(WorkerCommand::RouteAppById {
                process_name: p.to_string(),
                device_id: dev_id.to_string(),
            });
        });
    }
    {
        let s = sender.clone();
        window.on_apply_profile(move |idx| {
            if idx >= 0 {
                let _ = s.send(WorkerCommand::ApplyProfile(idx as usize));
            }
        });
    }
    {
        let s = sender.clone();
        window.on_save_current_as_profile(move |name| {
            let _ = s.send(WorkerCommand::SaveCurrentProfile(name.to_string()));
        });
    }
    {
        let s = sender.clone();
        window.on_select_profile_editor(move |idx| {
            if idx >= 0 {
                let _ = s.send(WorkerCommand::SelectProfileEditor(idx as usize));
            }
        });
    }
    {
        let s = sender.clone();
        window.on_create_new_profile(move |name| {
            let _ = s.send(WorkerCommand::CreateNewProfile(name.to_string()));
        });
    }
    {
        let s = sender.clone();
        window.on_rename_profile(move |idx, name| {
            if idx >= 0 {
                let _ = s.send(WorkerCommand::RenameProfile {
                    index: idx as usize,
                    new_name: name.to_string(),
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_duplicate_profile(move |idx| {
            if idx >= 0 {
                let _ = s.send(WorkerCommand::DuplicateProfile(idx as usize));
            }
        });
    }
    {
        let s = sender.clone();
        window.on_delete_profile(move |idx| {
            if idx >= 0 {
                let _ = s.send(WorkerCommand::DeleteProfile(idx as usize));
            }
        });
    }
    {
        let s = sender.clone();
        window.on_add_profile_row(move |pidx, proc_name| {
            if pidx >= 0 {
                let _ = s.send(WorkerCommand::AddProfileRow {
                    profile_index: pidx as usize,
                    process_name: proc_name.to_string(),
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_remove_profile_row(move |pidx, ridx| {
            if pidx >= 0 && ridx >= 0 {
                let _ = s.send(WorkerCommand::RemoveProfileRow {
                    profile_index: pidx as usize,
                    row_index: ridx as usize,
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_profile_row_device_changed(move |pidx, ridx, didx| {
            if pidx >= 0 && ridx >= 0 && didx >= 0 {
                let _ = s.send(WorkerCommand::ProfileRowDeviceChanged {
                    profile_index: pidx as usize,
                    row_index: ridx as usize,
                    device_index: didx as usize,
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_profile_row_volume_changed(move |pidx, ridx, vol| {
            if pidx >= 0 && ridx >= 0 {
                let _ = s.send(WorkerCommand::ProfileRowVolumeChanged {
                    profile_index: pidx as usize,
                    row_index: ridx as usize,
                    volume_pct: vol,
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_profile_row_toggle_mute(move |pidx, ridx, muted| {
            if pidx >= 0 && ridx >= 0 {
                let _ = s.send(WorkerCommand::ProfileRowToggleMute {
                    profile_index: pidx as usize,
                    row_index: ridx as usize,
                    muted,
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_add_rule(move |proc_name, didx| {
            if didx >= 0 {
                let _ = s.send(WorkerCommand::AddRule {
                    process_name: proc_name.to_string(),
                    device_index: didx as usize,
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_rule_device_changed(move |id, didx| {
            if didx >= 0 {
                let _ = s.send(WorkerCommand::RuleDeviceChanged {
                    id: id.to_string(),
                    device_index: didx as usize,
                });
            }
        });
    }
    {
        let s = sender.clone();
        window.on_rule_toggled(move |id, enabled| {
            let _ = s.send(WorkerCommand::RuleToggled {
                id: id.to_string(),
                enabled,
            });
        });
    }
    {
        let s = sender.clone();
        window.on_rule_deleted(move |id| {
            let _ = s.send(WorkerCommand::RuleDeleted(id.to_string()));
        });
    }
    {
        let s = sender.clone();
        window.on_reset_all_apps_confirmed(move || {
            let _ = s.send(WorkerCommand::ResetAllAppsToDefault);
        });
    }
    {
        let settings = Rc::clone(&settings);
        let spath = settings_path.clone();
        let w = window.as_weak();
        window.on_toggle_autostart(move |enabled| {
            match autostart::set_autostart(enabled, use_mock) {
                Ok(()) => {
                    let mut st = settings.borrow_mut();
                    if st.start_with_windows != enabled {
                        st.start_with_windows = enabled;
                        let _ = save_ui_settings(&spath, &st);
                    }
                }
                Err(e) => {
                    if let Some(ui) = w.upgrade() {
                        ui.set_start_with_windows(!enabled);
                        ui.set_toast_is_error(true);
                        ui.set_toast_text(e.into());
                    }
                }
            }
        });
    }
    {
        let settings = Rc::clone(&settings);
        let spath = settings_path.clone();
        window.on_toggle_minimize_to_tray(move |enabled| {
            let mut st = settings.borrow_mut();
            if st.minimize_to_tray != enabled {
                st.minimize_to_tray = enabled;
                let _ = save_ui_settings(&spath, &st);
            }
        });
    }
    {
        let settings = Rc::clone(&settings);
        let spath = settings_path.clone();
        let m_weak = mini_window.as_weak();
        window.on_toggle_show_meters(move |enabled| {
            if let Some(mini) = m_weak.upgrade() {
                mini.set_show_meters(enabled);
            }
            let mut st = settings.borrow_mut();
            if st.show_level_meters != enabled {
                st.show_level_meters = enabled;
                let _ = save_ui_settings(&spath, &st);
            }
        });
    }
    {
        let settings = Rc::clone(&settings);
        let spath = settings_path.clone();
        let s = sender.clone();
        window.on_toggle_restore_on_exit(move |enabled| {
            let _ = s.send(WorkerCommand::SetRestoreOnExit(enabled));
            let mut st = settings.borrow_mut();
            if st.restore_on_exit != enabled {
                st.restore_on_exit = enabled;
                let _ = save_ui_settings(&spath, &st);
            }
        });
    }
    {
        let settings = Rc::clone(&settings);
        let spath = settings_path.clone();
        let w = window.as_weak();
        let m_weak = mini_window.as_weak();
        window.on_select_accent(move |idx| {
            let preset = AccentPreset::from_index(idx);
            if let Some(ui) = w.upgrade() {
                apply_accent_to_theme(&ui, preset);
            }
            if let Some(mini) = m_weak.upgrade() {
                apply_accent_to_mini(&mini, preset);
            }
            let mut st = settings.borrow_mut();
            if st.accent != preset {
                st.accent = preset;
                let _ = save_ui_settings(&spath, &st);
            }
        });
    }
    {
        let settings = Rc::clone(&settings);
        let spath = settings_path;
        let hk_mgr = Rc::clone(&hotkey_mgr);
        let w = window.as_weak();
        window.on_update_hotkeys(move |mute_spec, next_spec| {
            let mute_str = mute_spec.to_string();
            let next_str = next_spec.to_string();
            if let Some(mgr) = hk_mgr.borrow_mut().as_mut() {
                if let Err(err) = mgr.register_pair(&mute_str, &next_str) {
                    if let Some(ui) = w.upgrade() {
                        ui.set_toast_is_error(true);
                        ui.set_toast_text(format!("Hotkey error: {err}").into());
                    }
                    return;
                }
            }
            let mut st = settings.borrow_mut();
            if st.hotkey_mute_music != mute_str || st.hotkey_next_profile != next_str {
                st.hotkey_mute_music = mute_str;
                st.hotkey_next_profile = next_str;
                let _ = save_ui_settings(&spath, &st);
            }
            if let Some(ui) = w.upgrade() {
                ui.set_toast_is_error(false);
                ui.set_toast_text("Hotkeys updated".into());
            }
        });
    }

    // Wire MiniMixerWindow callbacks
    {
        let s = sender.clone();
        mini_window.on_poll_meters(move || {
            let _ = s.send(WorkerCommand::PollMeters);
        });
    }
    {
        let s = sender.clone();
        mini_window.on_apply_profile(move |idx| {
            if idx >= 0 {
                let _ = s.send(WorkerCommand::ApplyProfile(idx as usize));
            }
        });
    }
    {
        let s = sender.clone();
        mini_window.on_volume_moved(move |p, v| {
            let _ = s.send(WorkerCommand::VolumeMoved {
                process_name: p.to_string(),
                pct: v,
            });
        });
    }
    {
        let s = sender.clone();
        mini_window.on_volume_released(move |p, v| {
            let _ = s.send(WorkerCommand::VolumeReleased {
                process_name: p.to_string(),
                pct: v,
            });
        });
    }
    {
        let s = sender.clone();
        mini_window.on_toggle_mute(move |p, muted| {
            let _ = s.send(WorkerCommand::ToggleMute {
                process_name: p.to_string(),
                muted,
            });
        });
    }
    {
        let s = sender.clone();
        mini_window.on_device_selected(move |p, idx| {
            if idx >= 0 {
                let _ = s.send(WorkerCommand::RouteApp {
                    process_name: p.to_string(),
                    device_index: idx as usize,
                });
            }
        });
    }
    {
        let m_weak = mini_window.as_weak();
        mini_window.on_close_requested(move || {
            if let Some(m) = m_weak.upgrade() {
                m.set_is_open(false);
                let _ = m.hide();
            }
        });
        let m_weak2 = mini_window.as_weak();
        mini_window.window().on_close_requested(move || {
            if let Some(m) = m_weak2.upgrade() {
                m.set_is_open(false);
            }
            CloseRequestResponse::HideWindow
        });
    }

    // MainWindow close behavior: minimize to tray or full exit
    {
        let settings = Rc::clone(&settings);
        let w_weak = window.as_weak();
        window.window().on_close_requested(move || {
            if settings.borrow().minimize_to_tray {
                if let Some(ui) = w_weak.upgrade() {
                    ui.set_window_minimized(true);
                }
                CloseRequestResponse::HideWindow
            } else {
                let _ = slint::quit_event_loop();
                CloseRequestResponse::HideWindow
            }
        });
    }

    // Tray icon & right-click menu
    let tray_ctrl = match tray::TrayController::new() {
        Ok(t) => Some(t),
        Err(e) => {
            warn!("Tray icon unavailable: {e}");
            None
        }
    };

    // Poll global hotkeys + tray events at 100ms
    let _hotkey_timer = {
        let t = Timer::default();
        let s = sender;
        let hk_mgr = Rc::clone(&hotkey_mgr);
        let w_weak = window.as_weak();
        let m_weak = mini_window.as_weak();
        let tray_ref = tray_ctrl.as_ref().map(|_| ());
        let _ = tray_ref;
        t.start(TimerMode::Repeated, Duration::from_millis(100), move || {
            while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
                if ev.state == HotKeyState::Pressed {
                    if let Some(mgr) = hk_mgr.borrow().as_ref() {
                        if Some(ev.id) == mgr.mute_music_id {
                            let _ = s.send(WorkerCommand::HotkeyMuteMusic);
                        } else if Some(ev.id) == mgr.next_profile_id {
                            let _ = s.send(WorkerCommand::HotkeyNextProfile);
                        }
                    }
                }
            }
            if let Some(ref tc) = tray_ctrl {
                for action in tc.poll_actions() {
                    match action {
                        tray::TrayAction::ToggleMiniMixer => {
                            if let Some(m) = m_weak.upgrade() {
                                if m.get_is_open() {
                                    m.set_is_open(false);
                                    let _ = m.hide();
                                } else {
                                    m.set_is_open(true);
                                    let _ = m.show();
                                }
                            }
                        }
                        tray::TrayAction::OpenMain => {
                            if let Some(ui) = w_weak.upgrade() {
                                ui.set_window_minimized(false);
                                let _ = ui.show();
                            }
                        }
                        tray::TrayAction::Quit => {
                            let _ = slint::quit_event_loop();
                        }
                    }
                }
            }
        });
        t
    };

    if let Err(e) = window.run() {
        error!("Slint event loop error: {e}");
    }

    if let Some(mgr) = hotkey_mgr.borrow_mut().as_mut() {
        mgr.unregister_all();
    }
    // Note: tray_ctrl is moved into _hotkey_timer closure and dropped cleanly on exit.
    ctrl.shutdown();
}
