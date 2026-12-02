use crate::{decode_wide, reg::Key, services, wide};
use core_model::{DiagnosticsState, EventLogEntry};
use std::{fs, path::PathBuf};
use windows::{
    Win32::System::{EventLog::*, Registry::*, SystemInformation::GetSystemDirectoryW},
    core::{PCWSTR, w},
};

struct EventHandle(EVT_HANDLE);

impl Drop for EventHandle {
    fn drop(&mut self) {
        let _ = unsafe { EvtClose(self.0) };
    }
}

fn event_message(event: EVT_HANDLE, provider: &str) -> Option<String> {
    let provider = wide(provider);
    let metadata = EventHandle(
        unsafe { EvtOpenPublisherMetadata(None, PCWSTR(provider.as_ptr()), PCWSTR::null(), 0, 0) }
            .ok()?,
    );
    let mut size = 0;
    let flags = EvtFormatMessageEvent.0 as u32;
    let _ = unsafe {
        EvtFormatMessage(
            Some(metadata.0),
            Some(event),
            0,
            None,
            flags,
            None,
            &mut size,
        )
    };
    if size == 0 || size > 64 * 1024 {
        return None;
    }
    let mut text = vec![0; size as usize];
    unsafe {
        EvtFormatMessage(
            Some(metadata.0),
            Some(event),
            0,
            None,
            flags,
            Some(&mut text),
            &mut size,
        )
    }
    .ok()?;
    Some(decode_wide(&text))
}

fn render_event(event: EVT_HANDLE) -> Option<EventLogEntry> {
    let (mut size, mut properties) = (0, 0);
    let flags = EvtRenderEventXml.0 as u32;
    let _ = unsafe { EvtRender(None, event, flags, 0, None, &mut size, &mut properties) };
    if size == 0 || size > 1024 * 1024 {
        return None;
    }
    let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
    unsafe {
        EvtRender(
            None,
            event,
            flags,
            size,
            Some(buffer.as_mut_ptr().cast()),
            &mut size,
            &mut properties,
        )
    }
    .ok()?;
    let xml = decode_wide(&buffer);
    let system = xml.split_once("<System>")?.1.split_once("</System>")?.0;
    let element = |tag: &str| {
        let start = system.split_once(&format!("<{tag}"))?.1;
        Some(start.split_once('>')?.1.split_once('<')?.0)
    };
    let attribute = |tag: &str, name: &str| {
        let attrs = system.split_once(&format!("<{tag} "))?.1.split_once('>')?.0;
        let value = attrs
            .split_once(&format!(" {name}="))
            .map(|(_, value)| value)
            .or_else(|| attrs.strip_prefix(&format!("{name}=")))?;
        let quote = value.chars().next()?;
        value.get(1..)?.split_once(quote).map(|(value, _)| value)
    };
    let provider = attribute("Provider", "Name").unwrap_or_default();
    let event_id = element("EventID")
        .and_then(|id| id.parse().ok())
        .unwrap_or_default();
    Some(EventLogEntry {
        time_created: attribute("TimeCreated", "SystemTime")
            .unwrap_or_default()
            .into(),
        provider: provider.into(),
        event_id,
        level: if element("Level") == Some("1") {
            "Critical"
        } else {
            "Error"
        }
        .into(),
        message: event_message(event, provider)
            .unwrap_or_else(|| format!("{provider} event {event_id}")),
    })
}

fn recent_events() -> Vec<EventLogEntry> {
    let Ok(query) = (unsafe {
        EvtQuery(
            None,
            w!("System"),
            w!("*[System[(Level=1 or Level=2)]]"),
            (EvtQueryChannelPath.0 | EvtQueryReverseDirection.0) as u32,
        )
    }) else {
        return Vec::new();
    };
    let query = EventHandle(query);
    let mut entries = Vec::new();
    for _ in 0..20 {
        let mut events = [0];
        let mut count = 0;
        if unsafe { EvtNext(query.0, &mut events, 100, 0, &mut count) }.is_err() || count == 0 {
            break;
        }
        let event = EventHandle(EVT_HANDLE(events[0]));
        entries.extend(render_event(event.0));
    }
    entries
}

pub(crate) fn get_diagnostics_state() -> Result<DiagnosticsState, String> {
    let mut buffer = [0; 32768];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err("Could not locate System32".into());
    }
    let hosts = fs::read(PathBuf::from(decode_wide(&buffer[..len])).join(r"drivers\etc\hosts"))
        .map_err(|e| format!("Could not read the hosts file: {e}"))?;
    let hosts_content = if let Some(bytes) = hosts.strip_prefix(&[0xff, 0xfe]) {
        String::from_utf16_lossy(
            &bytes
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(hosts.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&hosts))
            .into_owned()
    };
    let edition = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        KEY_READ,
    )?
    .string("EditionID")
    .ok_or("Windows edition is unavailable")?;
    let remote_desktop_supported = !edition.starts_with("Core");
    Ok(DiagnosticsState {
        hosts_content,
        search_service_status: match services::is_running("WSearch") {
            Some(true) => "Running",
            Some(false) => "Stopped",
            None => "Unavailable",
        }
        .into(),
        remote_desktop_enabled: remote_desktop_supported
            && crate::reg::read_dword(
                HKEY_LOCAL_MACHINE,
                r"SYSTEM\CurrentControlSet\Control\Terminal Server",
                "fDenyTSConnections",
            ) == Some(0),
        remote_desktop_supported,
        recent_events: recent_events(),
    })
}
