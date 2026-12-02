use crate::{com::ComApartment, elevated_client::execute_admin_command, reg::Key};
use core_model::{rpc::AdminCommand, streamline::*};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        System::{Com::*, Registry::*, TaskScheduler::*, Variant::VARIANT},
        UI::Shell::{Common::COMDLG_FILTERSPEC, *},
    },
    core::{BSTR, HSTRING, w},
};

use BaselineValue as Value;
use StreamlineTweakId as Id;
use TweakLiveStatus as Status;

#[derive(Clone, Copy)]
enum Target {
    Registry(HKEY, &'static str, &'static str, u32),
    Service(&'static str, u32),
    Task(&'static str),
}

fn target(id: Id) -> Target {
    use Id::*;
    const CONTENT: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
    let (root, path, name, value) = match id {
        AdvertisingId => (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
            "Enabled",
            0,
        ),
        TailoredExperiences => (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Privacy",
            "TailoredExperiencesWithDiagnosticDataEnabled",
            0,
        ),
        StartRecommendations => (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            "Start_IrisRecommendations",
            0,
        ),
        FeedbackFrequencyNever => (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Siuf\Rules",
            "NumberOfSIUFInPeriod",
            0,
        ),
        LockScreenFunFacts => (
            HKEY_CURRENT_USER,
            CONTENT,
            "SubscribedContent-338387Enabled",
            0,
        ),
        SettingsSuggestedContent => (
            HKEY_CURRENT_USER,
            CONTENT,
            "SubscribedContent-338393Enabled",
            0,
        ),
        WelcomeExperienceTips => (
            HKEY_CURRENT_USER,
            CONTENT,
            "SubscribedContent-310093Enabled",
            0,
        ),
        WebsiteLanguageOptOut => (
            HKEY_CURRENT_USER,
            r"Control Panel\International\User Profile",
            "HttpAcceptLanguageOptOut",
            1,
        ),
        DiagnosticDataRequired => (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            "AllowTelemetry",
            1,
        ),
        SearchHighlights => (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Policies\Microsoft\Windows\Windows Search",
            "EnableDynamicContentInWSB",
            0,
        ),
        WidgetsPolicy => (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Policies\Microsoft\Dsh",
            "AllowNewsAndInterests",
            0,
        ),
        CeipConsolidatorTask => return Target::Task("Consolidator"),
        CeipUsbTask => return Target::Task("UsbCeip"),
        DisablePrintSpooler => return Target::Service("Spooler", 4),
        DisableWmpNetworkSharing => return Target::Service("WMPNetworkSvc", 4),
        ManualOfflineMaps => return Target::Service("MapsBroker", 3),
        DisableRetailDemo => return Target::Service("RetailDemo", 4),
        DisableFaxService => return Target::Service("Fax", 4),
    };
    Target::Registry(root, path, name, value)
}

fn is_home() -> Result<bool, String> {
    let key = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        KEY_QUERY_VALUE | KEY_WOW64_64KEY,
    )?;
    let edition = key
        .string("EditionID")
        .ok_or("Could not read Windows EditionID")?;
    Ok(edition.to_ascii_lowercase().starts_with("core"))
}

fn read_value(id: Id) -> Result<Option<Value>, String> {
    match target(id) {
        Target::Registry(root, path, name, _) => {
            let view = if root == HKEY_LOCAL_MACHINE {
                KEY_WOW64_64KEY
            } else {
                REG_SAM_FLAGS(0)
            };
            let Some(key) = Key::open_optional(root, path, KEY_QUERY_VALUE | view)? else {
                return Ok(Some(Value::RegAbsent));
            };
            let value = match key.read_value(name, RRF_RT_REG_DWORD) {
                Ok(bytes) => Value::RegDword(u32::from_le_bytes(
                    bytes
                        .try_into()
                        .map_err(|_| format!("{name} has an invalid DWORD size"))?,
                )),
                Err(ERROR_FILE_NOT_FOUND) => Value::RegAbsent,
                Err(error) => return Err(format!("{name}: {}", error.to_hresult().message())),
            };
            Ok(Some(value))
        }
        Target::Service(name, _) => {
            crate::services::query_start_type(name).map(|value| value.map(Value::ServiceStartType))
        }
        Target::Task(name) => read_task(name),
    }
}

fn read_task(name: &str) -> Result<Option<Value>, String> {
    let read = || -> windows::core::Result<Option<Value>> {
        let _apartment = ComApartment::enter()?;
        unsafe {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty)?;
            let task = service
                .GetFolder(&BSTR::from(
                    r"\Microsoft\Windows\Customer Experience Improvement Program",
                ))
                .and_then(|folder| folder.GetTask(&BSTR::from(name)));
            match task {
                Ok(task) => Ok(Some(Value::TaskEnabled(task.Enabled()?.0 != 0))),
                Err(error)
                    if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND]
                        .iter()
                        .any(|code| error.code() == code.to_hresult()) =>
                {
                    Ok(None)
                }
                Err(error) => Err(error),
            }
        }
    };
    read().map_err(|error| error.to_string())
}

