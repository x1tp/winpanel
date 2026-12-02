use core_model::disk_cleanup::{
    CleanupFileEntry, DiskScanEvent, DiskScanProgress, DiskScanResult, RecycleReport,
    display_path as model_display_path,
};
use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf, Prefix},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
};

pub const PAGE_SIZE: usize = 60;

pub fn display_path(path: &Path) -> String {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::VerbatimUNC(..) => {
                let stripped = model_display_path(path);
                format!(r"\\{}", &stripped[4..])
            }
            // Volume GUID paths require the verbatim prefix.
            Prefix::Verbatim(_) => path.to_string_lossy().into_owned(),
            _ => model_display_path(path),
        },
        _ => model_display_path(path),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiskCleanupTab {
    #[default]
    Largest,
    Folders,
    Temporary,
}

pub struct ActiveDiskScan {
    pub rx: Receiver<DiskScanEvent>,
    pub cancel: Arc<AtomicBool>,
    pub root: PathBuf,
    pub progress: DiskScanProgress,
}

pub struct DiskCleanupState {
    pub target: String,
    pub tab: DiskCleanupTab,
    pub filter: String,
    pub visible_limit: usize,
    pub active_scan: Option<ActiveDiskScan>,
    pub result: Option<DiskScanResult>,
    pub selected: BTreeSet<PathBuf>,
    pub review_open: bool,
    pub recycling: bool,
    pub last_report: Option<RecycleReport>,
    pub notice: Option<(bool, String)>,
    pub dialog_open: bool,
}

impl Default for DiskCleanupState {
    fn default() -> Self {
        Self {
            target: String::new(),
            tab: DiskCleanupTab::default(),
            filter: String::new(),
            visible_limit: PAGE_SIZE,
            active_scan: None,
            result: None,
            selected: BTreeSet::new(),
            review_open: false,
            recycling: false,
            last_report: None,
            notice: None,
            dialog_open: false,
        }
    }
}

impl DiskCleanupState {
    pub fn can_select(&self) -> bool {
        self.active_scan.is_none() && !self.review_open && !self.recycling
    }

    pub fn can_start_scan(&self) -> bool {
        !self.recycling && !self.dialog_open
    }

    pub fn start_scan(&mut self, root: Option<PathBuf>) {
        if !self.can_start_scan() {
            return;
        }
        let root = root.unwrap_or_else(|| PathBuf::from(self.target.trim()));
        if !root.is_absolute() {
            self.notice = Some((true, "Enter an absolute drive or folder path.".into()));
            return;
        }
        self.cancel_scan();
        self.target = display_path(&root);
        self.review_open = false;
        self.notice = None;
        let (rx, cancel) = win_api::disk_cleanup::start_scan(root.clone());
        self.active_scan = Some(ActiveDiskScan {
            rx,
            cancel,
            root,
            progress: DiskScanProgress::default(),
        });
    }

    pub fn cancel_scan(&self) {
        if let Some(active) = &self.active_scan {
            active.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn poll_scan(&mut self) {
        let Some(active) = &mut self.active_scan else {
            return;
        };
        let error = loop {
            match active.rx.try_recv() {
                Ok(DiskScanEvent::Progress(progress)) => active.progress = progress,
                Ok(DiskScanEvent::Finished(result)) => {
                    self.active_scan = None;
                    self.target = display_path(&result.root);
                    self.result = Some(result);
                    self.selected.clear();
                    self.review_open = false;
                    self.last_report = None;
                    self.visible_limit = PAGE_SIZE;
                    return;
                }
                Ok(DiskScanEvent::Failed(error)) => break error,
                Err(TryRecvError::Disconnected) => {
                    break "The disk scan worker stopped unexpectedly.".into();
                }
                Err(TryRecvError::Empty) => return,
            }
        };
        self.active_scan = None;
        self.notice = Some((true, error));
    }

    fn recyclable_entry(&self, path: &Path) -> Option<&CleanupFileEntry> {
        let result = self.result.as_ref()?;
        result
            .largest
            .iter()
            .chain(&result.temporary)
            .find(|entry| entry.can_recycle && entry.path == path)
    }

    pub fn toggle_selection(&mut self, path: PathBuf) {
        if self.can_select()
            && self.recyclable_entry(&path).is_some()
            && !self.selected.remove(&path)
        {
            self.selected.insert(path);
        }
    }

    pub fn selected_entries(&self) -> impl Iterator<Item = &CleanupFileEntry> {
        let mut included = BTreeSet::new();
        self.result
            .iter()
            .flat_map(|result| result.largest.iter().chain(&result.temporary))
            .filter(move |entry| {
                entry.can_recycle
                    && self.selected.contains(&entry.path)
                    && included.insert(&entry.path)
            })
    }

    pub fn selected_bytes(&self) -> u64 {
        self.selected_entries()
            .fold(0, |total, entry| total.saturating_add(entry.size))
    }

    pub fn apply_report(&mut self, report: RecycleReport) {
        let succeeded: BTreeSet<_> = report.succeeded.iter().collect();
        self.selected.retain(|path| !succeeded.contains(path));
        if let Some(result) = &mut self.result {
            result
                .largest
                .retain(|entry| !succeeded.contains(&entry.path));
            result
                .temporary
                .retain(|entry| !succeeded.contains(&entry.path));
        }
        self.last_report = Some(report);
        self.review_open = false;
        self.recycling = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_cleanup_selection_skips_protected_and_updates_after_recycle() {
        let root = PathBuf::from(r"C:\example");
        let entry = |name, size, can_recycle| CleanupFileEntry {
            path: root.join(name),
            size,
            modified: None,
            identity: None,
            temporary: true,
            can_recycle,
        };
        let protected = entry("protected.tmp", 2, false);
        let moved = entry("moved.tmp", 10, true);
        let failed = entry("failed.tmp", 20, true);
        let entries = vec![protected.clone(), moved.clone(), failed.clone()];
        let mut state = DiskCleanupState {
            result: Some(DiskScanResult {
                root,
                largest: entries.clone(),
                temporary: entries,
                folders: Vec::new(),
                progress: DiskScanProgress::default(),
                cancelled: false,
                elapsed_seconds: 0.0,
            }),
            ..DiskCleanupState::default()
        };
        state.toggle_selection(protected.path.clone());
        assert!(state.selected.is_empty());
        state.toggle_selection(moved.path.clone());
        state.toggle_selection(failed.path.clone());
        assert_eq!(
            state.selected,
            BTreeSet::from([moved.path.clone(), failed.path.clone()])
        );
        assert_eq!(state.selected_bytes(), 30);

        let report = RecycleReport {
            succeeded: vec![moved.path],
            bytes: moved.size,
            failures: vec![(failed.path.clone(), "File changed".into())],
        };
        state.apply_report(report.clone());
        assert_eq!(state.selected, BTreeSet::from([failed.path.clone()]));
        assert_eq!(state.selected_bytes(), 20);
        assert_eq!(state.last_report, Some(report));
        let result = state.result.unwrap();
        assert_eq!(result.largest, vec![protected, failed]);
        assert_eq!(result.temporary, result.largest);
    }
}
