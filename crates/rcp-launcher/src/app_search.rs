use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, GlobalFree, HANDLE, POINT};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IPersistFile, STGM_READ,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, Common::ITEMIDLIST, DROPFILES, FOLDERID_AppsFolder, FOLDERID_CommonPrograms,
    FOLDERID_Programs, IEnumShellItems, ILCreateFromPathW, ILFree, IShellItem, IShellLinkW,
    KNOWN_FOLDER_FLAG, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHGetKnownFolderItem, SHGetKnownFolderPath, SHOpenFolderAndSelectItems, SHParseDisplayName,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SLGP_RAWPATH,
    ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, SW_SHOWNORMAL, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::{BOOL, Interface, PCWSTR, PWSTR, w};

#[derive(Clone)]
pub(super) struct App {
    pub title: String,
    pub search_name: String,
    pub detail: String,
    pub qualified_name: String,
    pub core_name: String,
    pub aliases: Vec<String>,
    pub priority_bias: i32,
    group: String,
    pub target: Target,
}

impl App {
    pub(super) fn new(title: String, detail: String, target: Target, priority_bias: i32) -> Self {
        let search_name = title.trim().to_lowercase();
        let core_name = [
            "microsoft ",
            "google ",
            "windows ",
            "mozilla ",
            "adobe ",
            "apple ",
            "nvidia ",
            "intel ",
            "amd ",
        ]
        .iter()
        .find_map(|prefix| search_name.strip_prefix(prefix))
        .filter(|name| name.chars().count() >= 2)
        .unwrap_or(&search_name)
        .to_owned();
        let aliases = derived_aliases(&search_name, "");
        let auxiliary = matches!(&target, Target::Shortcut(path)
            if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("url")))
            || [
                "uninstall",
                "release notes",
                "readme",
                "help",
                "manual",
                "documentation",
                "support center",
                "website",
                "license",
                "changelog",
                "secure dns",
                "sdk",
                "native tools",
                "cross tools",
                "(x86)",
                "ise ",
            ]
            .iter()
            .any(|word| search_name.contains(word));
        Self {
            title,
            search_name,
            detail,
            core_name,
            aliases,
            target,
            priority_bias: if auxiliary { -28 } else { priority_bias },
            group: String::new(),
            qualified_name: String::new(),
        }
    }

    pub fn id_key(&self) -> String {
        format!("app:{}|{}", self.search_name, self.detail.to_lowercase())
    }

    fn merge_aliases(&mut self, aliases: impl IntoIterator<Item = String>) {
        for alias in aliases {
            if !self.aliases.contains(&alias) {
                self.aliases.push(alias);
            }
        }
    }
}

fn derived_aliases(title: &str, app_id: &str) -> Vec<String> {
    let app_id = app_id.to_lowercase();
    let mut aliases = Vec::new();
    let mut add = |alias: &str| {
        if !alias.is_empty() && !aliases.iter().any(|value| value == alias) {
            aliases.push(alias.to_owned());
        }
    };
    let mut id = app_id.as_str();
    if let Some(stem) = executable_stem(Path::new(&app_id)) {
        add(&stem);
        id = "";
    } else if app_id.contains(['\\', '/', ':']) {
        id = "";
    } else {
        if let Some((family, _)) = id.split_once('!') {
            id = family.split('_').next().unwrap_or(family);
        }
        let segment = id.rsplit('.').next().unwrap_or_default();
        if segment.chars().all(|c| c.is_alphanumeric() || c == '-') {
            add(segment);
        }
    }
    let known: &[&str] = match (id, title) {
        ("msedge", _) | (_, "microsoft edge") => &["msedge", "edge"],
        ("microsoft.visualstudiocode", _) | (_, "visual studio code") => &["vscode", "code"],
        ("microsoft.windowsterminal", _) | (_, "terminal" | "windows terminal") => {
            &["wt", "terminal"]
        }
        ("microsoft.windowscalculator", _) | (_, "calculator") => &["calc"],
        ("microsoft.paint", _) | (_, "paint") => &["mspaint"],
        ("microsoft.windows.explorer", _) | (_, "file explorer") => &["explorer"],
        ("microsoft.windows.controlpanel", _) | (_, "control panel") => &["control"],
        (_, "command prompt") => &["cmd"],
        (_, "task manager") => &["taskmgr"],
        (_, "registry editor") => &["regedit"],
        (_, "snipping tool") => &["snip", "snippingtool"],
        (_, "powershell 7 (x64)" | "powershell 7") => &["pwsh", "powershell"],
        _ => &[],
    };
    for alias in known {
        add(alias);
    }
    aliases
}