fn desired(id: Id) -> Value {
    match target(id) {
        Target::Registry(_, _, _, value) => Value::RegDword(value),
        Target::Task(_) => Value::TaskEnabled(false),
        Target::Service(_, start) => Value::ServiceStartType(start),
    }
}

fn streamlined(id: Id, value: &Value) -> bool {
    *value == desired(id)
        || matches!(
            (id, value),
            (Id::DiagnosticDataRequired, Value::RegDword(0))
                | (Id::ManualOfflineMaps, Value::ServiceStartType(4))
        )
}

fn label(value: &Value) -> String {
    match value {
        Value::RegAbsent => "Windows default (unset)".into(),
        Value::RegDword(value) => format!("Registry DWORD: {value}"),
        Value::TaskEnabled(true) => "Enabled".into(),
        Value::TaskEnabled(false) => "Disabled".into(),
        Value::ServiceStartType(0) => "Boot".into(),
        Value::ServiceStartType(1) => "System".into(),
        Value::ServiceStartType(2) => "Automatic".into(),
        Value::ServiceStartType(3) => "Manual".into(),
        Value::ServiceStartType(4) => "Disabled".into(),
        Value::ServiceStartType(value) => format!("Service start type: {value}"),
    }
}

pub(crate) fn overview() -> Result<StreamlineOverview, String> {
    let is_home = is_home()?;
    let store = StreamlineBaselineStore::load_or_default(&StreamlineBaselineStore::default_path());
    let items: Vec<_> = catalog()
        .into_iter()
        .map(|entry| {
            let baseline = store.records.get(&entry.id).cloned();
            let (status, current_value_label) = if is_home && entry.pro_plus_only {
                (
                    Status::NotSupportedOnEdition,
                    "Requires Windows 11 Pro or Enterprise".into(),
                )
            } else {
                match read_value(entry.id) {
                    Ok(Some(value)) => {
                        let status = if streamlined(entry.id, &value) {
                            Status::Streamlined
                        } else if baseline.is_some() {
                            Status::ResetByWindows
                        } else {
                            Status::DefaultOrUnchanged
                        };
                        (status, label(&value))
                    }
                    Ok(None) => (Status::NotPresent, "Not present".into()),
                    Err(error) => (Status::Unavailable, error),
                }
            };
            StreamlineItemState {
                id: entry.id,
                status,
                current_value_label,
                baseline,
            }
        })
        .collect();
    let reset_by_windows_count = items
        .iter()
        .filter(|item| item.status == Status::ResetByWindows)
        .count();
    let mut consumer_apps: Vec<_> = curated_consumer_apps()
        .into_iter()
        .map(|app| ConsumerAppStatus {
            family_name: app.family_name.into(),
            display_name: app.display_name.into(),
            warning: app.warning.into(),
            store_url: app.store_url.into(),
            installed: false,
            full_name: None,
        })
        .collect();
    crate::apps::with_package_manager(|manager| {
        let packages = manager
            .FindPackagesByUserSecurityId(&HSTRING::new())?
            .First()?;
        while packages.HasCurrent()? {
            let package = packages.Current()?;
            let id = package.Id()?;
            let family = id.FamilyName()?.to_string_lossy();
            if let Some(app) = consumer_apps
                .iter_mut()
                .find(|app| app.family_name.eq_ignore_ascii_case(&family))
            {
                app.installed = true;
                app.full_name = Some(id.FullName()?.to_string_lossy());
            }
            packages.MoveNext()?;
        }
        Ok(())
    })
    .map_err(|error| format!("Could not inspect current-user packages: {error}"))?;
    Ok(StreamlineOverview {
        is_home,
        items,
        consumer_apps,
        reset_by_windows_count,
        active_changes_count: store.records.len(),
    })
}

