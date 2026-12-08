use gtk::prelude::*;

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Folder(PathBuf),
    Note(PathBuf),
}

impl Entry {
    fn path(&self) -> &Path {
        match self {
            Self::Folder(path) | Self::Note(path) => path,
        }
    }

    fn is_folder(&self) -> bool {
        matches!(self, Self::Folder(_))
    }
}

fn directory_entries(folder: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();

    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;

        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }

        if kind.is_dir() {
            entries.push(Entry::Folder(path));
        } else if kind.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            entries.push(Entry::Note(path));
        }
    }

    entries.sort_by(|a, b| {
        b.is_folder()
            .cmp(&a.is_folder())
            .then_with(|| a.path().cmp(b.path()))
    });

    Ok(entries)
}

fn checked_folder(root: &Path, folder: &Path) -> io::Result<PathBuf> {
    let folder = fs::canonicalize(folder)?;

    if !folder.starts_with(root) || !folder.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Folder is outside the notebook",
        ));
    }

    Ok(folder)
}

pub(crate) struct Notebook {
    panel: gtk::Box,
    list: gtk::ListBox,
    title: gtk::Label,
    status: gtk::Label,
    up: gtk::Button,
    root: RefCell<Option<PathBuf>>,
    folder: RefCell<Option<PathBuf>>,
    entries: Rc<RefCell<Vec<Entry>>>,
}

impl Notebook {
    pub(crate) fn new() -> Self {
        let panel = gtk::Box::new(gtk::Orientation::Vertical, 8);

        panel.set_size_request(180, -1);
        panel.set_margin_top(12);
        panel.set_margin_bottom(12);
        panel.set_margin_start(10);
        panel.set_margin_end(10);

        let title = gtk::Label::new(Some("Notebook"));
        title.set_xalign(0.0);
        title.add_css_class("heading");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);

        let status = gtk::Label::new(Some("Choose a notebook folder"));

        status.set_xalign(0.0);
        status.set_wrap(true);
        status.add_css_class("dim-label");

        let choose = gtk::Button::with_label("Open folder");
        choose.set_action_name(Some("win.notebook"));

        let up = gtk::Button::with_label("Parent folder");
        up.set_action_name(Some("win.parent-folder"));
        up.set_sensitive(false);

        let new_note = gtk::Button::with_label("+ New note");
        new_note.set_action_name(Some("win.new-note"));

        let refresh = gtk::Button::with_label("Refresh");
        refresh.set_action_name(Some("win.refresh-notebook"));

        let list = gtk::ListBox::new();

        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_activate_on_single_click(true);
        list.add_css_class("navigation-sidebar");

        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();

        panel.append(&title);
        panel.append(&choose);
        panel.append(&up);
        panel.append(&new_note);
        panel.append(&refresh);

        panel.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        panel.append(&status);
        panel.append(&scroll);

        Self {
            panel,
            list,
            title,
            status,
            up,
            root: RefCell::new(None),
            folder: RefCell::new(None),
            entries: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub(crate) fn widget(&self) -> &gtk::Box {
        &self.panel
    }

    pub(crate) fn folder(&self) -> Option<PathBuf> {
        self.folder.borrow().clone()
    }

    pub(crate) fn set_folder(&self, folder: PathBuf) -> io::Result<()> {
        let folder = fs::canonicalize(folder)?;
        let entries = directory_entries(&folder)?;

        self.root.replace(Some(folder.clone()));
        self.show_folder(folder, entries);

        Ok(())
    }

    pub(crate) fn navigate(&self, folder: &Path) -> io::Result<()> {
        let root = self
            .root
            .borrow()
            .clone()
            .ok_or_else(|| io::Error::other("No notebook is open"))?;

        let folder = checked_folder(&root, folder)?;
        let entries = directory_entries(&folder)?;

        self.show_folder(folder, entries);

        Ok(())
    }

    pub(crate) fn go_up(&self) -> io::Result<()> {
        let Some(folder) = self.folder() else {
            return Ok(());
        };

        if self.root.borrow().as_ref() == Some(&folder) {
            return Ok(());
        }

        if let Some(parent) = folder.parent() {
            self.navigate(parent)?;
        }

        Ok(())
    }

    fn show_folder(&self, folder: PathBuf, entries: Vec<Entry>) {
        let root = self.root.borrow();

        let is_root = root.as_ref() == Some(&folder);

        let name = folder
            .file_name()
            .unwrap_or(folder.as_os_str())
            .to_string_lossy();

        self.title.set_label(&name);

        self.title.set_tooltip_text(Some(&folder.to_string_lossy()));

        self.up.set_sensitive(!is_root);

        self.folder.replace(Some(folder));
        self.populate(entries);
    }

    pub(crate) fn refresh(&self) {
        let Some(folder) = self.folder() else {
            return;
        };

        if let Err(error) = self.navigate(&folder) {
            self.populate(Vec::new());

            self.status
                .set_label(&format!("Cannot read folder: {error}"));
        }
    }

    fn populate(&self, entries: Vec<Entry>) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }

        let folders = entries.iter().filter(|entry| entry.is_folder()).count();

        let notes = entries.len() - folders;

        for entry in &entries {
            let path = entry.path();

            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();

            let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);

            let icon = gtk::Image::from_icon_name(if entry.is_folder() {
                "folder-symbolic"
            } else {
                "text-x-generic-symbolic"
            });

            let label = gtk::Label::new(Some(&name));

            label.set_xalign(0.0);
            label.set_hexpand(true);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);

            content.set_margin_top(8);
            content.set_margin_bottom(8);
            content.set_margin_start(8);
            content.set_margin_end(8);

            content.append(&icon);
            content.append(&label);

            let row = gtk::ListBoxRow::new();

            row.set_child(Some(&content));
            row.set_tooltip_text(Some(&path.to_string_lossy()));

            self.list.append(&row);
        }

        self.status
            .set_label(&format!("{folders} folders · {notes} notes"));

        self.entries.replace(entries);
    }

    pub(crate) fn connect_open(&self, callback: impl Fn(Entry) + 'static) {
        let entries = Rc::clone(&self.entries);

        self.list.connect_row_activated(move |_, row| {
            let Ok(index) = usize::try_from(row.index()) else {
                return;
            };

            let entry = entries.borrow().get(index).cloned();

            if let Some(entry) = entry {
                callback(entry);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_folder() -> PathBuf {
        gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap()
    }

    #[test]
    fn folders_appear_before_markdown_notes() {
        let folder = temporary_folder();

        fs::create_dir(folder.join("Physics")).unwrap();
        fs::write(folder.join("B.md"), "").unwrap();
        fs::write(folder.join("A.MD"), "").unwrap();
        fs::write(folder.join("A.md.ink.json"), "{}").unwrap();
        fs::write(folder.join("other.txt"), "").unwrap();
        fs::write(folder.join(".hidden.md"), "").unwrap();

        assert_eq!(
            directory_entries(&folder).unwrap(),
            vec![
                Entry::Folder(folder.join("Physics")),
                Entry::Note(folder.join("A.MD")),
                Entry::Note(folder.join("B.md")),
            ],
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nested_notes_can_be_listed() {
        let folder = temporary_folder();
        let nested = folder.join("Mathematics");

        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("Algebra.md"), "").unwrap();

        assert_eq!(
            directory_entries(&nested).unwrap(),
            vec![Entry::Note(nested.join("Algebra.md"))],
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn navigation_cannot_escape_notebook_root() {
        let folder = temporary_folder();
        let root = fs::canonicalize(&folder).unwrap();

        assert_eq!(
            checked_folder(&root, root.parent().unwrap())
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied,
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn symbolic_links_are_not_listed() {
        let folder = temporary_folder();

        std::os::unix::fs::symlink("/tmp", folder.join("external")).unwrap();

        assert!(directory_entries(&folder).unwrap().is_empty());

        fs::remove_dir_all(folder).unwrap();
    }
}
