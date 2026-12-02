use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use core_model::search::{SearchEntry, search_entries};

use crate::files::{FileIndex, file_path_bias};

#[path = "app_search.rs"]
mod apps;
#[path = "calculator.rs"]
mod calculator;
#[path = "mru.rs"]
mod mru;
#[path = "window_search.rs"]
mod windows;

#[derive(Clone)]
pub struct Engine {
    apps: Arc<RwLock<Vec<apps::App>>>,
    settings: Arc<Vec<SearchEntry>>,
    files: Arc<FileIndex>,
    mru: Arc<RwLock<mru::History>>,
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub detail: String,
    pub key: String,
    action: Action,
}

impl Hit {
    pub fn file_path(&self) -> Option<&Path> {
        match &self.action {
            Action::File(path) | Action::App(apps::Target::Shortcut(path)) => Some(path.as_path()),
            _ => None,
        }
    }

    pub fn is_file_entry(&self) -> bool {
        matches!(&self.action, Action::File(_))
    }

    pub fn primary_verb(&self) -> &'static str {
        match &self.action {
            Action::Window(_) => "Switch to window",
            Action::Copy(_) => "Copy result",
            _ => "Open",
        }
    }
}

#[derive(Clone)]
enum Action {
    App(apps::Target),
    Window(windows::Target),
    Setting(String),
    File(PathBuf),
    Copy(String),
}

impl Engine {
    pub fn new() -> Self {
        let mut initial_apps = Vec::new();
        apps::add_winpanel(&mut initial_apps);
        let apps = Arc::new(RwLock::new(initial_apps.clone()));
        let catalog = Arc::downgrade(&apps);
        std::thread::Builder::new()
            .name("launcher-apps".into())
            .spawn(move || {
                let apartment = apps::Apartment::initialize();
                let mut initial_scan = true;
                while let Some(catalog) = catalog.upgrade() {
                    let mut entries = apps::shortcuts();
                    if initial_scan {
                        *catalog.write().unwrap() =
                            entries.iter().chain(&initial_apps).cloned().collect();
                        initial_scan = false;
                    }
                    if apartment.is_ok() {
                        apps::add_shell_items(&mut entries);
                    }
                    entries.extend(initial_apps.iter().cloned());
                    apps::add_registered_apps(&mut entries);
                    *catalog.write().unwrap() = entries;
                    drop(catalog);
                    std::thread::sleep(Duration::from_secs(30));
                }
            })
            .ok();

        Self {
            apps,
            settings: Arc::new(win_api::panel_search_catalog()),
            files: Arc::new(FileIndex::start()),
            mru: Arc::new(RwLock::new(mru::History::load())),
        }
    }

    pub fn search_fast(&self, query: &str) -> Vec<Hit> {
        let query = Query::new(query);
        if query.text.is_empty() || query.scope == Some("files") {
            return Vec::new();
        }
        query.finish(self.fast_results(&query))
    }

    #[allow(dead_code)] // Retain the synchronous search API.
    pub fn search(&self, query: &str) -> Vec<Hit> {
        self.search_with_cancel(query, &|| false)
            .unwrap_or_default()
    }

    pub fn search_with_cancel(&self, query: &str, cancel: &dyn Fn() -> bool) -> Option<Vec<Hit>> {
        if cancel() {
            return None;
        }
        let query = Query::new(query);
        if query.text.is_empty() {
            return Some(Vec::new());
        }
        let mut results = self.fast_results(&query);
        if query.includes("files") && (query.file_intent || query.text.chars().count() >= 3) {
            let paths = self.files.search_cancellable(
                query.text,
                if query.scope.is_some() { 100 } else { 24 },
                cancel,
            )?;
            let history = self.mru.read().unwrap();
            results.extend(
                paths
                    .into_iter()
                    .filter_map(|path| query.file(path, &history)),
            );
        }
        (!cancel()).then(|| query.finish(results))
    }

    fn fast_results(&self, query: &Query<'_>) -> Vec<(i32, Hit)> {
        let mut results = Vec::new();
        let history = self.mru.read().unwrap();
        if query.scope.is_none()
            && let Some(value) = calculator::evaluate(query.text)
        {
            results.push((
                10_000,
                Hit {
                    title: value.clone(),
                    detail: "Calculator · Copy result".into(),
                    key: format!("copy:{value}"),
                    action: Action::Copy(value),
                },
            ));
        }
        if query.includes("apps") {
            results.extend(
                self.apps
                    .read()
                    .unwrap()
                    .iter()
                    .filter_map(|app| query.app(app, &history)),
            );
        }
        if query.includes("windows") {
            results.extend(
                windows::running()
                    .into_iter()
                    .filter_map(|(title, target)| query.window(title, target, &history)),
            );
        }
        if query.includes("settings") {
            query.settings(&self.settings, &mut results);
        }
        results
    }

