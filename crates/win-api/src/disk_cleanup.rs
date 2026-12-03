use core_model::disk_cleanup::{
    CleanupFileEntry, DiskScanEvent, DiskScanProgress, DiskScanResult, FileIdentity, FolderUsage,
    RecycleReport,
};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant, SystemTime},
};

const LARGEST_LIMIT: usize = 3000;
const TEMP_LIMIT: usize = 10000;

/// Reads attributes and identity from the same handle without reading file contents.
pub fn file_snapshot(path: &Path) -> Result<(std::fs::Metadata, Option<FileIdentity>), String> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .map_err(|e| e.to_string())?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    Ok((
        meta,
        Some(FileIdentity {
            volume: info.dwVolumeSerialNumber as u64,
            index: ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
        }),
    ))
}

pub fn is_reparse(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}

pub fn is_cloud(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & (0x1000 | 0x40000 | 0x400000) != 0
}

pub fn protected(path: &Path) -> bool {
    let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
    if path.components().any(|c| {
        matches!(
            c.as_os_str().to_string_lossy().to_lowercase().as_str(),
            "$recycle.bin" | "system volume information" | ".git" | "$windows.~bt" | "recovery"
        )
    }) {
        return true;
    }
    if matches!(
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase()
            .as_str(),
        "pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "dumpstack.log.tmp"
    ) {
        return true;
    }
    for variable in [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ] {
        if let Some(root) = std::env::var_os(variable) {
            let root = root.to_string_lossy().replace('/', "\\").to_lowercase();
            // canonicalize on Windows introduces the verbatim prefix.
            let text = text.strip_prefix("\\\\?\\").unwrap_or(&text);
            if text == root || text.starts_with(&(root + "\\")) {
                return true;
            }
        }
    }
    false
}

fn excluded(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if matches!(name.as_str(), "$recycle.bin" | "system volume information") {
        return true;
    }
    if let Some(root) = std::env::var_os("SystemRoot") {
        let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
        let text = text.strip_prefix("\\\\?\\").unwrap_or(&text);
        let root = root.to_string_lossy().replace('/', "\\").to_lowercase();
        if text == root || text.starts_with(&(root + "\\")) {
            return true;
        }
    }
    false
}

fn retains_size(heap: &BinaryHeap<Reverse<CleanupFileEntry>>, size: u64, limit: usize) -> bool {
    heap.len() < limit || heap.peek().is_some_and(|smallest| size > smallest.0.size)
}

fn retain_largest(
    heap: &mut BinaryHeap<Reverse<CleanupFileEntry>>,
    file: CleanupFileEntry,
    limit: usize,
) {
    if heap.len() == limit {
        heap.pop();
    }
    heap.push(Reverse(file));
}
pub fn start_scan(root: PathBuf) -> (Receiver<DiskScanEvent>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    std::thread::spawn(move || {
        let result = scan(&root, &worker_cancel, |p| {
            let _ = tx.send(DiskScanEvent::Progress(p));
        });
        let _ = tx.send(match result {
            Ok(r) => DiskScanEvent::Finished(r),
            Err(e) => DiskScanEvent::Failed(e),
        });
    });
    (rx, cancel)
}

