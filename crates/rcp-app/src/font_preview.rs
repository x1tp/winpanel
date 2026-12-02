use core_model::FontEntry;
use iced::advanced::graphics::text::{cosmic_text::fontdb, font_system};
use iced::font::{Font, Stretch, Style, Weight};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{LazyLock, Mutex},
};

// Iced stores named font families as &'static str. Intern each installed family once.
static FAMILIES: LazyLock<Mutex<HashSet<&'static str>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

fn intern(name: &str) -> &'static str {
    let mut names = FAMILIES.lock().expect("font family cache");
    if let Some(&cached) = names.get(name) {
        return cached;
    }
    let name = Box::leak(name.to_owned().into_boxed_str());
    names.insert(name);
    name
}

pub fn resolve(entries: &[FontEntry]) -> Vec<Option<Font>> {
    let mut system = font_system().write().expect("Iced font database");
    let mut by_filename: HashMap<String, Vec<(&Path, &fontdb::FaceInfo)>> = HashMap::new();
    for face in system.raw().db().faces() {
        use fontdb::Source::*;
        let path = match &face.source {
            File(path) | SharedFile(path, _) => path,
            Binary(_) => continue,
        };
        if let Some(file) = path.file_name().and_then(|name| name.to_str()) {
            by_filename
                .entry(file.to_lowercase())
                .or_default()
                .push((path, face));
        }
    }
    entries
        .iter()
        .map(|entry| {
            let path = Path::new(&entry.file);
            let file = path.file_name()?.to_str()?.to_lowercase();
            let label = entry.name.to_lowercase();
            let (_, face) = by_filename
                .get(&file)?
                .iter()
                .filter(|(source, _)| {
                    !path.is_absolute() || source.as_os_str().eq_ignore_ascii_case(path.as_os_str())
                })
                .max_by_key(|(_, face)| {
                    face.families
                        .iter()
                        .filter_map(|(family, _)| {
                            label
                                .starts_with(&family.to_lowercase())
                                .then_some(family.len())
                        })
                        .max()
                        .unwrap_or(0)
                })?;
            let family = intern(&face.families.first()?.0);
            let weight = match face.weight.0 {
                ..=149 => Weight::Thin,
                150..=249 => Weight::ExtraLight,
                250..=349 => Weight::Light,
                350..=449 => Weight::Normal,
                450..=549 => Weight::Medium,
                550..=649 => Weight::Semibold,
                650..=749 => Weight::Bold,
                750..=849 => Weight::ExtraBold,
                _ => Weight::Black,
            };
            let stretch = match face.stretch {
                fontdb::Stretch::UltraCondensed => Stretch::UltraCondensed,
                fontdb::Stretch::ExtraCondensed => Stretch::ExtraCondensed,
                fontdb::Stretch::Condensed => Stretch::Condensed,
                fontdb::Stretch::SemiCondensed => Stretch::SemiCondensed,
                fontdb::Stretch::Normal => Stretch::Normal,
                fontdb::Stretch::SemiExpanded => Stretch::SemiExpanded,
                fontdb::Stretch::Expanded => Stretch::Expanded,
                fontdb::Stretch::ExtraExpanded => Stretch::ExtraExpanded,
                fontdb::Stretch::UltraExpanded => Stretch::UltraExpanded,
            };
            let style = match face.style {
                fontdb::Style::Normal => Style::Normal,
                fontdb::Style::Italic => Style::Italic,
                fontdb::Style::Oblique => Style::Oblique,
            };
            Some(Font {
                weight,
                stretch,
                style,
                ..Font::with_name(family)
            })
        })
        .collect()
}