fn write_user(id: Id, value: &Value) -> Result<(), String> {
    let Target::Registry(HKEY_CURRENT_USER, path, name, _) = target(id) else {
        return Err("Expected a current-user registry tweak".into());
    };
    match value {
        Value::RegDword(value) => Key::create(HKEY_CURRENT_USER, path)?.set_dword(name, *value),
        Value::RegAbsent => {
            if let Some(key) = Key::open_optional(HKEY_CURRENT_USER, path, KEY_SET_VALUE)? {
                key.delete_value_if_present(name)?;
            }
            Ok(())
        }
        _ => Err("Baseline value does not match the registry target".into()),
    }
}

// Lock the stable sidecar so replacing the baseline file never drops the lock.
fn lock_baseline(path: &Path) -> Result<File, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Creating baseline directory: {error}"))?;
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(|error| format!("Opening baseline lock: {error}"))?;
    lock.lock()
        .map_err(|error| format!("Locking baseline store: {error}"))?;
    Ok(lock)
}

fn load_baseline_for_edit(path: &Path) -> Result<StreamlineBaselineStore, String> {
    match std::fs::read(path) {
        Ok(data) => serde_json::from_slice(&data)
            .map_err(|error| format!("Reading Streamline baseline: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(StreamlineBaselineStore::default())
        }
        Err(error) => Err(format!("Reading Streamline baseline: {error}")),
    }
}

fn save_baseline(path: &Path, store: &StreamlineBaselineStore) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(store).map_err(|error| error.to_string())?;
    let temp = path.with_extension("json.tmp");
    let write = || -> std::io::Result<()> {
        let mut file = File::create(&temp)?;
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    };
    write().map_err(|error| format!("Saving Streamline baseline: {error}"))
}

