mod autosave;
mod document;
mod ink;
mod navigation;
mod notebook;
mod pdf_export;
mod recovery;
mod settings;
mod ui;

use ink::InkLayer;

use gtk::{gio, glib};
use sourceview5::prelude::*;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const APP_ID: &str = "io.inknote.desktop";

struct Editor {
    buffer: sourceview5::Buffer,
    path: RefCell<Option<PathBuf>>,
    window: glib::WeakRef<gtk::ApplicationWindow>,
    ink: InkLayer,
    notebook: notebook::Notebook,
    recovery: recovery::Recovery,
    save_status: gtk::Label,
    save_failed: std::cell::Cell<bool>,
    autosave_baseline: RefCell<Option<(PathBuf, autosave::DiskState)>>,
    recovered_from: RefCell<Option<(PathBuf, String)>>,
}

impl Editor {
    fn new_note(&self) {
        self.save_failed.set(false);
        self.ink.clear();

        self.ink.replace_text(self.buffer.upcast_ref(), "");

        self.recovered_from.borrow_mut().take();
        self.autosave_baseline.borrow_mut().take();
        self.path.replace(None);
        self.buffer.set_modified(false);
        self.clear_recovery();

        self.update_title();
    }

    fn choose_notebook(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };

        let dialog = gtk::FileDialog::builder()
            .title("Choose your notebook folder")
            .modal(true)
            .build();

        if let Some(folder) = self.notebook.folder() {
            dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
        }

        let editor = Rc::downgrade(self);