    pub fn should_launch_async(&self, hit: &Hit) -> bool {
        matches!(&hit.action, Action::App(_) | Action::File(_))
    }

    pub fn precheck_activation(&self, hit: &Hit) -> Result<(), String> {
        match &hit.action {
            Action::File(path) | Action::App(apps::Target::Shortcut(path)) if !path.exists() => {
                Err(format!(
                    "This item is no longer available: {}",
                    path.display()
                ))
            }
            _ => Ok(()),
        }
    }

    pub fn reveal_in_explorer(&self, hit: &Hit) -> Result<(), String> {
        let path = hit
            .file_path()
            .ok_or_else(|| "This item does not have a file location.".to_owned())?;
        apps::reveal_in_explorer(path)
    }

    pub fn copy_file(&self, hit: &Hit) -> Result<(), String> {
        let path = hit
            .file_path()
            .ok_or_else(|| "This item cannot be copied as a file.".to_owned())?;
        apps::copy_file_to_clipboard(path)
    }

    pub fn copy_path(&self, hit: &Hit) -> Result<(), String> {
        let path = hit
            .file_path()
            .ok_or_else(|| "This item does not have a file path.".to_owned())?;
        calculator::copy(&path.display().to_string())
    }

    pub fn activate(&self, query: &str, hit: &Hit) -> Result<(), String> {
        let result = match &hit.action {
            Action::App(target) => apps::activate(target),
            Action::Window(target) => windows::activate(*target),
            Action::Setting(id) => {
                if win_api::panel_route::forward(id) {
                    Ok(())
                } else {
                    let path = std::env::current_exe()
                        .map_err(|err| err.to_string())?
                        .with_file_name("rcp-app.exe");
                    Command::new(&path)
                        .args(["--open-setting", id])
                        .spawn()
                        .map(|_| ())
                        .map_err(|err| format!("Couldn't start {}: {err}", path.display()))
                }
            }
            Action::File(path) => apps::open_path(path),
            Action::Copy(value) => calculator::copy(value),
        };
        if result.is_ok() {
            self.mru.write().unwrap().record_launch(query, &hit.key);
        }
        result
    }

    pub fn status(&self) -> String {
        self.files.status()
    }

    pub fn is_initial_scan(&self) -> bool {
        self.files.is_initial_scan()
    }
}

pub(super) fn split_scope(query: &str) -> (Option<&str>, &str) {
    let text = query.trim();
    text.split_once(':')
        .and_then(|(prefix, rest)| {
            let scope = ["apps", "windows", "settings", "files"]
                .into_iter()
                .find(|scope| prefix.eq_ignore_ascii_case(scope))?;
            Some((Some(scope), rest.trim()))
        })
        .unwrap_or((None, text))
}

pub(crate) fn has_file_intent(query: &str, scope: Option<&str>) -> bool {
    let (query_scope, query) = split_scope(query);
    let query = query.trim_matches('"');
    scope.or(query_scope) == Some("files")
        || query.contains(['\\', '/'])
        || matches!(query.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
        || query
            .split_whitespace()
            .last()
            .and_then(|token| token.rsplit_once('.'))
            .is_some_and(|(_, ext)| {
                (1..=6).contains(&ext.len())
                    && ext.bytes().all(|byte| byte.is_ascii_alphanumeric())
                    && ext.bytes().any(|byte| byte.is_ascii_alphabetic())
            })
}

struct Query<'a> {
    text: &'a str,
    scope: Option<&'a str>,
    normalized: String,
    history_query: String,
    file_intent: bool,
}

impl<'a> Query<'a> {
    fn new(input: &'a str) -> Self {
        let (scope, text) = split_scope(input);
        Self {
            text,
            scope,
            normalized: text.to_lowercase(),
            history_query: mru::normalize(input),
            file_intent: has_file_intent(text, scope),
        }
    }

    fn includes(&self, kind: &str) -> bool {
        self.scope.is_none() || self.scope == Some(kind)
    }

