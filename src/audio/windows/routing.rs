// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-xhpvxyy2m4fp

use std::ffi::c_void;

use windows::core::{IInspectable, Interface, GUID, HRESULT, HSTRING};
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole,
};
use windows::Win32::System::WinRT::RoGetActivationFactory;

use crate::audio::windows::map_win_err;
use crate::error::{AusplitError, Result};

const ACTIVATABLE_CLASS: &str = "Windows.Media.Internal.AudioPolicyConfig";
const MMDEVAPI_TOKEN: &str = r"\\?\SWD#MMDEVAPI#";
const DEVINTERFACE_AUDIO_RENDER: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

/// Windows 10 (21H2+) and Windows 11 IID for IAudioPolicyConfigFactory.
const IID_AUDIO_POLICY_CONFIG_21H2: GUID = GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324);

/// Legacy Windows 10 (< 21H2) IID for IAudioPolicyConfigFactory.
const IID_AUDIO_POLICY_CONFIG_DOWNLEVEL: GUID =
    GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258);

/// Exact COM vtable layout matching EarTrumpet's `IAudioPolicyConfigFactoryVariantFor21H2`
/// and `IAudioPolicyConfigFactoryVariantForDownlevel` (inherits `IInspectable`).
#[repr(C)]
struct IAudioPolicyConfigFactoryVtbl {
    // IUnknown (slots 0..=2)
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT, // slot 0: IUnknown::QueryInterface
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32, // slot 1: IUnknown::AddRef
    release: unsafe extern "system" fn(*mut c_void) -> u32, // slot 2: IUnknown::Release

    // IInspectable (slots 3..=5)
    get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> HRESULT, // slot 3: IInspectable::GetIids
    get_runtime_class_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT, // slot 4: IInspectable::GetRuntimeClassName
    get_trust_level: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT, // slot 5: IInspectable::GetTrustLevel

    // IAudioPolicyConfigFactory methods in exact EarTrumpet order (slots 6..=27)
    add_ctx_volume_change: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 6: __incomplete__add_CtxVolumeChange
    remove_ctx_volume_changed: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 7: __incomplete__remove_CtxVolumeChanged
    add_ringer_vibrate_state_changed: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 8: __incomplete__add_RingerVibrateStateChanged
    remove_ringer_vibrate_state_change: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 9: __incomplete__remove_RingerVibrateStateChange
    set_volume_group_gain_for_id: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 10: __incomplete__SetVolumeGroupGainForId
    get_volume_group_gain_for_id: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 11: __incomplete__GetVolumeGroupGainForId
    get_active_volume_group_for_endpoint_id: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 12: __incomplete__GetActiveVolumeGroupForEndpointId
    get_volume_groups_for_endpoint: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 13: __incomplete__GetVolumeGroupsForEndpoint
    get_current_volume_context: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 14: __incomplete__GetCurrentVolumeContext
    set_volume_group_mute_for_id: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 15: __incomplete__SetVolumeGroupMuteForId
    get_volume_group_mute_for_id: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 16: __incomplete__GetVolumeGroupMuteForId
    set_ringer_vibrate_state: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 17: __incomplete__SetRingerVibrateState
    get_ringer_vibrate_state: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 18: __incomplete__GetRingerVibrateState
    set_preferred_chat_application: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 19: __incomplete__SetPreferredChatApplication
    reset_preferred_chat_application: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 20: __incomplete__ResetPreferredChatApplication
    get_preferred_chat_application: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 21: __incomplete__GetPreferredChatApplication
    get_current_chat_applications: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 22: __incomplete__GetCurrentChatApplications
    add_chat_context_changed: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 23: __incomplete__add_ChatContextChanged
    remove_chat_context_changed: unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 24: __incomplete__remove_ChatContextChanged
    set_persisted_default_audio_endpoint:
        unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut c_void) -> HRESULT, // slot 25: SetPersistedDefaultAudioEndpoint
    get_persisted_default_audio_endpoint:
        unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut *mut c_void) -> HRESULT, // slot 26: GetPersistedDefaultAudioEndpoint
    clear_all_persisted_application_default_endpoints:
        unsafe extern "system" fn(*mut c_void) -> HRESULT, // slot 27: ClearAllPersistedApplicationDefaultEndpoints
}

#[repr(C)]
struct RawAudioPolicyConfigFactory {
    vtbl: *const IAudioPolicyConfigFactoryVtbl,
}

struct PolicyConfigHandle {
    ptr: *mut RawAudioPolicyConfigFactory,
}

// ausplit-canary: ausplit-5wk98byujbfb
impl PolicyConfigHandle {
    fn acquire() -> Result<Self> {
        let class_name = HSTRING::from(ACTIVATABLE_CLASS);
        let factory_inspectable: IInspectable = unsafe { RoGetActivationFactory(&class_name) }
            .map_err(|e| {
                AusplitError::RoutingUnavailable(format!(
                    "RoGetActivationFactory({ACTIVATABLE_CLASS}) failed: {} ({:?})",
                    e.message(),
                    e.code()
                ))
            })?;

        let mut last_err = None;

        for iid in [
            IID_AUDIO_POLICY_CONFIG_21H2,
            IID_AUDIO_POLICY_CONFIG_DOWNLEVEL,
        ] {
            let mut raw: *mut c_void = std::ptr::null_mut();
            let hr = unsafe { factory_inspectable.query(&iid, &mut raw) };
            if hr.is_ok() && !raw.is_null() {
                return Ok(Self {
                    ptr: raw as *mut RawAudioPolicyConfigFactory,
                });
            }
            last_err = Some(format!("QueryInterface({iid:?}) failed: {hr:?}"));
        }

        Err(AusplitError::RoutingUnavailable(last_err.unwrap_or_else(
            || "IAudioPolicyConfigFactory not available on this Windows build".to_string(),
        )))
    }

