use crate::document;

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub(crate) notebook: Option<PathBuf>,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) note: Option<PathBuf>,
    pub(crate) sidebar_width: i32,
    pub(crate) window_width: i32,
    pub(crate) window_height: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            notebook: None,
            folder: None,
            note: None,
            sidebar_width: 220,
            window_width: 800,
            window_height: 600,
        }
    }
}

fn config_path() -> io::Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|path| path.join(".config"))
        })
        .ok_or_else(|| io::Error::other("Cannot locate configuration directory"))?;

    Ok(base.join("inknote").join("settings.json"))
}

pub(crate) fn load() -> io::Result<Settings> {
    read(&config_path()?)
}

pub(crate) fn save(settings: &Settings) -> io::Result<()> {
    write(&config_path()?, settings)
}

fn read(path: &Path) -> io::Result<Settings> {
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Settings::default());
        }
        Err(error) => return Err(error),
    };

    let mut settings: Settings = serde_json::from_str(&content)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    settings.sidebar_width = settings.sidebar_width.clamp(180, 600);
    settings.window_width = settings.window_width.clamp(320, 4096);
    settings.window_height = settings.window_height.clamp(320, 4096);

    Ok(settings)
}

fn write(path: &Path, settings: &Settings) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Invalid configuration path"))?;

    let content = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;

    fs::create_dir_all(parent)?;

    document::save(path, &content).map_err(io::Error::other)
}

pub(crate) fn restorable_note(root: &Path, note: &Path) -> Option<PathBuf> {
    let root = fs::canonicalize(root).ok()?;
    let note = fs::canonicalize(note).ok()?;

    let is_markdown = note
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));

    if note.starts_with(root) && note.is_file() && is_markdown {
        Some(note)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_folder() -> PathBuf {
        gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap()
    }

    #[test]
    fn settings_survive_round_trip() {
        let root = temporary_folder();
        let path = root.join("settings.json");

        let original = Settings {
            notebook: Some(root.clone()),
            folder: Some(root.join("Physics")),
            note: Some(root.join("Physics/Notes.md")),
            sidebar_width: 250,
            window_width: 900,
            window_height: 700,
        };

        write(&path, &original).unwrap();

        assert_eq!(read(&path).unwrap(), original);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_settings_use_defaults() {
        let root = temporary_folder();

        assert_eq!(
            read(&root.join("missing.json")).unwrap(),
            Settings::default(),
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_settings_are_rejected() {
        let root = temporary_folder();
        let path = root.join("settings.json");

        fs::write(&path, "{ invalid json").unwrap();

        assert_eq!(read(&path).unwrap_err().kind(), io::ErrorKind::InvalidData,);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_dimensions_are_clamped() {
        let root = temporary_folder();
        let path = root.join("settings.json");

        fs::write(
            &path,
            r#"{
                "sidebar_width": -20,
                "window_width": 999999,
                "window_height": 1
            }"#,
        )
        .unwrap();

        let settings = read(&path).unwrap();

        assert_eq!(settings.sidebar_width, 180);
        assert_eq!(settings.window_width, 4096);
        assert_eq!(settings.window_height, 320);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restoring_notes_respects_notebook_boundary() {
        let root = temporary_folder();
        let external = temporary_folder();

        let note = root.join("Notes.md");
        let outside = external.join("Outside.md");

        fs::write(&note, "# Notes").unwrap();
        fs::write(&outside, "# Outside").unwrap();

        assert_eq!(
            restorable_note(&root, &note),
            Some(fs::canonicalize(&note).unwrap()),
        );

        assert!(restorable_note(&root, &outside).is_none());
        assert!(restorable_note(&root, &root.join("Missing.md")).is_none());

        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }
}