fn executable_stem(path: &Path) -> Option<String> {
    if !path.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    Some(path.file_stem()?.to_str()?.to_lowercase())
}

fn shortcut_alias(path: &Path) -> Option<String> {
    if !path.extension()?.eq_ignore_ascii_case("lnk") {
        return executable_stem(path);
    }
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe { persist.Load(PCWSTR(path.as_ptr()), STGM_READ) }.ok()?;
    let mut target = [0u16; 260];
    unsafe { link.GetPath(&mut target, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32) }.ok()?;
    let end = target.iter().position(|unit| *unit == 0)?;
    let target = String::from_utf16_lossy(&target[..end]);
    if target.starts_with(['\\', '/']) {
        return None;
    }
    executable_stem(Path::new(&target))
}

#[derive(Clone)]
pub(super) enum Target {
    Shortcut(PathBuf),
    ShellItem(String),
}

pub(super) struct Apartment(bool);

impl Apartment {
    pub(super) fn initialize() -> Result<Self, String> {
        let result =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        // The UI's thread can already own a COM apartment.
        if result.0 == 0x80010106u32 as i32 {
            return Ok(Self(false));
        }
        result.ok().map_err(|err| err.to_string())?;
        Ok(Self(true))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

pub(super) fn shortcuts() -> Vec<App> {
    let mut apps = Vec::new();
    for id in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
        let Ok(path) = (unsafe { SHGetKnownFolderPath(&id, KNOWN_FOLDER_FLAG(0), None) }) else {
            continue;
        };
        let root = PathBuf::from(std::ffi::OsString::from_wide(unsafe { path.as_wide() }));
        unsafe { CoTaskMemFree(Some(path.0.cast())) };
        collect_shortcuts(root, &mut apps);
    }
    apps
}

fn collect_shortcuts(root: PathBuf, apps: &mut Vec<App>) {
    let mut remaining = vec![root.clone()];
    while let Some(directory) = remaining.pop() {
        let Ok(contents) = std::fs::read_dir(&directory) else {
            continue;
        };
        let relative = directory
            .strip_prefix(&root)
            .expect("directory under Start menu");
        for entry in contents.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                const REPARSE_POINT: u32 = 0x400;
                if entry.metadata().is_ok_and(|metadata| {
                    std::os::windows::fs::MetadataExt::file_attributes(&metadata) & REPARSE_POINT
                        == 0
                }) {
                    remaining.push(path);
                }
                continue;
            }
            if !kind.is_file()
                || !path
                    .extension()
                    .and_then(OsStr::to_str)
                    .is_some_and(|extension| {
                        ["lnk", "appref-ms", "exe", "url"]
                            .iter()
                            .any(|allowed| extension.eq_ignore_ascii_case(allowed))
                    })
            {
                continue;
            }
            if let Some(title) = path.file_stem() {
                let title = title.to_string_lossy().into_owned();
                add_shortcut(apps, title, relative, path);
            }
        }
    }
}

fn add_shortcut(apps: &mut Vec<App>, title: String, relative: &Path, path: PathBuf) {
    let search_name = title.trim().to_lowercase();
    let group = relative.to_string_lossy();
    let group_key = group.to_lowercase();
    if search_name.is_empty() || apps.iter().any(|app| {
        app.search_name == search_name && app.group == group_key
            && matches!(&app.target, Target::Shortcut(other) if other.extension() == path.extension())
    }) {
        return;
    }
    let detail = if group.is_empty() {
        "App · Start menu shortcut".into()
    } else {
        format!("App · Start menu · {group}")
    };
    let qualified_name = if group_key.is_empty() {
        String::new()
    } else {
        format!("{group_key} {search_name}")
    };
    let alias = shortcut_alias(&path);
    let priority_bias = if group_key.is_empty() { 12 } else { 4 };
    let mut app = App::new(title, detail, Target::Shortcut(path), priority_bias);
    app.group = group_key;
    app.qualified_name = qualified_name;
    app.merge_aliases(alias);
    apps.push(app);
}