    fn app(&self, app: &apps::App, history: &mru::History) -> Option<(i32, Hit)> {
        let query = &self.normalized;
        let tokens: Vec<_> = query.split_whitespace().collect();
        let best = match_score(&app.search_name, query, &tokens)
            .max(match_score(&app.core_name, query, &tokens).map(|score| score.min(295)))
            .max(
                app.aliases
                    .iter()
                    .filter_map(|alias| {
                        match_score(alias, query, &tokens).and_then(|score| match score {
                            300 => Some(292),
                            240..300 => Some(238),
                            110 => None,
                            _ => Some(score),
                        })
                    })
                    .max(),
            )
            .max(acronym_score(&app.search_name, query))
            .max(match_score(&app.qualified_name, query, &tokens).map(|score| score.min(160)))?;
        let key = app.id_key();
        let base = if self.file_intent { 300 } else { 600 };
        Some((
            base + best + app.priority_bias + history.boost(&self.history_query, &key),
            Hit {
                title: app.title.clone(),
                detail: app.detail.clone(),
                key,
                action: Action::App(app.target.clone()),
            },
        ))
    }

    fn window(
        &self,
        title: String,
        target: windows::Target,
        history: &mru::History,
    ) -> Option<(i32, Hit)> {
        let name = title.to_lowercase();
        let score = self.match_name(&name)?;
        let key = format!("window:{name}");
        Some((
            520 + score + history.boost(&self.history_query, &key),
            Hit {
                title,
                detail: "Running window · Switch to window".into(),
                key,
                action: Action::Window(target),
            },
        ))
    }

    fn settings(&self, entries: &[SearchEntry], results: &mut Vec<(i32, Hit)>) {
        let mut settings: Vec<_> = search_entries(entries, self.text)
            .into_iter()
            .filter(|matched| matched.score >= 20)
            .collect();
        settings.truncate(if self.scope.is_some() { 100 } else { 12 });
        let best = settings.first().map_or(100, |item| item.score.max(100));
        for matched in settings {
            let entry = matched.entry;
            let direct = self
                .match_name(&entry.title.to_lowercase())
                .filter(|score| *score >= 240);
            let keyword = entry
                .keywords
                .iter()
                .any(|word| word.eq_ignore_ascii_case(self.text));
            let score = direct
                .max(keyword.then_some(295))
                .map_or(420 + 140 * matched.score / best, |direct| 590 + direct);
            results.push((
                score,
                Hit {
                    title: entry.title,
                    detail: format!("Setting · {}", entry.subtitle),
                    key: format!("setting:{}", entry.id.to_lowercase()),
                    action: Action::Setting(entry.id),
                },
            ));
        }
    }

    fn file(&self, path: PathBuf, history: &mru::History) -> Option<(i32, Hit)> {
        let title = path.file_name()?.to_string_lossy().into_owned();
        let score = self
            .match_name(&title.to_lowercase())
            .max(path.file_stem().and_then(|stem| {
                self.match_name(&stem.to_string_lossy().to_lowercase())
                    .map(|score| score.min(290))
            }))
            .unwrap_or(110);
        let base = if self.file_intent { 650 } else { 220 };
        let key = format!("file:{}", path.to_string_lossy().to_lowercase());
        Some((
            base + score + file_path_bias(&path) + history.boost(&self.history_query, &key),
            Hit {
                title,
                detail: format!(
                    "{} · {}",
                    if path.is_dir() { "Folder" } else { "File" },
                    path.display()
                ),
                key,
                action: Action::File(path),
            },
        ))
    }

    fn match_name(&self, target: &str) -> Option<i32> {
        let tokens: Vec<_> = self.normalized.split_whitespace().collect();
        match_score(target, &self.normalized, &tokens)
    }

    fn finish(&self, mut results: Vec<(i32, Hit)>) -> Vec<Hit> {
        results.sort_by(|(left_score, left), (right_score, right)| {
            right_score
                .cmp(left_score)
                .then_with(|| left.title.cmp(&right.title))
                .then_with(|| left.detail.cmp(&right.detail))
        });
        results
            .into_iter()
            .take(if self.scope.is_some() { 100 } else { 36 })
            .map(|(_, hit)| hit)
            .collect()
    }
}

