// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-gczhgtgnmnc4

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crossbeam_channel::{unbounded, Receiver, Sender};
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, BOOL, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_NOINTERFACE, PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateExpired,
    EDataFlow, ERole, IAudioSessionControl, IAudioSessionEvents, IAudioSessionEvents_Vtbl,
    IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Vtbl,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Vtbl, DEVICE_STATE,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::CLSCTX_ALL;

use crate::audio::backend::AudioEvent;
use crate::audio::windows::devices::{create_enumerator, get_device_id, read_device_info};
use crate::audio::windows::map_win_err;
use crate::audio::windows::sessions::read_session_info;
use crate::error::Result;

type Subscribers = Arc<Mutex<Vec<Sender<AudioEvent>>>>;

fn broadcast(subs: &Subscribers, event: AudioEvent) {
    if let Ok(mut list) = subs.lock() {
        list.retain(|tx| tx.send(event.clone()).is_ok());
    }
}

unsafe fn com_query_interface<T: Interface>(
    this: *mut c_void,
    iid: *const GUID,
    ppv: *mut *mut c_void,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
) -> HRESULT {
    if ppv.is_null() {
        return HRESULT(-2147467261); // E_POINTER
    }
    *ppv = std::ptr::null_mut();
    if iid.is_null() {
        return E_NOINTERFACE;
    }
    let requested = *iid;
    if requested == IUnknown::IID || requested == T::IID {
        *ppv = this;
        add_ref(this);
        S_OK
    } else {
        E_NOINTERFACE
    }
}

// ---------------------------------------------------------------------------
// IAudioSessionEvents
// ---------------------------------------------------------------------------

#[repr(C)]
struct SessionEventsObj {
    vtbl: *const IAudioSessionEvents_Vtbl,
    ref_count: AtomicU32,
    session_id: String,
    pid: u32,
    subs: Subscribers,
}

impl SessionEventsObj {
    fn into_interface(session_id: String, pid: u32, subs: Subscribers) -> IAudioSessionEvents {
        let boxed = Box::new(Self {
            vtbl: &SESSION_EVENTS_VTBL,
            ref_count: AtomicU32::new(1),
            session_id,
            pid,
            subs,
        });
        unsafe { IAudioSessionEvents::from_raw(Box::into_raw(boxed) as *mut c_void) }
    }

    unsafe extern "system" fn qi(
        this: *mut c_void,
        iid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        com_query_interface::<IAudioSessionEvents>(this, iid, ppv, Self::add_ref)
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let obj = &*(this as *const Self);
        obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let obj = &*(this as *const Self);
        let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut Self));
        }
        prev - 1
    }

    unsafe extern "system" fn on_display_name_changed(
        _this: *mut c_void,
        _newdisplayname: PCWSTR,
        _eventcontext: *const GUID,
    ) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn on_icon_path_changed(
        _this: *mut c_void,
        _newiconpath: PCWSTR,
        _eventcontext: *const GUID,
    ) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn on_simple_volume_changed(
        this: *mut c_void,
        newvolume: f32,
        newmute: BOOL,
        _eventcontext: *const GUID,
    ) -> HRESULT {
        let obj = &*(this as *const Self);
        broadcast(
            &obj.subs,
            AudioEvent::VolumeChanged {
                session_id: obj.session_id.clone(),
                pid: obj.pid,
                volume: newvolume,
                muted: newmute.as_bool(),
            },
        );
        S_OK
    }

    unsafe extern "system" fn on_channel_volume_changed(
        _this: *mut c_void,
        _channelcount: u32,
        _newchannelvolumearray: *const f32,
        _changedchannel: u32,
        _eventcontext: *const GUID,
    ) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn on_grouping_param_changed(
        _this: *mut c_void,
        _newgroupingparam: *const GUID,
        _eventcontext: *const GUID,
    ) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn on_state_changed(
        this: *mut c_void,
        newstate: AudioSessionState,
    ) -> HRESULT {
        if newstate == AudioSessionStateExpired {
            let obj = &*(this as *const Self);
            broadcast(
                &obj.subs,
                AudioEvent::SessionEnded {
                    session_id: obj.session_id.clone(),
                    pid: obj.pid,
                },
            );
        }
        S_OK
    }

    unsafe extern "system" fn on_session_disconnected(
        this: *mut c_void,
        _disconnectreason: AudioSessionDisconnectReason,
    ) -> HRESULT {
        let obj = &*(this as *const Self);
        broadcast(
            &obj.subs,
            AudioEvent::SessionEnded {
                session_id: obj.session_id.clone(),
                pid: obj.pid,
            },
        );
        S_OK
    }
}

