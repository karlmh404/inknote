use crate::ink::storage::sidecar_path;

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn copy_new(source: &Path, target: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(source)?.is_file() {
        return Err(io::Error::other("Source is not a regular file"));
    }

    let mut input = File::open(source)?;

    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;

    let result = io::copy(&mut input, &mut output).and_then(|_| output.sync_all());

    drop(output);

    if let Err(error) = result {
        fs::remove_file(target).map_err(|cleanup| {
            io::Error::other(format!("Copy failed: {error}. Cleanup failed: {cleanup}"))
        })?;

        return Err(error);
    }

    Ok(())
}

pub(super) fn note(source: &Path) -> io::Result<PathBuf> {
    if !fs::symlink_metadata(source)?.is_file() {
        return Err(io::Error::other("Invalid source note"));
    }

    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Invalid note location"))?;

    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| io::Error::other("Invalid note name"))?;

    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .filter(|value| value.eq_ignore_ascii_case("md"))
        .ok_or_else(|| io::Error::other("Not a Markdown note"))?;

    let source_ink = sidecar_path(source);
    let has_ink = exists(&source_ink)?;

    if has_ink && !fs::symlink_metadata(&source_ink)?.is_file() {
        return Err(io::Error::other("Ink companion is not a regular file"));
    }

    for index in 1..=10_000 {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!(" {index}")
        };

        let target = parent.join(format!("{stem} copy{suffix}.{extension}"));

        let target_ink = sidecar_path(&target);

        if exists(&target)? || exists(&target_ink)? {
            continue;
        }

        if has_ink {
            copy_new(&source_ink, &target_ink)?;
        }

        if let Err(error) = copy_new(source, &target) {
            if has_ink && let Err(cleanup) = fs::remove_file(&target_ink) {
                return Err(io::Error::other(format!(
                    "Duplication failed: {error}. \
                     Ink cleanup failed: {cleanup}"
                )));
            }

            return Err(error);
        }

        return Ok(target);
    }

    Err(io::Error::other("Cannot find an available duplicate name"))
}

fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    let mut pending = vec![(source.to_path_buf(), target.to_path_buf())];

    while let Some((source, target)) = pending.pop() {
        if !fs::symlink_metadata(&source)?.is_dir() {
            return Err(io::Error::other("Invalid source directory"));
        }

        for entry in fs::read_dir(&source)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let destination = target.join(entry.file_name());

            if kind.is_dir() {
                fs::create_dir(&destination)?;

                pending.push((entry.path(), destination));
            } else if kind.is_file() {
                copy_new(&entry.path(), &destination)?;
            } else {
                return Err(io::Error::other(format!(
                    "Unsupported file: {}",
                    entry.path().display()
                )));
            }
        }
    }

    Ok(())
}

pub(super) fn folder(source: &Path) -> io::Result<PathBuf> {
    if !fs::symlink_metadata(source)?.is_dir() {
        return Err(io::Error::other("Invalid source folder"));
    }

    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Invalid folder location"))?;

    let name = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| io::Error::other("Invalid folder name"))?;

    for index in 1..=10_000 {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!(" {index}")
        };

        let target = parent.join(format!("{name} copy{suffix}"));

        match fs::create_dir(&target) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                continue;
            }
            Err(error) => return Err(error),
        }

        if let Err(error) = copy_tree(source, &target) {
            if let Err(cleanup) = fs::remove_dir_all(&target) {
                return Err(io::Error::other(format!(
                    "Duplication failed: {error}. \
                     Cleanup failed: {cleanup}"
                )));
            }

            return Err(error);
        }

        return Ok(target);
    }

    Err(io::Error::other(
        "Cannot find an available duplicate folder name",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_folder() -> PathBuf {
        gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap()
    }

    #[test]
    fn duplicates_nested_folders_and_ink() {
        let root = temporary_folder();
        let source = root.join("Engineering");
        let nested = source.join("Projects");

        fs::create_dir_all(&nested).unwrap();

        let original = nested.join("Robotics.md");

        fs::write(&original, "# Robotics").unwrap();
        fs::write(sidecar_path(&original), "ink data").unwrap();

        let target = folder(&source).unwrap();
        let duplicate = target.join("Projects/Robotics.md");

        assert_eq!(target, root.join("Engineering copy"));

        assert_eq!(fs::read_to_string(&duplicate).unwrap(), "# Robotics",);

        assert_eq!(
            fs::read_to_string(sidecar_path(&duplicate)).unwrap(),
            "ink data",
        );

        assert!(original.exists());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicates_empty_folder() {
        let root = temporary_folder();
        let source = root.join("Empty");

        fs::create_dir(&source).unwrap();

        let target = folder(&source).unwrap();

        assert!(target.is_dir());
        assert_eq!(fs::read_dir(target).unwrap().count(), 0);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn repeated_folder_duplicates_preserve_existing_data() {
        let root = temporary_folder();
        let source = root.join("Engineering");

        fs::create_dir(&source).unwrap();

        let first = folder(&source).unwrap();

        fs::write(first.join("Keep.md"), "keep me").unwrap();

        let second = folder(&source).unwrap();

        assert_eq!(second, root.join("Engineering copy 2"),);

        assert_eq!(
            fs::read_to_string(first.join("Keep.md")).unwrap(),
            "keep me",
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folder_duplication_rejects_symbolic_links() {
        let root = temporary_folder();
        let source = root.join("Engineering");

        fs::create_dir(&source).unwrap();
        fs::write(source.join("Note.md"), "original").unwrap();

        std::os::unix::fs::symlink(&root, source.join("Link")).unwrap();

        assert!(folder(&source).is_err());
        assert!(!root.join("Engineering copy").exists());
        assert!(source.join("Note.md").exists());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicates_note_and_ink() {
        let root = temporary_folder();
        let source = root.join("Physics.md");

        fs::write(&source, "# Physics").unwrap();
        fs::write(sidecar_path(&source), "ink data").unwrap();

        let target = note(&source).unwrap();

        assert_eq!(target, root.join("Physics copy.md"));

        assert_eq!(fs::read(&source).unwrap(), fs::read(&target).unwrap(),);

        assert_eq!(
            fs::read(sidecar_path(&source)).unwrap(),
            fs::read(sidecar_path(&target)).unwrap(),
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn repeated_duplicates_do_not_overwrite() {
        let root = temporary_folder();
        let source = root.join("Physics.md");

        fs::write(&source, "original").unwrap();

        let first = note(&source).unwrap();
        fs::write(&first, "edited copy").unwrap();

        let second = note(&source).unwrap();

        assert_eq!(second, root.join("Physics copy 2.md"));

        assert_eq!(fs::read_to_string(first).unwrap(), "edited copy",);

        assert!(!sidecar_path(&second).exists());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn existing_ink_companions_are_preserved() {
        let root = temporary_folder();
        let source = root.join("Physics.md");

        fs::write(&source, "original").unwrap();

        let occupied = sidecar_path(&root.join("Physics copy.md"));

        fs::write(&occupied, "existing ink").unwrap();

        let target = note(&source).unwrap();

        assert_eq!(target, root.join("Physics copy 2.md"));

        assert_eq!(fs::read_to_string(occupied).unwrap(), "existing ink",);

        fs::remove_dir_all(root).unwrap();
    }
}