    fn set_persisted_endpoint(
        &self,
        pid: u32,
        role: ERole,
        hstring_raw: *mut c_void,
    ) -> Result<()> {
        unsafe {
            let vtbl = &*(*self.ptr).vtbl;
            let hr = (vtbl.set_persisted_default_audio_endpoint)(
                self.ptr as *mut c_void,
                pid,
                eRender,
                role,
                hstring_raw,
            );
            hr.ok()
                .map_err(|e| map_win_err("SetPersistedDefaultAudioEndpoint", &e))
        }
    }

    fn get_persisted_endpoint(&self, pid: u32, role: ERole) -> Result<Option<String>> {
        unsafe {
            let vtbl = &*(*self.ptr).vtbl;
            let mut raw_hstring: *mut c_void = std::ptr::null_mut();
            let hr = (vtbl.get_persisted_default_audio_endpoint)(
                self.ptr as *mut c_void,
                pid,
                eRender,
                role,
                &mut raw_hstring,
            );
            if hr.is_err() || raw_hstring.is_null() {
                return Ok(None);
            }
            // SAFETY: HSTRING is #[repr(transparent)] around the WinRT HSTRING handle;
            // taking ownership ensures WindowsDeleteString runs on Drop.
            let hstr: HSTRING = std::mem::transmute(raw_hstring);
            let s = hstr.to_string_lossy();
            let unpacked = unpack_mmdevapi_render_path(s.trim());
            if unpacked.is_empty() {
                Ok(None)
            } else {
                Ok(Some(unpacked))
            }
        }
    }
}

impl Drop for PolicyConfigHandle {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                let vtbl = &*(*self.ptr).vtbl;
                (vtbl.release)(self.ptr as *mut c_void);
            }
        }
    }
}

/// Convert an MMDevice endpoint ID (e.g. `{0.0.0.00000000}.{...}`) into the
/// MMDevAPI device interface path expected by `IAudioPolicyConfigFactory`.
pub fn format_mmdevapi_render_path(endpoint_id: &str) -> String {
    if endpoint_id.starts_with(MMDEVAPI_TOKEN) {
        endpoint_id.to_string()
    } else {
        format!("{MMDEVAPI_TOKEN}{endpoint_id}{DEVINTERFACE_AUDIO_RENDER}")
    }
}

/// Unpack an MMDevAPI device interface path back to its MMDevice endpoint ID.
pub fn unpack_mmdevapi_render_path(raw: &str) -> String {
    let mut s = raw;
    if let Some(rest) = s.strip_prefix(MMDEVAPI_TOKEN) {
        s = rest;
    }
    if let Some(rest) = s.strip_suffix(DEVINTERFACE_AUDIO_RENDER) {
        s = rest;
    }
    s.to_string()
}

/// Query the persisted output device override for a process (`pid`), if any.
pub fn get_process_output_device(pid: u32) -> Result<Option<String>> {
    let factory = PolicyConfigHandle::acquire()?;
    for role in [eMultimedia, eConsole] {
        if let Some(id) = factory.get_persisted_endpoint(pid, role)? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Route a process (`pid`) to a specific render endpoint (`device_id`) for all audio roles.
pub fn set_process_output_device(pid: u32, device_id: &str) -> Result<()> {
    let factory = PolicyConfigHandle::acquire()?;
    let mmdevapi_path = format_mmdevapi_render_path(device_id);
    let hstring = HSTRING::from(mmdevapi_path.as_str());
    // SAFETY: HSTRING is #[repr(transparent)] around the WinRT HSTRING handle;
    // transmute_copy borrows the handle while `hstring` remains alive for the calls below.
    let hstring_raw: *mut c_void = unsafe { std::mem::transmute_copy(&hstring) };

    for role in [eConsole, eMultimedia, eCommunications] {
        factory.set_persisted_endpoint(pid, role, hstring_raw)?;
    }

    Ok(())
}

/// Clear per-process output device overrides for all audio roles, reverting to the system default.
pub fn reset_process_to_default(pid: u32) -> Result<()> {
    let factory = PolicyConfigHandle::acquire()?;

    for role in [eConsole, eMultimedia, eCommunications] {
        factory.set_persisted_endpoint(pid, role, std::ptr::null_mut())?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{format_mmdevapi_render_path, unpack_mmdevapi_render_path};

    #[test]
    fn formats_endpoint_id_to_mmdevapi_render_path() {
        let id = "{0.0.0.00000000}.{a4384fcf-7c9b-46fc-a9e6-5ac0b00c31ff}";
        let expected = r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{a4384fcf-7c9b-46fc-a9e6-5ac0b00c31ff}#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
        assert_eq!(format_mmdevapi_render_path(id), expected);
        assert_eq!(unpack_mmdevapi_render_path(expected), id);
    }

    #[test]
    fn preserves_already_formatted_mmdevapi_path() {
        let path = r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{a4384fcf-7c9b-46fc-a9e6-5ac0b00c31ff}#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
        assert_eq!(format_mmdevapi_render_path(path), path);
    }
}
