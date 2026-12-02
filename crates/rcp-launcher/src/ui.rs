use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETCUEBANNER, EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETSEL, ODS_FOCUS,
    ODS_SELECTED, SetWindowTheme, WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCSTR, PCWSTR, w};

use crate::engine::{self, Engine, Hit};

#[path = "ui_key.rs"]
mod key;

const CLASS: PCWSTR = w!("RcpLauncherPalette.v1");
const TITLE: PCWSTR = w!("WinPanel Search");
const READY: PCWSTR = w!("RcpLauncherReady.v1");
const INSTANCE: PCWSTR = w!("Local\\RcpLauncherPalette.v1");
const SHOW: u32 = WM_APP + 1;
const STOP: u32 = WM_APP + 2;
const RESULTS: u32 = WM_APP + 3;
const EDIT_ID: u16 = 1001;
const LIST_ID: u16 = 1002;
const STATUS_ID: u16 = 1003;
const RESTORE_ID: u16 = 1004;
const REFRESH_TIMER: usize = 1;
const RESTORE_LABEL: &str = "Restore Microsoft Search";
const SCOPES: [&str; 4] = ["apps:", "files:", "settings:", "windows:"];
const SEARCH_GLYPH: &str = "\u{E721}";

/// Win11 Fluent colours mirrored from `rcp-app`'s `theme.rs` light and dark tokens.
#[derive(Clone, Copy)]
struct Colors {
    dark: bool,
    surface: COLORREF,
    field: COLORREF,
    field_border: COLORREF,
    footer: COLORREF,
    divider: COLORREF,
    selected: COLORREF,
    selected_border: COLORREF,
    hover: COLORREF,
    window_border: COLORREF,
    text: COLORREF,
    muted: COLORREF,
    faint: COLORREF,
    accent: COLORREF,
    success: COLORREF,
    warning: COLORREF,
}

impl Colors {
    fn new(light: bool) -> Self {
        if light {
            let (surface, border, text, accent) =
                (rgb(0xffffff), rgb(0xdde1e7), rgb(0x1b1f27), rgb(0x005fb8));
            Self {
                dark: false,
                surface,
                field: rgb(0xf5f6f8),
                field_border: border,
                footer: rgb(0xf3f4f6),
                divider: border,
                selected: mix(surface, text, 0.06),
                selected_border: mix(surface, text, 0.11),
                hover: mix(surface, text, 0.04),
                window_border: mix(border, accent, 0.35),
                text,
                muted: rgb(0x5a6372),
                faint: rgb(0x868f9e),
                accent,
                success: rgb(0x0f7b3f),
                warning: rgb(0x9a5b00),
            }
        } else {
            let (surface, border, text, accent) =
                (rgb(0x1f2229), rgb(0x2d323b), rgb(0xe9edf3), rgb(0x6cb6ff));
            let white = rgb(0xffffff);
            Self {
                dark: true,
                surface,
                field: rgb(0x262a32),
                field_border: mix(border, text, 0.08),
                footer: rgb(0x191c21),
                divider: border,
                selected: mix(surface, white, 0.075),
                selected_border: mix(surface, white, 0.12),
                hover: mix(surface, white, 0.045),
                window_border: mix(border, accent, 0.35),
                text,
                muted: rgb(0xa1a9b7),
                faint: rgb(0x737c8b),
                accent,
                success: rgb(0x6fcf97),
                warning: rgb(0xf2c063),
            }
        }
    }

    /// Soft tinted fill for pills and icon tiles, like `theme::pill`.
    fn tint(&self, base: COLORREF, tone: COLORREF) -> COLORREF {
        mix(base, tone, if self.dark { 0.16 } else { 0.10 })
    }
}

#[derive(Clone, Copy, Default)]
struct Brushes {
    surface: HBRUSH,
    field: HBRUSH,
    footer: HBRUSH,
}

impl Brushes {
    fn new(colors: &Colors) -> Self {
        unsafe {
            Self {
                surface: CreateSolidBrush(colors.surface),
                field: CreateSolidBrush(colors.field),
                footer: CreateSolidBrush(colors.footer),
            }
        }
    }

    fn delete(self) {
        for brush in [self.surface, self.field, self.footer] {
            if !brush.is_invalid() {
                let _ = unsafe { DeleteObject(HGDIOBJ(brush.0)) };
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Fonts {
    query: HFONT,
    title: HFONT,
    detail: HFONT,
    pill: HFONT,
    icon: HFONT,
}

impl Fonts {
    fn delete(self) {
        for font in [self.query, self.title, self.detail, self.pill, self.icon] {
            if !font.is_invalid() {
                let _ = unsafe { DeleteObject(HGDIOBJ(font.0)) };
            }
        }
    }
}

/// Client-area layout shared by child placement, painting and hit testing.
struct Geometry {
    search: RECT,
    glyph: RECT,
    edit: RECT,
    list: RECT,
    footer: RECT,
    status: RECT,
    restore: RECT,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    App,
    Setting,
    Window,
    File,
    Folder,
    Calculator,
}

impl Category {
    fn label(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Setting => "Setting",
            Self::Window => "Window",
            Self::File => "File",
            Self::Folder => "Folder",
            Self::Calculator => "Calculator",
        }
    }

    /// Segoe Fluent Icons / MDL2 Assets glyph.
    fn glyph(self) -> &'static str {
        match self {
            Self::App => "\u{E71D}",
            Self::Setting => "\u{E713}",
            Self::Window => "\u{E7C4}",
            Self::File => "\u{E8A5}",
            Self::Folder => "\u{E8B7}",
            Self::Calculator => "\u{E8EF}",
        }
    }

    fn tone(self, colors: &Colors) -> COLORREF {
        match self {
            Self::App | Self::Calculator => colors.accent,
            Self::Window => colors.success,
            Self::Folder => colors.warning,
            Self::Setting | Self::File => colors.muted,
        }
    }
}

/// Splits `"App · Start menu"` into the category pill and the remaining subtitle.
fn categorize(detail: &str) -> (Option<Category>, &str) {
    let (prefix, rest) = detail.split_once(" · ").unwrap_or((detail, ""));
    let category = match prefix.trim() {
        "App" => Category::App,
        "Setting" => Category::Setting,
        "Window" | "Running window" => Category::Window,
        "File" => Category::File,
        "Folder" => Category::Folder,
        "Calculator" => Category::Calculator,
        _ => return (None, detail),
    };
    (Some(category), rest.trim())
}

enum EmptyState {
    Hints,
    NoResults(String),
    Blank,
}

type Request = (u64, String);
type Response = (u64, Vec<Hit>, String, bool);

#[derive(Default)]
struct Mailbox {
    request: Mutex<Option<Request>>,
    wake: Condvar,
    response: Mutex<Option<Response>>,
}

#[derive(Clone, Copy)]
struct Controls {
    window: HWND,
    edit: HWND,
    list: HWND,
    status: HWND,
    restore: HWND,
}

struct Palette {
    controls: Controls,
    engine: Engine,
    mailbox: Arc<Mailbox>,
    generation: Cell<u64>,
    latest_generation: Arc<AtomicU64>,
    results_generation: Cell<u64>,
    results_final: Cell<bool>,
    user_moved_selection: Cell<bool>,
    pending: Cell<bool>,
    refreshing: Cell<bool>,
    fonts: Cell<Fonts>,
    faces: (PCWSTR, PCWSTR),
    query_height: Cell<i32>,
    light: Cell<Option<bool>>,
    colors: Cell<Colors>,
    brushes: Cell<Brushes>,
    hot_row: Cell<Option<usize>>,
    restore_hot: Cell<bool>,
    dpi: Cell<u32>,
    hits: RefCell<Vec<Hit>>,
    status: RefCell<String>,
    query: RefCell<String>,
    displayed_query: RefCell<String>,
    mouse_down: Cell<Option<(u64, u16)>>,
    menu_open: Cell<bool>,
    queued_enter: Cell<Option<u64>>,
    error_visible: Cell<bool>,
}

thread_local! {
    static PALETTE: std::cell::OnceCell<Palette> = const { std::cell::OnceCell::new() };
}

fn existing() -> Option<HWND> {
    unsafe {
        let hwnd = FindWindowW(CLASS, PCWSTR::null()).ok()?;
        (!GetPropW(hwnd, READY).is_invalid()).then_some(hwnd)
    }
}

pub fn is_running() -> bool {
    existing().is_some()
}

pub fn show_existing() -> bool {
    let Some(hwnd) = existing() else { return false };
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
        PostMessageW(Some(hwnd), SHOW, WPARAM(0), LPARAM(0)).is_ok()
    }
}

pub fn stop_existing() -> Result<(), String> {
    unsafe {
        let Ok(hwnd) = FindWindowW(CLASS, PCWSTR::null()) else {
            return Ok(());
        };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let handle =
            OwnedHandle(OpenProcess(PROCESS_SYNCHRONIZE, false, pid).map_err(|e| e.to_string())?);
        PostMessageW(Some(hwnd), STOP, WPARAM(0), LPARAM(0)).map_err(|e| e.to_string())?;
        match WaitForSingleObject(handle.0, 5000) {
            WAIT_OBJECT_0 => Ok(()),
            _ => Err("The resident launcher did not exit within five seconds.".to_owned()),
        }
    }
}

struct OwnedHandle(HANDLE);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn text(value: &str) -> Vec<u16> {
    value
        .encode_utf16()
        .filter(|unit| *unit != 0)
        .chain([0])
        .collect()
}

fn send(hwnd: HWND, message: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(hwnd, message, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

fn set_text(hwnd: HWND, value: &str) {
    let value = text(value);
    let _ = unsafe { SetWindowTextW(hwnd, PCWSTR(value.as_ptr())) };
}

fn get_text(hwnd: HWND) -> String {
    let mut value = vec![0; unsafe { GetWindowTextLengthW(hwnd) }.max(0) as usize + 1];
    let len = unsafe { GetWindowTextW(hwnd, &mut value) }.max(0) as usize;
    String::from_utf16_lossy(&value[..len])
}

fn child(
    window: HWND,
    instance: HINSTANCE,
    id: u16,
    class: PCWSTR,
    label: PCWSTR,
    border: WINDOW_EX_STYLE,
    style: WINDOW_STYLE,
) -> windows::core::Result<HWND> {
    unsafe {
        CreateWindowExW(
            border,
            class,
            label,
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            1,
            1,
            Some(window),
            Some(HMENU(id as usize as *mut _)),
            Some(instance),
            None,
        )
    }
}

fn sync_menu_theme(dark: bool) {
    unsafe {
        let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        if let Some(proc) = GetProcAddress(uxtheme, PCSTR(135usize as *const u8)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc);
            // PreferredAppMode: AllowDark = 1, ForceLight = 3
            let _ = set_mode(if dark { 1 } else { 3 });
        }
        if let Some(proc) = GetProcAddress(uxtheme, PCSTR(136usize as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(proc);
            flush();
        }
        let _ = FreeLibrary(uxtheme);
    }
}

fn system_uses_light_theme() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    status == ERROR_SUCCESS && value != 0
}

fn create_font(face: PCWSTR, height: i32, weight: FONT_WEIGHT) -> HFONT {
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            face,
        )
    }
}