pub fn scan(
    root: &Path,
    cancel: &AtomicBool,
    mut progress_callback: impl FnMut(DiskScanProgress),
) -> Result<DiskScanResult, String> {
    let meta = std::fs::symlink_metadata(root)
        .map_err(|e| format!("Cannot open {}: {e}", root.display()))?;
    if !meta.is_dir() || is_reparse(&meta) {
        return Err("Choose an ordinary folder or drive, not a link or junction.".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if excluded(&root) {
        return Err("This Windows system location is excluded from scanning.".into());
    }
    std::fs::read_dir(&root).map_err(|e| format!("Cannot read this folder: {e}"))?;
    let temp_root = std::env::temp_dir().canonicalize().ok();
    let start = Instant::now();
    let mut last = Instant::now();
    let mut p = DiskScanProgress::default();
    let mut largest = BinaryHeap::new();
    let mut temporary = BinaryHeap::new();
    let mut folders: HashMap<PathBuf, FolderUsage> = HashMap::new();
    // Hold only one directory iterator open. Recheck queued directories before descent.
    let mut stack = vec![(root.clone(), 0usize)];
    'scan: while let Some((directory, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if last.elapsed() >= Duration::from_millis(150) {
            p.current = directory.to_string_lossy().into_owned();
            progress_callback(p.clone());
            last = Instant::now();
        }
        if !std::fs::symlink_metadata(&directory)
            .is_ok_and(|meta| meta.is_dir() && !is_reparse(&meta) && !is_cloud(&meta))
        {
            p.skipped += 1;
            continue;
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                p.skipped += 1;
                continue;
            }
        };
        for item in entries {
            if cancel.load(Ordering::Relaxed) {
                break 'scan;
            }
            if last.elapsed() >= Duration::from_millis(150) {
                p.current = item.as_ref().map_or_else(
                    |_| directory.to_string_lossy().into_owned(),
                    |entry| entry.path().to_string_lossy().into_owned(),
                );
                progress_callback(p.clone());
                last = Instant::now();
                if cancel.load(Ordering::Relaxed) {
                    break 'scan;
                }
            }
            let Ok(entry) = item else {
                p.skipped += 1;
                continue;
            };
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                p.skipped += 1;
                continue;
            };
            if is_reparse(&meta) || is_cloud(&meta) || excluded(&path) {
                p.skipped += 1;
                continue;
            }
            if meta.is_dir() {
                stack.push((path, depth + 1));
                continue;
            }
            if !meta.is_file() {
                continue;
            }

            let size = meta.len();
            p.files += 1;
            p.bytes = p.bytes.saturating_add(size);
            if depth > 0 {
                let mut components = directory.strip_prefix(&root).unwrap().components();
                if let Some(component) = components.next() {
                    let folder_path = root.join(component.as_os_str());
                    let folder =
                        folders
                            .entry(folder_path.clone())
                            .or_insert_with(|| FolderUsage {
                                path: folder_path,
                                ..Default::default()
                            });
                    folder.size = folder.size.saturating_add(size);
                    folder.files += 1;
                }
            }
            let modified = meta.modified().ok();
            let temp = temp_root.as_ref().is_some_and(|t| path.starts_with(t))
                && modified
                    .and_then(|m| SystemTime::now().duration_since(m).ok())
                    .is_some_and(|age| age > Duration::from_secs(24 * 3600));
            let keep_largest = retains_size(&largest, size, LARGEST_LIMIT);
            let keep_temporary = temp && retains_size(&temporary, size, TEMP_LIMIT);
            if !keep_largest && !keep_temporary {
                continue;
            }
            let identity = file_snapshot(&path).ok().and_then(|(snapshot, identity)| {
                if snapshot.is_file()
                    && !is_reparse(&snapshot)
                    && !is_cloud(&snapshot)
                    && snapshot.len() == size
                    && snapshot.modified().ok() == modified
                {
                    identity
                } else {
                    None
                }
            });
            let file = CleanupFileEntry {
                can_recycle: path.to_str().is_some() && !protected(&path) && identity.is_some(),
                path,
                size,
                modified,
                identity,
                temporary: temp,
            };
            if keep_temporary {
                retain_largest(&mut temporary, file.clone(), TEMP_LIMIT);
            }
            if keep_largest {
                retain_largest(&mut largest, file, LARGEST_LIMIT);
            }
        }
    }
    let mut largest: Vec<_> = largest.into_iter().map(|r| r.0).collect();
    largest.sort_unstable_by(|a, b| b.size.cmp(&a.size));
    let mut temporary: Vec<_> = temporary.into_iter().map(|r| r.0).collect();
    temporary.sort_unstable_by(|a, b| b.size.cmp(&a.size));
    let mut folders: Vec<_> = folders.into_values().collect();
    folders.sort_unstable_by(|a, b| b.size.cmp(&a.size));
    Ok(DiskScanResult {
        root,
        largest,
        temporary,
        folders,
        progress: p,
        cancelled: cancel.load(Ordering::Relaxed),
        elapsed_seconds: start.elapsed().as_secs_f64(),
    })
}