pub(super) fn add_shell_items(apps: &mut Vec<App>) {
    let Ok(folder) = (unsafe {
        SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KNOWN_FOLDER_FLAG(0), None)
    }) else {
        return;
    };
    let Ok(items) =
        (unsafe { folder.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems) })
    else {
        return;
    };

    loop {
        let mut item = [None];
        if unsafe { items.Next(&mut item, None) }.is_err() {
            break;
        }
        let [Some(item)] = item else { break };
        let Some(name) = display_name(&item, SIGDN_NORMALDISPLAY) else {
            continue;
        };
        let Some(app_id) = display_name(&item, SIGDN_PARENTRELATIVEPARSING) else {
            continue;
        };
        let packaged = app_id.split_once('!').is_some_and(|(family, id)| {
            family.contains('_') && !id.is_empty() && !id.contains(['\\', '/'])
        });
        let parsing_name = display_name(&item, SIGDN_DESKTOPABSOLUTEPARSING)
            .filter(|name| !name.is_empty() && name != &app_id)
            .unwrap_or_else(|| format!("shell:AppsFolder\\{app_id}"));
        add_shell_item(apps, name, parsing_name, &app_id, packaged);
    }
}

fn add_shell_item(
    apps: &mut Vec<App>,
    title: String,
    parsing_name: String,
    app_id: &str,
    packaged: bool,
) {
    let search_name = title.trim().to_lowercase();
    if search_name.is_empty() {
        return;
    }
    let aliases = derived_aliases(&search_name, app_id);
    let matches = |app: &App| match &app.target {
        Target::Shortcut(_) => app.search_name == search_name,
        Target::ShellItem(existing) => existing.eq_ignore_ascii_case(&parsing_name),
    };
    let mut existing = apps.iter_mut().filter(|app| matches(app)).peekable();
    if existing.peek().is_some() {
        for app in existing {
            app.merge_aliases(aliases.iter().cloned());
        }
        return;
    }
    let detail = if packaged {
        "App · Installed package"
    } else {
        "App · Installed desktop app"
    };
    let mut app = App::new(title, detail.into(), Target::ShellItem(parsing_name), 12);
    app.merge_aliases(aliases);
    apps.push(app);
}

pub(super) fn add_winpanel(apps: &mut Vec<App>) {
    if let Some(path) = std::env::current_exe()
        .ok()
        .map(|path| path.with_file_name("rcp-app.exe"))
        .filter(|path| path.is_file())
    {
        let mut app = App::new(
            "WinPanel".into(),
            "App · WinPanel Control Panel".into(),
            Target::Shortcut(path),
            12,
        );
        app.merge_aliases(["winpanel", "rcp", "control panel"].map(str::to_owned));
        apps.push(app);
    }
}

