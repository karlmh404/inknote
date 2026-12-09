use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct SearchState {
    matches: Vec<(i32, i32)>,
    current: usize,
}

fn find_matches(buffer: &gtk::TextBuffer, query: &str) -> Vec<(i32, i32)> {
    if query.is_empty() {
        return Vec::new();
    }

    let mut result = Vec::new();
    let mut position = buffer.start_iter();

    while let Some((start, end)) = position.forward_search(
        query,
        gtk::TextSearchFlags::CASE_INSENSITIVE | gtk::TextSearchFlags::TEXT_ONLY,
        None,
    ) {
        result.push((start.offset(), end.offset()));
        position = end;

        if result.len() >= 10_000 {
            break;
        }
    }

    result
}

fn show_match(view: &gtk::TextView, state: &SearchState, status: &gtk::Label) {
    if state.matches.is_empty() {
        status.set_label("No matches");
        return;
    }

    let (start, end) = state.matches[state.current];
    let buffer = view.buffer();

    if end > buffer.char_count() {
        return;
    }

    let mut first = buffer.iter_at_offset(start);
    let last = buffer.iter_at_offset(end);

    buffer.select_range(&last, &first);

    view.scroll_to_iter(&mut first, 0.15, true, 0.0, 0.4);

    status.set_label(&format!(
        "{} / {}{}",
        state.current + 1,
        state.matches.len(),
        if state.matches.len() == 10_000 {
            "+"
        } else {
            ""
        }
    ));
}

fn open_search(parent: &gtk::ApplicationWindow, view: &gtk::TextView) -> gtk::Window {
    let window = gtk::Window::builder()
        .title("Find in note")
        .transient_for(parent)
        .modal(true)
        .destroy_with_parent(true)
        .default_width(430)
        .resizable(false)
        .build();

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);

    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some("Search this note"));
    entry.set_size_request(-1, 44);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);

    let previous = gtk::Button::from_icon_name("go-up-symbolic");

    let next = gtk::Button::from_icon_name("go-down-symbolic");

    previous.set_tooltip_text(Some("Previous match"));
    next.set_tooltip_text(Some("Next match"));

    previous.set_size_request(44, 44);
    next.set_size_request(44, 44);

    let status = gtk::Label::new(Some("Enter a search term"));
    status.set_hexpand(true);

    let close = gtk::Button::with_label("Done");
    close.set_size_request(80, 44);

    row.append(&previous);
    row.append(&next);
    row.append(&status);
    row.append(&close);

    content.append(&entry);
    content.append(&row);

    let state = Rc::new(RefCell::new(SearchState {
        matches: Vec::new(),
        current: 0,
    }));

    let dirty = Rc::new(Cell::new(true));

    {
        let dirty = Rc::downgrade(&dirty);

        view.buffer().connect_changed(move |_| {
            if let Some(dirty) = dirty.upgrade() {
                dirty.set(true);
            }
        });
    }

    {
        let state = Rc::clone(&state);
        let dirty = Rc::clone(&dirty);
        let view = view.clone();
        let status = status.clone();

        entry.connect_changed(move |entry| {
            let mut state = state.borrow_mut();

            state.matches = find_matches(&view.buffer(), entry.text().as_str());

            state.current = 0;
            dirty.set(false);

            if entry.text().is_empty() {
                status.set_label("Enter a search term");
            } else {
                show_match(&view, &state, &status);
            }
        });
    }

    let navigate = {
        let state = Rc::clone(&state);
        let view = view.clone();
        let status = status.clone();
        let entry = entry.downgrade();

        Rc::new(move |forward: bool| {
            let Some(entry) = entry.upgrade() else {
                return;
            };

            let mut state = state.borrow_mut();

            if dirty.replace(false) {
                state.matches = find_matches(&view.buffer(), entry.text().as_str());

                state.current = 0;
            } else if !state.matches.is_empty() {
                let count = state.matches.len();

                state.current = if forward {
                    (state.current + 1) % count
                } else {
                    (state.current + count - 1) % count
                };
            }

            show_match(&view, &state, &status);
        })
    };

    {
        let navigate = Rc::clone(&navigate);
        previous.connect_clicked(move |_| navigate(false));
    }

    {
        let navigate = Rc::clone(&navigate);
        next.connect_clicked(move |_| navigate(true));
    }

    entry.connect_activate(move |_| navigate(true));

    {
        let weak = window.downgrade();

        close.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                window.close();
            }
        });
    }

    window.set_child(Some(&content));
    window.present();
    entry.grab_focus();
    window
}

pub(crate) fn install(
    parent: &gtk::ApplicationWindow,
    header: &gtk::HeaderBar,
    view: &gtk::TextView,
) {
    let button = gtk::Button::from_icon_name("system-search-symbolic");

    button.set_tooltip_text(Some("Find in note (Ctrl+F)"));
    button.set_size_request(44, 44);
    button.add_css_class("ink-header-action");

    header.pack_start(&button);

    let active = Rc::new(RefCell::new(None::<gtk::glib::WeakRef<gtk::Window>>));

    let action = {
        let parent = parent.downgrade();
        let view = view.downgrade();
        let active = Rc::clone(&active);

        Rc::new(move || {
            let Some(parent) = parent.upgrade() else {
                return;
            };

            let Some(view) = view.upgrade() else {
                return;
            };

            if let Some(existing) = active.borrow().as_ref().and_then(|weak| weak.upgrade()) {
                existing.present();
                return;
            }

            let window = open_search(&parent, &view);
            active.replace(Some(window.downgrade()));
        })
    };

    {
        let action = Rc::clone(&action);
        button.connect_clicked(move |_| action());
    }

    let keys = gtk::EventControllerKey::new();

    keys.connect_key_pressed(move |_, key, _, mods| {
        if mods.contains(gtk::gdk::ModifierType::CONTROL_MASK)
            && matches!(key, gtk::gdk::Key::f | gtk::gdk::Key::F)
        {
            action();
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });

    keys.set_propagation_phase(gtk::PropagationPhase::Capture);

    parent.add_controller(keys);
}
