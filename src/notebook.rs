mod duplicate;
mod rename;
mod search;
mod trash;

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

#[derive(Clone, Copy)]
pub(crate) enum ContextAction {
    Rename,
    Duplicate,
    Move,
    Trash,
}

type ContextCallback = Rc<RefCell<Option<Box<dyn Fn(Entry, ContextAction)>>>>;

impl Entry {
    pub(crate) fn path(&self) -> &Path {
        match self {
            Self::Folder(path) | Self::Note(path) => path,
        }
    }

    pub(crate) fn is_folder(&self) -> bool {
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

fn checked_entry(root: &Path, entry: &Entry) -> io::Result<PathBuf> {
    let source = entry.path();

    if source == root {
        return Err(io::Error::other("Cannot modify the notebook root"));
    }

    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Invalid entry path"))?;

    if checked_folder(root, parent)? != parent {
        return Err(io::Error::other("Invalid notebook entry location"));
    }

    let metadata = fs::symlink_metadata(source)?;

    if (entry.is_folder() && !metadata.is_dir()) || (!entry.is_folder() && !metadata.is_file()) {
        return Err(io::Error::other("The notebook entry has changed"));
    }

    Ok(parent.to_path_buf())
}

fn relocate_entry(root: &Path, entry: &Entry, destination: &Path) -> io::Result<PathBuf> {
    checked_entry(root, entry)?;

    let destination = checked_folder(root, destination)?;
    let source = entry.path();

    let filename = source
        .file_name()
        .ok_or_else(|| io::Error::other("Invalid entry name"))?;

    let target = destination.join(filename);

    if entry.is_folder() {
        if destination.starts_with(source) {
            return Err(io::Error::other("Cannot move a folder into itself"));
        }

        rename::relocate_folder(source, target)
    } else {
        rename::relocate_note(source, target)
    }
}

fn create_subfolder(root: &Path, parent: &Path, name: &str) -> io::Result<()> {
    let name = name.trim();

    if name.is_empty()
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter a valid folder name",
        ));
    }

    let parent = checked_folder(root, parent)?;

    fs::create_dir(parent.join(name))
}

fn action_content(icon: &str, label: &str) -> gtk::Box {
    use crate::ui::{ToolIcon, icon_widget};

    let content = gtk::Box::new(gtk::Orientation::Vertical, 3);

    content.set_halign(gtk::Align::Center);
    content.set_valign(gtk::Align::Center);

    let symbol = match icon {
        "document-new-symbolic" => Some(ToolIcon::NewNote),
        "folder-new-symbolic" => Some(ToolIcon::NewFolder),
        "document-edit-symbolic" => Some(ToolIcon::Rename),
        "user-trash-symbolic" => Some(ToolIcon::Trash),
        _ => None,
    };

    if let Some(symbol) = symbol {
        content.append(&icon_widget(symbol));
    }

    let caption = gtk::Label::new(Some(label));
    caption.add_css_class("ink-sidebar-caption");
    content.append(&caption);

    content
}

pub(crate) struct Notebook {
    panel: gtk::Box,
    list: gtk::ListBox,
    title: gtk::Label,
    status: gtk::Label,
    up: gtk::Button,
    folder_name: gtk::Entry,
    folder_popup: gtk::Popover,
    search: gtk::SearchEntry,
    search_index: RefCell<Option<search::SearchIndex>>,
    root: RefCell<Option<PathBuf>>,
    active_note: RefCell<Option<PathBuf>>,
    folder: RefCell<Option<PathBuf>>,
    entries: Rc<RefCell<Vec<Entry>>>,
    context_callback: ContextCallback,
}