static SESSION_EVENTS_VTBL: IAudioSessionEvents_Vtbl = IAudioSessionEvents_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: SessionEventsObj::qi,
        AddRef: SessionEventsObj::add_ref,
        Release: SessionEventsObj::release,
    },
    OnDisplayNameChanged: SessionEventsObj::on_display_name_changed,
    OnIconPathChanged: SessionEventsObj::on_icon_path_changed,
    OnSimpleVolumeChanged: SessionEventsObj::on_simple_volume_changed,
    OnChannelVolumeChanged: SessionEventsObj::on_channel_volume_changed,
    OnGroupingParamChanged: SessionEventsObj::on_grouping_param_changed,
    OnStateChanged: SessionEventsObj::on_state_changed,
    OnSessionDisconnected: SessionEventsObj::on_session_disconnected,
};

// ---------------------------------------------------------------------------
// IAudioSessionNotification
// ---------------------------------------------------------------------------

// ausplit-canary: ausplit-sjusn8kz5s9m
struct SessionReg(IAudioSessionControl, IAudioSessionEvents);

// SAFETY: Registered in COM MTA and only used for Register/UnregisterAudioSessionNotification.
unsafe impl Send for SessionReg {}
unsafe impl Sync for SessionReg {}

#[repr(C)]
struct SessionNotificationObj {
    vtbl: *const IAudioSessionNotification_Vtbl,
    ref_count: AtomicU32,
    device_id: String,
    subs: Subscribers,
    session_regs: Arc<Mutex<Vec<SessionReg>>>,
}

impl SessionNotificationObj {
    fn into_interface(
        device_id: String,
        subs: Subscribers,
        session_regs: Arc<Mutex<Vec<SessionReg>>>,
    ) -> IAudioSessionNotification {
        let boxed = Box::new(Self {
            vtbl: &SESSION_NOTIF_VTBL,
            ref_count: AtomicU32::new(1),
            device_id,
            subs,
            session_regs,
        });
        unsafe { IAudioSessionNotification::from_raw(Box::into_raw(boxed) as *mut c_void) }
    }

    unsafe extern "system" fn qi(
        this: *mut c_void,
        iid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        com_query_interface::<IAudioSessionNotification>(this, iid, ppv, Self::add_ref)
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let obj = &*(this as *const Self);
        obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let obj = &*(this as *const Self);
        let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut Self));
        }
        prev - 1
    }

    unsafe extern "system" fn on_session_created(
        this: *mut c_void,
        newsession: *mut c_void,
    ) -> HRESULT {
        if newsession.is_null() {
            return S_OK;
        }
        let obj = &*(this as *const Self);
        let ctrl_ref = IAudioSessionControl::from_raw_borrowed(&newsession);
        let Some(ctrl) = ctrl_ref else {
            return S_OK;
        };

        if let Some(info) = read_session_info(ctrl, &obj.device_id, 0) {
            let ev_cb = SessionEventsObj::into_interface(
                info.session_id.clone(),
                info.pid,
                Arc::clone(&obj.subs),
            );
            if ctrl.RegisterAudioSessionNotification(&ev_cb).is_ok() {
                if let Ok(mut regs) = obj.session_regs.lock() {
                    regs.push(SessionReg(ctrl.clone(), ev_cb));
                }
            }
            broadcast(&obj.subs, AudioEvent::SessionStarted(info));
        }
        S_OK
    }
}

static SESSION_NOTIF_VTBL: IAudioSessionNotification_Vtbl = IAudioSessionNotification_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: SessionNotificationObj::qi,
        AddRef: SessionNotificationObj::add_ref,
        Release: SessionNotificationObj::release,
    },
    OnSessionCreated: SessionNotificationObj::on_session_created,
};

