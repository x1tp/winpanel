use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SW_RESTORE,
    SetForegroundWindow, ShowWindowAsync, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Default))]
pub(super) struct Target {
    handle: isize,
    pid: u32,
    thread: u32,
}

pub(super) fn running() -> Vec<(String, Target)> {
    let mut windows: Vec<(String, Target)> = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(collect),
            LPARAM((&mut windows as *mut Vec<_>) as isize),
        );
    }
    windows
}

unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
    if let Some(hit) = inspect(window) {
        let windows = unsafe { &mut *(data.0 as *mut Vec<(String, Target)>) };
        windows.push(hit);
    }
    BOOL(1)
}

fn inspect(window: HWND) -> Option<(String, Target)> {
    if !unsafe { IsWindowVisible(window) }.as_bool() {
        return None;
    }
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if thread == 0 || pid == std::process::id() {
        return None;
    }
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    if style & WS_EX_APPWINDOW.0 == 0
        && (style & WS_EX_TOOLWINDOW.0 != 0 || unsafe { GetWindow(window, GW_OWNER) }.is_ok())
    {
        return None;
    }
    let mut cloaked = 0u32;
    let _ = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if cloaked != 0 {
        return None;
    }

    let mut buffer = [0u16; 1024];
    let len = unsafe { GetWindowTextW(window, &mut buffer) };
    if len <= 0 {
        return None;
    }
    let title = String::from_utf16_lossy(&buffer[..len as usize]);
    if title.trim().is_empty() {
        return None;
    }

    Some((
        title,
        Target {
            handle: window.0 as isize,
            pid,
            thread,
        },
    ))
}

pub(super) fn activate(target: Target) -> Result<(), String> {
    let window = HWND(target.handle as _);
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if thread != target.thread || pid != target.pid || !unsafe { IsWindow(Some(window)) }.as_bool()
    {
        return Err("This window has closed.".into());
    }
    if unsafe { IsIconic(window) }.as_bool() {
        let _ = unsafe { ShowWindowAsync(window, SW_RESTORE) };
    }
    if unsafe { SetForegroundWindow(window) }.as_bool()
        || unsafe { GetForegroundWindow() } == window
    {
        Ok(())
    } else {
        Err("Windows didn't allow switching to this window.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a Windows desktop with an open application window"]
    fn running_windows_enumerate_read_only() {
        let list = running();
        println!("{} running windows", list.len());
        assert!(!list.is_empty());
        assert!(
            list.iter()
                .all(|(_, window)| window.pid != std::process::id())
        );
    }
}