pub(crate) fn apply(tweaks: &[Id], create_restore_point: bool) -> Result<String, String> {
    let is_home = is_home()?;
    let path = StreamlineBaselineStore::default_path();
    let _lock = lock_baseline(&path)?;
    let mut store = load_baseline_for_edit(&path)?;
    let ids: BTreeSet<_> = tweaks.iter().copied().collect();
    let mut skipped = tweaks.len() - ids.len();
    let mut edition_skipped = 0;
    let mut notes = Vec::new();
    let mut admin = Vec::new();
    let mut user = Vec::new();
    let mut captured = BTreeSet::new();
    let applied_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for id in ids {
        let entry = catalog_entry(id);
        if is_home && entry.pro_plus_only {
            edition_skipped += 1;
            continue;
        }
        let original = match read_value(id) {
            Ok(Some(Value::ServiceStartType(start))) if !matches!(start, 2..=4) => {
                skipped += 1;
                notes.push(format!("{}: Windows reported service start type {start}, which the helper cannot restore.", entry.title));
                continue;
            }
            Ok(Some(value)) if !streamlined(id, &value) => value,
            Ok(_) => {
                skipped += 1;
                continue;
            }
            Err(error) => {
                skipped += 1;
                notes.push(format!("{}: {error}", entry.title));
                continue;
            }
        };
        if let std::collections::btree_map::Entry::Vacant(slot) = store.records.entry(id) {
            slot.insert(StreamlineBaselineRecord {
                tweak_id: id,
                applied_unix,
                original_label: label(&original),
                original,
                applied_label: label(&desired(id)),
            });
            captured.insert(id);
        }
        if entry.requires_admin {
            admin.push(id);
        } else {
            user.push(id);
        }
    }
    if admin.is_empty() && user.is_empty() {
        notes.insert(0, format!("No actionable tweaks. Skipped {skipped} duplicate, already streamlined, missing, or unreadable selections. Skipped {edition_skipped} on Windows 11 Home."));
        return Ok(notes.join("\n"));
    }
    if create_restore_point {
        let restore = execute_admin_command(AdminCommand::CreateSystemRestorePoint {
            description: "WinPanel Streamline".into(),
        })?;
        notes.push(if restore.ok {
            restore.message
        } else {
            format!("Restore point warning: {}", restore.message)
        });
    }
    // Persist the originals before mutating Windows, then prune known failures.
    if !captured.is_empty() {
        save_baseline(&path, &store)?;
    }
    let mut applied = Vec::new();
    let mut failed = 0;
    let mut skipped_admin = 0;
    if !admin.is_empty() {
        let result = execute_admin_command(AdminCommand::StreamlineApplyBatch {
            tweaks: admin.clone(),
        });
        if matches!(&result, Err(error) if error == crate::elevated_client::APPROVAL_DECLINED) {
            store.records.retain(|id, _| !captured.contains(id));
            if !captured.is_empty() {
                save_baseline(&path, &store)?;
            }
            notes.push(result.unwrap_err());
            return Err(notes.join("\n"));
        }
        let responded = result.is_ok();
        notes.push(match result {
            Ok(response) => response.message,
            Err(error) => error,
        });
        for id in admin {
            match read_value(id) {
                Ok(Some(value)) if streamlined(id, &value) => applied.push(id),
                Ok(_) => {
                    skipped_admin += 1;
                    // A lost response can leave the helper running. Keep its undo data.
                    if responded && captured.contains(&id) {
                        store.records.remove(&id);
                    }
                }
                Err(error) => {
                    failed += 1;
                    notes.push(format!(
                        "Could not verify {}: {error}",
                        catalog_entry(id).title
                    ));
                }
            }
        }
    }
    for id in user {
        match write_user(id, &desired(id)) {
            Ok(()) => applied.push(id),
            Err(error) => {
                failed += 1;
                notes.push(format!("{}: {error}", catalog_entry(id).title));
                if captured.contains(&id) {
                    store.records.remove(&id);
                }
            }
        }
    }
    if !captured.is_empty() {
        save_baseline(&path, &store)?;
    }
    notes.insert(0, format!("Applied {}. Skipped {skipped}. Skipped {edition_skipped} on Windows 11 Home. Failed or unverified {failed}. Elevated tweaks without a verified change: {skipped_admin}.", applied.len()));
    if applied.iter().any(|id| catalog_entry(*id).requires_restart) {
        notes.push("Restart Windows to complete some changes.".into());
    } else if applied.iter().any(|id| catalog_entry(*id).requires_signout) {
        notes.push("Sign out and back in to complete some changes.".into());
    }
    Ok(notes.join("\n"))
}

