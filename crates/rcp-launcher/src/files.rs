use std::collections::{BinaryHeap, HashMap, HashSet};
use std::env;
use std::ffi::{OsStr, OsString, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, RwLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const NO_PARENT: u32 = u32::MAX;
const DIRECTORY: u32 = 0x10;
const REPARSE_POINT: u32 = 0x400;
const CACHE_MAGIC: &[u8; 8] = b"WPFIDX02";
const CACHE_BLOCK: usize = 128 * 1024;
const RECOVER_AFTER: Duration = Duration::from_secs(60);
const RECONCILE_AFTER: Duration = Duration::from_secs(2 * 60 * 60);
const SAVE_AFTER: Duration = Duration::from_secs(15 * 60);
const WIDE_NAME: u16 = 0x8000;

#[derive(Clone, Default)]
pub(crate) struct FileIndex(Arc<Shared>);

#[derive(Default)]
struct Shared {
    entries: RwLock<Entries>,
    phase: AtomicU8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    parent: u32,
    display: u32,
    folded: u32,
    first_child: u32,
    next_sibling: u32,
}

#[derive(Default, PartialEq, Eq)]
struct Entries {
    items: Vec<Entry>,
    display: String,
    folded: String,
    unusual_names: HashMap<u32, OsString>,
    removed: HashSet<u32>,
    live_count: usize,
}

fn segment_tier(name: &str) -> u8 {
    match name {
        "appdata"
        | "windows"
        | "winsxs"
        | "programdata"
        | "program files"
        | "program files (x86)"
        | "node_modules"
        | ".git"
        | ".cargo"
        | "target"
        | "__pycache__"
        | "$recycle.bin" => 2,
        "desktop" | "documents" | "downloads" | "pictures" | "videos" | "music" => 0,
        _ => 1,
    }
}

pub(crate) fn file_path_bias(path: &Path) -> i32 {
    let mut bias = 0;
    for segment in path.parent().into_iter().flat_map(Path::components) {
        if let std::path::Component::Normal(name) = segment {
            match segment_tier(&name.to_string_lossy().to_lowercase()) {
                2 => return -120,
                0 => bias = 60,
                _ => {}
            }
        }
    }
    bias
}

impl Entries {
    fn add(&mut self, parent: u32, name: &OsStr) -> Option<u32> {
        let name_display = name.to_string_lossy();
        let folded = if name_display.is_ascii() {
            None
        } else {
            Some(name_display.to_lowercase())
        };
        let id = u32::try_from(self.items.len())
            .ok()
            .filter(|id| *id != NO_PARENT)?;
        u32::try_from(self.display.len().checked_add(name_display.len())?).ok()?;
        let folded_name = folded.as_deref().unwrap_or(&name_display);
        u32::try_from(self.folded.len().checked_add(folded_name.len() + 1)?).ok()?;
        let next_sibling = self
            .items
            .get(parent as usize)
            .map_or(NO_PARENT, |entry| entry.first_child);
        if let Some(parent) = self.items.get_mut(parent as usize) {
            parent.first_child = id;
        }
        self.items.push(Entry {
            parent,
            display: self.display.len() as u32,
            folded: self.folded.len() as u32,
            first_child: NO_PARENT,
            next_sibling,
        });
        if name.to_str().is_none() {
            self.unusual_names.insert(id, name.to_owned());
        }
        self.display.push_str(&name_display);
        let folded_start = self.folded.len();
        self.folded.push_str(folded_name);
        if folded.is_none() {
            self.folded[folded_start..].make_ascii_lowercase();
        }
        self.folded.push('\0');
        self.live_count += 1;
        Some(id)
    }

    fn remove(&mut self, id: u32) -> bool {
        if !self.removed.insert(id) {
            return false;
        }
        let mut remaining = vec![id];
        while let Some(id) = remaining.pop() {
            self.live_count -= 1;
            let mut child = self.items[id as usize].first_child;
            while child != NO_PARENT {
                if !self.removed.contains(&child) {
                    remaining.push(child);
                }
                child = self.items[child as usize].next_sibling;
            }
        }
        true
    }

    fn child(&self, parent: u32, name: &OsStr) -> Option<u32> {
        let mut id = self.items[parent as usize].first_child;
        while id != NO_PARENT {
            if !self.removed.contains(&id) && self.original_name(id as usize) == name {
                return Some(id);
            }
            id = self.items[id as usize].next_sibling;
        }
        None
    }

    fn find_relative(&self, root: &Path, relative: &Path) -> Option<u32> {
        let mut id = self
            .items
            .iter()
            .enumerate()
            .take(26)
            .find_map(|(id, entry)| {
                (entry.parent == NO_PARENT && self.original_name(id) == root.as_os_str())
                    .then_some(id as u32)
            })?;
        for component in relative.components() {
            let std::path::Component::Normal(name) = component else {
                return None;
            };
            id = self.child(id, name)?;
        }
        Some(id)
    }

    fn is_live(&self, mut id: u32) -> bool {
        while id != NO_PARENT {
            if self.removed.contains(&id) {
                return false;
            }
            id = self.items[id as usize].parent;
        }
        true
    }

    fn folded_name(&self, id: usize) -> &str {
        let start = self.items[id].folded as usize;
        let end = self
            .items
            .get(id + 1)
            .map_or(self.folded.len(), |item| item.folded as usize);
        &self.folded[start..end - 1]
    }

    fn original_name(&self, id: usize) -> &OsStr {
        if let Some(unusual) = self.unusual_names.get(&(id as u32)) {
            return unusual;
        }
        let start = self.items[id].display as usize;
        let end = self
            .items
            .get(id + 1)
            .map_or(self.display.len(), |item| item.display as usize);
        OsStr::new(&self.display[start..end])
    }

    fn path(&self, mut id: usize) -> PathBuf {
        let mut names = Vec::new();
        loop {
            names.push(self.original_name(id));
            let parent = self.items[id].parent;
            if parent == NO_PARENT {
                break;
            }
            id = parent as usize;
        }
        names.into_iter().rev().collect()
    }

    fn path_suffix_matches(&self, mut id: usize, components: &[&str]) -> bool {
        for (index, component) in components.iter().enumerate().rev() {
            if !self.folded_name(id).contains(component) {
                return false;
            }
            let parent = self.items[id].parent;
            if parent == NO_PARENT {
                return index == 0;
            }
            id = parent as usize;
        }
        true
    }

    fn score(&self, id: usize, query: &str, components: &[&str], terms: &[&str]) -> Option<u8> {
        let name = self.folded_name(id);
        if query.contains('\\') && !components.is_empty() {
            return self.path_suffix_matches(id, components).then_some(0);
        }
        if name == query {
            Some(0)
        } else if name.starts_with(query) {
            Some(1)
        } else if name.contains(query) {
            Some(2)
        } else if terms.len() > 1 && terms.iter().all(|term| name.contains(term)) {
            Some(3)
        } else {
            None
        }
    }

    fn path_tier(&self, mut id: usize) -> u8 {
        let mut tier = 1;
        while self.items[id].parent != NO_PARENT {
            id = self.items[id].parent as usize;
            match segment_tier(self.folded_name(id)) {
                2 => return 2,
                0 => tier = 0,
                _ => {}
            }
        }
        tier
    }

    fn candidates(
        &self,
        query: &str,
        limit: usize,
        cancel: &dyn Fn() -> bool,
    ) -> Option<Vec<PathBuf>> {
        let components: Vec<_> = query.split('\\').filter(|part| !part.is_empty()).collect();
        let terms: Vec<_> = query.split_whitespace().collect();
        let mut best = BinaryHeap::new();
        let mut consider = |id| {
            if let Some(score) = self.score(id, query, &components, &terms) {
                let candidate = (score, self.path_tier(id), self.folded_name(id).len(), id);
                if (best.len() < limit || best.peek().is_some_and(|worst| &candidate < worst))
                    && (self.removed.is_empty() || self.is_live(id as u32))
                {
                    if best.len() == limit {
                        best.pop();
                    }
                    best.push(candidate);
                }
            }
        };
        let needle = if query.contains('\\') {
            components.last().copied().unwrap_or(query)
        } else {
            terms
                .iter()
                .copied()
                .max_by_key(|term| term.len())
                .unwrap_or(query)
        };
        if needle.len() >= 3 {
            // Scan bounded chunks ending at name boundaries so cancellation
            // stays responsive even when the needle has no matches.
            for (chunk_index, entries) in self.items.chunks(4096).enumerate() {
                if cancel() {
                    return None;
                }
                let start = entries[0].folded as usize;
                let end = self
                    .items
                    .get((chunk_index + 1) * 4096)
                    .map_or(self.folded.len(), |entry| entry.folded as usize);
                let mut next = 0;
                for (offset, _) in self.folded[start..end].match_indices(needle) {
                    let offset = start + offset;
                    if entries
                        .get(next)
                        .is_some_and(|entry| entry.folded as usize <= offset)
                    {
                        let id = next
                            + entries[next..]
                                .partition_point(|entry| entry.folded as usize <= offset)
                            - 1;
                        consider(chunk_index * 4096 + id);
                        next = id + 1;
                    }
                }
            }
        } else {
            for id in 0..self.items.len() {
                if id % 4096 == 0 && cancel() {
                    return None;
                }
                consider(id);
            }
        }
        Some(
            best.into_sorted_vec()
                .into_iter()
                .map(|(_, _, _, id)| self.path(id))
                .collect(),
        )
    }
}

impl FileIndex {
    pub(crate) fn start() -> Self {
        let index = Self::default();
        let shared = Arc::clone(&index.0);
        if thread::Builder::new()
            .name("WinPanel file index".into())
            .spawn(move || run_index(&shared))
            .is_err()
        {
            index.0.phase.store(3, Ordering::Relaxed);
        }
        index
    }

    #[allow(dead_code)] // Retain the synchronous search API.
    pub(crate) fn search(&self, query: &str, limit: usize) -> Vec<PathBuf> {
        self.search_cancellable(query, limit, &|| false)
            .unwrap_or_default()
    }

    pub(crate) fn search_cancellable(
        &self,
        query: &str,
        limit: usize,
        cancel: &dyn Fn() -> bool,
    ) -> Option<Vec<PathBuf>> {
        if cancel() {
            return None;
        }
        let query = query
            .trim()
            .trim_matches('"')
            .replace('/', "\\")
            .to_lowercase();
        if query.is_empty() || query.contains('\0') || limit == 0 {
            return Some(Vec::new());
        }
        let candidates = self.0.entries.read().unwrap().candidates(
            &query,
            limit.saturating_mul(3).max(24),
            cancel,
        )?;
        let mut results = Vec::new();
        for path in candidates {
            if cancel() {
                return None;
            }
            if visible_result(&path) {
                results.push(path);
                if results.len() == limit {
                    break;
                }
            }
        }
        Some(results)
    }

    pub(crate) fn status(&self) -> String {
        let count = self.0.entries.read().unwrap().live_count;
        match self.0.phase.load(Ordering::Relaxed) {
            0 => format!("Indexing files and folders… {count} found"),
            1 => format!("{count} files and folders indexed"),
            2 => format!("Refreshing {count} indexed files and folders…"),
            _ => "File indexing is unavailable".into(),
        }
    }

    pub(crate) fn is_initial_scan(&self) -> bool {
        self.0.phase.load(Ordering::Relaxed) == 0
    }
}

fn visible_result(path: &Path) -> bool {
    if fs::symlink_metadata(path).is_err() {
        return false;
    }
    // Opening with FILE_LIST_DIRECTORY checks that the current user can still
    // enumerate the parent of a name previously collected by the cache.
    path.parent().is_none_or(|parent| {
        OpenOptions::new()
            .access_mode(1)
            .custom_flags(0x0200_0000)
            .open(parent)
            .is_ok()
    })
}

fn run_index(shared: &Shared) {
    // This lowers the worker's Windows CPU, I/O, and memory scheduling priority.
    unsafe { SetThreadPriority(GetCurrentThread(), 0x0001_0000) };
    let (sender, receiver) = mpsc::sync_channel(8192);
    let missed = Arc::new(AtomicBool::new(false));
    let mut watching = HashSet::new();
    let mut roots = fixed_roots();
    add_watchers(&roots, &mut watching, &sender, &missed);
    let cache = cache_path();
    let cached = cache.as_deref().and_then(|path| read_cache(path).ok());
    let mut reconcile_at = Instant::now() + RECONCILE_AFTER;
    if let Some(cached) = cached {
        *shared.entries.write().unwrap() = cached;
        // Changes that happened while the launcher was stopped need a fresh scan.
        reconcile_at = Instant::now() + Duration::from_secs(5);
    } else {
        scan(&shared.entries, roots.clone());
        save_snapshot(shared, cache.as_deref());
    }
    shared.phase.store(1, Ordering::Relaxed);

    let mut dirty = false;
    let mut check_roots_at = Instant::now() + RECOVER_AFTER;
    let mut save_at = Instant::now() + SAVE_AFTER;
    loop {
        if let Ok(change) = receiver.recv_timeout(Duration::from_secs(1)) {
            match apply_change(&shared.entries, change) {
                Ok(changed) => dirty |= changed,
                Err(()) => missed.store(true, Ordering::Relaxed),
            }
        }
        let now = Instant::now();
        if now >= check_roots_at {
            let current = fixed_roots();
            if current != roots {
                add_watchers(&current, &mut watching, &sender, &missed);
                roots = current;
                reconcile_at = now;
            }
            check_roots_at = now + RECOVER_AFTER;
        }
        if missed.swap(false, Ordering::Relaxed) {
            reconcile_at = reconcile_at.min(now + RECOVER_AFTER);
        }
        if now >= reconcile_at {
            shared.phase.store(2, Ordering::Relaxed);
            let next = RwLock::new(Entries::default());
            scan(&next, roots.clone());
            let next = next.into_inner().unwrap();
            if *shared.entries.read().unwrap() != next {
                let previous = std::mem::replace(&mut *shared.entries.write().unwrap(), next);
                drop(previous);
                dirty = true;
            }
            shared.phase.store(1, Ordering::Relaxed);
            reconcile_at = Instant::now() + RECONCILE_AFTER;
        }
        if dirty && now >= save_at {
            save_snapshot(shared, cache.as_deref());
            dirty = false;
            save_at = Instant::now() + SAVE_AFTER;
        }
    }
}

fn save_snapshot(shared: &Shared, path: Option<&Path>) {
    if let Some(path) = path {
        let _ = write_cache(path, &shared.entries.read().unwrap());
    }
}

struct Change {
    root: Arc<PathBuf>,
    relative: PathBuf,
    added: bool,
}

fn add_watchers(
    roots: &[PathBuf],
    watching: &mut HashSet<PathBuf>,
    sender: &mpsc::SyncSender<Change>,
    missed: &Arc<AtomicBool>,
) {
    for root in roots {
        if watching.contains(root) {
            continue;
        }
        let watch_root = Arc::new(root.clone());
        let sender = sender.clone();
        let missed = Arc::clone(missed);
        if thread::Builder::new()
            .name(format!("WinPanel watches {}", root.display()))
            .spawn(move || {
                loop {
                    if watch_root_changes(&watch_root, &sender, &missed) {
                        missed.store(true, Ordering::Relaxed);
                    }
                    thread::sleep(RECOVER_AFTER);
                }
            })
            .is_ok()
        {
            watching.insert(root.clone());
        }
    }
}

fn watch_root_changes(
    root: &Arc<PathBuf>,
    sender: &mpsc::SyncSender<Change>,
    missed: &AtomicBool,
) -> bool {
    let Ok(handle) = OpenOptions::new()
        .access_mode(1) // FILE_LIST_DIRECTORY
        .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS allows directory handles
        .open(root.as_path())
    else {
        return false;
    };
    // Use DWORD-aligned memory for FILE_NOTIFY_INFORMATION.
    let mut buffer = vec![0u32; 16 * 1024];
    let mut received = 0;
    let mut observed = false;
    loop {
        let success = unsafe {
            ReadDirectoryChangesW(
                handle.as_raw_handle(),
                buffer.as_mut_ptr().cast(),
                (buffer.len() * size_of::<u32>()) as u32,
                1,
                3, // FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME
                &mut received,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if success == 0 {
            if io::Error::last_os_error().raw_os_error() == Some(1022) {
                missed.store(true, Ordering::Relaxed);
            }
            return observed;
        }
        observed = true;
        if received == 0 {
            missed.store(true, Ordering::Relaxed);
            continue;
        }
        if received as usize > buffer.len() * size_of::<u32>() {
            missed.store(true, Ordering::Relaxed);
            continue;
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), received as usize) };
        let mut pending = bytes;
        while let Some(header) = pending.get(..12) {
            let next = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
            let action = u32::from_le_bytes(header[4..8].try_into().unwrap());
            let length = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
            let Some(name) = pending.get(12..12 + length) else {
                missed.store(true, Ordering::Relaxed);
                break;
            };
            let added = match action {
                1 | 5 => Some(true),
                2 | 4 => Some(false),
                _ => None,
            };
            if let Some(added) = added {
                let units: Vec<_> = name
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                let relative = PathBuf::from(OsString::from_wide(&units));
                if sender
                    .try_send(Change {
                        root: Arc::clone(root),
                        relative,
                        added,
                    })
                    .is_err()
                {
                    missed.store(true, Ordering::Relaxed);
                }
            }
            if next == 0 {
                break;
            }
            let Some(tail) = pending.get(next..) else {
                missed.store(true, Ordering::Relaxed);
                break;
            };
            pending = tail;
        }
    }
}

fn apply_change(entries: &RwLock<Entries>, change: Change) -> Result<bool, ()> {
    let relative = &change.relative;
    if !change.added {
        let mut entries = entries.write().unwrap();
        return Ok(entries
            .find_relative(&change.root, relative)
            .is_some_and(|id| entries.remove(id)));
    }
    let path = change.root.join(relative);
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return Ok(false);
    };
    let name = relative.file_name().ok_or(())?;
    let relative_parent = relative.parent().ok_or(())?;
    if !fs::symlink_metadata(change.root.join(relative_parent))
        .is_ok_and(|metadata| metadata.file_attributes() & (DIRECTORY | REPARSE_POINT) == DIRECTORY)
    {
        return Ok(false);
    }
    let id = {
        let mut entries = entries.write().unwrap();
        let Some(parent) = entries.find_relative(&change.root, relative_parent) else {
            return Ok(false);
        };
        if entries.child(parent, name).is_some() {
            return Ok(false);
        }
        entries.add(parent, name).ok_or(())?
    };
    if metadata.file_attributes() & (DIRECTORY | REPARSE_POINT) == DIRECTORY {
        let mut directories = DirectoryQueue::new();
        directories.push(path, id, false, false);
        scan_directories(entries, directories);
    }
    Ok(true)
}