impl Notebook {
    pub(crate) fn new() -> Self {
        let panel = gtk::Box::new(gtk::Orientation::Vertical, 8);

        panel.set_size_request(180, -1);
        panel.add_css_class("ink-sidebar");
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

        let up = gtk::Button::with_label("Parent folder");
        up.set_action_name(Some("win.parent-folder"));
        up.set_sensitive(false);

        let new_note = gtk::Button::with_label("+ New note");
        new_note.set_action_name(Some("win.new-note"));

        let folder_name = gtk::Entry::new();

        folder_name.set_placeholder_text(Some("Folder name"));

        let create = gtk::Button::with_label("Create folder");

        create.set_action_name(Some("win.new-folder"));
        create.add_css_class("suggested-action");

        let folder_form = gtk::Box::new(gtk::Orientation::Vertical, 8);

        folder_form.set_margin_top(12);
        folder_form.set_margin_bottom(12);
        folder_form.set_margin_start(12);
        folder_form.set_margin_end(12);

        folder_form.append(&folder_name);
        folder_form.append(&create);

        let folder_popup = gtk::Popover::new();
        folder_popup.set_child(Some(&folder_form));

        let new_folder = gtk::MenuButton::new();
        new_folder.set_label("+ New folder");
        new_folder.set_popover(Some(&folder_popup));

        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Search notes"));

        let list = gtk::ListBox::new();

        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_activate_on_single_click(true);
        list.add_css_class("navigation-sidebar");

        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();

        // Navigation header.

        title.set_hexpand(true);
        title.add_css_class("ink-notebook-title");

        let theme = gtk::IconTheme::for_display(&panel.display());

        if theme.has_icon("go-up-symbolic") {
            up.set_icon_name("go-up-symbolic");
        } else {
            up.set_label("Up");
        }

        up.add_css_class("ink-sidebar-nav");
        up.set_size_request(36, 40);
        up.set_tooltip_text(Some("Parent folder"));

        let overflow = gtk::gio::Menu::new();

        overflow.append(Some("Open notebook folder"), Some("win.notebook"));

        overflow.append(Some("Refresh notebook"), Some("win.refresh-notebook"));

        overflow.append(Some("Recover drafts"), Some("win.recover"));

        let more = gtk::MenuButton::new();

        if theme.has_icon("view-more-symbolic") {
            more.set_icon_name("view-more-symbolic");
        } else {
            more.set_label("More");
        }

        more.set_menu_model(Some(&overflow));
        more.set_always_show_arrow(false);
        more.set_size_request(44, 44);
        more.set_valign(gtk::Align::Center);
        more.add_css_class("ink-entry-menu");
        more.set_tooltip_text(Some("Notebook options"));
        more.add_css_class("ink-sidebar-nav");

        let navigation = gtk::Box::new(gtk::Orientation::Horizontal, 4);

        more.set_margin_end(20);

        navigation.append(&up);
        navigation.append(&title);
        navigation.append(&more);

        // Compact file-management controls.

        new_note.set_child(Some(&action_content("document-new-symbolic", "Note")));

        new_note.set_tooltip_text(Some("Create new note"));
        new_note.add_css_class("ink-sidebar-action");
        new_note.set_size_request(42, 48);

        new_folder.set_child(Some(&action_content("folder-new-symbolic", "Folder")));

        new_folder.set_always_show_arrow(false);
        new_folder.set_tooltip_text(Some("Create folder"));
        new_folder.add_css_class("ink-sidebar-action");
        new_folder.set_size_request(42, 48);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 2);

        actions.set_homogeneous(true);

        actions.append(&new_note);
        actions.append(&new_folder);

        // Give the document list the remaining vertical space.

        list.add_css_class("ink-notes");
        search.add_css_class("ink-notebook-search");
        status.add_css_class("ink-notebook-status");

        panel.append(&navigation);
        panel.append(&actions);
        panel.append(&search);

        panel.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        panel.append(&scroll);
        panel.append(&status);

