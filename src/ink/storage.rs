use super::Stroke;
use crate::document;

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const FORMAT_VERSION: u32 = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct AnchorRecord {
    pub(crate) char_offset: i32,
    pub(crate) reference_y: f64,
}

#[derive(Serialize, Deserialize)]
struct InkFile {
    version: u32,
    markdown: String,
    strokes: Vec<Stroke>,

    #[serde(default)]
    anchors: Option<Vec<AnchorRecord>>,
}

#[derive(Debug)]
pub(crate) struct LoadedNote {
    pub(crate) markdown: String,
    pub(crate) strokes: Vec<Stroke>,
    pub(crate) anchors: Option<Vec<AnchorRecord>>,
}

pub(crate) fn sidecar_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".ink.json");
    PathBuf::from(name)
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn validate_anchors(
    markdown: &str,
    strokes: &[Stroke],
    anchors: &[AnchorRecord],
) -> io::Result<()> {
    if strokes.len() != anchors.len() {
        return Err(invalid_data("Anchor count does not match stroke count"));
    }

    let char_count = markdown.chars().count();

    for anchor in anchors {
        let valid_offset =
            usize::try_from(anchor.char_offset).is_ok_and(|offset| offset <= char_count);

        if !valid_offset || !anchor.reference_y.is_finite() {
            return Err(invalid_data("Invalid anchor position"));
        }
    }

    Ok(())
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

    if !matches!(data.version, 1 | 2 | 3 | FORMAT_VERSION) {
        return Err(invalid_data("Unsupported ink format version"));
    }

    if data.strokes.iter().any(|stroke| !stroke.is_valid()) {
        return Err(invalid_data("Invalid stroke data"));
    }

    if data.version >= 2 {
        let anchors = data
            .anchors
            .as_deref()
            .ok_or_else(|| invalid_data("Missing anchor data"))?;

        validate_anchors(&data.markdown, &data.strokes, anchors)?;
    }

    Ok(Some(data))
}

pub(crate) fn load_note(path: &Path) -> io::Result<LoadedNote> {
    let markdown = document::load(path)?;

    let Some(data) = read_ink(&sidecar_path(path))? else {
        return Ok(LoadedNote {
            markdown,
            strokes: Vec::new(),
            anchors: None,
        });
    };

    if data.markdown != markdown {
        return Err(invalid_data(
            "Markdown and ink no longer match. \
             Keep both files to recover the drawings.",
        ));
    }

    Ok(LoadedNote {
        markdown,
        strokes: data.strokes,
        anchors: if data.version >= 2 {
            data.anchors
        } else {
            None
        },
    })
}

#[derive(Debug, Deserialize)]
pub(crate) struct RecoveryDraft {
    version: u32,
    pub(crate) source: Option<PathBuf>,

    #[serde(default)]
    baseline: Option<String>,
    pub(crate) markdown: String,
    pub(crate) strokes: Vec<Stroke>,
    pub(crate) anchors: Vec<AnchorRecord>,
}

impl RecoveryDraft {
    pub(crate) fn matches_saved(&self) -> bool {
        let Some(path) = self.source.as_ref() else {
            return false;
        };

        if !path.is_absolute() {
            return false;
        }

        let Ok(before) = crate::autosave::DiskState::read(path) else {
            return false;
        };

        let Ok(note) = load_note(path) else {
            return false;
        };

        note.markdown == self.markdown
            && note.strokes == self.strokes
            && note.anchors.as_deref().unwrap_or(&[]) == self.anchors.as_slice()
            && before.matches(path).unwrap_or(false)
    }

    pub(crate) fn safe_original(&self) -> Option<(PathBuf, crate::autosave::DiskState)> {
        let path = self.source.as_ref()?;

        if !path.is_absolute() {
            return None;
        }

        let expected = self.baseline.as_ref()?;
        let state = crate::autosave::DiskState::read(path).ok()?;

        if state.fingerprint()?.as_str() != expected.as_str() {
            return None;
        }

        Some((path.clone(), state))
    }
}

