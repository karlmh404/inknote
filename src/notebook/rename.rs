use crate::ink::storage::sidecar_path;

use gtk::gio;
use gtk::gio::prelude::*;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn validated_name(name: &str) -> io::Result<&str> {
    let name = name.trim();

    if name.is_empty()
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter a valid name",
        ));
    }

    Ok(name)
}

fn ensure_available(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("Already exists: {}", path.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(super) fn move_file(source: &Path, target: &Path) -> io::Result<()> {
    gio::File::for_path(source)
        .move_(
            &gio::File::for_path(target),
            gio::FileCopyFlags::NO_FALLBACK_FOR_MOVE,
            gio::Cancellable::NONE,
            None,
        )
        .map_err(io::Error::other)
}

pub(super) fn note(folder: &Path, source: &Path, name: &str) -> io::Result<PathBuf> {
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

    let name = validated_name(name)?;

    let filename = if Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        name.to_owned()
    } else {
        format!("{name}.md")
    };

    let target = folder.join(filename);

    relocate_note(source, target)
}

pub(super) fn relocate_note(source: &Path, target: PathBuf) -> io::Result<PathBuf> {
    if !fs::symlink_metadata(source)?.is_file()
        || !source
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(io::Error::other("Invalid Markdown note"));
    }

    if source == target {
        return Ok(target);
    }

    let old_ink = sidecar_path(source);
    let new_ink = sidecar_path(&target);

    ensure_available(&target)?;
    ensure_available(&new_ink)?;

    let has_ink = match fs::symlink_metadata(&old_ink) {
        Ok(metadata) if metadata.is_file() => true,
        Ok(_) => return Err(io::Error::other("Ink companion is not a regular file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };

    if has_ink {
        move_file(&old_ink, &new_ink)?;
    }

    if let Err(error) = move_file(source, &target) {
        if has_ink && let Err(rollback) = move_file(&new_ink, &old_ink) {
            return Err(io::Error::other(format!(
                "Move failed: {error}. \
                 Ink rollback also failed: {rollback}. \
                 Your ink file remains at {}",
                new_ink.display(),
            )));
        }

        return Err(error);
    }

    Ok(target)
}

pub(super) fn folder(source: &Path, name: &str) -> io::Result<PathBuf> {
    let name = validated_name(name)?;

    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Cannot rename this folder"))?;

    let target = parent.join(name);

    relocate_folder(source, target)
}

pub(super) fn relocate_folder(source: &Path, target: PathBuf) -> io::Result<PathBuf> {
    if !fs::symlink_metadata(source)?.is_dir() {
        return Err(io::Error::other("Invalid source folder"));
    }

    if target == source {
        return Ok(target);
    }

    ensure_available(&target)?;
    move_file(source, &target)?;

    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_folder() -> PathBuf {
        gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap()
    }

    #[test]
    fn renames_markdown_and_ink_together() {
        let root = temporary_folder();
        let source = root.join("Physics.md");

        fs::write(&source, "# Physics").unwrap();
        fs::write(sidecar_path(&source), "ink data").unwrap();

        let target = note(&root, &source, "Mechanics").unwrap();

        assert_eq!(target, root.join("Mechanics.md"));
        assert!(!source.exists());
        assert!(!sidecar_path(&source).exists());

        assert_eq!(fs::read_to_string(&target).unwrap(), "# Physics",);

        assert_eq!(
            fs::read_to_string(sidecar_path(&target)).unwrap(),
            "ink data",
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_to_overwrite_existing_note() {
        let root = temporary_folder();

        let source = root.join("Original.md");
        let target = root.join("Existing.md");

        fs::write(&source, "original").unwrap();
        fs::write(&target, "existing").unwrap();

        assert!(note(&root, &source, "Existing").is_err());

        assert_eq!(fs::read_to_string(&source).unwrap(), "original",);

        assert_eq!(fs::read_to_string(&target).unwrap(), "existing",);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_to_overwrite_orphaned_ink() {
        let root = temporary_folder();
        let source = root.join("Original.md");

        fs::write(&source, "original").unwrap();

        let target = root.join("Existing.md");
        fs::write(sidecar_path(&target), "existing ink").unwrap();

        assert!(note(&root, &source, "Existing").is_err());

        assert!(source.exists());

        assert_eq!(
            fs::read_to_string(sidecar_path(&target)).unwrap(),
            "existing ink",
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_names_are_rejected() {
        for name in ["", ".", "..", ".hidden", "../outside", "A/B", "A\\B"] {
            assert!(validated_name(name).is_err());
        }
    }

    #[test]
    fn renaming_folder_preserves_contents() {
        let root = temporary_folder();
        let source = root.join("Physics");

        fs::create_dir(&source).unwrap();
        fs::write(source.join("Notes.md"), "notes").unwrap();

        let target = folder(&source, "Mechanics").unwrap();

        assert!(!source.exists());

        assert_eq!(
            fs::read_to_string(target.join("Notes.md")).unwrap(),
            "notes",
        );

        fs::remove_dir_all(root).unwrap();
    }
}