        Self {
            panel,
            list,
            title,
            status,
            up,
            folder_name,
            folder_popup,
            search,
            search_index: RefCell::new(None),
            root: RefCell::new(None),
            active_note: RefCell::new(None),
            folder: RefCell::new(None),
            entries: Rc::new(RefCell::new(Vec::new())),
            context_callback: Rc::new(RefCell::new(None)),
        }
    }

    pub(crate) fn widget(&self) -> &gtk::Box {
        &self.panel
    }

    pub(crate) fn set_active_note(&self, path: Option<&Path>) {
        if self.active_note.borrow().as_deref() == path {
            return;
        }

        self.active_note.replace(path.map(Path::to_path_buf));
        self.update_active_row();
    }

    fn update_active_row(&self) {
        let active = self.active_note.borrow();
        let entries = self.entries.borrow();

        for (index, entry) in entries.iter().enumerate() {
            let Ok(index) = i32::try_from(index) else {
                break;
            };

            if let Some(row) = self.list.row_at_index(index) {
                let selected = match entry {
                    Entry::Note(path) => active.as_ref() == Some(path),
                    Entry::Folder(_) => false,
                };

                if selected {
                    row.add_css_class("ink-active-note");
                } else {
                    row.remove_css_class("ink-active-note");
                }
            }
        }
    }

    pub(crate) fn root(&self) -> Option<PathBuf> {
        self.root.borrow().clone()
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
        self.search_index.borrow_mut().take();

        if !self.search.text().is_empty() {
            self.search.set_text("");
        }

        self.populate(entries);
    }

    pub(crate) fn create_folder(&self) -> io::Result<()> {
        let root = self
            .root
            .borrow()
            .clone()
            .ok_or_else(|| io::Error::other("Open a notebook first"))?;

        let parent = self
            .folder()
            .ok_or_else(|| io::Error::other("No folder selected"))?;

        let name = self.folder_name.text();

        create_subfolder(&root, &parent, name.as_str())?;

        self.folder_name.set_text("");
        self.folder_popup.popdown();

        self.refresh();

        Ok(())
    }

    pub(crate) fn rename_entry(&self, entry: &Entry, name: &str) -> io::Result<PathBuf> {
        let root = self
            .root()
            .ok_or_else(|| io::Error::other("Open a notebook first"))?;

        let source = entry.path();
        let parent = checked_entry(&root, entry)?;

        let target = if entry.is_folder() {
            rename::folder(source, name)?
        } else {
            rename::note(&parent, source, name)?
        };

        if entry.is_folder()
            && let Some(folder) = self.folder()
            && let Ok(relative) = folder.strip_prefix(source)
        {
            self.show_folder(target.join(relative), Vec::new());
        }

        self.refresh();

        Ok(target)
    }

    pub(crate) fn duplicate_note(&self, entry: &Entry) -> io::Result<PathBuf> {
        let root = self
            .root()
            .ok_or_else(|| io::Error::other("Open a notebook first"))?;

        checked_entry(&root, entry)?;

        if entry.is_folder() {
            return Err(io::Error::other("Select a note"));
        }

        let target = duplicate::note(entry.path())?;

        self.refresh();

        Ok(target)
    }

    pub(crate) fn move_entry(&self, entry: &Entry, destination: &Path) -> io::Result<PathBuf> {
        let root = self
            .root()
            .ok_or_else(|| io::Error::other("Open a notebook first"))?;

        let target = relocate_entry(&root, entry, destination)?;

        if entry.is_folder()
            && let Some(folder) = self.folder()
            && let Ok(relative) = folder.strip_prefix(entry.path())
        {
            self.show_folder(target.join(relative), Vec::new());
        }

        self.refresh();

        Ok(target)
    }

    pub(crate) fn trash_entry(&self, entry: &Entry) -> io::Result<()> {
        let root = self
            .root()
            .ok_or_else(|| io::Error::other("Open a notebook first"))?;

        let source = entry.path();
        let parent = checked_entry(&root, entry)?;

        if entry.is_folder() {
            trash::send_to_trash(source)?;

            if self
                .folder()
                .is_some_and(|folder| folder.starts_with(source))
            {
                self.show_folder(parent, Vec::new());
            }
        } else {
            trash::note(&parent, source)?;
        }

        self.refresh();

        Ok(())
    }

    pub(crate) fn refresh(&self) {
        self.search_index.borrow_mut().take();

        if !self.search.text().trim().is_empty() {
            self.update_search();
            return;
        }

        let Some(folder) = self.folder() else {
            return;
        };

        if let Err(error) = self.navigate(&folder) {
            self.populate(Vec::new());

            self.status
                .set_label(&format!("Cannot read folder: {error}"));
        }
    }

    pub(crate) fn connect_search(&self, callback: impl Fn() + 'static) {
        self.search.connect_search_changed(move |_| {
            callback();
        });
    }

    pub(crate) fn update_search(&self) {
        let query = self.search.text();

        if query.trim().is_empty() {
            self.refresh();
            return;
        }

        let Some(root) = self.root.borrow().clone() else {
            self.status.set_label("Open a notebook first");
            return;
        };

        if self.search_index.borrow().is_none() {
            match search::SearchIndex::scan(&root) {
                Ok(index) => {
                    self.search_index.replace(Some(index));
                }
                Err(error) => {
                    self.populate(Vec::new());
                    self.status.set_label(&format!("Search failed: {error}"));
                    return;
                }
            }
        }

        let (results, total, truncated) = {
            let index = self.search_index.borrow();

            let Some(index) = index.as_ref() else {
                return;
            };

            let (results, total) = index.matching(&query);

            (results, total, index.truncated)
        };

        let shown = results.len();

        self.populate_entries(results.into_iter().map(Entry::Note).collect(), true);

        let mut status = if total > shown {
            format!("Showing {shown} of {total} matches")
        } else {
            format!("{total} matches")
        };

        if truncated {
            status.push_str(" · Scan limit reached");
        }

        self.status.set_label(&status);
    }

    pub(crate) fn reveal_note(&self, path: &Path) -> io::Result<()> {
        let Some(parent) = path.parent() else {
            return Ok(());
        };

        if self.folder().as_deref() != Some(parent) || !self.search.text().trim().is_empty() {
            self.navigate(parent)?;
        }

        Ok(())
    }

    fn populate(&self, entries: Vec<Entry>) {
        self.populate_entries(entries, false);
    }

    fn populate_entries(&self, entries: Vec<Entry>, relative_paths: bool) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }

        let folders = entries.iter().filter(|entry| entry.is_folder()).count();

        let notes = entries.len() - folders;

        for entry in &entries {
            let path = entry.path();

            let root = self.root.borrow();

            let name = if relative_paths {
                root.as_ref()
                    .and_then(|root| path.strip_prefix(root).ok())
                    .unwrap_or(path)
                    .with_extension("")
                    .to_string_lossy()
                    .into_owned()
            } else if entry.is_folder() {
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            } else {
                path.file_stem()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            };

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

            content.set_margin_top(2);
            content.set_margin_bottom(2);
            content.set_margin_start(8);
            content.set_margin_end(8);

            let open_content = gtk::Box::new(gtk::Orientation::Horizontal, 8);

            open_content.append(&icon);
            open_content.append(&label);

            let open_button = gtk::Button::new();
            open_button.set_child(Some(&open_content));
            open_button.set_hexpand(true);
            open_button.set_size_request(-1, 44);
            open_button.add_css_class("flat");
            open_button.add_css_class("ink-entry-open");

            content.append(&open_button);

            let row = gtk::ListBoxRow::new();

            row.set_activatable(false);
            row.set_selectable(false);

            let weak_list = self.list.downgrade();
            let weak_row = row.downgrade();

            open_button.connect_clicked(move |_| {
                if let (Some(list), Some(row)) = (weak_list.upgrade(), weak_row.upgrade()) {
                    list.emit_by_name::<()>("row-activated", &[&row]);
                }
            });

            row.set_child(Some(&content));
            row.set_tooltip_text(Some(&path.to_string_lossy()));

            let model = gtk::gio::Menu::new();
            model.append(Some("Rename"), Some("entry.rename"));

            if !entry.is_folder() {
                model.append(Some("Duplicate"), Some("entry.duplicate"));
            }
            model.append(Some("Move to…"), Some("entry.move"));
            model.append(Some("Move to Trash"), Some("entry.trash"));

            let menu = gtk::MenuButton::new();
            menu.set_icon_name("view-more-symbolic");
            menu.set_always_show_arrow(false);
            menu.set_menu_model(Some(&model));
            menu.set_tooltip_text(Some("File options"));
            menu.set_size_request(44, 44);
            menu.set_valign(gtk::Align::Center);
            menu.add_css_class("ink-entry-menu");

            content.append(&menu);

            let group = gtk::gio::SimpleActionGroup::new();

            for (name, operation) in [
                ("rename", ContextAction::Rename),
                ("duplicate", ContextAction::Duplicate),
                ("move", ContextAction::Move),
                ("trash", ContextAction::Trash),
            ] {
                let action = gtk::gio::SimpleAction::new(name, None);
                let callback = Rc::clone(&self.context_callback);
                let entry = entry.clone();

                action.connect_activate(move |_, _| {
                    if let Some(callback) = callback.borrow().as_ref() {
                        callback(entry.clone(), operation);
                    }
                });

                group.add_action(&action);
            }

            row.insert_action_group("entry", Some(&group));

            // Desktop right-click.
            let right = gtk::GestureClick::new();
            right.set_button(3);
            right.set_propagation_phase(gtk::PropagationPhase::Capture);

            let weak_menu = menu.downgrade();

            right.connect_pressed(move |gesture, _, _, _| {
                gesture.set_state(gtk::EventSequenceState::Claimed);

                if let Some(menu) = weak_menu.upgrade() {
                    menu.popup();
                }
            });

            row.add_controller(right);

            // Touchscreen long-press.
            let hold = gtk::GestureLongPress::new();
            hold.set_touch_only(true);
            hold.set_propagation_phase(gtk::PropagationPhase::Capture);

            let weak_menu = menu.downgrade();

            hold.connect_pressed(move |gesture, _, _| {
                gesture.set_state(gtk::EventSequenceState::Claimed);

                if let Some(menu) = weak_menu.upgrade() {
                    menu.popup();
                }
            });

            open_button.add_controller(hold);

            self.list.append(&row);
        }

        self.status
            .set_label(&format!("{folders} folders · {notes} notes"));

        self.entries.replace(entries);
        self.update_active_row();
    }

    pub(crate) fn connect_context(&self, callback: impl Fn(Entry, ContextAction) + 'static) {
        self.context_callback.replace(Some(Box::new(callback)));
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
    fn context_actions_validate_entry_location() {
        let folder = temporary_folder();
        let root = fs::canonicalize(&folder).unwrap();

        let nested = root.join("Nested");
        fs::create_dir(&nested).unwrap();

        let note = nested.join("Test.md");
        fs::write(&note, "test").unwrap();

        assert_eq!(checked_entry(&root, &Entry::Note(note)).unwrap(), nested,);

        assert!(checked_entry(&root, &Entry::Folder(root.clone())).is_err());

        assert!(
            checked_entry(&root, &Entry::Folder(root.parent().unwrap().to_path_buf())).is_err()
        );

        let link = root.join("Link");
        std::os::unix::fs::symlink(&nested, &link).unwrap();

        assert!(checked_entry(&root, &Entry::Folder(link)).is_err());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn moves_note_and_ink_together() {
        use crate::ink::storage::sidecar_path;

        let temporary = temporary_folder();
        let root = fs::canonicalize(&temporary).unwrap();

        let source = root.join("Physics.md");
        let destination = root.join("Archive");

        fs::create_dir(&destination).unwrap();
        fs::write(&source, "# Physics").unwrap();
        fs::write(sidecar_path(&source), "ink data").unwrap();

        let target = relocate_entry(&root, &Entry::Note(source.clone()), &destination).unwrap();

        assert_eq!(target, destination.join("Physics.md"));
        assert!(!source.exists());
        assert!(!sidecar_path(&source).exists());
        assert_eq!(fs::read_to_string(&target).unwrap(), "# Physics");
        assert_eq!(
            fs::read_to_string(sidecar_path(&target)).unwrap(),
            "ink data",
        );

        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn moves_folder_with_contents() {
        let temporary = temporary_folder();
        let root = fs::canonicalize(&temporary).unwrap();

        let source = root.join("Physics");
        let destination = root.join("Archive");

        fs::create_dir(&source).unwrap();
        fs::create_dir(&destination).unwrap();

        fs::write(source.join("Notes.md"), "notes").unwrap();

        let target = relocate_entry(&root, &Entry::Folder(source.clone()), &destination).unwrap();

        assert!(!source.exists());
        assert_eq!(
            fs::read_to_string(target.join("Notes.md")).unwrap(),
            "notes",
        );

        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn moving_cannot_overwrite_existing_ink() {
        use crate::ink::storage::sidecar_path;

        let temporary = temporary_folder();
        let root = fs::canonicalize(&temporary).unwrap();

        let source = root.join("Note.md");
        let destination = root.join("Archive");

        fs::create_dir(&destination).unwrap();
        fs::write(&source, "original").unwrap();

        let occupied = sidecar_path(&destination.join("Note.md"));
        fs::write(&occupied, "existing ink").unwrap();

        assert!(relocate_entry(&root, &Entry::Note(source.clone()), &destination,).is_err());

        assert_eq!(fs::read_to_string(source).unwrap(), "original");
        assert_eq!(fs::read_to_string(occupied).unwrap(), "existing ink",);

        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn moving_cannot_escape_notebook_or_enter_itself() {
        let temporary = temporary_folder();
        let root = fs::canonicalize(&temporary).unwrap();

        let source = root.join("Physics");
        let child = source.join("Child");

        fs::create_dir_all(&child).unwrap();

        let entry = Entry::Folder(source.clone());

        assert!(relocate_entry(&root, &entry, &source).is_err());
        assert!(relocate_entry(&root, &entry, &child).is_err());
        assert!(relocate_entry(&root, &entry, root.parent().unwrap(),).is_err());

        assert!(source.exists());

        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn creates_folder_inside_notebook() {
        let folder = temporary_folder();
        let root = fs::canonicalize(&folder).unwrap();

        create_subfolder(&root, &root, "Mathematics").unwrap();

        assert!(root.join("Mathematics").is_dir());

        assert_eq!(
            create_subfolder(&root, &root, "Mathematics")
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists,
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn invalid_folder_names_are_rejected() {
        let folder = temporary_folder();
        let root = fs::canonicalize(&folder).unwrap();

        for name in ["", " ", ".", "..", ".hidden", "../outside", "A/B", "A\\B"] {
            assert_eq!(
                create_subfolder(&root, &root, name).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
            );
        }

        assert!(directory_entries(&root).unwrap().is_empty());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn cannot_create_folder_outside_notebook() {
        let folder = temporary_folder();
        let root = fs::canonicalize(&folder).unwrap();

        assert_eq!(
            create_subfolder(&root, root.parent().unwrap(), "outside",)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied,
        );

        fs::remove_dir_all(folder).unwrap();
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
