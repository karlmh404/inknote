use gtk::prelude::*;

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn markdown_files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut notes = Vec::new();

    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();

        let is_markdown = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));

        if entry.file_type()?.is_file() && is_markdown {
            notes.push(path);
        }
    }

    notes.sort();

    Ok(notes)
}

pub(crate) struct Notebook {
    panel: gtk::Box,
    list: gtk::ListBox,
    title: gtk::Label,
    status: gtk::Label,
    folder: RefCell<Option<PathBuf>>,
    notes: Rc<RefCell<Vec<PathBuf>>>,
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
            folder: RefCell::new(None),
            notes: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub(crate) fn widget(&self) -> &gtk::Box {
        &self.panel
    }

    pub(crate) fn folder(&self) -> Option<PathBuf> {
        self.folder.borrow().clone()
    }

    pub(crate) fn set_folder(&self, folder: PathBuf) -> io::Result<()> {
        let notes = markdown_files(&folder)?;

        let name = folder
            .file_name()
            .unwrap_or(folder.as_os_str())
            .to_string_lossy();

        self.title.set_label(&name);
        self.title.set_tooltip_text(Some(&folder.to_string_lossy()));

        self.folder.replace(Some(folder));
        self.populate(notes);

        Ok(())
    }

    pub(crate) fn refresh(&self) {
        let Some(folder) = self.folder() else {
            return;
        };

        match markdown_files(&folder) {
            Ok(notes) => self.populate(notes),
            Err(error) => {
                self.populate(Vec::new());

                self.status
                    .set_label(&format!("Cannot read folder: {error}"));
            }
        }
    }

    fn populate(&self, notes: Vec<PathBuf>) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }

        for path in &notes {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();

            let label = gtk::Label::new(Some(&name));

            label.set_xalign(0.0);
            label.set_margin_top(8);
            label.set_margin_bottom(8);
            label.set_margin_start(8);
            label.set_margin_end(8);

            label.set_ellipsize(gtk::pango::EllipsizeMode::End);

            let row = gtk::ListBoxRow::new();

            row.set_child(Some(&label));
            row.set_tooltip_text(Some(&path.to_string_lossy()));

            self.list.append(&row);
        }

        if notes.is_empty() {
            self.status.set_label("No notes yet");
        } else {
            self.status.set_label(&format!("{} notes", notes.len()));
        }

        self.notes.replace(notes);
    }

    pub(crate) fn connect_open(&self, callback: impl Fn(PathBuf) + 'static) {
        let notes = Rc::clone(&self.notes);

        self.list.connect_row_activated(move |_, row| {
            let Ok(index) = usize::try_from(row.index()) else {
                return;
            };

            let path = notes.borrow().get(index).cloned();

            if let Some(path) = path {
                callback(path);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_markdown_files_in_sorted_order() {
        let folder = gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap();

        fs::write(folder.join("B.md"), "").unwrap();
        fs::write(folder.join("A.MD"), "").unwrap();

        fs::write(folder.join("A.md.ink.json"), "{}").unwrap();

        fs::write(folder.join("other.txt"), "").unwrap();

        fs::create_dir(folder.join("folder.md")).unwrap();

        assert_eq!(
            markdown_files(&folder).unwrap(),
            vec![folder.join("A.MD"), folder.join("B.md"),],
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn empty_notebook_has_no_notes() {
        let folder = gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap();

        assert!(markdown_files(&folder).unwrap().is_empty());

        fs::remove_dir(folder).unwrap();
    }
}
