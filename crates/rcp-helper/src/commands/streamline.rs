use super::{RegistryKey, scheduled_task, set_service_state};
use core_model::{
    rpc::AdminResponse,
    streamline::{BaselineValue as Value, StreamlineRevertItem, StreamlineTweakId as Id},
};
use std::collections::BTreeSet;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Printing::*,
        System::{LibraryLoader::*, Registry::*, Services::*},
    },
    core::{BOOL, Error, PCWSTR, s, w},
};

enum Target {
    Policy(PCWSTR, PCWSTR, u32),
    Task(&'static str),
    Service(&'static str, SERVICE_START_TYPE),
}

fn target(id: Id) -> Result<Target, String> {
    Ok(match id {
        Id::DiagnosticDataRequired => Target::Policy(
            w!(r"SOFTWARE\Policies\Microsoft\Windows\DataCollection"),
            w!("AllowTelemetry"),
            1,
        ),
        Id::SearchHighlights => Target::Policy(
            w!(r"SOFTWARE\Policies\Microsoft\Windows\Windows Search"),
            w!("EnableDynamicContentInWSB"),
            0,
        ),
        Id::WidgetsPolicy => Target::Policy(
            w!(r"SOFTWARE\Policies\Microsoft\Dsh"),
            w!("AllowNewsAndInterests"),
            0,
        ),
        Id::CeipConsolidatorTask => {
            Target::Task(r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator")
        }
        Id::CeipUsbTask => {
            Target::Task(r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip")
        }
        Id::DisablePrintSpooler => Target::Service("Spooler", SERVICE_DISABLED),
        Id::DisableWmpNetworkSharing => Target::Service("WMPNetworkSvc", SERVICE_DISABLED),
        Id::ManualOfflineMaps => Target::Service("MapsBroker", SERVICE_DEMAND_START),
        Id::DisableRetailDemo => Target::Service("RetailDemo", SERVICE_DISABLED),
        Id::DisableFaxService => Target::Service("Fax", SERVICE_DISABLED),
        _ => return Err("Tweak is outside the elevated allowlist".into()),
    })
}

type Outcome = Result<Option<String>, String>;

fn response(ok: bool, message: String) -> AdminResponse {
    AdminResponse {
        ok,
        message,
        reboot_required: false,
    }
}

fn batch(
    verb: &str,
    items: impl IntoIterator<Item = (Id, Option<Value>)>,
    operation: impl Fn(Id, Option<Value>) -> Outcome,
) -> AdminResponse {
    let mut seen = BTreeSet::new();
    let (mut done, mut skipped, mut failed) = (0, 0, 0);
    let mut details = Vec::new();
    for (id, original) in items {
        if !seen.insert(id) {
            skipped += 1;
            continue;
        }
        match operation(id, original) {
            Ok(None) => done += 1,
            Ok(Some(note)) => {
                skipped += 1;
                details.push(format!("{}: {note}", id.key()));
            }
            Err(error) => {
                failed += 1;
                details.push(format!("{}: {error}", id.key()));
            }
        }
    }
    let mut message = format!("{verb} {done}. Skipped {skipped}. Failed {failed}.");
    for detail in details {
        message.push('\n');
        message.push_str(&detail);
    }
    response(failed == 0, message)
}

pub(super) fn apply(tweaks: Vec<Id>) -> AdminResponse {
    batch(
        "Applied",
        tweaks.into_iter().map(|id| (id, None)),
        |id, _| match target(id)? {
            Target::Policy(path, name, value) => policy(path, name, Some(value)),
            Target::Task(path) => task(path, false),
            Target::Service(name, start) => configure_service(name, start, true),
        },
    )
}

pub(super) fn revert(items: Vec<StreamlineRevertItem>) -> AdminResponse {
    batch(
        "Reverted",
        items
            .into_iter()
            .map(|item| (item.tweak_id, Some(item.original))),
        |id, original| match (target(id)?, original) {
            (Target::Policy(path, name, _), Some(Value::RegAbsent)) => policy(path, name, None),
            (Target::Policy(path, name, _), Some(Value::RegDword(value))) => {
                policy(path, name, Some(value))
            }
            (Target::Task(path), Some(Value::TaskEnabled(enabled))) => task(path, enabled),
            (Target::Service(name, _), Some(Value::ServiceStartType(start @ (2 | 3 | 4)))) => {
                configure_service(name, SERVICE_START_TYPE(start), false)
            }
            _ => Err("Baseline value does not match the allowlisted target".into()),
        },
    )
}

fn policy(path: PCWSTR, name: PCWSTR, value: Option<u32>) -> Outcome {
    let mut key = HKEY::default();
    let access = KEY_SET_VALUE | KEY_WOW64_64KEY;
    let status = unsafe {
        if value.is_some() {
            RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                path,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                access,
                None,
                &mut key,
                None,
            )
        } else {
            RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, None, access, &mut key)
        }
    };
    if value.is_none() && status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok().map_err(|error| error.to_string())?;
    let key = RegistryKey(key);
    let status = unsafe {
        match value {
            Some(value) => RegSetValueExW(key.0, name, None, REG_DWORD, Some(&value.to_le_bytes())),
            None => RegDeleteValueW(key.0, name),
        }
    };
    if value.is_none() && status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok().map_err(|error| error.to_string())?;
    Ok(None)
}

fn task(path: &str, enabled: bool) -> Outcome {
    match scheduled_task(path, |task| unsafe { task.SetEnabled(enabled.into()) }) {
        Ok(()) => Ok(None),
        Err(error)
            if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND]
                .iter()
                .any(|code| error.code() == code.to_hresult()) =>
        {
            Ok(Some("Scheduled task is missing; skipped.".into()))
        }
        Err(error) => Err(error.to_string()),
    }
}

fn configure_service(name: &str, start: SERVICE_START_TYPE, stop: bool) -> Outcome {
    let manager = super::Service(
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map_err(|error| error.to_string())?,
    );
    let name_wide = super::super::wide(name);
    let check_spooler = stop && name == "Spooler";
    let access = SERVICE_CHANGE_CONFIG
        | if check_spooler {
            SERVICE_ENUMERATE_DEPENDENTS
        } else {
            0
        };
    let service = match unsafe { OpenServiceW(manager.0, PCWSTR(name_wide.as_ptr()), access) } {
        Ok(handle) => super::Service(handle),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => {
            return Ok(Some("Service is missing; skipped.".into()));
        }
        Err(error) => return Err(error.to_string()),
    };
    if check_spooler {
        if print_jobs()
            .map_err(|error| format!("Could not check the Print Spooler queue: {error}"))?
            > 0
        {
            return Ok(Some(
                "Print Spooler has active print jobs queued; skipped.".into(),
            ));
        }
        let (mut needed, mut count) = (0, 0);
        match unsafe {
            EnumDependentServicesW(service.0, SERVICE_ACTIVE, None, 0, &mut needed, &mut count)
        } {
            Err(error) if error.code() == ERROR_MORE_DATA.to_hresult() => {
                return Ok(Some(
                    "Print Spooler has active dependent services; skipped.".into(),
                ));
            }
            Err(error) => {
                return Err(format!(
                    "Could not check Print Spooler dependent services: {error}"
                ));
            }
            Ok(()) if count > 0 => {
                return Ok(Some(
                    "Print Spooler has active dependent services; skipped.".into(),
                ));
            }
            Ok(()) => {}
        }
    }
    if stop {
        set_service_state(name, false)?;
    }
    let keep = PCWSTR::null();
    unsafe {
        ChangeServiceConfigW(
            service.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            start,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            keep,
            keep,
            None,
            keep,
            keep,
            keep,
            keep,
        )
    }
    .map_err(|error| error.to_string())?;
    Ok(None)
}

fn print_jobs() -> windows::core::Result<u64> {
    let (mut needed, mut returned) = (0, 0);
    let mut buffer = Vec::<usize>::new();
    loop {
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(
                buffer.as_mut_ptr().cast::<u8>(),
                buffer.len() * size_of::<usize>(),
            )
        };
        match unsafe {
            EnumPrintersW(
                PRINTER_ENUM_LOCAL,
                PCWSTR::null(),
                2,
                Some(bytes),
                &mut needed,
                &mut returned,
            )
        } {
            Ok(()) => {
                let printers = unsafe {
                    std::slice::from_raw_parts(
                        buffer.as_ptr().cast::<PRINTER_INFO_2W>(),
                        returned as usize,
                    )
                };
                return Ok(printers
                    .iter()
                    .map(|printer| u64::from(printer.cJobs))
                    .sum());
            }
            Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {
                buffer.resize((needed as usize).div_ceil(size_of::<usize>()), 0);
            }
            Err(error) => return Err(error),
        }
    }
}