// ---------------------------------------------------------------------------
// IMMNotificationClient
// ---------------------------------------------------------------------------

#[repr(C)]
struct DeviceNotificationObj {
    vtbl: *const IMMNotificationClient_Vtbl,
    ref_count: AtomicU32,
    enumerator: IMMDeviceEnumerator,
    subs: Subscribers,
}

impl DeviceNotificationObj {
    fn into_interface(enumerator: IMMDeviceEnumerator, subs: Subscribers) -> IMMNotificationClient {
        let boxed = Box::new(Self {
            vtbl: &DEVICE_NOTIF_VTBL,
            ref_count: AtomicU32::new(1),
            enumerator,
            subs,
        });
        unsafe { IMMNotificationClient::from_raw(Box::into_raw(boxed) as *mut c_void) }
    }

    unsafe extern "system" fn qi(
        this: *mut c_void,
        iid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        com_query_interface::<IMMNotificationClient>(this, iid, ppv, Self::add_ref)
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let obj = &*(this as *const Self);
        obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let obj = &*(this as *const Self);
        let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut Self));
        }
        prev - 1
    }

    unsafe extern "system" fn on_device_state_changed(
        this: *mut c_void,
        pwstrdeviceid: PCWSTR,
        dwnewstate: DEVICE_STATE,
    ) -> HRESULT {
        let obj = &*(this as *const Self);
        let id = pwstrdeviceid.to_string().unwrap_or_default();
        if id.is_empty() {
            return S_OK;
        }
        if dwnewstate == DEVICE_STATE_ACTIVE {
            if let Ok(dev) = obj.enumerator.GetDevice(pwstrdeviceid) {
                let default_id = obj
                    .enumerator
                    .GetDefaultAudioEndpoint(eRender, eConsole)
                    .ok()
                    .and_then(|d| get_device_id(&d).ok());
                if let Ok(info) = read_device_info(&dev, default_id.as_deref()) {
                    broadcast(&obj.subs, AudioEvent::DeviceAdded(info));
                    return S_OK;
                }
            }
        } else {
            broadcast(&obj.subs, AudioEvent::DeviceRemoved(id));
        }
        S_OK
    }

    unsafe extern "system" fn on_device_added(this: *mut c_void, pwstrdeviceid: PCWSTR) -> HRESULT {
        let obj = &*(this as *const Self);
        let id = pwstrdeviceid.to_string().unwrap_or_default();
        if id.is_empty() {
            return S_OK;
        }
        if let Ok(dev) = obj.enumerator.GetDevice(pwstrdeviceid) {
            let default_id = obj
                .enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|d| get_device_id(&d).ok());
            if let Ok(info) = read_device_info(&dev, default_id.as_deref()) {
                broadcast(&obj.subs, AudioEvent::DeviceAdded(info));
            }
        }
        S_OK
    }

    unsafe extern "system" fn on_device_removed(
        this: *mut c_void,
        pwstrdeviceid: PCWSTR,
    ) -> HRESULT {
        let obj = &*(this as *const Self);
        let id = pwstrdeviceid.to_string().unwrap_or_default();
        if !id.is_empty() {
            broadcast(&obj.subs, AudioEvent::DeviceRemoved(id));
        }
        S_OK
    }

    unsafe extern "system" fn on_default_device_changed(
        this: *mut c_void,
        flow: EDataFlow,
        role: ERole,
        pwstrdefaultdeviceid: PCWSTR,
    ) -> HRESULT {
        if flow == eRender && role == eConsole {
            let obj = &*(this as *const Self);
            let id = pwstrdefaultdeviceid.to_string().unwrap_or_default();
            if !id.is_empty() {
                broadcast(&obj.subs, AudioEvent::DefaultChanged(id));
            }
        }
        S_OK
    }

    unsafe extern "system" fn on_property_value_changed(
        _this: *mut c_void,
        _pwstrdeviceid: PCWSTR,
        _key: PROPERTYKEY,
    ) -> HRESULT {
        S_OK
    }
}

