use crate::wide;
use core_model::{ServiceInfo, rpc::is_protected_service};
use windows::{
    Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA},
        System::Services::*,
    },
    core::PCWSTR,
};

struct ServiceHandle(SC_HANDLE);

impl Drop for ServiceHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn manager(access: u32) -> Result<ServiceHandle, String> {
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), access) }
        .map(ServiceHandle)
        .map_err(|e| e.to_string())
}

pub(crate) fn is_running(name: &str) -> Option<bool> {
    let manager = manager(SC_MANAGER_CONNECT).ok()?;
    let name = wide(name);
    let service =
        match unsafe { OpenServiceW(manager.0, PCWSTR(name.as_ptr()), SERVICE_QUERY_STATUS) } {
            Ok(handle) => ServiceHandle(handle),
            Err(error)
                if error.code()
                    == windows::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() =>
            {
                return Some(false);
            }
            Err(_) => return None,
        };
    let mut status = SERVICE_STATUS::default();
    unsafe { QueryServiceStatus(service.0, &mut status) }.ok()?;
    Some(status.dwCurrentState == SERVICE_RUNNING)
}

fn query_start_type_on(manager: &ServiceHandle, name: &str) -> Result<Option<u32>, String> {
    let service =
        match unsafe { OpenServiceW(manager.0, PCWSTR(wide(name).as_ptr()), SERVICE_QUERY_CONFIG) }
        {
            Ok(handle) => ServiceHandle(handle),
            Err(error)
                if error.code()
                    == windows::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error.to_string()),
        };
    let mut bytes = 0;
    match unsafe { QueryServiceConfigW(service.0, None, 0, &mut bytes) } {
        Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
        Err(error) => return Err(error.to_string()),
        Ok(()) => return Err("Service configuration returned no data".into()),
    }
    let mut buffer = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
    let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    unsafe { QueryServiceConfigW(service.0, Some(config), bytes, &mut bytes) }
        .map_err(|error| error.to_string())?;
    Ok(Some(unsafe { (*config).dwStartType.0 }))
}

pub(crate) fn query_start_type(name: &str) -> Result<Option<u32>, String> {
    query_start_type_on(&manager(SC_MANAGER_CONNECT)?, name)
}

fn start_type(manager: &ServiceHandle, name: &str) -> Option<&'static str> {
    let start = SERVICE_START_TYPE(query_start_type_on(manager, name).ok()??);
    Some(match start {
        SERVICE_BOOT_START => "Boot",
        SERVICE_SYSTEM_START => "System",
        SERVICE_AUTO_START => "Automatic",
        SERVICE_DEMAND_START => "Manual",
        SERVICE_DISABLED => "Disabled",
        _ => "Unknown",
    })
}

fn enumerate(
    manager: &ServiceHandle,
    state: ENUM_SERVICE_STATE,
    mut visit: impl FnMut(&ENUM_SERVICE_STATUS_PROCESSW) -> Result<(), String>,
) -> Result<(), String> {
    let mut resume = 0;
    let mut buffer = vec![0usize; 256 * 1024 / size_of::<usize>()];
    loop {
        let mut needed = 0;
        let mut count = 0;
        let bytes =
            unsafe { std::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast(), 256 * 1024) };
        let result = unsafe {
            EnumServicesStatusExW(
                manager.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                state,
                Some(bytes),
                &mut needed,
                &mut count,
                Some(&mut resume),
                PCWSTR::null(),
            )
        };
        let more = match result {
            Ok(()) => false,
            Err(e) if e.code() == ERROR_MORE_DATA.to_hresult() && count != 0 => true,
            Err(e) => return Err(e.to_string()),
        };
        let rows = unsafe {
            std::slice::from_raw_parts(
                buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                count as usize,
            )
        };
        for row in rows {
            visit(row)?;
        }
        if !more {
            break;
        }
    }
    Ok(())
}

pub(crate) fn active_service_names() -> Result<std::collections::HashMap<u32, Vec<String>>, String>
{
    let manager = manager(SC_MANAGER_ENUMERATE_SERVICE)?;
    let mut names = std::collections::HashMap::<u32, Vec<String>>::new();
    enumerate(&manager, SERVICE_ACTIVE, |row| {
        let pid = row.ServiceStatusProcess.dwProcessId;
        if pid != 0 {
            let name =
                unsafe { row.lpServiceName.to_string() }.map_err(|error| error.to_string())?;
            names.entry(pid).or_default().push(name);
        }
        Ok(())
    })?;
    for services in names.values_mut() {
        services.sort_unstable();
    }
    Ok(names)
}

pub(crate) fn list_services() -> Result<Vec<ServiceInfo>, String> {
    let manager = manager(SC_MANAGER_ENUMERATE_SERVICE | SC_MANAGER_CONNECT)?;
    let mut services = Vec::new();
    enumerate(&manager, SERVICE_STATE_ALL, |row| {
        let name = unsafe { row.lpServiceName.to_string() }.map_err(|e| e.to_string())?;
        let display_name =
            unsafe { row.lpDisplayName.to_string() }.unwrap_or_else(|_| name.clone());
        let status = match row.ServiceStatusProcess.dwCurrentState {
            SERVICE_RUNNING => "Running",
            SERVICE_STOPPED => "Stopped",
            SERVICE_PAUSED => "Paused",
            SERVICE_START_PENDING => "Starting",
            SERVICE_STOP_PENDING => "Stopping",
            SERVICE_CONTINUE_PENDING => "Resuming",
            SERVICE_PAUSE_PENDING => "Pausing",
            _ => "Unknown",
        };
        services.push(ServiceInfo {
            is_critical: is_protected_service(&name),
            status: status.into(),
            start_type: start_type(&manager, &name).unwrap_or("Unknown").into(),
            name,
            display_name,
        });
        Ok(())
    })?;
    Ok(services)
}