        dialog.select_folder(Some(&window), gio::Cancellable::NONE, move |result| {
            let Some(editor) = editor.upgrade() else {
                return;
            };

            match result {
                Ok(file) => {
                    let Some(path) = file.path() else {
                        editor.show_error("Unsupported location", "Choose a local folder.");
                        return;
                    };

                    if let Err(error) = editor.notebook.set_folder(path) {
                        editor.show_error("Cannot open notebook", &error.to_string());
                    }
                }

                Err(error) if !dialog_cancelled(&error) => {
                    editor.show_error("Folder selection failed", &error.to_string());
                }

                _ => {}
            }
        });
    }

    fn file_actions_ready(&self) -> bool {
        if self.buffer.is_modified() || self.ink.is_modified() {
            self.show_error(
                "Unsaved changes",
                "Save your note before modifying files or folders.",
            );
            return false;
        }

        true
    }

    fn affected_path(&self, entry: &notebook::Entry) -> Option<PathBuf> {
        let current = self.path.borrow();
        let current = current.as_ref()?;

        let relative = |path: &Path| {
            if entry.is_folder() {
                path.strip_prefix(entry.path()).ok().map(Path::to_path_buf)
            } else {
                (path == entry.path()).then(PathBuf::new)
            }
        };

        relative(current).or_else(|| {
            let canonical = std::fs::canonicalize(current).ok()?;
            relative(&canonical)
        })
    }

    fn request_rename(self: &Rc<Self>, entry: notebook::Entry) {
        if !self.file_actions_ready() {
            return;
        }

        let Some(window) = self.window.upgrade() else {
            return;
        };

        let dialog = gtk::Window::builder()
            .title("Rename")
            .transient_for(&window)
            .modal(true)
            .resizable(false)
            .default_width(320)
            .build();

        let form = gtk::Box::new(gtk::Orientation::Vertical, 12);
        form.set_margin_top(16);
        form.set_margin_bottom(16);
        form.set_margin_start(16);
        form.set_margin_end(16);

        let name = gtk::Entry::new();
        name.set_placeholder_text(Some("New name"));

        let original = if entry.is_folder() {
            entry.path().file_name()
        } else {
            entry.path().file_stem()
        };

        if let Some(original) = original {
            name.set_text(&original.to_string_lossy());
        }

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_halign(gtk::Align::End);

        let cancel = gtk::Button::with_label("Cancel");
        let apply = gtk::Button::with_label("Rename");

        apply.add_css_class("suggested-action");

        buttons.append(&cancel);
        buttons.append(&apply);

        form.append(&name);
        form.append(&buttons);

        dialog.set_child(Some(&form));

        let weak_dialog = dialog.downgrade();

        cancel.connect_clicked(move |_| {
            if let Some(dialog) = weak_dialog.upgrade() {
                dialog.close();
            }
        });

        let weak_dialog = dialog.downgrade();
        let weak_name = name.downgrade();
        let weak_editor = Rc::downgrade(self);

        apply.connect_clicked(move |_| {
            let (Some(dialog), Some(name), Some(editor)) = (
                weak_dialog.upgrade(),
                weak_name.upgrade(),
                weak_editor.upgrade(),
            ) else {
                return;
            };

            let value = name.text();
            dialog.close();

            editor.rename_entry(&entry, value.as_str());
        });

        let weak_apply = apply.downgrade();

        name.connect_activate(move |_| {
            if let Some(apply) = weak_apply.upgrade() {
                apply.emit_clicked();
            }
        });

        dialog.present();
        name.grab_focus();
        name.select_region(0, -1);
    }

    fn rename_entry(&self, entry: &notebook::Entry, name: &str) {
        if !self.file_actions_ready() {
            return;
        }

        let relative = self.affected_path(entry);

        match self.notebook.rename_entry(entry, name) {
            Ok(target) => {
                if let Some(relative) = relative {
                    let path = if entry.is_folder() {
                        target.join(relative)
                    } else {
                        target
                    };

                    if let Some((previous, _)) = self.autosave_baseline.borrow_mut().as_mut() {
                        *previous = path.clone();
                    }

                    self.path.replace(Some(path));
                    self.update_title();
                }
            }
            Err(error) => {
                self.show_error("Cannot rename", &error.to_string());
            }
        }
    }

    fn duplicate_entry(&self, entry: &notebook::Entry) {
        if !self.file_actions_ready() {
            return;
        }

        if let Err(error) = self.notebook.duplicate_entry(entry) {
            self.show_error("Cannot duplicate entry", &error.to_string());
        }
    }

    fn request_move(self: &Rc<Self>, entry: notebook::Entry) {
        if !self.file_actions_ready() {
            return;
        }

        let Some(window) = self.window.upgrade() else {
            return;
        };

        let Some(root) = self.notebook.root() else {
            return;
        };

        let dialog = gtk::FileDialog::builder()
            .title("Move to notebook folder")
            .modal(true)
            .build();

        dialog.set_initial_folder(Some(&gio::File::for_path(root)));

        let weak = Rc::downgrade(self);

        dialog.select_folder(Some(&window), gio::Cancellable::NONE, move |result| {
            let Some(editor) = weak.upgrade() else {
                return;
            };

            match result {
                Ok(file) => {
                    let Some(destination) = file.path() else {
                        editor
                            .show_error("Unsupported location", "Choose a local notebook folder.");
                        return;
                    };

                    editor.move_entry(&entry, &destination);
                }

                Err(error) if !dialog_cancelled(&error) => {
                    editor.show_error("Folder selection failed", &error.to_string());
                }

                _ => {}
            }
        });
    }

    fn move_entry(&self, entry: &notebook::Entry, destination: &Path) {
        if !self.file_actions_ready() {
            return;
        }

        let relative = self.affected_path(entry);

        match self.notebook.move_entry(entry, destination) {
            Ok(target) => {
                if let Some(relative) = relative {
                    let path = if entry.is_folder() {
                        target.join(relative)
                    } else {
                        target
                    };

                    if let Some((previous, _)) = self.autosave_baseline.borrow_mut().as_mut() {
                        *previous = path.clone();
                    }

                    self.path.replace(Some(path));
                    self.update_title();
                }
            }

            Err(error) => {
                self.show_error("Cannot move entry", &error.to_string());
            }
        }
    }

    fn request_trash(self: &Rc<Self>, entry: notebook::Entry) {
        if !self.file_actions_ready() {
            return;
        }

        let Some(window) = self.window.upgrade() else {
            return;
        };

        let name = entry
            .path()
            .file_name()
            .unwrap_or(entry.path().as_os_str())
            .to_string_lossy();

        let detail = if entry.is_folder() {
            format!("Move {name} and all its contents to the system Trash?")
        } else {
            format!("Move {name} and its drawings to the system Trash?")
        };

        let dialog = gtk::AlertDialog::builder()
            .message("Move to Trash?")
            .detail(detail.as_str())
            .modal(true)
            .build();

        dialog.set_buttons(&["Cancel", "Move to Trash"]);
        dialog.set_cancel_button(0);
        dialog.set_default_button(0);

        let editor = Rc::clone(self);

        dialog.choose(
            Some(&window),
            gio::Cancellable::NONE,
            move |result| match result {
                Ok(1) => editor.trash_target(&entry),
                Err(error) if !dialog_cancelled(&error) => {
                    editor.show_error("Confirmation failed", &error.to_string());
                }
                _ => {}
            },
        );
    }

    fn trash_target(&self, entry: &notebook::Entry) {
        if !self.file_actions_ready() {
            return;
        }

        let close_note = self.affected_path(entry).is_some();

        match self.notebook.trash_entry(entry) {
            Ok(()) => {
                if close_note {
                    self.new_note();
                }
            }
            Err(error) => {
                self.show_error("Cannot move to Trash", &error.to_string());
            }
        }
    }

    fn restore_workspace(&self, preferences: &settings::Settings) {
        let Some(root) = preferences.notebook.clone() else {
            return;
        };

        if let Err(error) = self.notebook.set_folder(root.clone()) {
            eprintln!("Cannot restore notebook: {error}");
            return;
        }

        if let Some(folder) = &preferences.folder
            && let Err(error) = self.notebook.navigate(folder)
        {
            eprintln!("Cannot restore notebook folder: {error}");
        }

        if let Some(note) = &preferences.note
            && let Some(path) = settings::restorable_note(&root, note)
        {
            self.open_file(&path);
        }
    }

    fn persist_current_workspace(&self) {
        if let Some(window) = self.window.upgrade() {
            let sidebar_width = settings::load().unwrap_or_default().sidebar_width;

            self.save_workspace(&window, sidebar_width);
        }
    }

    fn save_workspace(&self, window: &gtk::ApplicationWindow, sidebar_width: i32) {
        let notebook = self.notebook.root();

        let note = match (notebook.as_ref(), self.path.borrow().as_ref()) {
            (Some(root), Some(note)) => settings::restorable_note(root, note),
            _ => None,
        };

        let preferences = settings::Settings {
            notebook,
            folder: self.notebook.folder(),
            note,
            sidebar_width: sidebar_width.clamp(180, 600),
            window_width: window.width().clamp(320, 4096),
            window_height: window.height().clamp(320, 4096),
        };

        if let Err(error) = settings::save(&preferences) {
            eprintln!("Cannot save application preferences: {error}");
        }
    }

    fn offer_recovery(self: &Rc<Self>, manual: bool) {
        if self.buffer.is_modified() || self.ink.is_modified() {
            if manual {
                self.show_error(
                    "Unsaved changes",
                    "Save your current note before recovering another.",
                );
            }

            return;
        }

        match self.recovery.drafts() {
            Ok(drafts) if !drafts.is_empty() => {
                self.show_recovery(Rc::new(drafts), 0);
            }
            Ok(_) => {
                if manual {
                    self.show_error(
                        "No recovery drafts",
                        "There are no interrupted notes to recover.",
                    );
                }
            }
            Err(error) => {
                self.show_error("Cannot list recovery drafts", &error.to_string());
            }
        }
    }

    fn show_recovery(self: &Rc<Self>, drafts: Rc<Vec<PathBuf>>, mut index: usize) {
        let Some(window) = self.window.upgrade() else {
            return;
        };

        // Preserve unreadable drafts and continue to older ones.
        let (path, original, draft) = loop {
            let Some(path) = drafts.get(index).cloned() else {
                self.show_error(
                    "Recovery unavailable",
                    "No readable recovery drafts remain.",
                );
                return;
            };

            match std::fs::read_to_string(&path).and_then(|original| {
                let draft = ink::storage::decode_recovery(&original)?;

                Ok((original, draft))
            }) {
                Ok((original, draft)) => {
                    break (path, original, draft);
                }
                Err(error) => {
                    eprintln!("Cannot read recovery draft {}: {error}", path.display(),);

                    index += 1;
                }
            }
        };

        let source = draft
            .source
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Untitled note".to_string());

        let preview: String = draft.markdown.chars().take(180).collect();

        let restore_original = draft.safe_original().is_some();

        let action = if restore_original {
            "Recover original"
        } else {
            "Recover copy"
        };

        let explanation = if restore_original {
            "Recover unsaved changes to the original note. Review before saving."
        } else {
            "Recover a separate copy to protect the original."
        };

        let detail = format!(
            "Draft {} of {}\n\
             Original: {}\n\
             Handwritten strokes: {}\n\n\
             {}\n\n\
             {}",
            index + 1,
            drafts.len(),
            source,
            draft.strokes.len(),
            preview,
            explanation,
        );

        let dialog = gtk::AlertDialog::builder()
            .message("Recover unsaved work?")
            .detail(detail.as_str())
            .modal(true)
            .build();

        let has_next = index + 1 < drafts.len();

        if has_next {
            dialog.set_buttons(&["Later", action, "Next older", "Discard draft"]);
        } else {
            dialog.set_buttons(&["Later", action, "Discard draft"]);
        }

        dialog.set_cancel_button(0);
        dialog.set_default_button(1);

        let editor = Rc::clone(self);

        dialog.choose(
            Some(&window),
            gio::Cancellable::NONE,
            move |result| match result {
                Ok(1) => {
                    editor.restore_recovery(path, original, draft, restore_original);
                }
                Ok(2) if has_next => {
                    editor.show_recovery(drafts, index + 1);
                }
                Ok(2) | Ok(3) => {
                    editor.request_discard_recovery(path, original, drafts, index);
                }
                Err(error) if !dialog_cancelled(&error) => {
                    editor.show_error("Recovery dialog failed", &error.to_string());
                }
                _ => {}
            },
        );
    }

    fn request_discard_recovery(
        self: &Rc<Self>,
        path: PathBuf,
        original: String,
        drafts: Rc<Vec<PathBuf>>,
        index: usize,
    ) {
        let Some(window) = self.window.upgrade() else {
            return;
        };

        let dialog = gtk::AlertDialog::builder()
            .message("Discard recovery draft?")
            .detail(
                "Unsaved changes in this draft will be lost.                  Your saved notes and drawings will not be deleted."
            )
            .modal(true)
            .build();

        dialog.set_buttons(&["Cancel", "Discard draft"]);
        dialog.set_cancel_button(0);
        dialog.set_default_button(0);

        let editor = Rc::clone(self);

        dialog.choose(
            Some(&window),
            gio::Cancellable::NONE,
            move |result| match result {
                Ok(1) => match recovery::retire_draft(&path, &original) {
                    Ok(()) => {
                        if index + 1 < drafts.len() {
                            editor.show_recovery(drafts, index + 1);
                        }
                    }
                    Err(error) => {
                        editor.show_error("Cannot discard draft", &error.to_string());
                    }
                },
                Ok(0) => {
                    editor.show_recovery(drafts, index);
                }
                _ => {}
            },
        );
    }

    fn restore_recovery(
        self: &Rc<Self>,
        path: PathBuf,
        original: String,
        draft: ink::storage::RecoveryDraft,
        restore_original: bool,
    ) {
        if self.buffer.is_modified() || self.ink.is_modified() {
            self.show_error(
                "Unsaved changes",
                "Save your current note before recovering another.",
            );
            return;
        }

        let original_state = if restore_original {
            draft.safe_original()
        } else {
            None
        };

        self.new_note();

        self.ink
            .replace_text(self.buffer.upcast_ref(), &draft.markdown);

        self.ink.load(draft.strokes, Some(draft.anchors));
        self.ink.refresh_after_layout();

        self.recovered_from.replace(Some((path, original)));

        // Restore the filename only when the saved
        // revision has been verified.
        if let Some((source, baseline)) = original_state {
            self.path.replace(Some(source.clone()));
            self.autosave_baseline.replace(Some((source, baseline)));
        } else if restore_original {
            self.show_error(
                "Original changed",
                "Recovered work is preserved as a separate copy.",
            );
        }
        self.buffer.set_modified(true);

        self.update_title();
        self.schedule_recovery();
    }

    fn finish_recovery(&self) {
        let recovered = self.recovered_from.borrow_mut().take();

        if let Some((path, original)) = recovered
            && let Err(error) = recovery::retire_draft(&path, &original)
        {
            eprintln!("Cannot retire recovered draft: {error}");
        }
    }

    fn is_dirty(&self) -> bool {
        self.buffer.is_modified() || self.ink.is_modified()
    }

    fn report_save_failure(&self, detail: &str) {
        let already_reported = self.save_failed.replace(true);

        self.update_title();

        if !already_reported {
            self.show_error("Cannot save note", detail);
        }
    }

    fn autosave_if_ready(&self) {
        if self.ink.has_active_stroke() || !self.is_dirty() {
            return;
        }

        let path = self.path.borrow().clone();

        // Recovered notes need explicit review before saving.
        // Failed saves remain protected by recovery drafts.
        if self.recovered_from.borrow().is_some() || self.save_failed.get() || path.is_none() {
            if let Err(error) = self.write_recovery() {
                self.report_save_failure(&error.to_string());
            }

            return;
        }

        if let Some(path) = path {
            self.save_file(&path);
        }
    }

    fn schedule_recovery(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);

        self.recovery.schedule(move || {
            let Some(editor) = weak.upgrade() else {
                return;
            };

            editor.recovery.timer_fired();

            if editor.ink.has_active_stroke() {
                editor.schedule_recovery();
                return;
            }

            editor.autosave_if_ready();
        });
    }

    fn write_recovery(&self) -> std::io::Result<()> {
        if !self.buffer.is_modified() && !self.ink.is_modified() {
            return Ok(());
        }

        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);

        let (strokes, anchors) = self.ink.snapshot();
        let source = self.path.borrow();

        let baseline = self
            .autosave_baseline
            .borrow()
            .as_ref()
            .filter(|(path, _)| source.as_deref() == Some(path.as_path()))
            .and_then(|(_, state)| state.fingerprint());

        let content = ink::storage::recovery_json(
            source.as_deref(),
            text.as_str(),
            &strokes,
            &anchors,
            baseline.as_deref(),
        )?;

        self.recovery.write(&content)
    }

    fn clear_recovery(&self) {
        if let Err(error) = self.recovery.clear() {
            eprintln!("Cannot clear recovery draft: {error}");
        }
    }

    fn update_title(&self) {
        let status = if self.save_failed.get() {
            "Save failed"
        } else if self.recovered_from.borrow().is_some() {
            "Review draft"
        } else if self.is_dirty() {
            if self.path.borrow().is_some() {
                "Saving…"
            } else {
                "Name note"
            }
        } else {
            "Saved"
        };

        self.save_status.set_label(status);

        if self.save_failed.get() {
            self.save_status.add_css_class("error");
        } else {
            self.save_status.remove_css_class("error");
        }

        self.notebook.set_active_note(self.path.borrow().as_deref());
        let name = self
            .path
            .borrow()
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_string());

        let modified = if self.buffer.is_modified() || self.ink.is_modified() {
            " *"
        } else {
            ""
        };

        if let Some(window) = self.window.upgrade() {
            window.set_title(Some(&format!("{name}{modified} — InkNote")));
        }
    }

    fn open_file(&self, path: &Path) {
        let before = autosave::DiskState::read(path).ok();

        match ink::storage::load_note(path) {
            Ok(note) => {
                self.save_failed.set(false);
                self.recovered_from.borrow_mut().take();
                let text = note.markdown;
                self.ink.replace_text(self.buffer.upcast_ref(), &text);
                self.ink.load(note.strokes, note.anchors);
                self.ink.refresh_after_layout();

                let baseline = before.filter(|state| state.matches(path).unwrap_or(false));

                self.autosave_baseline
                    .replace(baseline.map(|state| (path.to_path_buf(), state)));

                self.path.replace(Some(path.to_path_buf()));
                self.buffer.set_modified(false);
                self.clear_recovery();
                self.update_title();
                self.persist_current_workspace();
            }
            Err(error) => {
                self.show_error("Could not open file", &error.to_string());
            }
        }
    }

    fn save_file(&self, path: &Path) {
        if self.ink.has_active_stroke() {
            self.show_error(
                "Drawing in progress",
                "Finish the current stroke before saving.",
            );
            return;
        }

        let same_path = self.path.borrow().as_deref() == Some(path);

        if same_path && !self.is_dirty() {
            return;
        }

        // Preserve the unsaved work before attempting disk writes.
        if let Err(error) = self.write_recovery() {
            self.report_save_failure(&format!("Cannot create recovery draft: {error}"));
            return;
        }

        if same_path {
            let unchanged =
                self.autosave_baseline
                    .borrow()
                    .as_ref()
                    .is_some_and(|(source, state)| {
                        source == path && state.matches(path).unwrap_or(false)
                    });

            if !unchanged {
                self.report_save_failure(
                    "The original note or its drawings changed outside                      InkNote, or could not be verified. Your recovery                      draft is protected. Use Ctrl+Shift+S to save a copy."
                );
                return;
            }
        }

        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);

        let (strokes, anchors) = self.ink.snapshot();

        match ink::storage::save_note(path, text.as_str(), &strokes, &anchors) {
            Ok(()) => {
                self.save_failed.set(false);

                self.autosave_baseline.replace(
                    autosave::DiskState::read(path)
                        .ok()
                        .map(|state| (path.to_path_buf(), state)),
                );

                self.path.replace(Some(path.to_path_buf()));

                self.ink.mark_saved();
                self.finish_recovery();

                self.buffer.set_modified(false);
                self.clear_recovery();

                // Avoid rebuilding the sidebar on every autosave.
                if !same_path {
                    self.notebook.refresh();
                }

                self.update_title();
            }
            Err(error) => {
                self.report_save_failure(&error.to_string());
            }
        }
    }

    fn save(self: &Rc<Self>) {
        self.save_failed.set(false);
        let path = self.path.borrow().clone();

        match path {
            Some(path) => self.save_file(&path),
            None => self.choose_file(true),
        }
    }

    fn choose_file(self: &Rc<Self>, saving: bool) {
        self.choose_file_then(saving, || {});
    }

    fn choose_file_then(self: &Rc<Self>, saving: bool, after_save: impl FnOnce() + 'static) {
        let Some(window) = self.window.upgrade() else {
            return;
        };

        let dialog = gtk::FileDialog::builder()
            .title(if saving { "Save note" } else { "Open note" })
            .modal(true)
            .build();

        if saving {
            dialog.set_initial_name(Some("Untitled.md"));

            if let Some(folder) = self.notebook.folder() {
                dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
            }

            if let Some(path) = self.path.borrow().as_ref() {
                dialog.set_initial_file(Some(&gio::File::for_path(path)));
            }
        }

        let editor = Rc::clone(self);

        let callback = move |result: Result<gio::File, glib::Error>| match result {
            Ok(file) => {
                let Some(path) = file.path() else {
                    editor.show_error("Unsupported location", "Please select a local file.");
                    return;
                };

                if saving {
                    editor.save_failed.set(false);
                    editor.save_file(&path);

                    if !editor.is_dirty()
                        && !editor.save_failed.get()
                        && editor.path.borrow().as_ref() == Some(&path)
                    {
                        after_save();
                    }
                } else {
                    editor.open_file(&path);
                }
            }
            Err(error) => {
                if !dialog_cancelled(&error) {
                    editor.show_error("File dialog failed", &error.to_string());
                }
            }
        };

        if saving {
            dialog.save(Some(&window), gio::Cancellable::NONE, callback);
        } else {
            dialog.open(Some(&window), gio::Cancellable::NONE, callback);
        }
    }

    fn show_error(&self, title: &str, detail: &str) {
        if let Some(window) = self.window.upgrade() {
            gtk::AlertDialog::builder()
                .message(title)
                .detail(detail)
                .modal(true)
                .build()
                .show(Some(&window));
        }
    }

    fn save_before_leaving(self: &Rc<Self>, proceed: impl FnOnce() + 'static) {
        if self.ink.has_active_stroke() {
            self.show_error("Drawing in progress", "Finish the current stroke first.");
            return;
        }

        if !self.is_dirty() {
            proceed();
            return;
        }

        let path = self.path.borrow().clone();

        if let Some(path) = path {
            // Recovered originals must be reviewed manually.
            if self.recovered_from.borrow().is_some() {
                self.show_error(
                    "Review recovered note",
                    "Review the recovered changes and press Save                      before leaving this note.",
                );
                return;
            }

            self.save_failed.set(false);
            self.save_file(&path);

            if !self.is_dirty() && !self.save_failed.get() {
                proceed();
            }
        } else {
            // Unnamed documents must be saved before leaving.
            self.choose_file_then(true, proceed);
        }
    }

    fn create_named_note(self: &Rc<Self>, after_create: impl FnOnce() + 'static) {
        let Some(window) = self.window.upgrade() else {
            return;
        };

        let dialog = gtk::FileDialog::builder()
            .title("Create new note")
            .modal(true)
            .build();

        dialog.set_initial_name(Some("Untitled.md"));

        if let Some(folder) = self.notebook.folder() {
            dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
        }

        let editor = Rc::clone(self);

        dialog.save(
            Some(&window),
            gio::Cancellable::NONE,
            move |result| match result {
                Ok(file) => {
                    let Some(mut path) = file.path() else {
                        editor.show_error("Unsupported location", "Choose a local file.");
                        return;
                    };

                    if !path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                    {
                        let mut name = path.into_os_string();
                        name.push(".md");
                        path = PathBuf::from(name);
                    }

                    if editor.is_dirty() || editor.ink.has_active_stroke() {
                        editor.show_error("Unsaved changes", "Save the current note first.");
                        return;
                    }

                    match autosave::create_empty_note(&path) {
                        Ok(()) => {
                            editor.open_file(&path);
                            editor.notebook.refresh();

                            if editor.path.borrow().as_ref() == Some(&path) {
                                after_create();
                            }
                        }
                        Err(error) => {
                            editor.show_error("Cannot create note", &error.to_string());
                        }
                    }
                }
                Err(error) if !dialog_cancelled(&error) => {
                    editor.show_error("Cannot create note", &error.to_string());
                }
                _ => {}
            },
        );
    }
}