#[repr(C, packed(1))]
struct RestorePointInfo {
    dw_event_type: u32,
    dw_restore_pt_type: u32,
    ll_sequence_number: i64,
    sz_description: [u16; 256],
}

#[repr(C, packed(1))]
#[derive(Default)]
struct RestoreStatus {
    n_status: u32,
    ll_sequence_number: i64,
}

pub(super) fn restore_point(description: &str) -> AdminResponse {
    struct Library(HMODULE);
    impl Drop for Library {
        fn drop(&mut self) {
            let _ = unsafe { FreeLibrary(self.0) };
        }
    }

    type SetRestorePoint =
        unsafe extern "system" fn(*mut RestorePointInfo, *mut RestoreStatus) -> BOOL;
    let library = match unsafe { LoadLibraryW(w!("srclient.dll")) } {
        Ok(handle) => Library(handle),
        Err(error) => return response(false, format!("Loading System Restore: {error}")),
    };
    let Some(proc) = (unsafe { GetProcAddress(library.0, s!("SRSetRestorePointW")) }) else {
        return response(
            false,
            format!("Looking up SRSetRestorePointW: {}", Error::from_thread()),
        );
    };
    let set_restore_point = unsafe { std::mem::transmute::<_, SetRestorePoint>(proc) };
    let mut utf16 = [0; 256];
    let mut offset = 0;
    for ch in description.chars() {
        if offset + ch.len_utf16() >= utf16.len() {
            break;
        }
        offset += ch.encode_utf16(&mut utf16[offset..]).len();
    }
    let mut info = RestorePointInfo {
        dw_event_type: 100,     // BEGIN_SYSTEM_CHANGE
        dw_restore_pt_type: 12, // MODIFY_SETTINGS
        ll_sequence_number: 0,
        sz_description: utf16,
    };
    let call = |info: &mut RestorePointInfo| {
        let mut status = RestoreStatus::default();
        let ok = unsafe { set_restore_point(info, &mut status) }.as_bool();
        if ok && status.n_status == 0 {
            Ok(status.ll_sequence_number)
        } else if status.n_status != 0 {
            Err(status.n_status)
        } else {
            Err(unsafe { GetLastError() }.0)
        }
    };
    match call(&mut info) {
        Ok(0) => response(true, "Windows reused an existing System Restore point from the last 24 hours.".into()),
        Ok(seq) if seq > 0 => {
            info.dw_event_type = 101; // END_SYSTEM_CHANGE
            info.ll_sequence_number = seq;
            match call(&mut info) {
                Ok(_) => response(
                    true,
                    format!(
                        "System Restore point #{seq} ready (Windows may reuse an existing point if one was created in the last 24 hours)."
                    ),
                ),
                Err(code) => response(false, format!("Could not finalize System Restore point #{seq} (Win32 error {code}).")),
            }
        }
        Ok(seq) => response(false, format!("System Restore returned an invalid sequence number ({seq}).")),
        Err(code) if code == ERROR_SERVICE_DISABLED.0 => response(false,
            "System Protection is disabled on your system drive; enable it in System Properties to create restore points.".into()),
        Err(code) => response(false, format!("Could not create a System Restore point (Win32 error {code}).")),
    }
}