pub fn export_report(result: &DiskScanResult, destination: &Path) -> Result<(), String> {
    let file_json = |f: &CleanupFileEntry| serde_json::json!({"path": f.path.to_string_lossy(), "bytes": f.size, "temporary": f.temporary, "can_recycle": f.can_recycle});
    let report = serde_json::json!({
        "root": result.root.to_string_lossy(), "files_scanned": result.progress.files, "logical_bytes": result.progress.bytes,
        "skipped_entries": result.progress.skipped, "cancelled": result.cancelled, "seconds": result.elapsed_seconds,
        "notes": "Logical sizes; protected, inaccessible, cloud and linked entries may be excluded. Largest list capped at 3000 and old temporary files at 10000. Paths are display strings: invalid Unicode is replaced, and such files cannot be recycled in this app. No files deleted by this report.",
        "largest_files": result.largest.iter().map(file_json).collect::<Vec<_>>(),
        "temporary_files": result.temporary.iter().map(file_json).collect::<Vec<_>>(),
        "folders": result.folders.iter().map(|f| serde_json::json!({"path":f.path.to_string_lossy(),"bytes":f.size,"files":f.files})).collect::<Vec<_>>()
    });
    // A new report must never overwrite existing user data (including scan candidates).
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|e| e.to_string())?;
    file.write_all(
        serde_json::to_string_pretty(&report)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
    .map_err(|e| e.to_string())
}
pub fn validate(root: &Path, entry: &CleanupFileEntry) -> Result<PathBuf, String> {
    if entry.path.to_str().is_none() {
        return Err(
            "This filename cannot be displayed faithfully for review. Manage it in Explorer."
                .into(),
        );
    }
    if !entry.can_recycle || protected(&entry.path) {
        return Err("Protected location: use Windows or the application's own uninstaller.".into());
    }
    let root = root
        .canonicalize()
        .map_err(|e| format!("Scan folder unavailable: {e}"))?;
    let original = &entry.path;
    let resolved = original
        .canonicalize()
        .map_err(|e| format!("File unavailable: {e}"))?;
    {
        use std::path::{Component, Prefix};
        if !matches!(resolved.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_) | Prefix::Disk(_)))
        {
            return Err("Only files on local drives can be recycled here.".into());
        }
    }
    if resolved == root || !resolved.starts_with(&root) || resolved != *original {
        return Err("File location changed or is outside the scanned folder. Scan again.".into());
    }
    for ancestor in original.ancestors() {
        let meta = std::fs::symlink_metadata(ancestor).map_err(|e| e.to_string())?;
        if is_reparse(&meta) || is_cloud(&meta) {
            return Err("Links, junctions and cloud placeholders cannot be recycled here.".into());
        }
    }
    let (meta, identity) = file_snapshot(original)?;
    if !meta.is_file()
        || is_reparse(&meta)
        || is_cloud(&meta)
        || meta.len() != entry.size
        || meta.modified().ok() != entry.modified
        || identity != entry.identity
        || identity.is_none()
    {
        return Err("File changed since scanning. Scan again before recycling.".into());
    }
    Ok(resolved)
}

pub fn recycle_files(root: &Path, entries: &[CleanupFileEntry]) -> RecycleReport {
    let mut report = RecycleReport::default();
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        if !seen.insert(entry.path.clone()) {
            continue;
        }
        match validate(root, entry).and_then(|path| recycle_one(&path, root, entry)) {
            Ok(()) => {
                if entry.path.exists() {
                    report.failures.push((
                        entry.path.clone(),
                        "Windows did not remove the original file.".into(),
                    ));
                } else {
                    report.succeeded.push(entry.path.clone());
                    report.bytes = report.bytes.saturating_add(entry.size);
                }
            }
            Err(e) => report.failures.push((entry.path.clone(), e)),
        }
    }
    report
}