fn font_installed(face: PCWSTR) -> bool {
    unsafe {
        let font = create_font(face, 16, FW_NORMAL);
        if font.is_invalid() {
            return false;
        }
        let dc = GetDC(None);
        let old = SelectObject(dc, HGDIOBJ(font.0));
        let mut name = [0u16; 64];
        GetTextFaceW(dc, Some(&mut name));
        if !old.is_invalid() {
            SelectObject(dc, old);
        }
        ReleaseDC(None, dc);
        let _ = DeleteObject(HGDIOBJ(font.0));
        let end = name
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(name.len());
        let actual = String::from_utf16_lossy(&name[..end]);
        face.to_string()
            .is_ok_and(|wanted| wanted.eq_ignore_ascii_case(&actual))
    }
}

fn create_palette(engine: Engine, instance: HINSTANCE) -> windows::core::Result<Palette> {
    unsafe {
        let icon_big = LoadImageW(
            Some(instance),
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_DEFAULTCOLOR,
        )
        .ok()
        .map(|handle| HICON(handle.0))
        .unwrap_or_default();
        let icon_small = LoadImageW(
            Some(instance),
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
        .ok()
        .map(|handle| HICON(handle.0))
        .unwrap_or(icon_big);
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            hIcon: icon_big,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            // Painted in WM_ERASEBKGND/WM_PAINT with the themed surface (no white flash).
            hbrBackground: HBRUSH::default(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }

        // Frameless Fluent surface: DWM supplies rounded corners, border and shadow.
        let window = CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASS,
            TITLE,
            WS_POPUP | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            680,
            476,
            None,
            None,
            Some(instance),
            None,
        )?;
        if !icon_big.is_invalid() {
            send(window, WM_SETICON, ICON_BIG as usize, icon_big.0 as isize);
        }
        if !icon_small.is_invalid() {
            send(
                window,
                WM_SETICON,
                ICON_SMALL as usize,
                icon_small.0 as isize,
            );
        }
        let edit = child(
            window,
            instance,
            EDIT_ID,
            w!("Edit"),
            PCWSTR::null(),
            WINDOW_EX_STYLE(0),
            WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        )?;
        let list = child(
            window,
            instance,
            LIST_ID,
            w!("ListBox"),
            PCWSTR::null(),
            WINDOW_EX_STYLE(0),
            WS_TABSTOP
                | WS_VSCROLL
                | WINDOW_STYLE(
                    (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT)
                        as u32,
                ),
        )?;
        let status = child(
            window,
            instance,
            STATUS_ID,
            w!("Static"),
            w!("Loading index…"),
            WINDOW_EX_STYLE(0),
            WINDOW_STYLE(0x80 | 0x200 | 0x4000),
        )?; // SS_NOPREFIX | SS_CENTERIMAGE | SS_ENDELLIPSIS
        let restore = child(
            window,
            instance,
            RESTORE_ID,
            w!("Button"),
            w!("Restore Microsoft Search"),
            WINDOW_EX_STYLE(0),
            WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
        )?;
        send(edit, EM_SETLIMITTEXT, 512, 0);
        send(
            edit,
            EM_SETCUEBANNER,
            1,
            w!("Search apps, files, settings, or calculate…").as_ptr() as isize,
        );
        // Hover tracking and the painted empty state live in a light subclass.
        let _ = SetWindowSubclass(list, Some(control_proc), LIST_ID as usize, 0);
        let _ = SetWindowSubclass(restore, Some(control_proc), RESTORE_ID as usize, 0);

        let text_face = if font_installed(w!("Segoe UI Variable Text")) {
            w!("Segoe UI Variable Text")
        } else {
            w!("Segoe UI")
        };
        let icon_face = if font_installed(w!("Segoe Fluent Icons")) {
            w!("Segoe Fluent Icons")
        } else {
            w!("Segoe MDL2 Assets")
        };
        let light = system_uses_light_theme();

        Ok(Palette {
            controls: Controls {
                window,
                edit,
                list,
                status,
                restore,
            },
            engine,
            mailbox: Arc::new(Mailbox::default()),
            generation: Cell::new(0),
            latest_generation: Arc::new(AtomicU64::new(0)),
            results_generation: Cell::new(0),
            results_final: Cell::new(false),
            user_moved_selection: Cell::new(false),
            pending: Cell::new(false),
            refreshing: Cell::new(false),
            fonts: Cell::new(Fonts::default()),
            faces: (text_face, icon_face),
            query_height: Cell::new(0),
            light: Cell::new(None),
            colors: Cell::new(Colors::new(light)),
            brushes: Cell::new(Brushes::default()),
            hot_row: Cell::new(None),
            restore_hot: Cell::new(false),
            dpi: Cell::new(0),
            hits: RefCell::new(Vec::new()),
            status: RefCell::new(String::new()),
            query: RefCell::new(String::new()),
            displayed_query: RefCell::new(String::new()),
            mouse_down: Cell::new(None),
            menu_open: Cell::new(false),
            queued_enter: Cell::new(None),
            error_visible: Cell::new(false),
        })
    }
}

