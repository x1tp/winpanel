use crate::com::ComApartment;
use crate::{decode_wide, wide};
use core_model::{AudioEndpoint, AudioFlow, AudioSessionInfo};
use std::{ffi::c_void, ptr::null};
use windows::{
    Win32::{
        Foundation::*,
        Media::Audio::{Endpoints::*, *},
        System::{
            Com::{
                StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
                *,
            },
            Threading::*,
        },
    },
    core::{GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR},
};

fn with_audio<T>(
    f: impl FnOnce(&IMMDeviceEnumerator) -> windows::core::Result<T>,
) -> Result<T, String> {
    (|| {
        let _apartment = ComApartment::enter()?;
        let enumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
        f(&enumerator)
    })()
    .map_err(|e: windows::core::Error| e.to_string())
}

fn take_string(value: PWSTR) -> String {
    if value.is_null() {
        return String::new();
    }
    unsafe {
        let string = value.to_string().unwrap_or_default();
        CoTaskMemFree(Some(value.as_ptr().cast()));
        string
    }
}

fn endpoint_name(device: &IMMDevice) -> Option<String> {
    const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(&FRIENDLY_NAME).ok()?;
        let string = PropVariantToStringAlloc(&value).ok().map(take_string);
        let _ = PropVariantClear(&mut value);
        string.filter(|s| !s.is_empty())
    }
}

fn percent(scalar: f32) -> u32 {
    (scalar.clamp(0.0, 1.0) * 100.0).round() as u32
}
fn scalar(percent: u32) -> f32 {
    percent.min(100) as f32 / 100.0
}

pub(crate) fn list_audio_endpoints() -> Result<Vec<AudioEndpoint>, String> {
    with_audio(|enumerator| unsafe {
        let mut endpoints = Vec::new();
        for (native_flow, flow) in [(eRender, AudioFlow::Render), (eCapture, AudioFlow::Capture)] {
            let default_for = |role| {
                enumerator
                    .GetDefaultAudioEndpoint(native_flow, role)
                    .ok()
                    .and_then(|device| device.GetId().ok())
                    .map(take_string)
            };
            let default = default_for(eConsole);
            let comms = default_for(eCommunications);
            let devices = enumerator.EnumAudioEndpoints(
                native_flow,
                DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0),
            )?;
            for index in 0..devices.GetCount()? {
                let device = devices.Item(index)?;
                let id = take_string(device.GetId()?);
                let volume = device
                    .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                    .ok();
                let peak_level = device
                    .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                    .ok()
                    .and_then(|meter| meter.GetPeakValue().ok())
                    .unwrap_or(0.0);
                endpoints.push(AudioEndpoint {
                    name: endpoint_name(&device).unwrap_or_else(|| id.clone()),
                    is_default: default.as_ref() == Some(&id),
                    is_default_comms: comms.as_ref() == Some(&id),
                    volume_percent: volume
                        .as_ref()
                        .and_then(|v| v.GetMasterVolumeLevelScalar().ok())
                        .map(percent)
                        .unwrap_or(0),
                    muted: volume
                        .as_ref()
                        .and_then(|v| v.GetMute().ok())
                        .is_some_and(|v| v.as_bool()),
                    enabled: device.GetState()? == DEVICE_STATE_ACTIVE,
                    id,
                    flow,
                    peak_level,
                });
            }
        }
        Ok(endpoints)
    })
}

fn endpoint_volume<T>(
    id: &str,
    f: impl FnOnce(IAudioEndpointVolume) -> windows::core::Result<T>,
) -> Result<T, String> {
    if id.contains('\0') {
        return Err("Invalid audio endpoint ID".into());
    }
    with_audio(|enumerator| unsafe {
        let device = enumerator.GetDevice(PCWSTR(wide(id).as_ptr()))?;
        f(device.Activate(CLSCTX_ALL, None)?)
    })
}

pub(crate) fn set_audio_endpoint_volume(id: &str, volume: u32) -> Result<(), String> {
    endpoint_volume(id, |endpoint| unsafe {
        endpoint.SetMasterVolumeLevelScalar(scalar(volume), null())
    })
}
pub(crate) fn set_audio_endpoint_mute(id: &str, muted: bool) -> Result<(), String> {
    endpoint_volume(id, |endpoint| unsafe { endpoint.SetMute(muted, null()) })
}

#[repr(transparent)]
#[derive(Clone)]
struct PolicyConfig(IUnknown);

// The ten methods preceding SetDefaultEndpoint have a fixed ABI in IPolicyConfig.
#[repr(C)]
struct PolicyConfigVtable {
    base: windows::core::IUnknown_Vtbl,
    preceding_methods: [unsafe extern "system" fn(); 10],
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
    set_endpoint_visibility:
        unsafe extern "system" fn(*mut c_void, PCWSTR, windows::core::BOOL) -> HRESULT,
}

