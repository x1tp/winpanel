use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MASK_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xe8);
const MASK_TAG: usize = 0x5243_5031;

#[derive(Default)]
struct WinTap {
    windows_down: u8,
    candidate: bool,
}

impl WinTap {
    fn key(&mut self, vk: VIRTUAL_KEY, released: bool, preheld: bool) -> bool {
        let bit = match vk {
            VK_LWIN => 1,
            VK_RWIN => 2,
            _ => {
                self.cancel();
                return false;
            }
        };
        if released {
            let solo = self.candidate && self.windows_down == bit;
            self.windows_down &= !bit;
            self.cancel();
            return solo;
        }

        if self.windows_down & bit == 0 {
            self.candidate = self.windows_down == 0 && !preheld;
            self.windows_down |= bit;
        }
        false
    }

    fn cancel(&mut self) {
        self.candidate = false;
    }
}

thread_local! {
    static TAP: RefCell<WinTap> = RefCell::new(WinTap::default());
    static TARGET: Cell<HWND> = Cell::new(HWND::default());
}

struct Hooks {
    keyboard: HHOOK,
    mouse: HHOOK,
}

impl Drop for Hooks {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.keyboard);
            let _ = UnhookWindowsHookEx(self.mouse);
        }
    }
}

fn install(instance: HINSTANCE, window: HWND) -> Result<Hooks, String> {
    TARGET.set(window);
    unsafe {
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), Some(instance), 0)
            .map_err(|e| format!("Could not install the Windows-key hook. {e}"))?;
        match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), Some(instance), 0) {
            Ok(mouse) => Ok(Hooks { keyboard, mouse }),
            Err(error) => {
                let _ = UnhookWindowsHookEx(keyboard);
                Err(format!("Could not install the mouse-chord hook. {error}"))
            }
        }
    }
}

pub(super) struct HookThread {
    id: u32,
    worker: Option<JoinHandle<()>>,
}

impl Drop for HookThread {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(super) fn start(instance: HINSTANCE, window: HWND) -> Result<HookThread, String> {
    let (ready, startup) = mpsc::sync_channel(1);
    let instance = instance.0 as usize;
    let window = window.0 as usize;
    let worker = thread::Builder::new()
        .name("launcher-keyboard-hook".to_owned())
        .spawn(move || unsafe {
            let mut message = MSG::default();
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
            let hooks = install(HINSTANCE(instance as *mut _), HWND(window as *mut _));
            let _hooks = match hooks {
                Ok(hooks) => hooks,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            if ready.send(Ok(GetCurrentThreadId())).is_err() {
                return;
            }
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        })
        .map_err(|error| error.to_string())?;
    let id = startup
        .recv()
        .map_err(|_| "The launcher key hook exited during startup.".to_owned())??;
    Ok(HookThread {
        id,
        worker: Some(worker),
    })
}

fn another_key_is_down() -> bool {
    (VK_LBUTTON.0..=0xfe)
        .filter(|vk| ![VK_LWIN.0, VK_RWIN.0].contains(vk))
        .any(|vk| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0)
}

fn mask_and_release(vk: VIRTUAL_KEY) -> [INPUT; 3] {
    let event = |key, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                dwExtraInfo: MASK_TAG,
                ..Default::default()
            },
        },
    };
    [
        event(MASK_KEY, KEYBD_EVENT_FLAGS(0)),
        event(MASK_KEY, KEYEVENTF_KEYUP),
        event(vk, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY),
    ]
}

unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let event = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if !(event.flags.contains(LLKHF_INJECTED) && event.dwExtraInfo == MASK_TAG) {
            let vk = VIRTUAL_KEY(event.vkCode as u16);
            let released = event.flags.contains(LLKHF_UP);
            let solo = TAP.with(|tap| {
                let mut tap = tap.borrow_mut();
                let preheld = !released
                    && tap.windows_down == 0
                    && matches!(vk, VK_LWIN | VK_RWIN)
                    && another_key_is_down();
                tap.key(vk, released, preheld)
            });
            if solo {
                // Explorer sees the original Win-down, so system chords are native.
                // Mask its Start action before sending a replacement Win-up.
                let input = mask_and_release(vk);
                if unsafe { SendInput(&input, size_of::<INPUT>() as i32) } == input.len() as u32 {
                    let _ = unsafe {
                        PostMessageW(Some(TARGET.get()), super::SHOW, WPARAM(0), LPARAM(0))
                    };
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0
        && matches!(
            w.0 as u32,
            WM_LBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_MOUSEWHEEL
                | WM_MOUSEHWHEEL
        )
    {
        TAP.with(|tap| tap.borrow_mut().cancel());
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_and_right_taps_trigger_once_including_repeat() {
        for win in [VK_LWIN, VK_RWIN] {
            let mut keys = WinTap::default();
            assert!(!keys.key(win, false, false));
            assert!(!keys.key(win, false, false));
            assert!(keys.key(win, true, false));
            assert!(!keys.key(win, true, false));
        }
    }

    #[test]
    fn keyboard_and_mouse_chords_do_not_trigger() {
        for chord in [&[VK_E][..], &[VK_LSHIFT, VK_S][..], &[VK_RWIN][..]] {
            let mut keys = WinTap::default();
            assert!(!keys.key(VK_LWIN, false, false));
            for &key in chord {
                assert!(!keys.key(key, false, false));
                assert!(!keys.key(key, true, false));
            }
            assert!(!keys.key(VK_LWIN, true, false));
        }

        let mut keys = WinTap::default();
        assert!(!keys.key(VK_LWIN, false, true)); // Ctrl already held
        assert!(!keys.key(VK_LWIN, true, false));
        assert!(!keys.key(VK_LWIN, false, false));
        keys.cancel(); // mouse button/wheel hook
        assert!(!keys.key(VK_LWIN, true, false));
        assert!(!keys.key(VK_LWIN, false, false));
        assert!(keys.key(VK_LWIN, true, false));
    }

    #[test]
    fn mask_has_tag_and_releases_the_correct_windows_key() {
        for win in [VK_LWIN, VK_RWIN] {
            let events = mask_and_release(win);
            assert!(events.iter().all(|e| e.r#type == INPUT_KEYBOARD));
            let [down, up, win_up] = events.map(|e| unsafe { e.Anonymous.ki });
            assert_eq!((down.wVk, up.wVk, win_up.wVk), (MASK_KEY, MASK_KEY, win));
            assert_eq!(down.dwFlags, KEYBD_EVENT_FLAGS(0));
            assert_eq!(up.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(win_up.dwFlags, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY);
            assert!([down, up, win_up].iter().all(|e| e.dwExtraInfo == MASK_TAG));
        }
    }
}
