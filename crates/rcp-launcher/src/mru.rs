use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: usize = 256;

#[derive(Default)]
pub(super) struct History {
    path: Option<PathBuf>,
    entries: Vec<Entry>,
}

struct Entry {
    query: String,
    key: String,
    count: u32,
    last_epoch_secs: u64,
}

pub(super) fn normalize(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl History {
    pub(super) fn load() -> Self {
        let path = std::env::var_os("LOCALAPPDATA").map(|folder| {
            PathBuf::from(folder)
                .join("WinPanel")
                .join("launcher-mru.tsv")
        });
        let contents = path.as_ref().and_then(|path| fs::read_to_string(path).ok());
        let mut entries: Vec<_> = contents
            .as_deref()
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let query = fields.next()?.to_owned();
                let key = fields.next()?.to_owned();
                let count = fields.next()?.parse().ok()?;
                let last_epoch_secs = fields.next()?.parse().ok()?;
                (count > 0 && !query.is_empty() && !key.is_empty() && fields.next().is_none())
                    .then_some(Entry {
                        query,
                        key,
                        count,
                        last_epoch_secs,
                    })
            })
            .collect();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.last_epoch_secs));
        entries.truncate(LIMIT);
        Self { path, entries }
    }

    pub(super) fn boost(&self, query: &str, key: &str) -> i32 {
        let mut total = 0u32;
        for entry in self.entries.iter().filter(|entry| entry.key == key) {
            if entry.query == query {
                return 80 + entry.count.min(8) as i32 * 5;
            }
            total = total.saturating_add(entry.count);
        }
        total.min(10) as i32 * 3
    }

    pub(super) fn record_launch(&mut self, query: &str, key: &str) {
        let query = normalize(query);
        if query.is_empty() || key.contains(['\r', '\n', '\t']) {
            return;
        }
        let count = if let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.query == query && entry.key == key)
        {
            self.entries.remove(index).count.saturating_add(1)
        } else {
            1
        };
        self.entries.insert(
            0,
            Entry {
                query,
                key: key.to_owned(),
                count,
                last_epoch_secs: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
            },
        );
        self.entries.truncate(LIMIT);
        if let Some(path) = &self.path {
            let _ = self.save(path);
        }
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path.parent().expect("MRU path has a parent"))?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = (|| {
            let mut writer = BufWriter::new(File::create(&temporary)?);
            for entry in &self.entries {
                writeln!(
                    writer,
                    "{}\t{}\t{}\t{}",
                    entry.query, entry.key, entry.count, entry.last_epoch_secs
                )?;
            }
            writer.flush()?;
            writer.get_ref().sync_all()?;
            drop(writer);
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}