pub(crate) fn decode_recovery(content: &str) -> io::Result<RecoveryDraft> {
    let draft: RecoveryDraft = serde_json::from_str(content).map_err(io::Error::other)?;

    if draft.version != FORMAT_VERSION {
        return Err(invalid_data("Unsupported recovery format"));
    }

    if draft.markdown.contains('\0') {
        return Err(invalid_data("Invalid recovery text"));
    }

    validate_anchors(&draft.markdown, &draft.strokes, &draft.anchors)?;

    if draft.strokes.iter().any(|stroke| !stroke.is_valid()) {
        return Err(invalid_data("Invalid recovery strokes"));
    }

    Ok(draft)
}

pub(crate) fn recovery_json(
    source: Option<&Path>,
    markdown: &str,
    strokes: &[Stroke],
    anchors: &[AnchorRecord],
    baseline: Option<&str>,
) -> io::Result<String> {
    validate_anchors(markdown, strokes, anchors)?;

    if strokes.iter().any(|stroke| !stroke.is_valid()) {
        return Err(invalid_data("Invalid recovery stroke data"));
    }

    #[derive(Serialize)]
    struct Draft<'a> {
        version: u32,
        source: Option<&'a Path>,
        baseline: Option<&'a str>,
        markdown: &'a str,
        strokes: &'a [Stroke],
        anchors: &'a [AnchorRecord],
    }

    serde_json::to_string(&Draft {
        version: FORMAT_VERSION,
        source,
        baseline,
        markdown,
        strokes,
        anchors,
    })
    .map_err(io::Error::other)
}