pub(super) fn add_registered_apps(apps: &mut Vec<App>) {
    const APP_PATHS: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths");
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let mut key = HKEY::default();
            if unsafe { RegOpenKeyExW(hive, APP_PATHS, None, KEY_READ | view, &mut key) }
                != ERROR_SUCCESS
            {
                continue;
            }
            for index in 0.. {
                let mut name = [0u16; 256];
                let mut length = name.len() as u32;
                let result = unsafe {
                    RegEnumKeyExW(
                        key,
                        index,
                        Some(PWSTR(name.as_mut_ptr())),
                        &mut length,
                        None,
                        None,
                        None,
                        None,
                    )
                };
                if result == ERROR_NO_MORE_ITEMS {
                    break;
                }
                if result != ERROR_SUCCESS {
                    break;
                }
                let name_text = String::from_utf16_lossy(&name[..length as usize]);
                let Some(stem) = executable_stem(Path::new(&name_text)) else {
                    continue;
                };
                if ["unins", "setup", "update", "helper", "crash", "broker"]
                    .iter()
                    .any(|word| stem.contains(word))
                    || apps.iter().any(|app| {
                        app.search_name == stem
                            || app.core_name == stem
                            || app.aliases.contains(&stem)
                    })
                {
                    continue;
                }
                let mut path = vec![0u16; 32768];
                let mut bytes = (path.len() * size_of::<u16>()) as u32;
                if unsafe {
                    RegGetValueW(
                        key,
                        PCWSTR(name.as_ptr()),
                        PCWSTR::null(),
                        RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                        None,
                        Some(path.as_mut_ptr().cast()),
                        Some(&mut bytes),
                    )
                } != ERROR_SUCCESS
                {
                    continue;
                }
                let end = path
                    .iter()
                    .position(|unit| *unit == 0)
                    .unwrap_or(path.len());
                let path_text = String::from_utf16_lossy(&path[..end]);
                let path = PathBuf::from(path_text.trim().trim_matches('"'));
                if path.is_absolute() && executable_stem(&path).is_some() && path.is_file() {
                    apps.push(App::new(
                        stem,
                        "App · Registered command".into(),
                        Target::Shortcut(path),
                        6,
                    ));
                }
            }
            let _ = unsafe { RegCloseKey(key) };
        }
    }
}

fn display_name(item: &IShellItem, kind: windows::Win32::UI::Shell::SIGDN) -> Option<String> {
    let value = unsafe { item.GetDisplayName(kind) }.ok()?;
    let name = unsafe { value.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(value.0.cast())) };
    name
}

pub(super) fn activate(target: &Target) -> Result<(), String> {
    match target {
        Target::Shortcut(path) => open_path(path),
        Target::ShellItem(parsing_name) => {
            let _apartment = Apartment::initialize()?;
            let id_list = parse_item(parsing_name)
                .map_err(|err| format!("The installed app is unavailable: {err}"))?;
            let result = execute(PCWSTR::null(), id_list.cast());
            unsafe { CoTaskMemFree(Some(id_list.cast())) };
            result
        }
    }
}

fn parse_item(parsing_name: &str) -> windows::core::Result<*mut ITEMIDLIST> {
    let parsing_name: Vec<_> = parsing_name.encode_utf16().chain([0]).collect();
    let mut id_list = std::ptr::null_mut();
    unsafe {
        SHParseDisplayName(
            PCWSTR(parsing_name.as_ptr()),
            None::<&IBindCtx>,
            &mut id_list,
            0,
            None,
        )
    }?;
    Ok(id_list)
}

pub(super) fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!(
            "This item is no longer available: {}",
            path.display()
        ));
    }
    let _apartment = Apartment::initialize()?;
    let value: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    execute(PCWSTR(value.as_ptr()), std::ptr::null_mut())
}

pub(super) fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!(
            "This item is no longer available: {}",
            path.display()
        ));
    }
    let _apartment = Apartment::initialize()?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let pidl = unsafe { ILCreateFromPathW(PCWSTR(wide.as_ptr())) };
    if !pidl.is_null() {
        let result = unsafe { SHOpenFolderAndSelectItems(pidl, None, 0) };
        unsafe { ILFree(Some(pidl)) };
        if result.is_ok() {
            return Ok(());
        }
    }
    let explorer = win_api::windows_explorer_exe()?;
    std::process::Command::new(explorer)
        .arg(format!("/select,{}", path.display()))
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("Couldn't open File Explorer: {err}"))
}

fn build_hdrop_bytes(path: &Path) -> Vec<u8> {
    let header_len = std::mem::size_of::<DROPFILES>();
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut bytes = Vec::with_capacity(header_len + wide.len() * std::mem::size_of::<u16>());
    let header = DROPFILES {
        pFiles: header_len as u32,
        pt: POINT::default(),
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    let header_slice = unsafe {
        std::slice::from_raw_parts((&header as *const DROPFILES).cast::<u8>(), header_len)
    };
    bytes.extend_from_slice(header_slice);
    for unit in wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

pub(super) fn copy_file_to_clipboard(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!(
            "This item is no longer available: {}",
            path.display()
        ));
    }
    unsafe { copy_hdrop(path) }.map_err(|err| format!("Couldn't copy the item: {err}"))
}

