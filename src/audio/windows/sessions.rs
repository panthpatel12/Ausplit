// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-j6xwe6y6qk2x

use std::path::Path;

use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::{
    eRender, AudioSessionStateActive, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionManager2, ISimpleAudioVolume, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::audio::backend::AudioSession;
use crate::audio::windows::devices::{create_enumerator, get_device_id, pwstr_to_string_and_free};
use crate::audio::windows::map_win_err;
use crate::error::Result;

pub(crate) fn resolve_process_info(pid: u32) -> (String, Option<String>) {
    if pid == 0 {
        return ("System Sounds".to_string(), None);
    }

    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (format!("pid:{pid}"), None);
        };

        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);

        if !ok || len == 0 {
            return (format!("pid:{pid}"), None);
        }

        let exe_path = String::from_utf16_lossy(&buf[..len as usize]);
        let process_name = Path::new(&exe_path)
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| exe_path.clone());

        (process_name, Some(exe_path))
    }
}

pub(crate) fn read_session_info(
    ctrl: &IAudioSessionControl,
    device_id: &str,
    fallback_idx: usize,
) -> Option<AudioSession> {
    let ctrl2 = ctrl.cast::<IAudioSessionControl2>().ok()?;
    let pid = unsafe { ctrl2.GetProcessId().unwrap_or(0) };
    let is_system_sounds = unsafe { ctrl2.IsSystemSoundsSession() == S_OK };

    let raw_session_id = unsafe {
        ctrl2
            .GetSessionInstanceIdentifier()
            .or_else(|_| ctrl2.GetSessionIdentifier())
            .map(pwstr_to_string_and_free)
            .unwrap_or_else(|_| format!("{device_id}#{pid}#{fallback_idx}"))
    };

    let raw_display_name = unsafe {
        ctrl.GetDisplayName()
            .map(pwstr_to_string_and_free)
            .unwrap_or_default()
    };

    let (process_name, exe_path) = if is_system_sounds && pid == 0 {
        ("System Sounds".to_string(), None)
    } else {
        resolve_process_info(pid)
    };

    let display_name =
        if raw_display_name.is_empty() || raw_display_name.starts_with("@%SystemRoot%") {
            process_name.clone()
        } else {
            raw_display_name
        };

    let is_active = unsafe {
        ctrl.GetState()
            .map(|st| st == AudioSessionStateActive)
            .unwrap_or(false)
    };

    let (volume, muted) = match ctrl.cast::<ISimpleAudioVolume>() {
        Ok(vol) => unsafe {
            let v = vol.GetMasterVolume().unwrap_or(1.0);
            let m = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            (v, m)
        },
        Err(_) => (1.0, false),
    };

    Some(AudioSession {
        session_id: raw_session_id,
        pid,
        process_name,
        exe_path,
        display_name,
        volume,
        muted,
        device_id: device_id.to_string(),
        is_active,
    })
}

pub fn list_audio_sessions() -> Result<Vec<AudioSession>> {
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

    let mut sessions = Vec::new();

    for d_idx in 0..dev_count {
        let Ok(device) = (unsafe { collection.Item(d_idx) }) else {
            continue;
        };
        let Ok(device_id) = get_device_id(&device) else {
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
            if let Some(info) = read_session_info(&ctrl, &device_id, s_idx as usize) {
                sessions.push(info);
            }
        }
    }

    Ok(sessions)
}