pub(crate) fn save_note(
    path: &Path,
    markdown: &str,
    strokes: &[Stroke],
    anchors: &[AnchorRecord],
) -> io::Result<()> {
    validate_anchors(markdown, strokes, anchors)?;

    if strokes.iter().any(|stroke| !stroke.is_valid()) {
        return Err(invalid_data("Invalid stroke data"));
    }

    let sidecar = sidecar_path(path);
    let existing = read_ink(&sidecar)?;

    let json = if strokes.is_empty() && existing.is_none() {
        None
    } else {
        let data = InkFile {
            version: FORMAT_VERSION,
            markdown: markdown.to_owned(),
            strokes: strokes.to_vec(),
            anchors: Some(anchors.to_vec()),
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

    fn anchor() -> AnchorRecord {
        AnchorRecord {
            char_offset: 0,
            reference_y: 24.0,
        }
    }

    #[test]
    fn redundant_recovery_matches_saved_note() {
        let path = temporary_note();

        save_note(&path, "Saved text", &[], &[]).unwrap();

        let json = recovery_json(Some(&path), "Saved text", &[], &[], None).unwrap();

        let draft = decode_recovery(&json).unwrap();

        assert!(draft.matches_saved());

        save_note(&path, "Changed text", &[], &[]).unwrap();

        assert!(!draft.matches_saved());

        cleanup(&path);
    }

    #[test]
    fn recovery_original_requires_matching_baseline() {
        let path = temporary_note();

        save_note(&path, "Original", &[], &[]).unwrap();

        let baseline = crate::autosave::DiskState::read(&path)
            .unwrap()
            .fingerprint()
            .unwrap();

        let json =
            recovery_json(Some(&path), "Unsaved changes", &[], &[], Some(&baseline)).unwrap();

        let draft = decode_recovery(&json).unwrap();

        assert!(!draft.matches_saved());
        assert!(draft.safe_original().is_some());

        save_note(&path, "External changes", &[], &[]).unwrap();

        assert!(draft.safe_original().is_none());

        cleanup(&path);
    }

    #[test]
    fn recovery_preserves_text_and_ink() {
        let strokes = vec![Stroke::from(vec![(10.0, 20.0)])];

        let anchors = vec![anchor()];

        let json = recovery_json(None, "# Recovered", &strokes, &anchors, None).unwrap();

        let draft = decode_recovery(&json).unwrap();

        assert_eq!(draft.markdown, "# Recovered");
        assert_eq!(draft.strokes, strokes);
        assert_eq!(draft.anchors, anchors);
        assert!(draft.source.is_none());
    }

    #[test]
    fn invalid_recovery_format_is_rejected() {
        let json = r#"{
            "version": 999,
            "source": null,
            "markdown": "Test",
            "strokes": [],
            "anchors": []
        }"#;

        assert!(decode_recovery(json).is_err());
    }

    #[test]
    fn plain_markdown_needs_no_sidecar() {
        let path = temporary_note();

        save_note(&path, "# Hello", &[], &[]).unwrap();

        assert!(!sidecar_path(&path).exists());

        let note = load_note(&path).unwrap();

        assert_eq!(note.markdown, "# Hello");
        assert!(note.strokes.is_empty());

        cleanup(&path);
    }

    #[test]
    fn drawings_and_anchors_survive_round_trip() {
        let path = temporary_note();

        let strokes = vec![
            Stroke::from(vec![(10.0, 20.0), (30.0, 40.0)]),
            Stroke::from(vec![(50.0, 60.0)]),
        ];

        let anchors = vec![
            anchor(),
            AnchorRecord {
                char_offset: 4,
                reference_y: 80.0,
            },
        ];

        save_note(&path, "# Physics", &strokes, &anchors).unwrap();

        let note = load_note(&path).unwrap();

        assert_eq!(note.markdown, "# Physics");
        assert_eq!(note.strokes, strokes);
        assert_eq!(note.anchors, Some(anchors));

        cleanup(&path);
    }

    #[test]
    fn external_text_changes_are_detected() {
        let path = temporary_note();

        save_note(
            &path,
            "# Original",
            &[Stroke::from(vec![(10.0, 20.0)])],
            &[anchor()],
        )
        .unwrap();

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

        save_note(
            &path,
            "# Note",
            &[Stroke::from(vec![(10.0, 20.0)])],
            &[anchor()],
        )
        .unwrap();

        save_note(&path, "# Note", &[], &[]).unwrap();

        let note = load_note(&path).unwrap();

        assert!(note.strokes.is_empty());

        cleanup(&path);
    }

    #[test]
    fn legacy_version_three_is_supported() {
        let path = temporary_note();

        fs::write(&path, "# Note").unwrap();

        fs::write(
            sidecar_path(&path),
            r##"{
                "version": 3,
                "markdown": "# Note",
                "strokes": [{
                    "points": [[10.0, 20.0]],
                    "style": {
                        "color": "blue",
                        "width": 3
                    }
                }],
                "anchors": [{
                    "char_offset": 0,
                    "reference_y": 24.0
                }]
            }"##,
        )
        .unwrap();

        let note = load_note(&path).unwrap();

        assert_eq!(note.strokes, vec![Stroke::from(vec![(10.0, 20.0)])],);

        cleanup(&path);
    }

    #[test]
    fn legacy_version_one_is_supported() {
        let path = temporary_note();

        fs::write(&path, "# Old note").unwrap();

        fs::write(
            sidecar_path(&path),
            r##"{
                "version": 1,
                "markdown": "# Old note",
                "strokes": [[[10.0, 20.0]]]
            }"##,
        )
        .unwrap();

        let note = load_note(&path).unwrap();

        assert_eq!(note.strokes, vec![Stroke::from(vec![(10.0, 20.0)])]);
        assert!(note.anchors.is_none());

        cleanup(&path);
    }

    #[test]
    fn anchor_count_must_match_strokes() {
        assert!(validate_anchors("# Note", &[Stroke::from(vec![(10.0, 20.0)])], &[],).is_err());
    }

    #[test]
    fn anchor_offsets_count_unicode_characters() {
        let strokes = vec![Stroke::from(vec![(10.0, 20.0)])];

        let mut record = AnchorRecord {
            char_offset: 4,
            reference_y: 24.0,
        };

        assert!(validate_anchors("café", &strokes, &[record.clone()],).is_ok());

        record.char_offset = 5;

        assert!(validate_anchors("café", &strokes, &[record],).is_err());
    }
}