struct DirectoryQueue {
    preferred: HashMap<String, bool>,
    leading: Vec<(PathBuf, u32, bool)>,
    preferred_children: Vec<(PathBuf, u32, bool)>,
    other: Vec<(PathBuf, u32, bool)>,
}

impl DirectoryQueue {
    fn new() -> Self {
        let mut preferred = HashMap::new();
        let profile_folders = [
            "USERPROFILE",
            "OneDrive",
            "OneDriveConsumer",
            "OneDriveCommercial",
        ]
        .into_iter()
        .filter_map(env::var_os)
        .flat_map(|home| {
            ["Desktop", "Documents", "Downloads"].map(|folder| PathBuf::from(&home).join(folder))
        });
        for path in profile_folders.chain(std::iter::once(env::temp_dir())) {
            // GetTempPathW includes a trailing separator. Directory entries
            // discovered during traversal use the ordinary component spelling.
            let path: PathBuf = path.components().collect();
            for ancestor in path.ancestors() {
                let key = ancestor.to_string_lossy().to_lowercase();
                let target = ancestor == path;
                preferred
                    .entry(key)
                    .and_modify(|is_target| *is_target |= target)
                    .or_insert(target);
            }
        }
        Self {
            preferred,
            leading: Vec::new(),
            preferred_children: Vec::new(),
            other: Vec::new(),
        }
    }

