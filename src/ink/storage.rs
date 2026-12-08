use super::Stroke;
use crate::document;

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const FORMAT_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct InkFile {
    version: u32,
    markdown: String,
    strokes: Vec<Stroke>,
}

fn sidecar_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".ink.json");
    PathBuf::from(name)
}

fn read_ink(path: &Path) -> io::Result<Option<InkFile>> {
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };

    let data: InkFile = serde_json::from_str(&content)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    if data.version != FORMAT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unsupported ink format version",
        ));
    }

    if data.strokes.iter().any(|stroke| {
        stroke.is_empty()
            || stroke
                .iter()
                .any(|&(x, y)| !x.is_finite() || !y.is_finite())
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid stroke data",
        ));
    }

    Ok(Some(data))
}

pub(crate) fn load_note(path: &Path) -> io::Result<(String, Vec<Stroke>)> {
    let markdown = document::load(path)?;

    let Some(data) = read_ink(&sidecar_path(path))? else {
        return Ok((markdown, Vec::new()));
    };

    if data.markdown != markdown {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Markdown and ink no longer match. \
             Keep both files to recover the drawings.",
        ));
    }

    Ok((markdown, data.strokes))
}

pub(crate) fn save_note(path: &Path, markdown: &str, strokes: &[Stroke]) -> io::Result<()> {
    let sidecar = sidecar_path(path);
    let existing = read_ink(&sidecar)?;

    let json = if strokes.is_empty() && existing.is_none() {
        None
    } else {
        let data = InkFile {
            version: FORMAT_VERSION,
            markdown: markdown.to_owned(),
            strokes: strokes.to_vec(),
        };

        Some(serde_json::to_string(&data).map_err(io::Error::other)?)
    };

    document::save(path, markdown)
        .map_err(|error| io::Error::other(format!("Markdown save failed: {error}")))?;

    if let Some(json) = json {
        document::save(&sidecar, &json).map_err(|error| {
            io::Error::other(format!(
                "Markdown was saved, but ink saving failed. \
                     Please retry before closing: {error}"
            ))
        })?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::gio;
    use gtk::gio::prelude::*;

    fn temporary_note() -> PathBuf {
        let (file, stream) = gio::File::new_tmp(Some("inknote-XXXXXX")).unwrap();

        stream.close(gio::Cancellable::NONE).unwrap();

        file.path().unwrap()
    }

    fn cleanup(path: &Path) {
        let sidecar = sidecar_path(path);

        if sidecar.exists() {
            fs::remove_file(sidecar).unwrap();
        }

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn plain_markdown_needs_no_sidecar() {
        let path = temporary_note();

        save_note(&path, "# Hello", &[]).unwrap();

        assert!(!sidecar_path(&path).exists());
        assert_eq!(
            load_note(&path).unwrap(),
            ("# Hello".to_string(), Vec::new()),
        );

        cleanup(&path);
    }

    #[test]
    fn drawings_survive_round_trip() {
        let path = temporary_note();

        let strokes = vec![vec![(10.0, 20.0), (30.0, 40.0)], vec![(50.0, 60.0)]];

        save_note(&path, "# Physics", &strokes).unwrap();

        let (markdown, restored) = load_note(&path).unwrap();

        assert_eq!(markdown, "# Physics");
        assert_eq!(restored, strokes);

        cleanup(&path);
    }

    #[test]
    fn external_text_changes_are_detected() {
        let path = temporary_note();

        save_note(&path, "# Original", &[vec![(10.0, 20.0)]]).unwrap();

        fs::write(&path, "# Changed externally").unwrap();

        assert_eq!(
            load_note(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData,
        );

        cleanup(&path);
    }

    #[test]
    fn removing_ink_does_not_restore_old_strokes() {
        let path = temporary_note();

        save_note(&path, "# Note", &[vec![(10.0, 20.0)]]).unwrap();

        save_note(&path, "# Note", &[]).unwrap();

        let (_, strokes) = load_note(&path).unwrap();

        assert!(strokes.is_empty());

        cleanup(&path);
    }
}