pub fn run(engine: Engine, show_on_start: bool) -> Result<(), String> {
    unsafe {
        let mutex = CreateMutexW(None, false, INSTANCE).map_err(|e| e.to_string())?;
        let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
        let _instance = OwnedHandle(mutex);
        if already_running {
            if show_on_start {
                for _ in 0..40 {
                    if show_existing() {
                        return Ok(());
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                return Err("The resident launcher did not become ready.".to_owned());
            }
            return Ok(());
        }

        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = HINSTANCE(
            GetModuleHandleW(PCWSTR::null())
                .map_err(|e| e.to_string())?
                .0,
        );
        let palette = create_palette(engine, instance).map_err(|e| e.to_string())?;
        let window = palette.controls.window;
        palette.apply_theme(true);
        palette.layout();
        start_worker(&palette).map_err(|e| e.to_string())?;
        PALETTE.with(|state| assert!(state.set(palette).is_ok()));
        let _hooks = key::start(instance, window)?;
        SetPropW(window, READY, Some(HANDLE(1 as *mut _))).map_err(|e| e.to_string())?;
        if show_on_start {
            PALETTE.with(|state| state.get().unwrap().show());
        }
        let mut message = MSG::default();
        loop {
            match GetMessageW(&mut message, None, 0, 0).0 {
                -1 => return Err(windows::core::Error::from_thread().to_string()),
                0 => break,
                _ => {
                    let handled = PALETTE.with(|state| state.get().unwrap().pretranslate(&message));
                    if !handled {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        }
        PALETTE.with(|state| state.get().unwrap().release_gdi());
        Ok(())
    }
}

fn start_worker(palette: &Palette) -> std::io::Result<()> {
    let mailbox = Arc::clone(&palette.mailbox);
    let engine = palette.engine.clone();
    let latest = Arc::clone(&palette.latest_generation);
    let window_address = palette.controls.window.0 as usize;
    thread::Builder::new()
        .name("launcher-search".to_owned())
        .spawn(move || {
            let window = HWND(window_address as *mut _);
            loop {
                let (generation, query) = {
                    let mut pending = mailbox.request.lock().unwrap();
                    while pending.is_none() {
                        pending = mailbox.wake.wait(pending).unwrap();
                    }
                    pending.take().unwrap()
                };
                let cancel = || latest.load(Ordering::Relaxed) != generation;
                let publish = |hits, is_final| {
                    if cancel() {
                        return true;
                    }
                    let status = engine.status();
                    if cancel() {
                        return true;
                    }
                    *mailbox.response.lock().unwrap() = Some((generation, hits, status, is_final));
                    unsafe { PostMessageW(Some(window), RESULTS, WPARAM(0), LPARAM(0)) }.is_ok()
                };
                let (scope, text) = engine::split_scope(&query);
                if !cancel()
                    && scope != Some("files")
                    && !text.is_empty()
                    && !publish(engine.search_fast(&query), false)
                {
                    return;
                }
                if let Some(hits) = engine.search_with_cancel(&query, &cancel)
                    && !publish(hits, true)
                {
                    return;
                }
            }
        })?;
    Ok(())
}

impl Palette {
    fn show(&self) {
        let Controls { window, edit, .. } = self.controls;
        self.apply_theme(false);
        unsafe {
            let foreground = GetForegroundWindow();
            if !IsWindowVisible(window).as_bool() {
                self.position(foreground);
                self.error_visible.set(false);
                self.user_moved_selection.set(false);
                set_text(edit, "");
                self.query.borrow_mut().clear();
                self.clear_hits();
                self.update_query(true);
                let _ = SetTimer(Some(window), REFRESH_TIMER, 900, None);
            }
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(window);
            if foreground != window && !SetForegroundWindow(window).as_bool() {
                let foreground_thread = GetWindowThreadProcessId(foreground, None);
                let current_thread = GetCurrentThreadId();
                if foreground_thread != 0
                    && current_thread != foreground_thread
                    && !IsHungAppWindow(foreground).as_bool()
                    && AttachThreadInput(current_thread, foreground_thread, true).as_bool()
                {
                    let _ = SetForegroundWindow(window);
                    let _ = SetFocus(Some(edit));
                    let _ = AttachThreadInput(current_thread, foreground_thread, false);
                }
            }
            let _ = SetFocus(Some(edit));
            send(edit, EM_SETSEL, 0, -1);
        }
    }

    fn hide(&self) {
        self.mouse_down.set(None);
        self.queued_enter.set(None);
        self.hot_row.set(None);
        self.restore_hot.set(false);
        unsafe {
            let _ = KillTimer(Some(self.controls.window), REFRESH_TIMER);
            let _ = ShowWindow(self.controls.window, SW_HIDE);
        }
    }

    fn position(&self, foreground: HWND) {
        unsafe {
            let monitor = if foreground.is_invalid() {
                let mut cursor = POINT::default();
                let _ = GetCursorPos(&mut cursor);
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST)
            };
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return;
            }
            let work = info.rcWork;
            let mut dpi = 96;
            let mut vertical_dpi = 96;
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical_dpi);
            let work_height = work.bottom - work.top;
            let width = scale(680, dpi).min(work.right - work.left);
            let height = scale(476, dpi).min(work_height);
            let left = work.left + (work.right - work.left - width) / 2;
            let top = work.top + (work_height * 22 / 100).min(work_height - height).max(0);
            let _ = SetWindowPos(
                self.controls.window,
                Some(HWND_TOPMOST),
                left,
                top,
                width,
                height,
                SWP_NOACTIVATE,
            );
            self.layout();
        }
    }

    fn layout(&self) {
        let Controls {
            window,
            edit,
            list,
            status,
            restore,
        } = self.controls;
        unsafe {
            let dpi = GetDpiForWindow(window).max(96);
            let px = |n| scale(n, dpi);
            if self.dpi.replace(dpi) != dpi {
                let tenths = |n: i32| (n * dpi as i32 + 480) / 960;
                let (text_face, icon_face) = self.faces;
                let fonts = Fonts {
                    query: create_font(text_face, tenths(150), FW_NORMAL),
                    title: create_font(text_face, tenths(145), FW_SEMIBOLD),
                    detail: create_font(text_face, tenths(120), FW_NORMAL),
                    pill: create_font(text_face, tenths(110), FW_SEMIBOLD),
                    icon: create_font(icon_face, tenths(160), FW_NORMAL),
                };
                let dc = GetDC(None);
                let old = SelectObject(dc, HGDIOBJ(fonts.query.0));
                let mut metrics = TEXTMETRICW::default();
                let query_height = if GetTextMetricsW(dc, &mut metrics).as_bool() {
                    metrics.tmHeight
                } else {
                    px(20)
                };
                if !old.is_invalid() {
                    SelectObject(dc, old);
                }
                ReleaseDC(None, dc);
                self.query_height.set(query_height);
                let old_fonts = self.fonts.replace(fonts);
                for hwnd in [list, status, restore] {
                    send(hwnd, WM_SETFONT, fonts.detail.0 as usize, 1);
                }
                send(edit, WM_SETFONT, fonts.query.0 as usize, 1);
                send(edit, EM_SETMARGINS, 3, (px(4) << 16) as isize);
                send(list, LB_SETITEMHEIGHT, 0, px(52) as isize);
                old_fonts.delete();
            }

            let Some(geometry) = self.geometry() else {
                return;
            };
            for (hwnd, rect) in [
                (edit, geometry.edit),
                (list, geometry.list),
                (status, geometry.status),
                (restore, geometry.restore),
            ] {
                let _ = MoveWindow(
                    hwnd,
                    rect.left,
                    rect.top,
                    (rect.right - rect.left).max(1),
                    (rect.bottom - rect.top).max(1),
                    true,
                );
            }
            let _ = InvalidateRect(Some(window), None, false);
        }
    }

    fn geometry(&self) -> Option<Geometry> {
        let mut area = RECT::default();
        unsafe { GetClientRect(self.controls.window, &mut area) }.ok()?;
        let dpi = self.dpi.get().max(96);
        let px = |n| scale(n, dpi);
        let (width, height) = (area.right, area.bottom);
        let pad = px(12);
        let search = RECT {
            left: pad,
            top: pad,
            right: (width - pad).max(pad + px(80)),
            bottom: pad + px(48),
        };
        let glyph = RECT {
            left: search.left + px(12),
            top: search.top,
            right: search.left + px(40),
            bottom: search.bottom,
        };
        let edit_height = (self.query_height.get() + px(2))
            .max(px(18))
            .min(search.bottom - search.top - px(4));
        let edit_top = search.top + (search.bottom - search.top - edit_height) / 2;
        let edit = RECT {
            left: search.left + px(44),
            top: edit_top,
            right: (search.right - px(14)).max(search.left + px(45)),
            bottom: edit_top + edit_height,
        };
        let footer = RECT {
            left: 0,
            top: (height - px(44)).max(search.bottom + px(16)),
            right: width,
            bottom: height.max(search.bottom + px(16) + px(44)),
        };
        let list = RECT {
            left: px(8),
            top: search.bottom + px(8),
            right: (width - px(8)).max(px(9)),
            bottom: (footer.top - px(4)).max(search.bottom + px(9)),
        };
        let button_width = px(184).min((width - px(28)).max(1));
        let button_height = px(30);
        let button_top = footer.top + 1 + (footer.bottom - footer.top - 1 - button_height) / 2;
        let restore = RECT {
            left: width - px(12) - button_width,
            top: button_top,
            right: width - px(12),
            bottom: button_top + button_height,
        };
        let status = RECT {
            left: px(16),
            top: footer.top + 1,
            right: (restore.left - px(12)).max(px(17)),
            bottom: footer.bottom,
        };
        Some(Geometry {
            search,
            glyph,
            edit,
            list,
            footer,
            status,
            restore,
        })
    }

    /// Re-reads `AppsUseLightTheme` and restyles the window, DWM frame and child
    /// controls when it changed (or when `force` is set).
    fn apply_theme(&self, force: bool) {
        let light = system_uses_light_theme();
        if !force && self.light.get() == Some(light) {
            return;
        }
        self.light.set(Some(light));
        sync_menu_theme(!light);
        let colors = Colors::new(light);
        self.colors.set(colors);
        let old_brushes = self.brushes.replace(Brushes::new(&colors));
        let Controls {
            window, edit, list, ..
        } = self.controls;
        unsafe {
            let dark = i32::from(!light);
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                size_of::<i32>() as u32,
            );
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                size_of_val(&corner) as u32,
            );
            let border = colors.window_border;
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_BORDER_COLOR,
                &border as *const COLORREF as *const _,
                size_of::<COLORREF>() as u32,
            );
            let _ = SetWindowTheme(
                list,
                if light {
                    w!("Explorer")
                } else {
                    w!("DarkMode_Explorer")
                },
                PCWSTR::null(),
            );
            let _ = SetWindowTheme(
                edit,
                if light {
                    PCWSTR::null()
                } else {
                    w!("DarkMode_CFD")
                },
                PCWSTR::null(),
            );
            let _ = RedrawWindow(
                Some(window),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
        }
        old_brushes.delete();
    }

    fn release_gdi(&self) {
        self.fonts.take().delete();
        self.brushes.take().delete();
    }

    /// Paints the frame (surface, Fluent search field, footer strip) double-buffered.
    fn paint_frame(&self, hdc: HDC) {
        let mut area = RECT::default();
        if unsafe { GetClientRect(self.controls.window, &mut area) }.is_err() {
            return;
        }
        let Some(geometry) = self.geometry() else {
            return;
        };
        let focused = unsafe { GetFocus() } == self.controls.edit;
        let colors = self.colors.get();
        let fonts = self.fonts.get();
        let px = |n| scale(n, self.dpi.get().max(96));
        unsafe {
            buffered(hdc, area, |dc, local| {
                fill(dc, local, colors.surface);
                let search = geometry.search;
                round_rect(dc, search, px(16), colors.field, Some(colors.field_border));
                // Fluent TextBox bottom stroke: 2px accent when focused, clipped to the corners.
                let (thickness, stroke) = if focused {
                    (px(2), colors.accent)
                } else {
                    (1, mix(colors.field_border, colors.text, 0.22))
                };
                let region = CreateRoundRectRgn(
                    search.left,
                    search.top,
                    search.right + 1,
                    search.bottom + 1,
                    px(16),
                    px(16),
                );
                SelectClipRgn(dc, Some(region));
                fill(
                    dc,
                    RECT {
                        top: search.bottom - thickness,
                        ..search
                    },
                    stroke,
                );
                SelectClipRgn(dc, None);
                let _ = DeleteObject(HGDIOBJ(region.0));
                draw_label(
                    dc,
                    SEARCH_GLYPH,
                    geometry.glyph,
                    fonts.icon,
                    colors.muted,
                    DT_CENTER | DT_VCENTER,
                );
                fill(dc, geometry.footer, colors.footer);
                fill(
                    dc,
                    RECT {
                        bottom: geometry.footer.top + 1,
                        ..geometry.footer
                    },
                    colors.divider,
                );
            });
        }
    }

    fn empty_state(&self) -> EmptyState {
        let query = self.query.borrow().trim().to_owned();
        if engine::split_scope(&query).1.trim().is_empty() {
            return EmptyState::Hints;
        }
        let settled = self.results_final.get()
            && self.results_generation.get() == self.generation.get()
            && self.hits.borrow().is_empty();
        if settled {
            EmptyState::NoResults(query)
        } else {
            EmptyState::Blank
        }
    }

    /// Calm centred hint painted inside the empty result list.
    fn paint_empty(&self, hdc: HDC, area: RECT) {
        let state = self.empty_state();
        let colors = self.colors.get();
        let fonts = self.fonts.get();
        let px = |n| scale(n, self.dpi.get().max(96));
        unsafe {
            buffered(hdc, area, |dc, local| {
                fill(dc, local, colors.surface);
                let line = |top: i32, height: i32| RECT {
                    left: local.left + px(16),
                    top,
                    right: local.right - px(16),
                    bottom: top + height,
                };
                let centered = DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS;
                match state {
                    EmptyState::Blank => {}
                    EmptyState::NoResults(query) => {
                        let top = (local.bottom - px(44)) / 2 - px(10);
                        draw_label(
                            dc,
                            &format!("No results for \u{201c}{query}\u{201d}"),
                            line(top, px(22)),
                            fonts.title,
                            colors.text,
                            centered,
                        );
                        draw_label(
                            dc,
                            "Try other words, or a scope such as files: or settings:",
                            line(top + px(26), px(18)),
                            fonts.detail,
                            colors.muted,
                            centered,
                        );
                    }
                    EmptyState::Hints => {
                        let top = ((local.bottom - px(144)) / 2 - px(8)).max(px(8));
                        draw_label(
                            dc,
                            "Start typing to search this PC",
                            line(top, px(22)),
                            fonts.title,
                            colors.text,
                            centered,
                        );
                        draw_label(
                            dc,
                            "Apps, files, settings and open windows. Narrow it with a scope:",
                            line(top + px(26), px(18)),
                            fonts.detail,
                            colors.muted,
                            centered,
                        );
                        let chip_height = px(26);
                        let gap = px(8);
                        let widths =
                            SCOPES.map(|scope| text_width(dc, fonts.detail, scope) + px(24));
                        let total = widths.iter().sum::<i32>() + gap * (SCOPES.len() as i32 - 1);
                        let mut left = (local.right - total) / 2;
                        let chip_top = top + px(60);
                        for (scope, width) in SCOPES.iter().zip(widths) {
                            let chip = RECT {
                                left,
                                top: chip_top,
                                right: left + width,
                                bottom: chip_top + chip_height,
                            };
                            round_rect(
                                dc,
                                chip,
                                chip_height,
                                colors.field,
                                Some(colors.field_border),
                            );
                            draw_label(
                                dc,
                                scope,
                                chip,
                                fonts.detail,
                                colors.text,
                                DT_CENTER | DT_VCENTER,
                            );
                            left += width + gap;
                        }
                        draw_label(
                            dc,
                            "Enter to open  \u{00b7}  Esc to close",
                            line(chip_top + chip_height + px(16), px(18)),
                            fonts.detail,
                            colors.faint,
                            centered,
                        );
                        draw_label(
                            dc,
                            "\u{00a9} 2026 windows-apps.co.uk",
                            line(chip_top + chip_height + px(40), px(18)),
                            fonts.detail,
                            colors.faint,
                            centered,
                        );
                    }
                }
            });
        }
    }

    fn invalidate_row(&self, index: Option<usize>) {
        let Some(index) = index else { return };
        let list = self.controls.list;
        let mut rect = RECT::default();
        if send(list, LB_GETITEMRECT, index, &mut rect as *mut RECT as isize) >= 0 {
            let _ = unsafe { InvalidateRect(Some(list), Some(&rect), false) };
        }
    }

    /// Subclass hook for the result list and the footer button. `None` falls through
    /// to the control's default handling.
    fn control_message(&self, hwnd: HWND, message: u32, l: LPARAM) -> Option<LRESULT> {
        let Controls { list, restore, .. } = self.controls;
        if !matches!(
            message,
            WM_ERASEBKGND | WM_PAINT | WM_MOUSEMOVE | WM_MOUSELEAVE
        ) {
            return None;
        }
        let track_leave = || {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = unsafe { TrackMouseEvent(&mut track) };
        };
        if hwnd == list {
            // Use DefSubclassProc (never SendMessageW) inside the list's own subclass proc!
            let count = unsafe { DefSubclassProc(list, LB_GETCOUNT, WPARAM(0), LPARAM(0)).0 };
            let empty = count <= 0;
            match message {
                WM_ERASEBKGND if empty => return Some(LRESULT(1)),
                WM_PAINT if empty => unsafe {
                    let mut paint = PAINTSTRUCT::default();
                    let hdc = BeginPaint(list, &mut paint);
                    let mut area = RECT::default();
                    if !hdc.is_invalid() && GetClientRect(list, &mut area).is_ok() {
                        self.paint_empty(hdc, area);
                    }
                    let _ = EndPaint(list, &paint);
                    return Some(LRESULT(0));
                },
                WM_MOUSEMOVE => {
                    let point = POINT {
                        x: (l.0 & 0xffff) as i16 as i32,
                        y: ((l.0 >> 16) & 0xffff) as i16 as i32,
                    };
                    let row =
                        unsafe { DefSubclassProc(list, LB_ITEMFROMPOINT, WPARAM(0), l).0 };
                    let mut rect = RECT::default();
                    let hot = (!empty
                        && row >> 16 == 0
                        && (row & 0xffff) < count
                        && unsafe {
                            DefSubclassProc(
                                list,
                                LB_GETITEMRECT,
                                WPARAM((row & 0xffff) as usize),
                                LPARAM(&mut rect as *mut RECT as isize),
                            )
                            .0
                        } >= 0
                        && contains(rect, point))
                    .then_some((row & 0xffff) as usize);
                    let previous = self.hot_row.replace(hot);
                    if previous != hot {
                        self.invalidate_row(previous);
                        self.invalidate_row(hot);
                    }
                    track_leave();
                }
                WM_MOUSELEAVE => {
                    let previous = self.hot_row.take();
                    self.invalidate_row(previous);
                }
                _ => {}
            }
        } else if hwnd == restore {
            match message {
                WM_MOUSEMOVE if !self.restore_hot.replace(true) => {
                    track_leave();
                    let _ = unsafe { InvalidateRect(Some(restore), None, false) };
                }
                WM_MOUSELEAVE => {
                    self.restore_hot.set(false);
                    let _ = unsafe { InvalidateRect(Some(restore), None, false) };
                }
                _ => {}
            }
        }
        None
    }

    fn update_query(&self, refresh: bool) {
        let query = get_text(self.controls.edit);
        let changed = query != *self.query.borrow();
        if !changed && !refresh {
            return;
        }
        if self.pending.get() && !changed {
            return;
        }

        let previous_generation = self.generation.get();
        let generation = previous_generation.wrapping_add(1);
        if !changed
            && self.results_final.get()
            && self.results_generation.get() == previous_generation
        {
            self.results_generation.set(generation);
        }
        self.generation.set(generation);
        self.latest_generation.store(generation, Ordering::Relaxed);
        self.pending.set(true);
        self.refreshing.set(!changed);
        if changed {
            self.user_moved_selection.set(false);
            self.queued_enter.set(None);
            self.error_visible.set(false);
            *self.query.borrow_mut() = query.clone();
            if query.trim().is_empty() {
                self.clear_hits();
            }
            self.update_status("Searching…");
            self.invalidate_empty_list();
        }
        *self.mailbox.request.lock().unwrap() = Some((generation, query));
        self.mailbox.wake.notify_one();
    }

    fn clear_hits(&self) {
        self.hits.borrow_mut().clear();
        self.displayed_query.borrow_mut().clear();
        self.mouse_down.set(None);
        self.hot_row.set(None);
        send(self.controls.list, LB_RESETCONTENT, 0, 0);
        self.invalidate_empty_list();
    }

    /// Repaints the empty-state hint when the list has no rows.
    fn invalidate_empty_list(&self) {
        let list = self.controls.list;
        if send(list, LB_GETCOUNT, 0, 0) <= 0 {
            let _ = unsafe { InvalidateRect(Some(list), None, false) };
        }
    }

    fn update_status(&self, value: &str) {
        if *self.status.borrow() == value {
            return;
        }
        *self.status.borrow_mut() = value.to_owned();
        set_text(self.controls.status, value);
    }

    fn show_error(&self, error: &str) {
        self.error_visible.set(true);
        self.update_status(error);
    }

    fn apply_results(&self) {
        let Some((generation, hits, status, is_final)) =
            self.mailbox.response.lock().unwrap().take()
        else {
            return;
        };
        // Keep the full list visible during a background refresh of the same query.
        if generation != self.generation.get() || (self.refreshing.get() && !is_final) {
            return;
        }
        self.results_generation.set(generation);
        self.results_final.set(is_final);
        self.pending.set(!is_final);
        if !self.error_visible.get() {
            if hits.is_empty() && !self.query.borrow().trim().is_empty() {
                let prefix = if is_final {
                    "No results"
                } else {
                    "Searching…"
                };
                self.update_status(&format!("{prefix} · {status}"));
            } else {
                self.update_status(&status);
            }
        }

        let same = {
            let current = self.hits.borrow();
            current
                .iter()
                .map(|h| (&h.key, &h.title, &h.detail))
                .eq(hits.iter().map(|h| (&h.key, &h.title, &h.detail)))
        };
        if same {
            let has_hits = !hits.is_empty();
            *self.hits.borrow_mut() = hits;
            if !self.user_moved_selection.get()
                && has_hits
                && send(self.controls.list, LB_GETCURSEL, 0, 0) < 0
            {
                send(self.controls.list, LB_SETCURSEL, 0, 0);
            }
        } else {
            self.replace_hits(hits);
        }
        self.invalidate_empty_list();
        if self.queued_enter.get() == Some(generation) {
            if self.can_activate() {
                self.queued_enter.set(None);
                self.activate();
            } else if is_final {
                self.queued_enter.set(None);
            }
        }
    }

    fn replace_hits(&self, hits: Vec<Hit>) {
        self.mouse_down.set(None);
        self.hot_row.set(None);
        let list = self.controls.list;
        let current_query = self.query.borrow().clone();
        let same_query = *self.displayed_query.borrow() == current_query;
        let saved_top = if same_query {
            send(list, LB_GETTOPINDEX, 0, 0).max(0) as usize
        } else {
            0
        };
        let selection = if self.user_moved_selection.get() {
            let previous = send(list, LB_GETCURSEL, 0, 0);
            let old_key = self
                .hits
                .borrow()
                .get(previous as usize)
                .map(|old| old.key.clone());
            old_key
                .and_then(|key| hits.iter().position(|hit| hit.key == key))
                .unwrap_or(0)
        } else {
            0
        };
        send(list, WM_SETREDRAW, 0, 0);
        send(list, LB_RESETCONTENT, 0, 0);
        let rows = hits
            .iter()
            .map(|hit| text(&format!("{}, {}", hit.title, hit.detail)))
            .collect::<Vec<_>>();
        *self.hits.borrow_mut() = hits;
        *self.displayed_query.borrow_mut() = current_query;
        for row in &rows {
            if send(list, LB_ADDSTRING, 0, row.as_ptr() as isize) < 0 {
                break;
            }
        }
        let count = send(list, LB_GETCOUNT, 0, 0);
        if count > 0 {
            let max_index = count as usize - 1;
            send(list, LB_SETCURSEL, selection.min(max_index), 0);
            if same_query && saved_top > 0 {
                send(list, LB_SETTOPINDEX, saved_top.min(max_index), 0);
            }
        }
        send(list, WM_SETREDRAW, 1, 0);
        let _ = unsafe { InvalidateRect(Some(list), None, true) };
    }

    fn move_selection(&self, offset: isize) {
        if self.results_generation.get() != self.generation.get() {
            return;
        }
        self.user_moved_selection.set(true);
        let list = self.controls.list;
        let count = send(list, LB_GETCOUNT, 0, 0);
        if count > 0 {
            let selection = send(list, LB_GETCURSEL, 0, 0);
            send(
                list,
                LB_SETCURSEL,
                (selection + offset).clamp(0, count - 1) as usize,
                0,
            );
        }
    }

    fn can_activate(&self) -> bool {
        self.results_generation.get() == self.generation.get()
            && !self.hits.borrow().is_empty()
            && (self.results_final.get() || !engine::has_file_intent(&self.query.borrow(), None))
    }

    fn activate(&self) {
        if !unsafe { IsWindowVisible(self.controls.window) }.as_bool() {
            return;
        }
        let index = send(self.controls.list, LB_GETCURSEL, 0, 0);
        if index < 0 {
            return;
        }
        // Clone both hit and query and drop all RefCell borrows BEFORE any Win32/shell call
        // (ShellExecuteExW pumps messages and can re-enter window_proc!).
        let Some(hit) = self.hits.borrow().get(index as usize).cloned() else {
            return;
        };
        let query = self.query.borrow().clone();
        if self.engine.should_launch_async(&hit) {
            if let Err(error) = self.engine.precheck_activation(&hit) {
                self.show_error(&error);
                return;
            }
            let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            self.hide();
            let engine = self.engine.clone();
            let _ = thread::Builder::new()
                .name("launcher-activate".into())
                .spawn(move || {
                    let _ = engine.activate(&query, &hit);
                });
            return;
        }
        match self.engine.activate(&query, &hit) {
            Ok(()) => self.hide(),
            Err(error) => self.show_error(&error),
        }
    }

    fn show_context_menu(&self, l: LPARAM) {
        let Controls { window, list, .. } = self.controls;
        let count = send(list, LB_GETCOUNT, 0, 0);
        if count <= 0 || self.results_generation.get() != self.generation.get() {
            return;
        }
        let px = |n| scale(n, self.dpi.get().max(96));
        let (index, screen_pt) = if l.0 == -1 {
            let sel = send(list, LB_GETCURSEL, 0, 0);
            if sel < 0 || sel >= count {
                return;
            }
            let mut rect = RECT::default();
            if send(list, LB_GETITEMRECT, sel as usize, &mut rect as *mut RECT as isize) < 0 {
                return;
            }
            let mut pt = POINT {
                x: rect.left + px(48),
                y: rect.bottom,
            };
            let _ = unsafe { ClientToScreen(list, &mut pt) };
            (sel as usize, pt)
        } else {
            let screen = POINT {
                x: (l.0 & 0xffff) as i16 as i32,
                y: ((l.0 >> 16) & 0xffff) as i16 as i32,
            };
            let mut client = screen;
            let _ = unsafe { ScreenToClient(list, &mut client) };
            let packed = ((client.y as u16 as usize) << 16) | (client.x as u16 as usize);
            let row = send(list, LB_ITEMFROMPOINT, 0, packed as isize);
            let idx = (row & 0xffff) as usize;
            let mut rect = RECT::default();
            if row >> 16 != 0
                || idx >= count as usize
                || send(list, LB_GETITEMRECT, idx, &mut rect as *mut RECT as isize) < 0
                || !contains(rect, client)
            {
                return;
            }
            self.user_moved_selection.set(true);
            send(list, LB_SETCURSEL, idx, 0);
            (idx, screen)
        };

        // Clone the hit and release RefCell borrows before the modal menu loop pumps messages.
        let Some(hit) = self.hits.borrow().get(index).cloned() else {
            return;
        };
        const CMD_OPEN: usize = 1;
        const CMD_REVEAL: usize = 2;
        const CMD_COPY_FILE: usize = 3;
        const CMD_COPY_PATH: usize = 4;

        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };
        let append = |id: usize, label: &str| {
            let wide = text(label);
            let _ = unsafe { AppendMenuW(menu, MF_STRING, id, PCWSTR(wide.as_ptr())) };
        };
        append(CMD_OPEN, hit.primary_verb());
        if hit.file_path().is_some() {
            append(
                CMD_REVEAL,
                if hit.is_file_entry() {
                    "Show in File Explorer"
                } else {
                    "Open file location"
                },
            );
            let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
            if hit.is_file_entry() {
                append(CMD_COPY_FILE, "Copy");
            }
            append(CMD_COPY_PATH, "Copy path");
        }

        self.menu_open.set(true);
        let chosen = unsafe {
            TrackPopupMenuEx(
                menu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                screen_pt.x,
                screen_pt.y,
                window,
                None,
            )
            .0 as usize
        };
        self.menu_open.set(false);
        let _ = unsafe { DestroyMenu(menu) };

        match chosen {
            CMD_OPEN => self.activate(),
            CMD_REVEAL => {
                if let Err(error) = self.engine.precheck_activation(&hit) {
                    self.show_error(&error);
                    return;
                }
                let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                self.hide();
                let engine = self.engine.clone();
                let _ = thread::Builder::new()
                    .name("launcher-reveal".into())
                    .spawn(move || {
                        let _ = engine.reveal_in_explorer(&hit);
                    });
            }
            CMD_COPY_FILE => match self.engine.copy_file(&hit) {
                Ok(()) => self.hide(),
                Err(error) => self.show_error(&error),
            },
            CMD_COPY_PATH => match self.engine.copy_path(&hit) {
                Ok(()) => self.hide(),
                Err(error) => self.show_error(&error),
            },
            _ => {}
        }
    }

    fn restore(&self) {
        let result = std::env::current_exe()
            .and_then(|path| std::process::Command::new(path).arg("--restore").spawn());
        if let Err(error) = result {
            self.show_error(&format!("Could not restore Microsoft Search. {error}"));
        }
    }

    fn pretranslate(&self, message: &MSG) -> bool {
        let Controls {
            window,
            edit,
            list,
            restore,
            ..
        } = self.controls;
        if message.hwnd == list && message.message == WM_RBUTTONDOWN {
            let row = send(list, LB_ITEMFROMPOINT, 0, message.lParam.0);
            let idx = (row & 0xffff) as usize;
            let count = send(list, LB_GETCOUNT, 0, 0);
            if self.results_generation.get() == self.generation.get()
                && row >> 16 == 0
                && (idx as isize) < count
            {
                self.user_moved_selection.set(true);
                send(list, LB_SETCURSEL, idx, 0);
            }
            return false;
        }
        if message.hwnd == list
            && matches!(
                message.message,
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP
            )
        {
            let row = send(list, LB_ITEMFROMPOINT, 0, message.lParam.0);
            let item = if self.results_generation.get() == self.generation.get()
                && row >> 16 == 0
                && (row & 0xffff) < send(list, LB_GETCOUNT, 0, 0)
            {
                Some((self.generation.get(), row as u16))
            } else {
                None
            };
            if message.message == WM_LBUTTONUP {
                if let Some((_, index)) = item.filter(|_| self.mouse_down.take() == item) {
                    send(list, LB_SETCURSEL, index as usize, 0);
                    // Let the list release mouse capture before a launch changes focus.
                    unsafe {
                        DispatchMessageW(message);
                    }
                    self.activate();
                    return true;
                }
                self.mouse_down.set(None);
            } else {
                if item.is_some() {
                    self.user_moved_selection.set(true);
                }
                self.mouse_down.set(item);
            }
        }
        if message.message != WM_KEYDOWN || ![window, edit, list, restore].contains(&message.hwnd) {
            return false;
        }
        match VIRTUAL_KEY(message.wParam.0 as u16) {
            VK_ESCAPE => self.hide(),
            VK_RETURN if message.lParam.0 & (1 << 30) != 0 => {}
            VK_RETURN if message.hwnd == restore => self.restore(),
            VK_RETURN if self.can_activate() => self.activate(),
            VK_RETURN if self.pending.get() => self.queued_enter.set(Some(self.generation.get())),
            VK_RETURN => {}
            VK_UP if message.hwnd != restore => self.move_selection(-1),
            VK_DOWN if message.hwnd != restore => self.move_selection(1),
            VK_PRIOR if message.hwnd != restore => self.move_selection(-7),
            VK_NEXT if message.hwnd != restore => self.move_selection(7),
            VK_TAB => {
                let reverse = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let stops = [edit, list, restore];
                let current = stops
                    .iter()
                    .position(|hwnd| *hwnd == message.hwnd)
                    .unwrap_or(0);
                let next = (current + if reverse { 2 } else { 1 }) % stops.len();
                let _ = unsafe { SetFocus(Some(stops[next])) };
            }
            _ => return false,
        }
        true
    }

    fn draw_hit(&self, draw: &DRAWITEMSTRUCT) {
        let Some((title_text, detail_text)) = self
            .hits
            .borrow()
            .get(draw.itemID as usize)
            .map(|hit| (hit.title.clone(), hit.detail.clone()))
        else {
            return;
        };
        let selected = draw.itemState.0 & ODS_SELECTED.0 != 0;
        let focused = selected && draw.itemState.0 & ODS_FOCUS.0 != 0;
        let hot = self.hot_row.get() == Some(draw.itemID as usize);
        let colors = self.colors.get();
        let fonts = self.fonts.get();
        let px = |n| scale(n, self.dpi.get().max(96));
        let (category, subtitle) = categorize(&detail_text);
        unsafe {
            buffered(draw.hDC, draw.rcItem, |dc, area| {
                fill(dc, area, colors.surface);
                let card = RECT {
                    left: area.left + px(4),
                    top: area.top + px(2),
                    right: area.right - px(4),
                    bottom: area.bottom - px(2),
                };
                let middle = (card.top + card.bottom) / 2;
                let row = if selected {
                    colors.selected
                } else if hot {
                    colors.hover
                } else {
                    colors.surface
                };
                if selected {
                    let border = if focused {
                        colors.accent
                    } else {
                        colors.selected_border
                    };
                    round_rect(dc, card, px(12), colors.selected, Some(border));
                    // 3px accent indicator, like rcp-app's navigation rail.
                    let (bar_width, bar_height) = (px(3), px(18));
                    let bar = RECT {
                        left: card.left + px(2),
                        top: middle - bar_height / 2,
                        right: card.left + px(2) + bar_width,
                        bottom: middle - bar_height / 2 + bar_height,
                    };
                    round_rect(dc, bar, bar_width, colors.accent, None);
                } else if hot {
                    round_rect(dc, card, px(12), colors.hover, None);
                }

                let tone = category.map_or(colors.muted, |kind| kind.tone(&colors));
                let tile_size = px(32);
                let tile = RECT {
                    left: card.left + px(12),
                    top: middle - tile_size / 2,
                    right: card.left + px(12) + tile_size,
                    bottom: middle - tile_size / 2 + tile_size,
                };
                round_rect(dc, tile, px(12), colors.tint(row, tone), None);
                draw_label(
                    dc,
                    category.map_or(SEARCH_GLYPH, Category::glyph),
                    tile,
                    fonts.icon,
                    tone,
                    DT_CENTER | DT_VCENTER,
                );

                let mut text_right = card.right - px(14);
                if let Some(kind) = category {
                    let pill_height = px(20);
                    let pill_width = text_width(dc, fonts.pill, kind.label()) + px(18);
                    let pill = RECT {
                        left: card.right - px(12) - pill_width,
                        top: middle - pill_height / 2,
                        right: card.right - px(12),
                        bottom: middle - pill_height / 2 + pill_height,
                    };
                    round_rect(
                        dc,
                        pill,
                        pill_height,
                        colors.tint(row, tone),
                        Some(mix(row, tone, 0.30)),
                    );
                    draw_label(
                        dc,
                        kind.label(),
                        pill,
                        fonts.pill,
                        tone,
                        DT_CENTER | DT_VCENTER,
                    );
                    text_right = pill.left - px(12);
                }

                let text_left = tile.right + px(12);
                let (title_height, detail_height) = (px(20), px(17));
                let title_top = if subtitle.is_empty() {
                    middle - title_height / 2
                } else {
                    middle - (title_height + detail_height) / 2
                };
                let title = RECT {
                    left: text_left,
                    top: title_top,
                    right: text_right,
                    bottom: title_top + title_height,
                };
                draw_label(
                    dc,
                    &title_text,
                    title,
                    fonts.title,
                    colors.text,
                    DT_VCENTER | DT_END_ELLIPSIS,
                );
                if !subtitle.is_empty() {
                    let ellipsis = if matches!(category, Some(Category::File | Category::Folder)) {
                        DT_PATH_ELLIPSIS
                    } else {
                        DT_END_ELLIPSIS
                    };
                    draw_label(
                        dc,
                        subtitle,
                        RECT {
                            top: title.bottom,
                            bottom: title.bottom + detail_height,
                            ..title
                        },
                        fonts.detail,
                        colors.muted,
                        DT_VCENTER | ellipsis,
                    );
                }
            });
        }
    }

    /// Fluent subtle button, matching rcp-app's `subtle_button` outline states.
    fn draw_restore(&self, draw: &DRAWITEMSTRUCT) {
        let pressed = draw.itemState.0 & ODS_SELECTED.0 != 0;
        let focused = draw.itemState.0 & ODS_FOCUS.0 != 0;
        let hot = self.restore_hot.get();
        let colors = self.colors.get();
        let fonts = self.fonts.get();
        let px = |n| scale(n, self.dpi.get().max(96));
        let (fill_amount, outline_amount) = if pressed {
            (0.17, 0.74)
        } else if hot {
            (0.11, 0.60)
        } else {
            (0.04, 0.38)
        };
        unsafe {
            buffered(draw.hDC, draw.rcItem, |dc, area| {
                fill(dc, area, colors.footer);
                let outline = if focused {
                    colors.accent
                } else {
                    mix(colors.surface, colors.text, outline_amount)
                };
                round_rect(
                    dc,
                    area,
                    px(12),
                    mix(colors.surface, colors.text, fill_amount),
                    Some(outline),
                );
                draw_label(
                    dc,
                    RESTORE_LABEL,
                    area,
                    fonts.detail,
                    colors.text,
                    DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS,
                );
            });
        }
    }
}

fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

const fn rgb(hex: u32) -> COLORREF {
    COLORREF(((hex & 0xff) << 16) | (hex & 0xff00) | ((hex >> 16) & 0xff))
}

fn mix(a: COLORREF, b: COLORREF, amount: f32) -> COLORREF {
    let channel = |shift: u32| {
        let from = ((a.0 >> shift) & 0xff) as f32;
        let to = ((b.0 >> shift) & 0xff) as f32;
        ((from + (to - from) * amount).round().clamp(0.0, 255.0) as u32) << shift
    };
    COLORREF(channel(0) | channel(8) | channel(16))
}

fn contains(rect: RECT, point: POINT) -> bool {
    point.x >= rect.left && point.x < rect.right && point.y >= rect.top && point.y < rect.bottom
}

/// Paints `area` of `hdc` through an off-screen bitmap. The closure receives the
/// memory DC and the area translated to its origin.
unsafe fn buffered(hdc: HDC, area: RECT, paint: impl FnOnce(HDC, RECT)) {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    if width <= 0 || height <= 0 {
        return;
    }
    unsafe {
        let memory = CreateCompatibleDC(Some(hdc));
        let bitmap = CreateCompatibleBitmap(hdc, width, height);
        if memory.is_invalid() || bitmap.is_invalid() {
            if !bitmap.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
            }
            if !memory.is_invalid() {
                let _ = DeleteDC(memory);
            }
            let origin = SaveDC(hdc);
            let _ = SetViewportOrgEx(hdc, area.left, area.top, None);
            paint(
                hdc,
                RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
            );
            let _ = RestoreDC(hdc, origin);
            return;
        }
        let old = SelectObject(memory, HGDIOBJ(bitmap.0));
        paint(
            memory,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
        );
        let _ = BitBlt(
            hdc,
            area.left,
            area.top,
            width,
            height,
            Some(memory),
            0,
            0,
            SRCCOPY,
        );
        SelectObject(memory, old);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(memory);
    }
}