fn recycle_one(path: &Path, root: &Path, entry: &CleanupFileEntry) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::{System::Com::*, UI::Shell::*},
        core::PCWSTR,
    };
    // Each worker owns its COM apartment. RECYCLEONDELETE explicitly requests recycling;
    // there is no permanent-delete fallback in this application.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe {
                    CoUninitialize();
                }
            }
        }
        let _apartment = Apartment;
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| e.to_string())?;
        operation
            .SetOperationFlags(
                FOF_NO_UI
                    | FOF_WANTNUKEWARNING
                    | FOFX_RECYCLEONDELETE
                    | FOFX_ADDUNDORECORD
                    | FOFX_EARLYFAILURE
                    | FOF_NO_CONNECTED_ELEMENTS,
            )
            .map_err(|e| e.to_string())?;
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        if wide.starts_with(&[92, 92, 63, 92]) {
            wide.drain(..4);
        }
        wide.push(0);
        let item: IShellItem =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(|e| e.to_string())?;
        recycle_sink::check_shell_path(&item, path).map_err(|e| e.to_string())?;
        let outcome = std::sync::Arc::new(std::sync::Mutex::new(None));
        let sink: IFileOperationProgressSink = recycle_sink::RecycleSink {
            root: root.to_path_buf(),
            entry: entry.clone(),
            outcome: outcome.clone(),
        }
        .into();
        operation
            .DeleteItem(&item, &sink)
            .map_err(|e| e.to_string())?;
        operation.PerformOperations().map_err(|e| e.to_string())?;
        if operation
            .GetAnyOperationsAborted()
            .map_err(|e| e.to_string())?
            .as_bool()
        {
            return Err("Windows cancelled recycling. The file may be in use or recycling may be unavailable.".into());
        }
        outcome
            .lock()
            .map_err(|_| "Cannot read recycling result.")?
            .take()
            .ok_or("Windows did not confirm that the file reached the Recycle Bin.")??;
    }
    Ok(())
}

mod recycle_sink {
    use super::*;
    use std::{
        os::windows::ffi::OsStringExt,
        sync::{Arc, Mutex},
    };
    use windows::{
        Win32::{Foundation::E_ABORT, System::Com::CoTaskMemFree, UI::Shell::*},
        core::{Error, HRESULT, PCWSTR, Ref, Result as WResult, implement},
    };

    pub(super) fn shell_path(item: &IShellItem) -> WResult<PathBuf> {
        let raw = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH)? };
        let path = PathBuf::from(std::ffi::OsString::from_wide(unsafe { raw.as_wide() }));
        unsafe {
            CoTaskMemFree(Some(raw.0.cast()));
        }
        Ok(path)
    }

    pub fn check_shell_path(item: &IShellItem, expected: &Path) -> WResult<()> {
        let path = shell_path(item)?;
        if path.canonicalize().ok().as_deref() != Some(expected) {
            return Err(Error::new(
                E_ABORT,
                "Windows resolved a different file path. Scan again.",
            ));
        }
        Ok(())
    }

    #[implement(IFileOperationProgressSink)]
    pub struct RecycleSink {
        pub root: PathBuf,
        pub entry: CleanupFileEntry,
        pub outcome: Arc<Mutex<Option<Result<(), String>>>>,
    }
    impl IFileOperationProgressSink_Impl for RecycleSink_Impl {
        fn PreDeleteItem(&self, flags: u32, item: Ref<IShellItem>) -> WResult<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                return Err(Error::new(
                    E_ABORT,
                    "Windows is not attempting to recycle this file.",
                ));
            }
            // Recheck immediately before Shell acts. This narrows, but cannot eliminate,
            // the race between pathname validation and the Shell's filesystem operation.
            let expected = validate(&self.root, &self.entry).map_err(|e| Error::new(E_ABORT, e))?;
            check_shell_path(item.ok()?, &expected)
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            result: HRESULT,
            recycled: Ref<IShellItem>,
        ) -> WResult<()> {
            let result = result.ok().map_err(|e| e.to_string()).and_then(|_| {
                if recycled.is_null() { Err("Windows did not return a Recycle Bin item; recycling could not be confirmed.".into()) }
                else { Ok(()) }
            });
            *self
                .outcome
                .lock()
                .map_err(|_| Error::from_hresult(E_ABORT))? = Some(result);
            Ok(())
        }
        fn StartOperations(&self) -> WResult<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> WResult<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WResult<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> WResult<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> WResult<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> WResult<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> WResult<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> WResult<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WResult<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> WResult<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> WResult<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> WResult<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> WResult<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> WResult<()> {
            Ok(())
        }
    }
}

