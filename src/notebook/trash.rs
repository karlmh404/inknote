use super::rename::move_file;
use crate::ink::storage::sidecar_path;

use gtk::gio;
use gtk::gio::prelude::*;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn send_to_trash(path: &Path) -> io::Result<()> {
    gio::File::for_path(path)
        .trash(gio::Cancellable::NONE)
        .map_err(io::Error::other)
}

pub(super) fn note(folder: &Path, source: &Path) -> io::Result<()> {
    trash_note_with(folder, source, send_to_trash)
}

fn trash_note_with(
    folder: &Path,
    source: &Path,
    trash: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    if source.parent() != Some(folder)
        || !fs::symlink_metadata(source)?.is_file()
        || !source
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Open a Markdown note in the current folder first",
        ));
    }

    let ink = sidecar_path(source);

    match fs::symlink_metadata(&ink) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => {
            return Err(io::Error::other("Ink companion is not a regular file"));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return trash(source);
        }
        Err(error) => return Err(error),
    }

    let filename = source
        .file_name()
        .ok_or_else(|| io::Error::other("Invalid note name"))?;

    // Keep the recovery folder on the same filesystem.
    let bundle = gtk::glib::mkdtemp(folder.join("InkNote recovery-XXXXXX"))
        .ok_or_else(|| io::Error::other("Cannot create recovery folder"))?;

    let bundled_note = bundle.join(filename);
    let bundled_ink = sidecar_path(&bundled_note);

    let operations = [(source.to_path_buf(), bundled_note), (ink, bundled_ink)];

    let mut moved = Vec::new();

    for (original, target) in operations {
        if let Err(error) = move_file(&original, &target) {
            return Err(rollback(&bundle, &moved, error));
        }

        moved.push((original, target));
    }

    if let Err(error) = trash(&bundle) {
        return Err(rollback(&bundle, &moved, error));
    }

    Ok(())
}

fn rollback(bundle: &Path, moved: &[(PathBuf, PathBuf)], cause: io::Error) -> io::Error {
    let mut errors = Vec::new();

    for (original, target) in moved.iter().rev() {
        if let Err(error) = move_file(target, original) {
            errors.push(error.to_string());
        }
    }

    if errors.is_empty() {
        if let Err(error) = fs::remove_dir(bundle) {
            errors.push(error.to_string());
        }
    }

    if errors.is_empty() {
        cause
    } else {
        io::Error::other(format!(
            "Trash operation failed: {cause}. \
             Recovery incomplete: {}. \
             Check recovery folder: {}",
            errors.join("; "),
            bundle.display(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_folder() -> PathBuf {
        gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap()
    }

    #[test]
    fn plain_note_is_trashed_directly() {
        let root = temporary_folder();
        let source = root.join("Note.md");

        fs::write(&source, "# Note").unwrap();

        trash_note_with(&root, &source, |path| {
            assert_eq!(path, source.as_path());
            Ok(())
        })
        .unwrap();

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn note_and_ink_are_bundled_together() {
        let root = temporary_folder();
        let source = root.join("Physics.md");

        fs::write(&source, "# Physics").unwrap();
        fs::write(sidecar_path(&source), "drawings").unwrap();

        trash_note_with(&root, &source, |bundle| {
            assert!(bundle.is_dir());

            assert_eq!(
                fs::read_to_string(bundle.join("Physics.md")).unwrap(),
                "# Physics",
            );

            assert_eq!(
                fs::read_to_string(bundle.join("Physics.md.ink.json")).unwrap(),
                "drawings",
            );

            Ok(())
        })
        .unwrap();

        assert!(!source.exists());
        assert!(!sidecar_path(&source).exists());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_trash_restores_both_files() {
        let root = temporary_folder();
        let source = root.join("Physics.md");

        fs::write(&source, "# Physics").unwrap();
        fs::write(sidecar_path(&source), "drawings").unwrap();

        let result = trash_note_with(&root, &source, |_| {
            Err(io::Error::other("Simulated trash failure"))
        });

        assert!(result.is_err());

        assert_eq!(fs::read_to_string(&source).unwrap(), "# Physics",);

        assert_eq!(
            fs::read_to_string(sidecar_path(&source)).unwrap(),
            "drawings",
        );

        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn symbolic_link_companion_is_rejected() {
        let root = temporary_folder();
        let source = root.join("Note.md");

        fs::write(&source, "note").unwrap();

        std::os::unix::fs::symlink(&source, sidecar_path(&source)).unwrap();

        assert!(
            trash_note_with(&root, &source, |_| {
                panic!("Invalid companion must not be trashed")
            })
            .is_err()
        );

        assert!(source.exists());

        fs::remove_dir_all(root).unwrap();
    }
}