fn words(target: &str) -> impl Iterator<Item = &str> + Clone {
    target
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn match_score(target: &str, query: &str, tokens: &[&str]) -> Option<i32> {
    if target.is_empty() || query.is_empty() {
        return None;
    }
    let proportional = |max| (max * query.len() / target.len().max(1)) as i32;
    let parts = words(target);
    if target == query {
        Some(300)
    } else if target.starts_with(query) {
        Some(240 + proportional(30))
    } else if parts.clone().any(|word| word == query) {
        Some(210 + proportional(30))
    } else if tokens.len() > 1
        && tokens
            .iter()
            .all(|token| parts.clone().any(|word| word.starts_with(token)))
    {
        Some(190 + proportional(20))
    } else if parts.clone().any(|word| word.starts_with(query)) {
        Some(175 + proportional(25))
    } else if tokens.len() > 1 && tokens.iter().all(|token| target.contains(token)) {
        Some(135)
    } else if target.contains(query) {
        Some(110)
    } else {
        None
    }
}

fn acronym_score(target: &str, query: &str) -> Option<i32> {
    if query.len() < 2 || !query.chars().all(char::is_alphanumeric) {
        return None;
    }
    let mut initials = words(target).filter_map(|word| word.chars().next());
    if !query
        .chars()
        .all(|character| initials.next() == Some(character))
    {
        return None;
    }
    Some(if initials.next().is_none() { 195 } else { 150 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(title: &str, bias: i32) -> apps::App {
        apps::App::new(
            title.into(),
            "App · Test fixture".into(),
            apps::Target::Shortcut(PathBuf::from(format!("{title}.lnk"))),
            bias,
        )
    }

    fn setting(title: &str, keyword: &str) -> SearchEntry {
        SearchEntry {
            id: title.into(),
            title: title.into(),
            subtitle: "Test fixture".into(),
            domain: core_model::Domain::Network,
            subtab: None,
            prefill_filter: None,
            keywords: vec![keyword.into()],
            deep_link_target: None,
            requires_admin: false,
        }
    }

    #[test]
    fn exact_matches_rank_above_prefix_and_substring_matches() {
        let rank = |target| match_score(target, "calendar", &["calendar"]).unwrap();
        assert!(rank("calendar") > rank("calendar editor"));
        assert!(rank("calendar editor") > rank("work calendar"));
        assert!(rank("work calendar") > rank("workcalendar"));
    }

    #[test]
    fn program_queries_rank_primary_apps_above_files_and_auxiliary_shortcuts() {
        let apps = [
            app("Microsoft Edge", 12),
            app("Edge Secure DNS UI", 12),
            app("Google Chrome", 12),
            app("Visual Studio Code", 12),
            app("T3 Code (Beta)", 12),
            app("Command Prompt", 4),
            app("Git CMD", 4),
            app("Calculator", 12),
            app("Calculator Tools 10.0", 12),
            app("Steam", 12),
            app("Steam Support Center", 12),
            app("WinPanel", 12),
        ];
        let paths = [
            r"C:\Program Files (x86)\Microsoft\Edge",
            r"C:\Users\me\AppData\Local\Microsoft\Edge\edge.json",
            r"C:\Users\me\Documents\report.pdf",
        ];
        let settings = [
            setting("Wi-Fi", "wifi"),
            setting("Default Apps", "default apps"),
        ];
        let history = mru::History::default();
        for (input, expected) in [
            ("edge", "Microsoft Edge"),
            ("edg", "Microsoft Edge"),
            ("msedge", "Microsoft Edge"),
            ("chrome", "Google Chrome"),
            ("code", "Visual Studio Code"),
            ("vscode", "Visual Studio Code"),
            ("cmd", "Command Prompt"),
            ("calc", "Calculator"),
            ("steam", "Steam"),
            ("winpanel", "WinPanel"),
            ("wifi", "Wi-Fi"),
            ("report.pdf", "report.pdf"),
        ] {
            let query = Query::new(input);
            let mut results: Vec<_> = apps
                .iter()
                .filter_map(|app| query.app(app, &history))
                .collect();
            results.extend(query.window(
                "edge.rs - Visual Studio Code".into(),
                windows::Target::default(),
                &history,
            ));
            results.extend(
                paths
                    .into_iter()
                    .map(PathBuf::from)
                    .filter(|path| path.to_string_lossy().to_lowercase().contains(input))
                    .filter_map(|path| query.file(path, &history)),
            );
            query.settings(&settings, &mut results);
            let hits = query.finish(results);
            assert_eq!(
                hits.first().map(|hit| hit.title.as_str()),
                Some(expected),
                "{input}"
            );
        }
    }

    #[test]
    fn mru_boost_promotes_previously_selected_app_for_query() {
        let apps = [app("Calendar", 12), app("Calendar Editor", 12)];
        let query = Query::new("calendar");
        let mut history = mru::History::default();
        let rank = |history: &mru::History| {
            query.finish(
                apps.iter()
                    .filter_map(|app| query.app(app, history))
                    .collect(),
            )
        };
        let hits = rank(&history);
        assert_eq!(hits[0].title, "Calendar");
        history.record_launch("  Calendar  ", &hits[1].key);
        assert_eq!(rank(&history)[0].title, "Calendar Editor");
    }
}