pub fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("This path is no longer available.".into());
    }
    // Explorer's select syntax is a single argument; never pass paths through a shell.
    let mut argument = std::ffi::OsString::from("/select,");
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        let wide = if wide.starts_with(&[92, 92, 63, 92]) {
            &wide[4..]
        } else {
            &wide
        };
        argument.push(std::ffi::OsString::from_wide(wide));
    }
    std::process::Command::new(crate::windows_explorer_exe()?)
        .arg(argument)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn open_recycle_bin() -> Result<(), String> {
    std::process::Command::new(crate::windows_explorer_exe()?)
        .arg("shell:RecycleBinFolder")
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn sta_path_dialog(
    create: impl FnOnce() -> windows::core::Result<windows::Win32::UI::Shell::IFileDialog>
    + Send
    + 'static,
) -> Result<Option<PathBuf>, String> {
    use windows::Win32::{
        Foundation::ERROR_CANCELLED,
        System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE},
    };

    std::thread::spawn(move || {
        let _apartment = crate::com::ComApartment::initialize(
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
        )?;
        let dialog = create()?;
        match unsafe { dialog.Show(None) } {
            Ok(()) => recycle_sink::shell_path(&unsafe { dialog.GetResult()? }).map(Some),
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
            Err(error) => Err(error),
        }
    })
    .join()
    .map_err(|_| "The file dialog stopped unexpectedly.".to_string())?
    .map_err(|error| error.to_string())
}

pub fn pick_scan_folder() -> Result<Option<PathBuf>, String> {
    use windows::Win32::{System::Com::*, UI::Shell::*};

    sta_path_dialog(|| unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
        )?;
        Ok(dialog.into())
    })
}

pub fn export_report_dialog(result: &DiskScanResult) -> Result<Option<PathBuf>, String> {
    use windows::{
        Win32::{
            System::Com::*,
            UI::Shell::{Common::COMDLG_FILTERSPEC, *},
        },
        core::w,
    };

    let path = sta_path_dialog(|| unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            (dialog.GetOptions()? & !FOS_OVERWRITEPROMPT) | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
        )?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: w!("JSON Report (*.json)"),
            pszSpec: w!("*.json"),
        }])?;
        dialog.SetFileName(w!("winpanel-disk-report.json"))?;
        dialog.SetDefaultExtension(w!("json"))?;
        Ok(dialog.into())
    })?;
    if let Some(path) = &path {
        export_report(result, path)?;
    }
    Ok(path)
}

pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    use windows::{
        Win32::{
            Foundation::{ERROR_SUCCESS, GlobalFree, HANDLE, SetLastError},
            System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT},
            UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
        },
        core::{Error, PCWSTR, w},
    };

    if text.contains('\0') {
        return Err("Clipboard text cannot contain a NUL character.".into());
    }
    let wide = crate::wide(text);
    unsafe {
        // EmptyClipboard needs a real owner for the subsequent SetClipboardData call.
        let owner = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
        .map_err(|error| error.to_string())?;
        let result = (|| -> windows::core::Result<()> {
            let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(wide.as_slice()))?;
            let result = (|| {
                let buffer = GlobalLock(memory).cast::<u16>();
                if buffer.is_null() {
                    return Err(Error::from_thread());
                }
                std::ptr::copy_nonoverlapping(wide.as_ptr(), buffer, wide.len());
                // Win32 returns zero with no error when the last lock is released.
                SetLastError(ERROR_SUCCESS);
                if let Err(error) = GlobalUnlock(memory)
                    && error.code() != ERROR_SUCCESS.to_hresult()
                {
                    return Err(error);
                }
                OpenClipboard(Some(owner))?;
                let result = EmptyClipboard().and_then(|()| {
                    SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(memory.0)))
                });
                let _ = CloseClipboard();
                result.map(|_| ())
            })();
            if result.is_err() {
                let _ = GlobalFree(Some(memory));
            }
            result
        })();
        let _ = DestroyWindow(owner);
        result.map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let id = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "winpanel-disk-cleanup-test-{}-{id}",
                std::process::id()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            // Only disposable files created by this test; never follow external links.
            if self.0.parent() == Some(std::env::temp_dir().as_path())
                && self
                    .0
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("winpanel-disk-cleanup-test-")
            {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn scan_accounts_for_nested_files_old_temp_and_cancellation() {
        let f = Fixture::new();
        std::fs::create_dir(f.0.join("nested")).unwrap();
        std::fs::write(f.0.join("a.txt"), [1u8; 80]).unwrap();
        let old = f.0.join("nested/old.tmp");
        std::fs::write(&old, [2u8; 200]).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(172800))
            .unwrap();
        let result = scan(&f.0, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!((result.progress.files, result.progress.bytes), (2, 280));
        assert_eq!(result.largest[0].size, 200);
        assert_eq!(result.folders[0].size, 200);
        assert_eq!(result.temporary.len(), 1);
        assert!(!result.cancelled);
        let cancelled = scan(&f.0, &AtomicBool::new(true), |_| {}).unwrap();
        assert!(cancelled.cancelled);
        assert_eq!(cancelled.progress.files, 0);
        let output = f.0.join("report.json");
        export_report(&result, &output).unwrap();
        assert!(export_report(&result, &output).is_err());
    }

    #[test]
    fn cleanup_rejects_changed_outside_and_protected_files() {
        let f = Fixture::new();
        let other = Fixture::new();
        std::fs::write(f.0.join("keep.txt"), "before").unwrap();
        let result = scan(&f.0, &AtomicBool::new(false), |_| {}).unwrap();
        let file = &result.largest[0];
        assert!(validate(&f.0, file).is_ok());
        assert!(validate(&other.0, file).is_err());
        std::fs::write(&file.path, "changed after scan").unwrap();
        let report = recycle_files(&f.0, std::slice::from_ref(file));
        assert!(report.succeeded.is_empty());
        assert_eq!(report.failures.len(), 1);
        assert!(file.path.exists());
        assert!(protected(&PathBuf::from("C:\\pagefile.sys")));
        assert!(protected(&PathBuf::from(
            "D:\\project\\.git\\objects\\file"
        )));
    }

    #[test]
    fn cleanup_rejects_replacement_with_the_same_size_and_timestamp() {
        let f = Fixture::new();
        let path = f.0.join("reviewed.txt");
        std::fs::write(&path, "original").unwrap();
        let result = scan(&f.0, &AtomicBool::new(false), |_| {}).unwrap();
        let entry = &result.largest[0];
        // Keep the old file alive so Windows cannot reuse its file identity.
        std::fs::rename(&path, f.0.join("original-kept.txt")).unwrap();
        std::fs::write(&path, "replaced").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(entry.modified.unwrap())
            .unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), entry.size);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().ok(),
            entry.modified
        );
        assert!(validate(&result.root, entry).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "replaced");
    }
}