unsafe impl Interface for PolicyConfig {
    type Vtable = PolicyConfigVtable;
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
}

pub(crate) fn set_default_audio_endpoint(id: &str) -> Result<(), String> {
    set_default_roles(id, &[eConsole, eMultimedia])
}

pub(crate) fn set_default_comms_audio_endpoint(id: &str) -> Result<(), String> {
    set_default_roles(id, &[eCommunications])
}

fn set_default_roles(id: &str, roles: &[ERole]) -> Result<(), String> {
    with_endpoint_policy(id, |policy, id| unsafe {
        for &role in roles {
            (policy.vtable().set_default_endpoint)(policy.as_raw(), id, role).ok()?;
        }
        Ok(())
    })
}

pub(crate) fn set_audio_endpoint_enabled(id: &str, enabled: bool) -> Result<(), String> {
    with_endpoint_policy(id, |policy, id| unsafe {
        (policy.vtable().set_endpoint_visibility)(policy.as_raw(), id, enabled.into()).ok()
    })
}

fn with_endpoint_policy(
    id: &str,
    apply: impl FnOnce(&PolicyConfig, PCWSTR) -> windows::core::Result<()>,
) -> Result<(), String> {
    const POLICY_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    if id.contains('\0') {
        return Err("Invalid audio endpoint ID".into());
    }
    let id = wide(id);
    with_audio(|enumerator| unsafe {
        let id = PCWSTR(id.as_ptr());
        enumerator.GetDevice(id)?;
        let policy: PolicyConfig = CoCreateInstance(&POLICY_CLIENT, None, CLSCTX_ALL)?;
        apply(&policy, id)
    })
}

fn for_sessions(
    enumerator: &IMMDeviceEnumerator,
    mut f: impl FnMut(&str, IAudioSessionControl2) -> windows::core::Result<bool>,
) -> windows::core::Result<()> {
    unsafe {
        let endpoints = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for index in 0..endpoints.GetCount()? {
            let manager: IAudioSessionManager2 =
                endpoints.Item(index)?.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for index in 0..sessions.GetCount()? {
                let Ok(session) = sessions
                    .GetSession(index)
                    .and_then(|session| session.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                if session
                    .GetState()
                    .is_ok_and(|state| state == AudioSessionStateExpired)
                {
                    continue;
                }
                let Ok(id) = session.GetSessionInstanceIdentifier() else {
                    continue;
                };
                if f(&take_string(id), session)? {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

fn process_name(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut path = vec![0u16; 32_768];
    let mut len = path.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    result.ok()?;
    let path = decode_wide(&path[..len as usize]);
    Some(path.rsplit('\\').next()?.into())
}

pub(crate) fn list_audio_sessions() -> Result<Vec<AudioSessionInfo>, String> {
    with_audio(|enumerator| {
        let mut output = Vec::new();
        for_sessions(enumerator, |id, session| unsafe {
            let Ok(volume) = session.cast::<ISimpleAudioVolume>() else {
                return Ok(false);
            };
            let Ok(volume_percent) = volume.GetMasterVolume() else {
                return Ok(false);
            };
            let pid = session.GetProcessId().unwrap_or(0);
            let name = session
                .GetDisplayName()
                .ok()
                .map(take_string)
                .unwrap_or_default();
            let display_name = if !name.is_empty() && !name.starts_with('@') {
                name
            } else if session.IsSystemSoundsSession() == S_OK {
                "System Sounds".into()
            } else {
                process_name(pid).unwrap_or_else(|| format!("Process {pid}"))
            };
            output.push(AudioSessionInfo {
                session_id: id.into(),
                process_id: pid,
                display_name,
                volume_percent: percent(volume_percent),
                muted: volume.GetMute().is_ok_and(|v| v.as_bool()),
                peak_level: session
                    .cast::<IAudioMeterInformation>()
                    .ok()
                    .and_then(|m| m.GetPeakValue().ok())
                    .unwrap_or(0.0),
            });
            Ok(false)
        })?;
        Ok(output)
    })
}

fn session_volume(
    id: &str,
    f: impl Fn(ISimpleAudioVolume) -> windows::core::Result<()>,
) -> Result<(), String> {
    let found = with_audio(|enumerator| {
        let mut found = false;
        for_sessions(enumerator, |session_id, session| {
            if id != session_id {
                return Ok(false);
            }
            f(session.cast()?)?;
            found = true;
            Ok(true)
        })?;
        Ok(found)
    })?;
    if found {
        Ok(())
    } else {
        Err("Audio session is no longer available".into())
    }
}

pub(crate) fn set_audio_session_volume(id: &str, volume: u32) -> Result<(), String> {
    session_volume(id, |session| unsafe {
        session.SetMasterVolume(scalar(volume), null())
    })
}
pub(crate) fn set_audio_session_mute(id: &str, muted: bool) -> Result<(), String> {
    session_volume(id, |session| unsafe { session.SetMute(muted, null()) })
}
