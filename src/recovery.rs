use crate::document;

use gtk::glib;
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SAVE_INTERVAL: u32 = 1;

#[derive(Default)]
pub(crate) struct Recovery {
    directory: RefCell<Option<PathBuf>>,
    pending: RefCell<Option<glib::SourceId>>,
}

fn recovery_root() -> io::Result<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|path| path.join(".local/state"))
        })
        .ok_or_else(|| io::Error::other("Cannot locate state directory"))?;

    Ok(base.join("inknote").join("recovery"))
}

fn drafts_in(root: &Path, active: Option<&Path>) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    };

    let mut drafts = Vec::new();

    for entry in entries {
        let entry = entry?;
        let directory = entry.path();

        if active == Some(directory.as_path())
            || !entry.file_type()?.is_dir()
            || !entry.file_name().to_string_lossy().starts_with("session-")
        {
            continue;
        }

        let path = directory.join("draft.json");

        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => {
                let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);

                drafts.push((modified, path));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }

    drafts.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    Ok(drafts.into_iter().map(|(_, path)| path).collect())
}

// Remove a recovered draft only after its note was saved.
// Refuse removal if its contents changed in the meantime.
pub(crate) fn retire_draft(path: &Path, original: &str) -> io::Result<()> {
    if !fs::symlink_metadata(path)?.is_file() || fs::read_to_string(path)? != original {
        return Err(io::Error::other("Recovery draft changed; keeping it"));
    }

    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Invalid recovery path"))?;

    fs::remove_file(path)?;

    if fs::read_dir(parent)?.next().is_none() {
        fs::remove_dir(parent)?;
    }

    Ok(())
}

impl Recovery {
    pub(crate) fn drafts(&self) -> io::Result<Vec<PathBuf>> {
        let mut drafts = drafts_in(&recovery_root()?, self.directory.borrow().as_deref())?;

        drafts.retain(|path| {
            let Ok(original) = fs::read_to_string(path) else {
                return true;
            };

            let Ok(draft) = crate::ink::storage::decode_recovery(&original) else {
                return true;
            };

            if !draft.matches_saved() {
                return true;
            }

            // Keep the draft if safe removal fails.
            match retire_draft(path, &original) {
                Ok(()) => false,
                Err(error) => {
                    eprintln!("Cannot retire redundant draft: {error}");
                    true
                }
            }
        });

        Ok(drafts)
    }

    pub(crate) fn schedule(&self, callback: impl FnOnce() + 'static) {
        let mut pending = self.pending.borrow_mut();

        if pending.is_none() {
            *pending = Some(glib::timeout_add_local_once(
                std::time::Duration::from_secs(u64::from(SAVE_INTERVAL)),
                callback,
            ));
        }
    }

    pub(crate) fn timer_fired(&self) {
        self.pending.borrow_mut().take();
    }

    pub(crate) fn write(&self, content: &str) -> io::Result<()> {
        self.write_in(&recovery_root()?, content)
    }

    fn write_in(&self, root: &Path, content: &str) -> io::Result<()> {
        let directory = {
            let mut slot = self.directory.borrow_mut();

            if slot.is_none() {
                fs::create_dir_all(root)?;

                let directory = glib::mkdtemp(root.join("session-XXXXXX"))
                    .ok_or_else(|| io::Error::other("Cannot create recovery directory"))?;

                *slot = Some(directory);
            }

            slot.as_ref().unwrap().clone()
        };

        document::save(&directory.join("draft.json"), content).map_err(io::Error::other)
    }

    pub(crate) fn clear(&self) -> io::Result<()> {
        if let Some(source) = self.pending.borrow_mut().take() {
            source.remove();
        }

        let Some(directory) = self.directory.borrow_mut().take() else {
            return Ok(());
        };

        match fs::remove_file(directory.join("draft.json")) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }

        fs::remove_dir(directory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_folder() -> PathBuf {
        glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap()
    }

    #[test]
    fn discovery_excludes_active_session() {
        let root = temporary_folder();

        let first = Recovery::default();
        let second = Recovery::default();

        first.write_in(&root, "first").unwrap();
        second.write_in(&root, "second").unwrap();

        let active = first.directory.borrow().clone().unwrap();

        let drafts = drafts_in(&root, Some(&active)).unwrap();

        assert_eq!(drafts.len(), 1);
        assert!(!drafts[0].starts_with(&active));

        first.clear().unwrap();
        second.clear().unwrap();

        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn changed_draft_is_not_removed() {
        let root = temporary_folder();
        let session = root.join("session-test");

        fs::create_dir(&session).unwrap();

        let path = session.join("draft.json");

        fs::write(&path, "new content").unwrap();

        assert!(retire_draft(&path, "old content").is_err());
        assert!(path.exists());

        retire_draft(&path, "new content").unwrap();

        assert!(!session.exists());

        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn recovery_draft_can_be_updated() {
        let root = temporary_folder();
        let recovery = Recovery::default();

        recovery.write_in(&root, "first draft").unwrap();

        let directory = recovery.directory.borrow().clone().unwrap();

        recovery.write_in(&root, "second draft").unwrap();

        assert_eq!(
            fs::read_to_string(directory.join("draft.json")).unwrap(),
            "second draft",
        );

        assert_eq!(fs::read_dir(&root).unwrap().count(), 1,);

        recovery.clear().unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn recovery_sessions_are_independent() {
        let root = temporary_folder();

        let first = Recovery::default();
        let second = Recovery::default();

        first.write_in(&root, "first").unwrap();
        second.write_in(&root, "second").unwrap();

        assert_eq!(fs::read_dir(&root).unwrap().count(), 2,);

        first.clear().unwrap();

        assert_eq!(fs::read_dir(&root).unwrap().count(), 1,);

        second.clear().unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn clearing_recovery_is_idempotent() {
        let root = temporary_folder();
        let recovery = Recovery::default();

        recovery.write_in(&root, "draft").unwrap();

        recovery.clear().unwrap();
        recovery.clear().unwrap();

        assert_eq!(fs::read_dir(&root).unwrap().count(), 0,);

        fs::remove_dir(root).unwrap();
    }
}