    fn push(&mut self, path: PathBuf, id: u32, within_preferred: bool, check_preferred: bool) {
        if check_preferred {
            if let Some(&target) = self.preferred.get(&path.to_string_lossy().to_lowercase()) {
                self.leading.push((path, id, target || within_preferred));
                return;
            }
        }
        if within_preferred {
            self.preferred_children.push((path, id, true));
        } else {
            self.other.push((path, id, false));
        }
    }

    fn pop(&mut self) -> Option<(PathBuf, u32, bool, bool)> {
        if let Some((path, id, within)) = self.leading.pop() {
            return Some((path, id, within, true));
        }
        self.preferred_children
            .pop()
            .or_else(|| self.other.pop())
            .map(|(path, id, within)| (path, id, within, false))
    }
}

fn scan(entries: &RwLock<Entries>, roots: Vec<PathBuf>) {
    let mut directories = DirectoryQueue::new();
    for root in roots.into_iter().rev() {
        let Some(id) = entries.write().unwrap().add(NO_PARENT, root.as_os_str()) else {
            return;
        };
        directories.push(root, id, false, true);
    }
    scan_directories(entries, directories);
}

fn scan_directories(entries: &RwLock<Entries>, mut directories: DirectoryQueue) {
    while let Some((directory, parent, within_preferred, check_preferred)) = directories.pop() {
        let Ok(children) = fs::read_dir(&directory) else {
            continue;
        };
        let mut batch = Vec::with_capacity(256);
        for child in children.flatten() {
            let descend = child.file_type().is_ok_and(|kind| kind.is_dir())
                && child.metadata().is_ok_and(|metadata| {
                    metadata.file_attributes() & (DIRECTORY | REPARSE_POINT) == DIRECTORY
                });
            batch.push((child.file_name(), descend));
            if batch.len() == 256 {
                add_batch(
                    entries,
                    (&directory, parent, within_preferred, check_preferred),
                    &mut batch,
                    &mut directories,
                );
            }
        }
        add_batch(
            entries,
            (&directory, parent, within_preferred, check_preferred),
            &mut batch,
            &mut directories,
        );
    }
}

