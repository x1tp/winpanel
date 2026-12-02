use crate::{com::with_instance, time_updates::automation_date};
use core_model::ScheduledTaskInfo;
use windows::{
    Win32::{
        Foundation::E_ACCESSDENIED,
        System::{TaskScheduler::*, Variant::*},
    },
    core::BSTR,
};

pub(crate) fn list_scheduled_tasks() -> Result<Vec<ScheduledTaskInfo>, String> {
    with_instance(&TaskScheduler, |service: ITaskService| unsafe {
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let root = service.GetFolder(&BSTR::from("\\"))?;
        let mut tasks = Vec::new();
        collect_tasks(&root, &mut tasks)?;
        tasks.sort_by_cached_key(|task| task.path.to_lowercase());
        Ok(tasks)
    })
}

fn index(value: i32) -> VARIANT {
    let mut index = VARIANT::default();
    index.Anonymous.Anonymous = std::mem::ManuallyDrop::new(VARIANT_0_0 {
        vt: VT_I4,
        Anonymous: VARIANT_0_0_0 { lVal: value },
        ..Default::default()
    });
    index
}

fn collect_tasks(
    folder: &ITaskFolder,
    tasks: &mut Vec<ScheduledTaskInfo>,
) -> windows::core::Result<()> {
    unsafe {
        let entries = folder.GetTasks(TASK_ENUM_HIDDEN.0)?;
        for item in 1..=entries.Count()? {
            let read = || -> windows::core::Result<ScheduledTaskInfo> {
                let task = entries.get_Item(&index(item))?;
                let path = task.Path()?.display().to_string();
                let state = match task.State()? {
                    TASK_STATE_DISABLED => "Disabled",
                    TASK_STATE_QUEUED => "Queued",
                    TASK_STATE_READY => "Ready",
                    TASK_STATE_RUNNING => "Running",
                    _ => "Unknown",
                };
                let date = |value: windows::core::Result<f64>| {
                    // Task Scheduler reports 1899 or 1999 dates for unset run times.
                    value
                        .ok()
                        .and_then(automation_date)
                        .filter(|date| !date.starts_with("1999-11-30"))
                        .unwrap_or_else(|| "Never".into())
                };
                let mut author = BSTR::new();
                let _ = task
                    .Definition()
                    .and_then(|definition| definition.RegistrationInfo())
                    .and_then(|registration| registration.Author(&mut author));
                Ok(ScheduledTaskInfo {
                    is_system: path
                        .to_ascii_lowercase()
                        .starts_with(r"\microsoft\windows\"),
                    path,
                    name: task.Name()?.display().to_string(),
                    state: state.into(),
                    enabled: task.Enabled()?.as_bool(),
                    last_run: date(task.LastRunTime()),
                    next_run: date(task.NextRunTime()),
                    author: author.display().to_string(),
                })
            };
            if let Ok(task) = read() {
                tasks.push(task);
            }
        }
        let folders = folder.GetFolders(0)?;
        for item in 1..=folders.Count()? {
            match folders
                .get_Item(&index(item))
                .and_then(|child| collect_tasks(&child, tasks))
            {
                Err(error) if error.code() == E_ACCESSDENIED => continue,
                result => result?,
            }
        }
        Ok(())
    }
}