fn dialog_cancelled(error: &glib::Error) -> bool {
    error.matches(gtk::DialogError::Dismissed)
        || error.matches(gtk::DialogError::Cancelled)
        || error.matches(gio::IOErrorEnum::Cancelled)
}

fn main() -> glib::ExitCode {
    // Select the lightweight renderer before GTK starts.
    // SAFETY: No application threads have been started yet.
    unsafe {
        std::env::set_var("GSK_RENDERER", "cairo");
    }

    let app = gtk::Application::builder().application_id(APP_ID).build();

    app.connect_activate(build_ui);
    app.run()
}

fn build_ui(app: &gtk::Application) {
    let (preferences, remember) = match settings::load() {
        Ok(preferences) => (preferences, true),
        Err(error) => {
            eprintln!("Cannot read application preferences: {error}");

            // Preserve a damaged configuration for manual recovery.
            (settings::Settings::default(), false)
        }
    };

    let buffer = sourceview5::Buffer::new(None);

    if let Some(language) = sourceview5::LanguageManager::default().language("markdown") {
        buffer.set_language(Some(&language));
    }

    buffer.set_enable_undo(false);

    let view = gtk::TextView::with_buffer(&buffer);

    view.set_wrap_mode(gtk::WrapMode::WordChar);
    view.set_top_margin(24);
    view.set_bottom_margin(24);
    view.set_left_margin(24);
    view.set_right_margin(24);

    let scroll = gtk::ScrolledWindow::builder().child(&view).build();

    let ink = InkLayer::new(&scroll, &view);

    let notebook = notebook::Notebook::new();

    let layout = gtk::Paned::new(gtk::Orientation::Horizontal);

    layout.set_start_child(Some(notebook.widget()));
    layout.set_end_child(Some(ink.widget()));
    layout.set_position(preferences.sidebar_width);

    layout.set_resize_start_child(false);
    layout.set_shrink_start_child(false);

    let header = gtk::HeaderBar::new();

    let open_button = gtk::Button::with_label("Open");
    open_button.set_action_name(Some("win.open"));

    let save_button = gtk::Button::with_label("Save");
    save_button.set_action_name(Some("win.save"));

    let type_button = gtk::ToggleButton::with_label("Type");

    let undo_ink_button = gtk::Button::with_label("Undo");

    ui::decorate_tool(&type_button, "Type", ui::ToolIcon::Type);

    type_button.set_active(true);

    let (sidebar_button, sidebar_width) = ui::sidebar_toggle(&layout, preferences.sidebar_width);

    ui::decorate_header(&sidebar_button, "Notebook", ui::ToolIcon::Sidebar, false);

    sidebar_button.set_tooltip_text(Some("Show or hide notebook sidebar (F9)"));

    ui::decorate_header(&open_button, "Open", ui::ToolIcon::Open, false);

    ui::decorate_header(&save_button, "Save", ui::ToolIcon::Save, false);

    header.pack_start(&sidebar_button);
    header.pack_start(&open_button);
    let redo_ink_button = gtk::Button::with_label("Redo");

    ui::decorate_tool(&undo_ink_button, "Undo", ui::ToolIcon::Undo);

    ui::decorate_tool(&redo_ink_button, "Redo", ui::ToolIcon::Redo);

    undo_ink_button.set_tooltip_text(Some("Undo the last text or drawing edit (Ctrl+Z)"));

    redo_ink_button.set_tooltip_text(Some("Redo the last undone edit (Ctrl+Shift+Z)"));

    undo_ink_button.set_sensitive(false);
    redo_ink_button.set_sensitive(false);

    let pen_color =
        gtk::DropDown::from_strings(&["Black", "Blue", "Red", "Green", "Purple", "Yellow"]);

    pen_color.set_selected(1);
    pen_color.set_tooltip_text(Some("Pen color"));

    let pen_width = gtk::DropDown::from_strings(&["1 px", "3 px", "5 px", "8 px"]);

    pen_width.set_selected(1);
    pen_width.set_tooltip_text(Some("Pen thickness"));

    let pen_button = ui::tool_button("Pen", ui::ToolIcon::Pen, &type_button);

    let highlighter_button = ui::tool_button("Highlight", ui::ToolIcon::Highlight, &type_button);

    let eraser_button = ui::tool_button("Eraser", ui::ToolIcon::Eraser, &type_button);

    let select_button = ui::tool_button("Select", ui::ToolIcon::Focus, &type_button);

    select_button.set_tooltip_text(Some("Circle handwriting to select it, then drag to move"));

    let selection_menu = gtk::Box::new(gtk::Orientation::Horizontal, 2);

    selection_menu.set_halign(gtk::Align::Center);
    selection_menu.set_visible(false);

    let selection_choices = selection_menu.clone();

    {
        let menu = selection_menu.downgrade();

        select_button.connect_toggled(move |button| {
            if let Some(menu) = menu.upgrade() {
                menu.set_visible(button.is_active());
            }
        });
    }

    let save_status = gtk::Label::new(Some("Saved"));

    let save_indicator = gtk::Box::new(gtk::Orientation::Horizontal, 6);

    save_indicator.append(&ui::icon_widget(ui::ToolIcon::Autosave));

    save_indicator.append(&save_status);
    save_indicator.set_margin_start(6);
    save_indicator.set_margin_end(6);
    save_indicator.set_valign(gtk::Align::Center);

    save_indicator.set_tooltip_text(Some("Autosave is always enabled"));

    header.pack_end(&save_button);
    header.pack_end(&save_indicator);

    pen_color.set_size_request(-1, 44);
    pen_width.set_size_request(-1, 44);

    ui::decorate_selectors(&pen_color, &pen_width);

    header.add_css_class("ink-header");

    sidebar_button.add_css_class("ink-header-action");
    open_button.add_css_class("ink-header-action");
    save_button.add_css_class("ink-header-action");

    let (workspace, toolbars) = ui::workspace(
        &layout,
        &[
            type_button.upcast_ref(),
            pen_button.upcast_ref(),
            highlighter_button.upcast_ref(),
            eraser_button.upcast_ref(),
            select_button.upcast_ref(),
            selection_menu.upcast_ref(),
            undo_ink_button.upcast_ref(),
            redo_ink_button.upcast_ref(),
            pen_color.upcast_ref(),
            pen_width.upcast_ref(),
        ],
    );

    ui::install_formatting(&toolbars, &view, &type_button);

    let focus_button = ui::focus_toggle(&toolbars, &sidebar_button);

    header.pack_start(&focus_button);

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .default_width(preferences.window_width)
        .default_height(preferences.window_height)
        .child(&workspace)
        .build();

    window.set_titlebar(Some(&header));
    navigation::install(&window, &header, &view);

    let editor = Rc::new(Editor {
        buffer,
        path: RefCell::new(None),
        window: window.downgrade(),
        ink,
        notebook,
        recovery: recovery::Recovery::default(),
        save_status,
        save_failed: std::cell::Cell::new(false),
        autosave_baseline: RefCell::new(None),
        recovered_from: RefCell::new(None),
    });

    {
        let export_pdf = gtk::Button::from_icon_name("document-print-symbolic");

        export_pdf.set_size_request(44, 44);
        export_pdf.add_css_class("ink-header-action");
        export_pdf.set_tooltip_text(Some("Export PDF with handwriting"));

        header.pack_end(&export_pdf);

        let weak = Rc::downgrade(&editor);
        let adjustment = scroll.vadjustment();
        let pen = pen_button.clone();

        export_pdf.connect_clicked(move |_| {
            let Some(editor) = weak.upgrade() else {
                return;
            };

            let Some(window) = editor.window.upgrade() else {
                return;
            };

            if editor.ink.has_active_stroke() {
                return;
            }

            let name = editor
                .path
                .borrow()
                .as_ref()
                .and_then(|path| path.file_stem())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Untitled".into());

            let dialog = gtk::FileDialog::builder()
                .title("Export PDF")
                .initial_name(format!("{name}.pdf"))
                .modal(true)
                .build();

            let weak = Rc::downgrade(&editor);
            let adjustment = adjustment.clone();
            let pen = pen.clone();

            dialog.save(Some(&window), gio::Cancellable::NONE, move |result| {
                let Some(editor) = weak.upgrade() else {
                    return;
                };

                let file = match result {
                    Ok(file) => file,
                    Err(error) if !dialog_cancelled(&error) => {
                        editor.show_error("PDF export failed", &error.to_string());
                        return;
                    }
                    _ => return,
                };

                let Some(path) = file.path() else {
                    editor.show_error("Unsupported location", "Choose a local PDF file.");
                    return;
                };

                if !path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
                {
                    editor.show_error("Invalid filename", "Use a filename ending in .pdf.");
                    return;
                }

                let same_file = editor.path.borrow().as_ref().is_some_and(|current| {
                    current == &path
                        || current
                            .canonicalize()
                            .ok()
                            .zip(path.canonicalize().ok())
                            .is_some_and(|(a, b)| a == b)
                });

                if same_file {
                    editor.show_error(
                        "Invalid export destination",
                        "Export cannot overwrite the current note.",
                    );
                    return;
                }

                let Some(window) = editor.window.upgrade() else {
                    return;
                };

                // Render Markdown without an active
                // text cursor or selection outline.
                pen.set_active(true);

                let Some(document) = editor.ink.widget().first_child() else {
                    return;
                };

                let progress = gtk::Window::builder()
                    .title("Exporting PDF")
                    .transient_for(&window)
                    .modal(true)
                    .destroy_with_parent(true)
                    .deletable(false)
                    .resizable(false)
                    .default_width(300)
                    .build();

                let content = gtk::Box::new(gtk::Orientation::Vertical, 16);

                content.set_margin_top(24);
                content.set_margin_bottom(24);
                content.set_margin_start(24);
                content.set_margin_end(24);

                let spinner = gtk::Spinner::new();
                spinner.set_size_request(32, 32);
                spinner.start();

                content.append(&spinner);
                content.append(&gtk::Label::new(Some("Exporting document…")));

                progress.set_child(Some(&content));
                progress.present();

                let adjustment = adjustment.clone();

                glib::MainContext::default().spawn_local(async move {
                    let result = pdf_export::capture(&document, &adjustment).await;

                    progress.close();

                    match result {
                        Ok(bytes) => {
                            if let Err(error) = std::fs::write(&path, bytes) {
                                editor.show_error("PDF export failed", &error.to_string());
                            }
                        }
                        Err(error) => {
                            editor.show_error("PDF export failed", &error);
                        }
                    }
                });
            });
        });
    }

    {
        let export = gtk::Button::from_icon_name("document-send-symbolic");

        export.set_size_request(44, 44);
        export.set_tooltip_text(Some("Export Markdown"));
        export.add_css_class("ink-header-action");

        header.pack_end(&export);

        let weak = Rc::downgrade(&editor);

        export.connect_clicked(move |_| {
            let Some(editor) = weak.upgrade() else {
                return;
            };

            let Some(window) = editor.window.upgrade() else {
                return;
            };

            let source = editor
                .buffer
                .text(&editor.buffer.start_iter(), &editor.buffer.end_iter(), true)
                .to_string();

            let name = editor
                .path
                .borrow()
                .as_ref()
                .and_then(|path| path.file_stem())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Untitled".into());

            let dialog = gtk::FileDialog::builder()
                .title("Export Markdown — text only")
                .initial_name(format!("{name}-export.md"))
                .modal(true)
                .build();

            let weak = Rc::downgrade(&editor);

            dialog.save(Some(&window), gio::Cancellable::NONE, move |result| {
                let Some(editor) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(file) => {
                        let Some(path) = file.path() else {
                            editor.show_error("Unsupported location", "Choose a local file.");
                            return;
                        };

                        let same_file = editor.path.borrow().as_ref().is_some_and(|current| {
                            current == &path
                                || current
                                    .canonicalize()
                                    .ok()
                                    .zip(path.canonicalize().ok())
                                    .is_some_and(|(a, b)| a == b)
                        });

                        if same_file {
                            editor.show_error(
                                "Choose another filename",
                                "Export must not overwrite the current note.",
                            );
                            return;
                        }

                        if let Err(error) = std::fs::write(&path, &source) {
                            editor.show_error("Export failed", &error.to_string());
                        }
                    }
                    Err(error) if !dialog_cancelled(&error) => {
                        editor.show_error("Export failed", &error.to_string());
                    }
                    _ => {}
                }
            });
        });
    }

    for (label, icon, action) in [
        (
            "Enlarge selection",
            "zoom-in-symbolic",
            ink::SelectionAction::Grow,
        ),
        (
            "Shrink selection",
            "zoom-out-symbolic",
            ink::SelectionAction::Shrink,
        ),
        (
            "Duplicate selection",
            "edit-copy-symbolic",
            ink::SelectionAction::Duplicate,
        ),
        (
            "Delete selection",
            "edit-delete-symbolic",
            ink::SelectionAction::Delete,
        ),
    ] {
        let button = gtk::Button::new();

        button.set_icon_name(icon);
        button.set_tooltip_text(Some(label));
        button.set_size_request(44, 44);
        button.set_focus_on_click(false);
        button.add_css_class("flat");

        button.update_property(&[gtk::accessible::Property::Label(label)]);

        let weak = Rc::downgrade(&editor);

        button.connect_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.ink.selection_action(action);
            }
        });

        selection_choices.append(&button);
    }

    for (button, tool) in [
        (&pen_button, ink::PenTool::Pen),
        (&highlighter_button, ink::PenTool::Highlighter),
        (&eraser_button, ink::PenTool::Eraser),
        (&select_button, ink::PenTool::Select),
    ] {
        let weak = Rc::downgrade(&editor);

        button.connect_toggled(move |button| {
            if button.is_active()
                && let Some(editor) = weak.upgrade()
            {
                editor.ink.set_pen_tool(tool);
            }
        });
    }

    {
        let editor = Rc::downgrade(&editor);

        pen_color.connect_selected_notify(move |dropdown| {
            use ink::PenColor;

            let color = match dropdown.selected() {
                0 => PenColor::Black,
                1 => PenColor::Blue,
                2 => PenColor::Red,
                3 => PenColor::Green,
                4 => PenColor::Purple,
                5 => PenColor::Yellow,
                _ => return,
            };

            if let Some(editor) = editor.upgrade() {
                editor.ink.set_pen_color(color);
            }
        });
    }

    {
        let editor = Rc::downgrade(&editor);

        pen_width.connect_selected_notify(move |dropdown| {
            let width = match dropdown.selected() {
                0 => 1,
                1 => 3,
                2 => 5,
                3 => 8,
                _ => return,
            };

            if let Some(editor) = editor.upgrade() {
                editor.ink.set_pen_width(width);
            }
        });
    }

    {
        let editor = Rc::clone(&editor);
        let view = view.clone();

        type_button.connect_toggled(move |button| {
            let drawing = !button.is_active();

            editor.ink.set_drawing(drawing);
            view.set_editable(!drawing);
            view.set_cursor_visible(!drawing);

            if !drawing {
                view.grab_focus();
            }
        });
    }

    {
        let editor = Rc::clone(&editor);

        undo_ink_button.connect_clicked(move |_| {
            editor.ink.undo(editor.buffer.upcast_ref());
        });
    }

    {
        let editor = Rc::clone(&editor);

        redo_ink_button.connect_clicked(move |_| {
            editor.ink.redo(editor.buffer.upcast_ref());
        });
    }

    {
        let weak = Rc::downgrade(&editor);
        let window_ref = window.downgrade();
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            use gtk::gdk::{Key, ModifierType};

            if !modifiers.contains(ModifierType::CONTROL_MASK)
                || modifiers.intersects(ModifierType::ALT_MASK | ModifierType::SUPER_MASK)
            {
                return glib::Propagation::Proceed;
            }
            let redo = match key {
                Key::z | Key::Z => modifiers.contains(ModifierType::SHIFT_MASK),
                Key::y | Key::Y => true,
                _ => return glib::Propagation::Proceed,
            };
            // Notebook search and rename fields retain their own text undo.
            if let Some(window) = window_ref.upgrade()
                && let Some(focus) = gtk::prelude::RootExt::focus(&window)
                && focus.is::<gtk::Editable>()
            {
                return glib::Propagation::Proceed;
            }
            if let Some(editor) = weak.upgrade() {
                if redo {
                    editor.ink.redo(editor.buffer.upcast_ref());
                } else {
                    editor.ink.undo(editor.buffer.upcast_ref());
                }
            }
            glib::Propagation::Stop
        });
        window.add_controller(keys);
    }

    {
        let weak = Rc::downgrade(&editor);

        editor.buffer.connect_modified_changed(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.update_title();
            }
        });
    }

    {
        let editor = Rc::clone(&editor);

        add_action(&window, "open", move || {
            let next = Rc::clone(&editor);

            editor.save_before_leaving(move || {
                next.choose_file(false);
            });
        });
    }

    {
        let editor = Rc::clone(&editor);

        add_action(&window, "save", move || {
            editor.save();
        });
    }

    {
        let editor = Rc::clone(&editor);

        add_action(&window, "save-as", move || {
            editor.choose_file(true);
        });
    }

    {
        let editor = Rc::clone(&editor);
        let sidebar_width = Rc::clone(&sidebar_width);

        window.connect_close_request(move |window| {
            if editor.ink.has_active_stroke() {
                editor.show_error("Drawing in progress", "Finish the current stroke first.");
                return glib::Propagation::Stop;
            }

            if !editor.is_dirty() {
                if remember {
                    editor.save_workspace(window, sidebar_width.get());
                }

                editor.clear_recovery();
                return glib::Propagation::Proceed;
            }

            let window = window.downgrade();

            editor.save_before_leaving(move || {
                if let Some(window) = window.upgrade() {
                    window.close();
                }
            });

            glib::Propagation::Stop
        });
    }

    {
        let editor = Rc::clone(&editor);

        add_action(&window, "notebook", move || {
            let next = Rc::clone(&editor);

            editor.save_before_leaving(move || {
                next.choose_notebook();
            });
        });
    }

    {
        let editor = Rc::clone(&editor);

        add_action(&window, "recover", move || {
            editor.offer_recovery(true);
        });
    }

    {
        let editor = Rc::clone(&editor);

        add_action(&window, "refresh-notebook", move || {
            editor.notebook.refresh();
        });
    }

    {
        let editor = Rc::clone(&editor);
        let type_button = type_button.downgrade();

        add_action(&window, "new-note", move || {
            let next = Rc::clone(&editor);
            let type_button = type_button.clone();

            editor.save_before_leaving(move || {
                next.create_named_note(move || {
                    if let Some(button) = type_button.upgrade() {
                        button.set_active(true);
                    }
                });
            });
        });
    }

    {
        let editor = Rc::clone(&editor);

        add_action(&window, "new-folder", move || {
            if let Err(error) = editor.notebook.create_folder() {
                editor.show_error("Cannot create folder", &error.to_string());
            }
        });
    }

    {
        let editor = Rc::clone(&editor);

        add_action(&window, "parent-folder", move || {
            if let Err(error) = editor.notebook.go_up() {
                editor.show_error("Cannot navigate to parent folder", &error.to_string());
            }
        });
    }

    {
        let weak = Rc::downgrade(&editor);

        editor.notebook.connect_search({
            let weak = weak.clone();

            move || {
                if let Some(editor) = weak.upgrade() {
                    editor.notebook.update_search();
                }
            }
        });

        editor.notebook.connect_context({
            let weak = weak.clone();

            move |entry, action| {
                if let Some(editor) = weak.upgrade() {
                    match action {
                        notebook::ContextAction::Rename => {
                            editor.request_rename(entry);
                        }
                        notebook::ContextAction::Duplicate => {
                            editor.duplicate_entry(&entry);
                        }
                        notebook::ContextAction::Move => {
                            editor.request_move(entry);
                        }
                        notebook::ContextAction::Trash => {
                            editor.request_trash(entry);
                        }
                    }
                }
            }
        });

        editor.notebook.connect_open(move |entry| {
            let Some(editor) = weak.upgrade() else {
                return;
            };

            let path = match entry {
                notebook::Entry::Folder(path) => {
                    if let Err(error) = editor.notebook.navigate(&path) {
                        editor.show_error("Cannot open folder", &error.to_string());
                    }

                    return;
                }

                notebook::Entry::Note(path) => path,
            };

            if editor.path.borrow().as_ref() == Some(&path) {
                if let Err(error) = editor.notebook.reveal_note(&path) {
                    editor.show_error("Cannot reveal note", &error.to_string());
                }

                return;
            }

            let next = Rc::clone(&editor);

            editor.save_before_leaving(move || {
                next.open_file(&path);

                if next.path.borrow().as_ref() == Some(&path)
                    && let Err(error) = next.notebook.reveal_note(&path)
                {
                    next.show_error("Cannot reveal note", &error.to_string());
                }
            });
        });
    }

    app.set_accels_for_action("win.new-note", &["<Control>n"]);

    {
        let sidebar = sidebar_button.downgrade();

        add_action(&window, "toggle-sidebar", move || {
            if let Some(sidebar) = sidebar.upgrade()
                && sidebar.is_sensitive()
            {
                sidebar.set_active(!sidebar.is_active());
            }
        });
    }

    app.set_accels_for_action("win.toggle-sidebar", &["F9"]);

    {
        let focus = focus_button.downgrade();

        add_action(&window, "toggle-focus", move || {
            if let Some(focus) = focus.upgrade() {
                focus.set_active(!focus.is_active());
            }
        });
    }

    app.set_accels_for_action("win.toggle-focus", &["F8"]);

    app.set_accels_for_action("win.open", &["<Control>o"]);
    app.set_accels_for_action("win.save", &["<Control>s"]);
    app.set_accels_for_action("win.save-as", &["<Control><Shift>s"]);

    {
        let weak = Rc::downgrade(&editor);

        let undo_button = undo_ink_button.downgrade();
        let redo_button = redo_ink_button.downgrade();

        editor.ink.connect_changed(move || {
            if let Some(editor) = weak.upgrade() {
                editor.update_title();
                editor.schedule_recovery();

                if let Some(button) = undo_button.upgrade() {
                    button.set_sensitive(editor.ink.can_undo());
                }

                if let Some(button) = redo_button.upgrade() {
                    button.set_sensitive(editor.ink.can_redo());
                }
            }
        });
    }

    editor.update_title();

    {
        let weak = Rc::downgrade(&editor);

        editor.buffer.connect_changed(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.schedule_recovery();
            }
        });
    }

    {
        let weak = Rc::downgrade(&editor);

        ui::install_live_markdown(&view, &type_button, move || {
            if let Some(editor) = weak.upgrade() {
                editor.ink.refresh_visible_after_layout();
            }
        });
    }

    {
        let weak = Rc::downgrade(&editor);

        focus_button.connect_toggled(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.ink.refresh_after_layout();
            }
        });
    }

    window.present();
    editor.restore_workspace(&preferences);

    if editor.notebook.root().is_none() {
        let weak = Rc::downgrade(&editor);

        glib::idle_add_local_once(move || {
            if let Some(editor) = weak.upgrade() {
                editor.choose_notebook();
            }
        });
    } else {
        editor.offer_recovery(false);
    }

    view.grab_focus();
}

fn add_action(window: &gtk::ApplicationWindow, name: &str, callback: impl Fn() + 'static) {
    let action = gio::SimpleAction::new(name, None);

    action.connect_activate(move |_, _| {
        callback();
    });

    window.add_action(&action);
}