fn add_batch(
    entries: &RwLock<Entries>,
    (directory, parent, within_preferred, check_preferred): (&Path, u32, bool, bool),
    batch: &mut Vec<(OsString, bool)>,
    directories: &mut DirectoryQueue,
) {
    let mut entries = entries.write().unwrap();
    for (name, descend) in batch.drain(..) {
        if let Some(id) = entries.add(parent, &name).filter(|_| descend) {
            directories.push(directory.join(name), id, within_preferred, check_preferred);
        }
    }
}

fn fixed_roots() -> Vec<PathBuf> {
    let drives = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|index| drives & (1 << index) != 0)
        .filter_map(|index| {
            let letter = u16::from(b'A') + index;
            let root = [letter, u16::from(b':'), u16::from(b'\\'), 0];
            (unsafe { GetDriveTypeW(root.as_ptr()) } == 3)
                .then(|| PathBuf::from(OsString::from_wide(&root[..3])))
        })
        .collect()
}

fn cache_path() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("WinPanel").join("file-index-v2.dat"))
}

pub(crate) fn clear_cache() -> Result<(), String> {
    let Some(path) = cache_path() else {
        return Ok(());
    };
    let folder = path.parent().unwrap();
    let items = match fs::read_dir(folder) {
        Ok(items) => items,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
    };
    for item in items {
        let item = item.map_err(|error| error.to_string())?;
        let file_name = item.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let owned = ["file-index-v1", "file-index-v2"]
            .into_iter()
            .any(|prefix| {
                name.strip_prefix(prefix).is_some_and(|suffix| {
                    suffix == ".dat"
                        || suffix
                            .strip_prefix('.')
                            .and_then(|value| value.strip_suffix(".tmp"))
                            .is_some_and(|id| {
                                !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
                            })
                })
            });
        if owned {
            match fs::remove_file(item.path()) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("{}: {error}", item.path().display())),
            }
        }
    }
    Ok(())
}

