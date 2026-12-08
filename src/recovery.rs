use crate::document;

use gtk::glib;
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SAVE_INTERVAL: u32 = 5;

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

impl Recovery {
    pub(crate) fn schedule(&self, callback: impl FnOnce() + 'static) {
        let mut pending = self.pending.borrow_mut();

        if pending.is_none() {
            *pending = Some(glib::timeout_add_seconds_local_once(
                SAVE_INTERVAL,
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
