use crate::ink::storage::sidecar_path;

use std::fs;
use std::io;
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DiskState {
    markdown: Vec<u8>,
    ink: Option<Vec<u8>>,
}

impl DiskState {
    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        let markdown = read_regular_file(path)?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "Original note no longer exists")
        })?;

        let ink = read_regular_file(&sidecar_path(path))?;

        Ok(Self { markdown, ink })
    }

    pub(crate) fn fingerprint(&self) -> Option<String> {
        use gtk::glib::{ChecksumType, compute_checksum_for_data};

        let markdown = compute_checksum_for_data(ChecksumType::Sha256, &self.markdown)?;

        let ink = match &self.ink {
            Some(data) => compute_checksum_for_data(ChecksumType::Sha256, data)?.to_string(),
            None => "none".to_owned(),
        };

        Some(format!("{markdown}:{ink}"))
    }

    pub(crate) fn matches(&self, path: &Path) -> io::Result<bool> {
        Ok(*self == Self::read(path)?)
    }
}

pub(crate) fn create_empty_note(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(sidecar_path(path)) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "A drawing file already exists with this name",
            ));
        }

        Err(error) if error.kind() == io::ErrorKind::NotFound => {}

        Err(error) => return Err(error),
    }

    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .sync_all()
}

fn read_regular_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => fs::read(path).map(Some),

        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Autosave requires regular local files",
        )),

        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),

        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temporary_folder() -> PathBuf {
        gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap()
    }

    #[test]
    fn new_notes_are_created_without_overwriting() {
        let root = temporary_folder();
        let path = root.join("Note.md");

        create_empty_note(&path).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "");

        fs::write(&path, "Keep this").unwrap();

        assert!(create_empty_note(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "Keep this",);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn new_notes_do_not_overwrite_orphaned_ink() {
        let root = temporary_folder();
        let path = root.join("Note.md");
        let companion = sidecar_path(&path);

        fs::write(&companion, "Existing drawings").unwrap();

        assert!(create_empty_note(&path).is_err());
        assert!(!path.exists());

        assert_eq!(fs::read_to_string(&companion).unwrap(), "Existing drawings",);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unchanged_document_matches_baseline() {
        let root = temporary_folder();
        let note = root.join("Note.md");

        fs::write(&note, "# Original").unwrap();

        let state = DiskState::read(&note).unwrap();

        assert!(state.matches(&note).unwrap());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn external_text_changes_are_detected() {
        let root = temporary_folder();
        let note = root.join("Note.md");

        fs::write(&note, "# Original").unwrap();

        let state = DiskState::read(&note).unwrap();

        fs::write(&note, "# External edit").unwrap();

        assert!(!state.matches(&note).unwrap());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn external_ink_changes_are_detected() {
        let root = temporary_folder();
        let note = root.join("Note.md");
        let companion = sidecar_path(&note);

        fs::write(&note, "# Note").unwrap();

        let plain = DiskState::read(&note).unwrap();

        fs::write(&companion, "ink data").unwrap();

        assert!(!plain.matches(&note).unwrap());

        let annotated = DiskState::read(&note).unwrap();

        fs::write(&companion, "changed ink").unwrap();

        assert!(!annotated.matches(&note).unwrap());

        fs::remove_file(&companion).unwrap();

        assert!(!annotated.matches(&note).unwrap());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deleted_original_is_detected() {
        let root = temporary_folder();
        let note = root.join("Note.md");

        fs::write(&note, "# Note").unwrap();

        let state = DiskState::read(&note).unwrap();

        fs::remove_file(&note).unwrap();

        assert_eq!(
            state.matches(&note).unwrap_err().kind(),
            io::ErrorKind::NotFound,
        );

        fs::remove_dir_all(root).unwrap();
    }
}
