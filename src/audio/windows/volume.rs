// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-mkcs73km88jh

use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eRender, IAudioSessionControl2, IAudioSessionManager2, ISimpleAudioVolume, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::CLSCTX_ALL;

use crate::audio::backend::{normalize_process_name, AppTarget, DeviceVolume};
use crate::audio::windows::devices::create_enumerator;
use crate::audio::windows::map_win_err;
use crate::audio::windows::sessions::resolve_process_info;
use crate::error::{AusplitError, Result};

fn for_matching_sessions<F>(target: &AppTarget, mut f: F) -> Result<usize>
where
    F: FnMut(&windows::Win32::Media::Audio::IAudioSessionControl) -> Result<()>,
{
    let enumerator = create_enumerator()?;
    let collection = unsafe {
        enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .map_err(|e| map_win_err("EnumAudioEndpoints(active)", &e))?
    };

    let dev_count = unsafe {
        collection
            .GetCount()
            .map_err(|e| map_win_err("IMMDeviceCollection::GetCount", &e))?
    };

    let needle = match target {
        AppTarget::ProcessName(name) => Some(normalize_process_name(name)),
        AppTarget::Pid(_) => None,
    };

    let mut matched = 0usize;

    for d_idx in 0..dev_count {
        let Ok(device) = (unsafe { collection.Item(d_idx) }) else {
            continue;
        };
        let Ok(session_mgr) =
            (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) })
        else {
            continue;
        };
        let Ok(session_enum) = (unsafe { session_mgr.GetSessionEnumerator() }) else {
            continue;
        };
        let Ok(sess_count) = (unsafe { session_enum.GetCount() }) else {
            continue;
        };

        for s_idx in 0..sess_count {
            let Ok(ctrl) = (unsafe { session_enum.GetSession(s_idx) }) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };

            let pid = unsafe { ctrl2.GetProcessId().unwrap_or(0) };
            let is_match = match (target, &needle) {
                (AppTarget::Pid(target_pid), _) => pid == *target_pid,
                (AppTarget::ProcessName(_), Some(n)) => {
                    let is_sys = unsafe { ctrl2.IsSystemSoundsSession() == S_OK };
                    let proc_name = if is_sys && pid == 0 {
                        "System Sounds".to_string()
                    } else {
                        resolve_process_info(pid).0
                    };
                    normalize_process_name(&proc_name) == *n
                }
                _ => false,
            };

            if is_match {
                f(&ctrl)?;
                matched += 1;
            }
        }
    }

    if matched == 0 {
        return Err(AusplitError::SessionNotFound(format!("{target:?}")));
    }

    Ok(matched)
}

pub fn set_app_volume(target: &AppTarget, volume: f32) -> Result<()> {
    if volume.is_nan() || !(0.0..=1.0).contains(&volume) {
        return Err(AusplitError::InvalidArgument(format!(
            "volume must be between 0.0 and 1.0, got {volume}"
        )));
    }

    for_matching_sessions(target, |ctrl| {
        let vol = ctrl
            .cast::<ISimpleAudioVolume>()
            .map_err(|e| map_win_err("cast<ISimpleAudioVolume>", &e))?;
        unsafe {
            vol.SetMasterVolume(volume, std::ptr::null())
                .map_err(|e| map_win_err("ISimpleAudioVolume::SetMasterVolume", &e))
        }
    })?;

    Ok(())
}

pub fn set_app_mute(target: &AppTarget, muted: bool) -> Result<()> {
    for_matching_sessions(target, |ctrl| {
        let vol = ctrl
            .cast::<ISimpleAudioVolume>()
            .map_err(|e| map_win_err("cast<ISimpleAudioVolume>", &e))?;
        unsafe {
            vol.SetMute(muted, std::ptr::null())
                .map_err(|e| map_win_err("ISimpleAudioVolume::SetMute", &e))
        }
    })?;

    Ok(())
}

pub fn get_app_peak_level(target: &AppTarget) -> Result<f32> {
    let mut max_peak: f32 = 0.0;

    for_matching_sessions(target, |ctrl| {
        let meter = ctrl
            .cast::<IAudioMeterInformation>()
            .map_err(|e| map_win_err("cast<IAudioMeterInformation>", &e))?;
        let peak = unsafe {
            meter
                .GetPeakValue()
                .map_err(|e| map_win_err("IAudioMeterInformation::GetPeakValue", &e))?
        };
        if peak > max_peak {
            max_peak = peak;
        }
        Ok(())
    })?;

    Ok(max_peak)
}

fn open_endpoint_volume(device_id: &str) -> Result<IAudioEndpointVolume> {
    let enumerator = create_enumerator()?;
    let id_hstring = HSTRING::from(device_id);
    let device = unsafe {
        enumerator
            .GetDevice(&id_hstring)
            .map_err(|_| AusplitError::DeviceNotFound(device_id.to_string()))?
    };
    unsafe {
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .map_err(|e| map_win_err("Activate<IAudioEndpointVolume>", &e))
    }
}

pub fn get_device_volume(device_id: &str) -> Result<DeviceVolume> {
    let ep = open_endpoint_volume(device_id)?;
    unsafe {
        let volume = ep
            .GetMasterVolumeLevelScalar()
            .map_err(|e| map_win_err("GetMasterVolumeLevelScalar", &e))?;
        let muted = ep
            .GetMute()
            .map_err(|e| map_win_err("IAudioEndpointVolume::GetMute", &e))?
            .as_bool();
        Ok(DeviceVolume {
            volume: volume.clamp(0.0, 1.0),
            muted,
        })
    }
}

pub fn set_device_volume(device_id: &str, volume: f32) -> Result<()> {
    if volume.is_nan() {
        return Err(AusplitError::InvalidArgument(
            "device volume cannot be NaN".to_string(),
        ));
    }
    let clamped = volume.clamp(0.0, 1.0);
    let ep = open_endpoint_volume(device_id)?;
    unsafe {
        ep.SetMasterVolumeLevelScalar(clamped, std::ptr::null())
            .map_err(|e| map_win_err("SetMasterVolumeLevelScalar", &e))
    }
}

pub fn set_device_mute(device_id: &str, muted: bool) -> Result<()> {
    let ep = open_endpoint_volume(device_id)?;
    unsafe {
        ep.SetMute(muted, std::ptr::null())
            .map_err(|e| map_win_err("IAudioEndpointVolume::SetMute", &e))
    }
}