fn write_cache(path: &Path, entries: &Entries) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let mut writer = BufWriter::new(File::create(&temp)?);
        writer.write_all(CACHE_MAGIC)?;
        let mut block = Vec::with_capacity(CACHE_BLOCK);
        let mut remapped =
            (!entries.removed.is_empty()).then(|| Vec::with_capacity(entries.items.len()));
        let mut live = 0;
        for (id, item) in entries.items.iter().enumerate() {
            let mut parent = item.parent;
            if let Some(remapped) = &mut remapped {
                if parent != NO_PARENT {
                    parent = remapped[parent as usize];
                }
                if (parent == NO_PARENT && item.parent != NO_PARENT)
                    || entries.removed.contains(&(id as u32))
                {
                    remapped.push(NO_PARENT);
                    continue;
                }
                remapped.push(live);
                live += 1;
            }
            let name = entries.original_name(id);
            block.extend_from_slice(&parent.to_le_bytes());
            if let Some(name) = name.to_str() {
                let length = name_length(name.len())?;
                block.extend_from_slice(&length.to_le_bytes());
                block.extend_from_slice(name.as_bytes());
            } else {
                let length = WIDE_NAME | name_length(name.encode_wide().count())?;
                block.extend_from_slice(&length.to_le_bytes());
                for unit in name.encode_wide() {
                    block.extend_from_slice(&unit.to_le_bytes());
                }
            }
            if block.len() >= CACHE_BLOCK {
                write_block(&mut writer, &mut block)?;
            }
        }
        if !block.is_empty() {
            write_block(&mut writer, &mut block)?;
        }
        writer.write_all(&0u32.to_le_bytes())?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        drop(writer);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn name_length(length: usize) -> io::Result<u16> {
    u16::try_from(length)
        .ok()
        .filter(|length| *length < WIDE_NAME)
        .ok_or_else(invalid_cache)
}

