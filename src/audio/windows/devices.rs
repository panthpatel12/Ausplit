// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-27456pfxu7bt

use windows::core::PWSTR;
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_DeviceInterface_FriendlyName, PKEY_Device_EnumeratorName, PKEY_Device_FriendlyName,
};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE,
    DEVICE_STATEMASK_ALL, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT,
    DEVICE_STATE_UNPLUGGED,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

use crate::audio::backend::{AudioDevice, ConnectionType, DeviceState};
use crate::audio::windows::map_win_err;
use crate::error::Result;

pub(crate) fn pwstr_to_string_and_free(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe {
        let s = ptr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(ptr.0 as *const _));
        s
    }
}

pub(crate) fn create_enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|e| map_win_err("CoCreateInstance(MMDeviceEnumerator)", &e))
    }
}

pub(crate) fn get_device_id(device: &IMMDevice) -> Result<String> {
    unsafe {
        let raw = device
            .GetId()
            .map_err(|e| map_win_err("IMMDevice::GetId", &e))?;
        Ok(pwstr_to_string_and_free(raw))
    }
}

fn read_prop_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let prop = store.GetValue(key).ok()?;
        let pwstr = PropVariantToStringAlloc(&prop).ok()?;
        let s = pwstr_to_string_and_free(pwstr);
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

fn map_device_state(raw_state: u32) -> DeviceState {
    if raw_state == DEVICE_STATE_ACTIVE.0 {
        DeviceState::Active
    } else if raw_state == DEVICE_STATE_DISABLED.0 {
        DeviceState::Disabled
    } else if raw_state == DEVICE_STATE_NOTPRESENT.0 {
        DeviceState::NotPresent
    } else if raw_state == DEVICE_STATE_UNPLUGGED.0 {
        DeviceState::Unplugged
    } else {
        DeviceState::Unknown
    }
}

fn guess_connection_type(
    friendly_name: &str,
    enumerator_name: Option<&str>,
    interface_name: Option<&str>,
) -> ConnectionType {
    let combined = format!(
        "{} {} {}",
        friendly_name.to_ascii_lowercase(),
        enumerator_name.unwrap_or_default().to_ascii_lowercase(),
        interface_name.unwrap_or_default().to_ascii_lowercase()
    );

    if combined.contains("bth")
        || combined.contains("bluetooth")
        || combined.contains("a2dp")
        || combined.contains("hands-free")
        || combined.contains("avrcp")
    {
        return ConnectionType::Bluetooth;
    }

    if combined.contains("virtual")
        || combined.contains("vb-audio")
        || combined.contains("voicemeeter")
        || combined.contains("cable")
        || combined.contains("steam streaming")
        || combined.contains("oculus")
    {
        return ConnectionType::Virtual;
    }

    if combined.contains("hdaudio")
        || combined.contains("usb")
        || combined.contains("pci")
        || combined.contains("realtek")
        || combined.contains("high definition audio")
        || combined.contains("speakers")
        || combined.contains("headphones")
        || combined.contains("hdmi")
        || combined.contains("displayport")
        || combined.contains("aux")
    {
        return ConnectionType::Wired;
    }

    ConnectionType::Unknown
}

pub(crate) fn read_device_info(
    device: &IMMDevice,
    default_id: Option<&str>,
) -> Result<AudioDevice> {
    let id = get_device_id(device)?;
    let raw_state = unsafe {
        device
            .GetState()
            .map_err(|e| map_win_err("IMMDevice::GetState", &e))?
    };
    let state = map_device_state(raw_state.0);

    let store = unsafe { device.OpenPropertyStore(STGM_READ).ok() };
    let friendly_name = store
        .as_ref()
        .and_then(|s| read_prop_string(s, &PKEY_Device_FriendlyName))
        .unwrap_or_else(|| id.clone());
    let enumerator_name = store
        .as_ref()
        .and_then(|s| read_prop_string(s, &PKEY_Device_EnumeratorName));
    let interface_name = store
        .as_ref()
        .and_then(|s| read_prop_string(s, &PKEY_DeviceInterface_FriendlyName));

    let connection_type = guess_connection_type(
        &friendly_name,
        enumerator_name.as_deref(),
        interface_name.as_deref(),
    );
    let is_default = default_id == Some(id.as_str());

    Ok(AudioDevice {
        id,
        name: friendly_name,
        is_default,
        state,
        connection_type,
    })
}

pub fn list_output_devices() -> Result<Vec<AudioDevice>> {
    let enumerator = create_enumerator()?;

    let default_id = unsafe {
        enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()
            .and_then(|dev| get_device_id(&dev).ok())
    };

    let collection = unsafe {
        enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE(DEVICE_STATEMASK_ALL))
            .map_err(|e| map_win_err("EnumAudioEndpoints", &e))?
    };

    let count = unsafe {
        collection
            .GetCount()
            .map_err(|e| map_win_err("IMMDeviceCollection::GetCount", &e))?
    };

    let mut devices = Vec::with_capacity(count as usize);

    for i in 0..count {
        let device = unsafe {
            collection
                .Item(i)
                .map_err(|e| map_win_err("IMMDeviceCollection::Item", &e))?
        };
        devices.push(read_device_info(&device, default_id.as_deref())?);
    }

    Ok(devices)
}
