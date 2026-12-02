use crate::ControllerDeadzoneConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoEntry {
    pub timestamp_unix: u64,
    pub setting_id: String,
    pub description: String,
    pub previous_value: String,
    pub new_value: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UndoJournal {
    pub entries: Vec<UndoEntry>,
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir failed: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content).map_err(|e| format!("write temp file failed: {e}"))?;
    if path.exists() {
        let bak = path.with_extension("json.bak");
        let _ = fs::copy(path, bak);
    }
    fs::rename(&tmp, path)
        .or_else(|_| {
            // Windows fs::rename fails if target exists in some environments; fall back to copy + remove
            fs::copy(&tmp, path)?;
            let _ = fs::remove_file(&tmp);
            Ok(())
        })
        .map_err(|e: std::io::Error| format!("commit file failed: {e}"))
}

impl UndoJournal {
    pub fn load_or_default(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .or_else(|| {
                fs::read_to_string(path.with_extension("json.bak"))
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
            })
            .unwrap_or_default()
    }

    pub fn record_and_save(&mut self, path: &Path, entry: UndoEntry) -> Result<(), String> {
        self.entries.push(entry);
        if self.entries.len() > 200 {
            let drain_count = self.entries.len() - 200;
            self.entries.drain(0..drain_count);
        }
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize undo failed: {e}"))?;
        write_atomic(path, &json)
    }

    pub fn pop_latest(&mut self, path: &Path) -> Result<Option<UndoEntry>, String> {
        let popped = self.entries.pop();
        if popped.is_some() {
            let json = serde_json::to_string_pretty(self)
                .map_err(|e| format!("serialize undo failed: {e}"))?;
            write_atomic(path, &json)?;
        }
        Ok(popped)
    }

    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("WinPanel").join("undo_history.json")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeadzoneStore {
    pub controllers: HashMap<String, ControllerDeadzoneConfig>,
}

impl DeadzoneStore {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("WinPanel").join("controller_deadzones.json")
    }

    pub fn load_or_default(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize deadzones failed: {e}"))?;
        write_atomic(path, &json)
    }
}

/// Parses a Windows `StartupApproved` 12-byte binary registry blob.
pub fn parse_startup_approved_enabled(blob: &[u8]) -> bool {
    match blob.first() {
        Some(&b) => (b & 0x01) == 0,
        None => true,
    }
}

/// Produces a canonical 12-byte `StartupApproved` blob matching Windows Task Manager & Settings.
pub fn encode_startup_approved(enabled: bool) -> [u8; 12] {
    let mut blob = [0u8; 12];
    blob[0] = if enabled { 0x02 } else { 0x03 };
    blob
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_approved_blob_round_trips() {
        let enabled_blob = encode_startup_approved(true);
        assert_eq!(enabled_blob.len(), 12);
        assert!(parse_startup_approved_enabled(&enabled_blob));

        let disabled_blob = encode_startup_approved(false);
        assert_eq!(disabled_blob.len(), 12);
        assert!(!parse_startup_approved_enabled(&disabled_blob));
        assert!(parse_startup_approved_enabled(&[]));
    }

    #[test]
    fn undo_journal_persists_and_pops_lifo() {
        let dir = std::env::temp_dir().join(format!(
            "winpanel_undo_test_{}",
            std::process::id()
        ));
        let path = dir.join("undo.json");
        let _ = fs::remove_dir_all(&dir);

        let mut journal = UndoJournal::load_or_default(&path);
        assert!(journal.entries.is_empty());

        journal
            .record_and_save(
                &path,
                UndoEntry {
                    timestamp_unix: 100,
                    setting_id: "personalize.theme".into(),
                    description: "Switched to Dark Mode".into(),
                    previous_value: "light".into(),
                    new_value: "dark".into(),
                },
            )
            .unwrap();

        let mut reloaded = UndoJournal::load_or_default(&path);
        assert_eq!(reloaded.entries.len(), 1);
        let popped = reloaded.pop_latest(&path).unwrap().unwrap();
        assert_eq!(popped.setting_id, "personalize.theme");
        assert!(UndoJournal::load_or_default(&path).entries.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