fn write_block(writer: &mut impl Write, block: &mut Vec<u8>) -> io::Result<()> {
    let encrypted = protect(block, true)?;
    writer.write_all(&(encrypted.len() as u32).to_le_bytes())?;
    writer.write_all(&encrypted)?;
    block.clear();
    Ok(())
}

fn read_cache(path: &Path) -> io::Result<Entries> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut header = [0u8; CACHE_MAGIC.len()];
    reader.read_exact(&mut header)?;
    if &header != CACHE_MAGIC {
        return Err(invalid_cache());
    }
    let mut entries = Entries::default();
    let mut name = Vec::new();
    loop {
        let mut length = [0u8; 4];
        reader.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length == 0 {
            return Ok(entries);
        }
        if length > 3 * CACHE_BLOCK {
            return Err(invalid_cache());
        }
        let mut encrypted = vec![0u8; length];
        reader.read_exact(&mut encrypted)?;
        let block = protect(&mut encrypted, false)?;
        let mut data = block.as_slice();
        while !data.is_empty() {
            let mut parent = [0u8; 4];
            data.read_exact(&mut parent)?;
            let parent = u32::from_le_bytes(parent);
            if parent != NO_PARENT && parent as usize >= entries.items.len() {
                return Err(invalid_cache());
            }
            let mut length = [0u8; 2];
            data.read_exact(&mut length)?;
            let stored_length = u16::from_le_bytes(length);
            let wide = stored_length & WIDE_NAME != 0;
            let length = (stored_length & !WIDE_NAME) as usize;
            let bytes = if wide { length * 2 } else { length };
            if length == 0 || data.len() < bytes {
                return Err(invalid_cache());
            }
            let (units, remainder) = data.split_at(bytes);
            data = remainder;
            if wide {
                name.clear();
                name.extend(
                    units
                        .chunks_exact(2)
                        .map(|pair| u16::from_le_bytes([pair[0], pair[1]])),
                );
                entries
                    .add(parent, &OsString::from_wide(&name))
                    .ok_or_else(invalid_cache)?;
            } else {
                let name = std::str::from_utf8(units).map_err(io::Error::other)?;
                entries
                    .add(parent, OsStr::new(name))
                    .ok_or_else(invalid_cache)?;
            }
        }
    }
}