pub(crate) fn revert(tweaks: &[Id]) -> Result<String, String> {
    let path = StreamlineBaselineStore::default_path();
    let _lock = lock_baseline(&path)?;
    let mut store = load_baseline_for_edit(&path)?;
    let ids: BTreeSet<_> = tweaks.iter().copied().collect();
    let (mut skipped, mut done, mut failed) = (tweaks.len() - ids.len(), 0, 0);
    let (mut admin, mut user, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    for id in ids {
        let Some(record) = store.records.get(&id) else {
            skipped += 1;
            continue;
        };
        let item = StreamlineRevertItem {
            tweak_id: id,
            original: record.original.clone(),
        };
        if catalog_entry(id).requires_admin {
            admin.push(item);
        } else {
            user.push(item);
        }
    }
    if !admin.is_empty() {
        let result = execute_admin_command(AdminCommand::StreamlineRevertBatch {
            items: admin.clone(),
        });
        if matches!(&result, Err(error) if error == crate::elevated_client::APPROVAL_DECLINED) {
            return Err(result.unwrap_err());
        }
        notes.push(match result {
            Ok(response) => response.message,
            Err(error) => error,
        });
        for item in admin {
            match read_value(item.tweak_id) {
                Ok(Some(value)) if value == item.original => {
                    store.records.remove(&item.tweak_id);
                    done += 1;
                }
                Ok(_) => failed += 1,
                Err(error) => {
                    failed += 1;
                    notes.push(format!(
                        "Could not verify {}: {error}",
                        catalog_entry(item.tweak_id).title
                    ));
                }
            }
        }
    }
    for item in user {
        match write_user(item.tweak_id, &item.original) {
            Ok(()) => {
                store.records.remove(&item.tweak_id);
                done += 1;
            }
            Err(error) => {
                failed += 1;
                notes.push(format!("{}: {error}", catalog_entry(item.tweak_id).title));
            }
        }
    }
    if done != 0 {
        save_baseline(&path, &store)?;
    }
    notes.insert(0, format!("Restored {done} baselines. Skipped {skipped} duplicate selections or tweaks without a baseline. Could not confirm {failed} reverts."));
    Ok(notes.join("\n"))
}

pub(crate) fn remove_consumer_app(family_name: &str) -> Result<String, String> {
    let app = curated_consumer_apps()
        .into_iter()
        .find(|app| app.family_name.eq_ignore_ascii_case(family_name))
        .ok_or("Package family is outside the curated consumer-app list")?;
    std::thread::spawn(move || {
        let full_name = crate::apps::with_package_manager(|manager| {
            let packages = manager
                .FindPackagesByUserSecurityId(&HSTRING::new())?
                .First()?;
            while packages.HasCurrent()? {
                let package = packages.Current()?;
                let id = package.Id()?;
                if id
                    .FamilyName()?
                    .to_string_lossy()
                    .eq_ignore_ascii_case(app.family_name)
                    && !package.IsFramework()?
                {
                    return Ok(Some(id.FullName()?.to_string_lossy()));
                }
                packages.MoveNext()?;
            }
            Ok(None)
        })
        .map_err(|error| format!("Could not inspect {}: {error}", app.display_name))?;
        let Some(full_name) = full_name else {
            return Ok(format!(
                "No removable {} package is installed for the current user.",
                app.display_name
            ));
        };
        crate::apps::remove_package(&full_name)?;
        Ok(format!(
            "Removed {} for the current user.",
            app.display_name
        ))
    })
    .join()
    .map_err(|_| "Package removal thread stopped unexpectedly".to_string())?
}

pub(crate) fn export_undo_reg() -> Result<String, String> {
    let store = StreamlineBaselineStore::load_or_default(&StreamlineBaselineStore::default_path());
    let path = std::thread::spawn(|| -> windows::core::Result<Option<String>> {
        let _apartment =
            ComApartment::initialize(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)?;
        unsafe {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("Registry File (*.reg)"),
                pszSpec: w!("*.reg"),
            }])?;
            dialog.SetFileName(w!("winpanel-streamline-undo.reg"))?;
            dialog.SetDefaultExtension(w!("reg"))?;
            match dialog.Show(None) {
                Ok(()) => dialog
                    .GetResult()?
                    .GetDisplayName(SIGDN_FILESYSPATH)
                    .and_then(crate::personalize::take_com_string)
                    .map(Some),
                Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
                Err(error) => Err(error),
            }
        }
    })
    .join()
    .map_err(|_| "Registry export dialog stopped unexpectedly".to_string())?
    .map_err(|error| error.to_string())?;
    let Some(path) = path else {
        return Ok("Export cancelled.".into());
    };
    let bytes: Vec<_> = std::iter::once(0xfeff)
        .chain(store.export_undo_reg().encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&path, bytes).map_err(|error| format!("Writing {path}: {error}"))?;
    Ok(format!("Exported undo registry file to {path}"))
}