static DEVICE_NOTIF_VTBL: IMMNotificationClient_Vtbl = IMMNotificationClient_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: DeviceNotificationObj::qi,
        AddRef: DeviceNotificationObj::add_ref,
        Release: DeviceNotificationObj::release,
    },
    OnDeviceStateChanged: DeviceNotificationObj::on_device_state_changed,
    OnDeviceAdded: DeviceNotificationObj::on_device_added,
    OnDeviceRemoved: DeviceNotificationObj::on_device_removed,
    OnDefaultDeviceChanged: DeviceNotificationObj::on_default_device_changed,
    OnPropertyValueChanged: DeviceNotificationObj::on_property_value_changed,
};

// ---------------------------------------------------------------------------
// EventWatcher
// ---------------------------------------------------------------------------

pub(crate) struct EventWatcher {
    subs: Subscribers,
    enumerator: IMMDeviceEnumerator,
    device_cb: IMMNotificationClient,
    session_mgr_regs: Vec<(IAudioSessionManager2, IAudioSessionNotification)>,
    session_regs: Arc<Mutex<Vec<SessionReg>>>,
}

// SAFETY: COM pointers are created in MTA and accessed through COM/Mutex synchronization.
unsafe impl Send for EventWatcher {}
unsafe impl Sync for EventWatcher {}

impl EventWatcher {
    pub(crate) fn new() -> Result<Self> {
        let subs: Subscribers = Arc::new(Mutex::new(Vec::new()));
        let enumerator = create_enumerator()?;

        let device_cb =
            DeviceNotificationObj::into_interface(enumerator.clone(), Arc::clone(&subs));

        unsafe {
            enumerator
                .RegisterEndpointNotificationCallback(&device_cb)
                .map_err(|e| map_win_err("RegisterEndpointNotificationCallback", &e))?;
        }

        let session_regs = Arc::new(Mutex::new(Vec::new()));
        let mut session_mgr_regs = Vec::new();

        if let Ok(collection) =
            unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        {
            let count = unsafe { collection.GetCount().unwrap_or(0) };
            for d_idx in 0..count {
                let Ok(device) = (unsafe { collection.Item(d_idx) }) else {
                    continue;
                };
                let Ok(device_id) = get_device_id(&device) else {
                    continue;
                };
                let Ok(mgr) =
                    (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) })
                else {
                    continue;
                };

                // Enumerate existing sessions first (required by WASAPI before notifications fire).
                if let Ok(sess_enum) = unsafe { mgr.GetSessionEnumerator() } {
                    let s_count = unsafe { sess_enum.GetCount().unwrap_or(0) };
                    for s_idx in 0..s_count {
                        let Ok(ctrl) = (unsafe { sess_enum.GetSession(s_idx) }) else {
                            continue;
                        };
                        if let Some(info) = read_session_info(&ctrl, &device_id, s_idx as usize) {
                            let ev_cb = SessionEventsObj::into_interface(
                                info.session_id,
                                info.pid,
                                Arc::clone(&subs),
                            );
                            if unsafe { ctrl.RegisterAudioSessionNotification(&ev_cb) }.is_ok() {
                                if let Ok(mut regs) = session_regs.lock() {
                                    regs.push(SessionReg(ctrl, ev_cb));
                                }
                            }
                        }
                    }
                }

                let notif = SessionNotificationObj::into_interface(
                    device_id,
                    Arc::clone(&subs),
                    Arc::clone(&session_regs),
                );
                if unsafe { mgr.RegisterSessionNotification(&notif) }.is_ok() {
                    session_mgr_regs.push((mgr, notif));
                }
            }
        }

        Ok(Self {
            subs,
            enumerator,
            device_cb,
            session_mgr_regs,
            session_regs,
        })
    }

    pub(crate) fn subscribe(&self) -> Receiver<AudioEvent> {
        let (tx, rx) = unbounded();
        if let Ok(mut list) = self.subs.lock() {
            list.push(tx);
        }
        rx
    }
}

impl Drop for EventWatcher {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.device_cb);
            for (mgr, notif) in &self.session_mgr_regs {
                let _ = mgr.UnregisterSessionNotification(notif);
            }
            if let Ok(regs) = self.session_regs.lock() {
                for SessionReg(ctrl, ev) in regs.iter() {
                    let _ = ctrl.UnregisterAudioSessionNotification(ev);
                }
            }
        }
    }
}
