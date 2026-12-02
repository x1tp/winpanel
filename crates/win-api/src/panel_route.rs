//! The first open WinPanel accepts catalog IDs from subsequent launches in this desktop session.
use std::{cell::RefCell, ffi::c_void};
use windows::{
    Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("WinPanel.SettingsRoute.1");
const ROUTE: usize = 1;
thread_local! { static RECEIVE: RefCell<Option<Box<dyn Fn(&str) -> bool>>> = RefCell::new(None); }

pub fn forward(id: &str) -> bool {
    unsafe {
        let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), None, CLASS, PCWSTR::null()) else {
            return false;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let packet = COPYDATASTRUCT {
            dwData: ROUTE,
            cbData: id.len() as u32,
            lpData: id.as_ptr() as *mut c_void,
        };
        let mut accepted = 0;
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&packet as *const _ as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            400,
            Some(&mut accepted),
        )
        .0 != 0
            && accepted == 1
    }
}

unsafe extern "system" fn receive(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_COPYDATA && lparam.0 != 0 {
        let packet = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        if packet.dwData == ROUTE && !packet.lpData.is_null() && (1..=256).contains(&packet.cbData)
        {
            let bytes = unsafe {
                std::slice::from_raw_parts(packet.lpData.cast::<u8>(), packet.cbData as usize)
            };
            if let Ok(id) = std::str::from_utf8(bytes) {
                return LRESULT(
                    RECEIVE.with(|rx| rx.borrow().as_ref().is_some_and(|send| send(id))) as isize,
                );
            }
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

pub fn listen(send: impl Fn(&str) -> bool + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(receive),
            hInstance: module.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        RECEIVE.with(|slot| *slot.borrow_mut() = Some(Box::new(send)));
        let Ok(_window) = CreateWindowExW(
            Default::default(),
            CLASS,
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module.into()),
            None,
        ) else {
            return;
        };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    });
}