fn invalid_cache() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

#[repr(C)]
struct DataBlob {
    size: u32,
    bytes: *mut u8,
}

fn protect(data: &mut [u8], encrypt: bool) -> io::Result<Vec<u8>> {
    let input = DataBlob {
        size: data.len() as u32,
        bytes: data.as_mut_ptr(),
    };
    let mut output = DataBlob {
        size: 0,
        bytes: std::ptr::null_mut(),
    };
    // No optional entropy or prompts. The default DPAPI scope is this user.
    let result = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                1,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                1,
                &mut output,
            )
        }
    };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    let bytes = if output.size == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(output.bytes, output.size as usize) }.to_vec()
    };
    unsafe { LocalFree(output.bytes.cast()) };
    Ok(bytes)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetCurrentThread() -> *mut c_void;
    fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
    fn ReadDirectoryChangesW(
        directory: *mut c_void,
        buffer: *mut c_void,
        buffer_size: u32,
        watch_subtree: i32,
        filter: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
        completion: *mut c_void,
    ) -> i32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir(self.0.join("nested").join("loop"));
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn scans_nested_unicode_names_without_following_a_junction_and_refreshes_paths() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture = Fixture(env::temp_dir().join(format!("winpanel-file-index-{unique}")));
        let nested = fixture.0.join("nested");
        let sibling = fixture.0.join("sibling");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        let original = nested.join("Résumé.txt");
        let duplicate = sibling.join("Résumé.txt");
        fs::write(&original, []).unwrap();
        fs::write(&duplicate, []).unwrap();
        let junction = nested.join("loop");
        assert!(
            Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&junction)
                .arg(&fixture.0)
                .output()
                .unwrap()
                .status
                .success()
        );

        let index = FileIndex::default();
        scan(&index.0.entries, vec![fixture.0.clone()]);
        let matches = index.search("RÉSUMÉ", 10);
        assert_eq!(matches.len(), 2);
        assert!(matches.contains(&original));
        assert!(matches.contains(&duplicate));
        assert_eq!(index.search("nested/résumé", 10), vec![original.clone()]);
        assert_eq!(index.search("loop", 10), vec![junction]);

        let created = nested.join("created.txt");
        let renamed = nested.join("renamed.txt");
        let (send, receive) = mpsc::sync_channel(64);
        let root = Arc::new(fixture.0.clone());
        thread::spawn(move || watch_root_changes(&root, &send, &AtomicBool::new(false)));
        let start = Instant::now();
        loop {
            fs::write(&created, []).unwrap();
            if let Ok(change) = receive.recv_timeout(Duration::from_millis(100)) {
                apply_change(&index.0.entries, change).unwrap();
            }
            if index.search("created", 10) == vec![created.clone()] {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "watcher did not report a created file"
            );
            fs::remove_file(&created).unwrap();
        }
        fs::rename(&original, &renamed).unwrap();
        fs::remove_file(&duplicate).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while index
            .0
            .entries
            .read()
            .unwrap()
            .find_relative(&fixture.0, Path::new("sibling/Résumé.txt"))
            .is_some()
            || index.search("renamed", 10) != vec![renamed.clone()]
        {
            assert!(
                Instant::now() < deadline,
                "watcher did not report the rename and deletion"
            );
            let change = receive.recv_timeout(Duration::from_secs(1)).unwrap();
            apply_change(&index.0.entries, change).unwrap();
        }
        assert!(index.search("résumé", 10).is_empty());
        assert_eq!(index.search("created", 10), vec![created]);
        assert_eq!(index.search("renamed", 10), vec![renamed]);
    }
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const DataBlob,
        description: *const u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const DataBlob,
        description: *mut *mut u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut DataBlob,
    ) -> i32;
}