unsafe fn fill(dc: HDC, rect: RECT, color: COLORREF) {
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
    }
}

/// Rounded rectangle; `diameter` is the corner ellipse size (2 x radius).
unsafe fn round_rect(dc: HDC, rect: RECT, diameter: i32, fill: COLORREF, border: Option<COLORREF>) {
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    unsafe {
        let old_brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(dc, GetStockObject(DC_PEN));
        SetDCBrushColor(dc, fill);
        SetDCPenColor(dc, border.unwrap_or(fill));
        let _ = RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            diameter,
            diameter,
        );
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
    }
}

unsafe fn draw_label(
    dc: HDC,
    value: &str,
    mut rect: RECT,
    font: HFONT,
    color: COLORREF,
    format: DRAW_TEXT_FORMAT,
) {
    let mut units: Vec<u16> = value.encode_utf16().filter(|unit| *unit != 0).collect();
    if units.is_empty() || rect.right <= rect.left {
        return;
    }
    unsafe {
        let old = SelectObject(dc, HGDIOBJ(font.0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            &mut units,
            &mut rect,
            format | DT_SINGLELINE | DT_NOPREFIX,
        );
        if !old.is_invalid() {
            SelectObject(dc, old);
        }
    }
}

unsafe fn text_width(dc: HDC, font: HFONT, value: &str) -> i32 {
    let units: Vec<u16> = value.encode_utf16().collect();
    let mut size = SIZE::default();
    unsafe {
        let old = SelectObject(dc, HGDIOBJ(font.0));
        let _ = GetTextExtentPoint32W(dc, &units, &mut size);
        if !old.is_invalid() {
            SelectObject(dc, old);
        }
    }
    size.cx
}

unsafe extern "system" fn control_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let handled = PALETTE.with(|state| {
        state
            .get()
            .and_then(|palette| palette.control_message(hwnd, message, l))
    });
    handled.unwrap_or_else(|| unsafe { DefSubclassProc(hwnd, message, w, l) })
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    PALETTE.with(|state| {
        let Some(palette) = state.get() else {
            return unsafe { DefWindowProcW(hwnd, message, w, l) };
        };
        let window = palette.controls.window;
        match message {
            SHOW => palette.show(),
            STOP => unsafe {
                let _ = DestroyWindow(window);
            },
            WM_CLOSE => palette.hide(),
            WM_DESTROY => unsafe {
                let _ = RemovePropW(window, READY);
                PostQuitMessage(0);
            },
            WM_ACTIVATE if w.0 as u16 == WA_INACTIVE as u16 && !palette.menu_open.get() => {
                palette.hide();
            }
            WM_CONTEXTMENU if HWND(w.0 as *mut _) == palette.controls.list => {
                palette.show_context_menu(l);
            }
            WM_DPICHANGED => {
                if l.0 != 0 {
                    let r = unsafe { *(l.0 as *const RECT) };
                    let _ = unsafe {
                        SetWindowPos(
                            window,
                            None,
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        )
                    };
                }
                palette.layout();
            }
            WM_SIZE => palette.layout(),
            WM_SETTINGCHANGE | WM_THEMECHANGED => palette.apply_theme(false),
            WM_ERASEBKGND => {
                palette.paint_frame(HDC(w.0 as *mut _));
                return LRESULT(1);
            }
            WM_PAINT => unsafe {
                let mut paint = PAINTSTRUCT::default();
                let hdc = BeginPaint(window, &mut paint);
                if !hdc.is_invalid() {
                    palette.paint_frame(hdc);
                }
                let _ = EndPaint(window, &paint);
            },
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let colors = palette.colors.get();
                let brushes = palette.brushes.get();
                let (ink, paper, brush) = match message {
                    WM_CTLCOLOREDIT => (colors.text, colors.field, brushes.field),
                    WM_CTLCOLORLISTBOX => (colors.text, colors.surface, brushes.surface),
                    _ => (colors.muted, colors.footer, brushes.footer),
                };
                let hdc = HDC(w.0 as *mut _);
                unsafe {
                    SetTextColor(hdc, ink);
                    SetBkColor(hdc, paper);
                }
                return LRESULT(brush.0 as isize);
            }
            WM_NCHITTEST => {
                // Empty header/background/footer space drags the palette.
                let hit = unsafe { DefWindowProcW(hwnd, message, w, l) };
                if hit.0 == HTCLIENT as isize {
                    let mut point = POINT {
                        x: (l.0 & 0xffff) as i16 as i32,
                        y: ((l.0 >> 16) & 0xffff) as i16 as i32,
                    };
                    let _ = unsafe { ScreenToClient(window, &mut point) };
                    if !palette
                        .geometry()
                        .is_some_and(|geometry| contains(geometry.search, point))
                    {
                        return LRESULT(HTCAPTION as isize);
                    }
                }
                return hit;
            }
            WM_NCLBUTTONDBLCLK if w.0 == HTCAPTION as usize => {}
            WM_LBUTTONDOWN => {
                // A click on the search field chrome (icon, padding) focuses the query.
                let _ = unsafe { SetFocus(Some(palette.controls.edit)) };
            }
            WM_TIMER if w.0 == REFRESH_TIMER => {
                if palette.engine.is_initial_scan() {
                    palette.update_query(true);
                } else if !palette.error_visible.get() && !palette.pending.get() {
                    let status = palette.engine.status();
                    let empty_query = palette.query.borrow().trim().is_empty();
                    let empty_hits = palette.hits.borrow().is_empty();
                    if empty_hits && !empty_query {
                        palette.update_status(&format!("No results · {status}"));
                    } else {
                        palette.update_status(&status);
                    }
                }
            }
            RESULTS => palette.apply_results(),
            WM_COMMAND => {
                let id = w.0 as u16;
                let notification = (w.0 >> 16) as u16;
                if id == EDIT_ID && notification == EN_CHANGE as u16 {
                    palette.update_query(false);
                } else if id == EDIT_ID
                    && (notification == EN_SETFOCUS as u16 || notification == EN_KILLFOCUS as u16)
                {
                    // Repaint the Fluent focus underline.
                    if let Some(geometry) = palette.geometry() {
                        let _ =
                            unsafe { InvalidateRect(Some(window), Some(&geometry.search), false) };
                    }
                } else if id == RESTORE_ID && notification == BN_CLICKED as u16 {
                    palette.restore();
                }
            }
            WM_DRAWITEM if w.0 as u16 == LIST_ID && l.0 != 0 => {
                palette.draw_hit(unsafe { &*(l.0 as *const DRAWITEMSTRUCT) });
                return LRESULT(1);
            }
            WM_DRAWITEM if w.0 as u16 == RESTORE_ID && l.0 != 0 => {
                palette.draw_restore(unsafe { &*(l.0 as *const DRAWITEMSTRUCT) });
                return LRESULT(1);
            }
            _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
        }
        LRESULT(0)
    })
}