unsafe fn copy_hdrop(path: &Path) -> windows::core::Result<()> {
    const CF_HDROP: u32 = 15;
    let owner = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }?;
    let written = (|| {
        let payload = build_hdrop_bytes(path);
        let shared = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload.len()) }?;
        let result = (|| {
            let buffer = unsafe { GlobalLock(shared) };
            if buffer.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            unsafe {
                std::ptr::copy_nonoverlapping(payload.as_ptr(), buffer.cast(), payload.len());
                let _ = GlobalUnlock(shared);
                OpenClipboard(Some(owner))?;
            }
            let result = unsafe {
                EmptyClipboard().and_then(|()| SetClipboardData(CF_HDROP, Some(HANDLE(shared.0))))
            };
            let _ = unsafe { CloseClipboard() };
            result.map(|_| ())
        })();
        if result.is_err() {
            let _ = unsafe { GlobalFree(Some(shared)) };
        }
        result
    })();
    let _ = unsafe { DestroyWindow(owner) };
    written
}

fn execute(path: PCWSTR, id_list: *mut c_void) -> Result<(), String> {
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpFile: path,
        lpIDList: id_list,
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    if !id_list.is_null() {
        info.fMask |= SEE_MASK_IDLIST;
    }
    unsafe { ShellExecuteExW(&mut info) }.map_err(|err| format!("Couldn't open the item: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_the_merged_app_list_and_preserves_distinct_shortcuts() {
        let mut apps = Vec::new();
        add_shortcut(
            &mut apps,
            "Example App".into(),
            Path::new("Program One"),
            "User.lnk".into(),
        );
        add_shortcut(
            &mut apps,
            "example app".into(),
            Path::new("Program One"),
            "Common.lnk".into(),
        );
        add_shell_item(
            &mut apps,
            "Example App".into(),
            "example.identifier".into(),
            "example.identifier",
            false,
        );
        add_shortcut(
            &mut apps,
            "Example App".into(),
            Path::new("Program Two"),
            "Program Two.lnk".into(),
        );
        assert_eq!(apps.len(), 2);
        assert!(matches!(&apps[0].target, Target::Shortcut(path) if path == Path::new("User.lnk")));
        assert_ne!(apps[0].detail, apps[1].detail);
        add_shell_item(
            &mut apps,
            "Packaged App".into(),
            "example_123!App".into(),
            "example_123!App",
            true,
        );
        add_shell_item(
            &mut apps,
            "Desktop App".into(),
            "unrepresented.desktop".into(),
            "unrepresented.desktop",
            false,
        );
        assert_eq!(apps.len(), 4);

        let drop = build_hdrop_bytes(Path::new(r"C:\Temp\a.txt"));
        assert_eq!(drop.len(), std::mem::size_of::<DROPFILES>() + 15 * 2);
        assert_eq!(
            u32::from_le_bytes(drop[0..4].try_into().unwrap()),
            std::mem::size_of::<DROPFILES>() as u32
        );
        assert_eq!(u32::from_le_bytes(drop[16..20].try_into().unwrap()), 1);
        assert_eq!(&drop[drop.len() - 4..], &[0, 0, 0, 0]);
    }

    #[test]
    #[ignore = "uses the signed-in Windows user's installed AppsFolder entries"]
    fn installed_apps_enumerate_read_only() {
        let _apartment = Apartment::initialize().expect("shell COM apartment");
        let mut apps = shortcuts();
        let shortcuts = apps.len();
        add_shell_items(&mut apps);
        assert!(shortcuts > 0);
        let mut packages = 0;
        let mut desktop_items = 0;
        for app in &apps[shortcuts..] {
            let Target::ShellItem(parsing_name) = &app.target else {
                panic!("expected a shell app")
            };
            let id = parse_item(parsing_name)
                .unwrap_or_else(|error| panic!("{}: {parsing_name}: {error}", app.title));
            unsafe { CoTaskMemFree(Some(id.cast())) };
            if app.detail == "App · Installed package" {
                packages += 1
            } else {
                desktop_items += 1
            }
        }
        println!(
            "{shortcuts} shortcuts, {packages} additional packaged apps and {desktop_items} additional desktop apps"
        );
        assert!(packages > 0);
    }
}
