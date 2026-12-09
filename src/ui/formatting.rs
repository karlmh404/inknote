use gtk::prelude::*;

#[derive(Clone, Copy)]
enum Block {
    Heading1,
    Heading2,
    Heading3,
    Heading4,
    Heading5,
    Heading6,
    Quote,
    Bullet,
    Ordered,
    Checklist,
}

impl Block {
    fn prefix(self, index: usize) -> String {
        match self {
            Self::Heading1 => "# ".into(),
            Self::Heading2 => "## ".into(),
            Self::Heading3 => "### ".into(),
            Self::Heading4 => "#### ".into(),
            Self::Heading5 => "##### ".into(),
            Self::Heading6 => "###### ".into(),
            Self::Quote => "> ".into(),
            Self::Bullet => "- ".into(),
            Self::Ordered => format!("{}. ", index + 1),
            Self::Checklist => "- [ ] ".into(),
        }
    }
}

#[derive(Clone, Copy)]
enum Format {
    Inline(&'static str),
    Block(Block),
    Divider,
    InsertLink,
    InsertTable,
}

pub(crate) fn install(workspace: &gtk::Box, view: &gtk::TextView, type_button: &gtk::ToggleButton) {
    let toolbar = gtk::FlowBox::new();

    toolbar.set_selection_mode(gtk::SelectionMode::None);
    toolbar.set_min_children_per_line(1);
    toolbar.set_max_children_per_line(15);
    toolbar.set_column_spacing(2);
    toolbar.set_row_spacing(2);
    toolbar.set_halign(gtk::Align::Center);
    toolbar.add_css_class("ink-format-toolbar");

    let controls = [
        ("H1", "Heading 1", Format::Block(Block::Heading1)),
        ("H2", "Heading 2", Format::Block(Block::Heading2)),
        ("<b>B</b>", "Bold", Format::Inline("**")),
        ("<i>I</i>", "Italic", Format::Inline("*")),
        ("<s>S</s>", "Strikethrough", Format::Inline("~~")),
        ("•", "Bullet list", Format::Block(Block::Bullet)),
        ("1.", "Numbered list", Format::Block(Block::Ordered)),
        ("☐", "Checklist", Format::Block(Block::Checklist)),
        ("&lt;/&gt;", "Inline code", Format::Inline("`")),
        ("❝", "Blockquote", Format::Block(Block::Quote)),
        ("―", "Horizontal divider", Format::Divider),
        ("▦", "Insert or edit table", Format::InsertTable),
        ("↗", "Insert link", Format::InsertLink),
    ];

    for (symbol, description, format) in controls {
        let button = gtk::Button::new();

        let label = gtk::Label::new(None);
        label.set_markup(symbol);

        if matches!(format, Format::InsertLink) {
            button.set_icon_name("insert-link-symbolic");
        } else {
            button.set_child(Some(&label));
        }
        button.set_size_request(44, 44);
        button.set_focus_on_click(false);
        button.set_tooltip_text(Some(description));
        button.add_css_class("ink-format");

        button.update_property(&[gtk::accessible::Property::Label(description)]);

        let view = view.downgrade();

        button.connect_clicked(move |_| {
            let Some(view) = view.upgrade() else {
                return;
            };

            if !view.is_editable() {
                return;
            }

            let buffer = view.buffer();

            match format {
                Format::Inline(marker) => {
                    wrap_selection(&buffer, marker);
                }
                Format::Block(block) => {
                    format_lines(&buffer, block);
                }
                Format::Divider => {
                    insert_divider(&buffer);
                }
                Format::InsertTable => {
                    edit_table_at(&view, buffer.cursor_position());
                    return;
                }
                Format::InsertLink => {
                    insert_link(&buffer);
                }
            }

            view.grab_focus();
        });

        toolbar.insert(&button, -1);
    }

    let headings = gtk::MenuButton::new();

    headings.set_label("H3–6");
    headings.set_size_request(60, 44);
    headings.set_focus_on_click(false);
    headings.set_tooltip_text(Some("More heading levels"));
    headings.add_css_class("ink-format");

    let popup = gtk::Popover::new();
    let choices = gtk::Box::new(gtk::Orientation::Vertical, 4);

    choices.set_margin_top(6);
    choices.set_margin_bottom(6);
    choices.set_margin_start(6);
    choices.set_margin_end(6);

    for (label, block) in [
        ("H3 — Subsection", Block::Heading3),
        ("H4 — Subheading", Block::Heading4),
        ("H5 — Minor heading", Block::Heading5),
        ("H6 — Small heading", Block::Heading6),
    ] {
        let button = gtk::Button::with_label(label);

        button.set_size_request(150, 44);
        button.set_focus_on_click(false);
        button.add_css_class("flat");

        let weak_view = view.downgrade();
        let weak_popup = popup.downgrade();

        button.connect_clicked(move |_| {
            if let Some(popup) = weak_popup.upgrade() {
                popup.popdown();
            }

            if let Some(view) = weak_view.upgrade()
                && view.is_editable()
            {
                format_lines(&view.buffer(), block);
                view.grab_focus();
            }
        });

        choices.append(&button);
    }

    popup.set_child(Some(&choices));
    headings.set_popover(Some(&popup));

    toolbar.insert(&headings, 2);

    let advanced = gtk::MenuButton::new();

    advanced.set_label("⋯");
    advanced.set_size_request(44, 44);
    advanced.set_focus_on_click(false);
    advanced.set_tooltip_text(Some("Advanced formatting"));

    advanced.add_css_class("ink-format");

    let popup = gtk::Popover::new();

    let choices = gtk::Box::new(gtk::Orientation::Vertical, 4);

    choices.set_margin_top(6);
    choices.set_margin_bottom(6);
    choices.set_margin_start(6);
    choices.set_margin_end(6);

    for (label, action) in [
        ("Insert code block", 0),
        ("Copy code block", 1),
        ("Inline equation", 2),
        ("Display equation", 3),
        ("Preview equation", 4),
    ] {
        let button = gtk::Button::with_label(label);

        button.set_size_request(180, 44);
        button.set_focus_on_click(false);
        button.add_css_class("flat");

        let weak_view = view.downgrade();
        let weak_popup = popup.downgrade();

        button.connect_clicked(move |_| {
            if let Some(popup) = weak_popup.upgrade() {
                popup.popdown();
            }

            let Some(view) = weak_view.upgrade() else {
                return;
            };

            if !view.is_editable() {
                return;
            }

            let buffer = view.buffer();

            match action {
                0 => insert_advanced_block(&buffer, "```\n", "\n```"),
                1 => copy_code_at_cursor(&view),
                2 => wrap_selection(&buffer, "$"),
                3 => insert_advanced_block(&buffer, "$$\n", "\n$$"),
                4 => preview_equation(&view),
                _ => {}
            }

            view.grab_focus();
        });

        choices.append(&button);
    }

    popup.set_child(Some(&choices));
    advanced.set_popover(Some(&popup));

    toolbar.insert(&advanced, -1);

    toolbar.set_visible(type_button.is_active());

    let weak = toolbar.downgrade();

    type_button.connect_toggled(move |button| {
        if let Some(toolbar) = weak.upgrade() {
            toolbar.set_visible(button.is_active());
        }
    });

    workspace.append(&toolbar);

    install_list_continuation(view);
}

// Automatic Markdown list continuation.

fn list_prefix(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let indentation = &line[..line.len() - trimmed.len()];
    let bytes = trimmed.as_bytes();

    let (marker_length, next_marker) = match bytes.first().copied() {
        Some(b'-' | b'*' | b'+') => (1, trimmed[..1].to_owned()),

        Some(b'0'..=b'9') => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();

            if digits > 9 {
                return None;
            }

            let separator = bytes.get(digits).copied()?;

            if !matches!(separator, b'.' | b')') {
                return None;
            }

            let number = trimmed[..digits].parse::<u32>().ok()?;
            let next = number.checked_add(1)?;

            if next > 999_999_999 {
                return None;
            }

            (digits + 1, format!("{next}{}", char::from(separator)))
        }

        _ => return None,
    };

    let rest = &trimmed[marker_length..];

    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }

    let body = rest.trim_start_matches([' ', '\t']);
    let mut end = line.len() - body.len();
    let mut next = format!("{indentation}{next_marker} ");

    // Checked tasks always produce a new unchecked task.
    for marker in ["[ ]", "[x]", "[X]"] {
        if let Some(after) = body.strip_prefix(marker)
            && (after.is_empty() || after.starts_with([' ', '\t']))
        {
            end = line.len() - after.trim_start_matches([' ', '\t']).len();

            next.push_str("[ ] ");
            break;
        }
    }

    Some((end, next))
}

fn literal_markdown(text: &str, position: usize) -> bool {
    use pulldown_cmark::{Event, Options, Parser, Tag};

    Parser::new_ext(text, Options::ENABLE_TASKLISTS)
        .into_offset_iter()
        .any(|(event, range)| {
            range.contains(&position)
                && matches!(event, Event::Start(Tag::CodeBlock(_)) | Event::Rule)
        })
}

fn continue_list(view: &gtk::TextView) -> bool {
    if !view.is_editable() {
        return false;
    }

    let buffer = view.buffer();

    // Preserve native behaviour when replacing a selection.
    if buffer.selection_bounds().is_some() {
        return false;
    }

    let mut cursor = buffer.iter_at_offset(buffer.cursor_position());

    let Some(mut start) = buffer.iter_at_line(cursor.line()) else {
        return false;
    };

    let mut end = start;

    if !end.ends_line() {
        end.forward_to_line_end();
    }

    let line = buffer.text(&start, &end, true);

    let Some((prefix_end, next_prefix)) = list_prefix(line.as_str()) else {
        return false;
    };

    // The prefix contains ASCII characters only.
    if cursor.line_offset() < prefix_end as i32 {
        return false;
    }

    // Avoid parsing very large documents on the P8.
    if buffer.char_count() > 262_144 {
        return false;
    }

    let document = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);

    if document.len() > 256 * 1024 {
        return false;
    }

    let preceding = buffer.text(&buffer.start_iter(), &start, true);

    let indentation = line.len() - line.trim_start_matches([' ', '\t']).len();

    if literal_markdown(document.as_str(), preceding.len() + indentation) {
        return false;
    }

    let empty = line[prefix_end..].trim().is_empty();

    // One Enter operation must correspond to one undo action.
    buffer.begin_user_action();

    if empty {
        buffer.delete(&mut start, &mut end);
        buffer.place_cursor(&start);
    } else {
        buffer.insert(&mut cursor, &format!("\n{next_prefix}"));

        buffer.place_cursor(&cursor);
    }

    buffer.end_user_action();

    let mut position = buffer.iter_at_offset(buffer.cursor_position());

    view.scroll_to_iter(&mut position, 0.0, false, 0.0, 0.0);

    true
}

fn install_list_continuation(view: &gtk::TextView) {
    use gtk::gdk::{Key, ModifierType};
    use gtk::glib::Propagation;

    let keys = gtk::EventControllerKey::new();

    keys.set_propagation_phase(gtk::PropagationPhase::Capture);

    let weak = view.downgrade();

    keys.connect_key_pressed(move |_, key, _, modifiers| {
        if !matches!(key, Key::Return | Key::KP_Enter)
            || modifiers.intersects(
                ModifierType::SHIFT_MASK
                    | ModifierType::CONTROL_MASK
                    | ModifierType::ALT_MASK
                    | ModifierType::SUPER_MASK,
            )
        {
            return Propagation::Proceed;
        }

        if let Some(view) = weak.upgrade()
            && continue_list(&view)
        {
            return Propagation::Stop;
        }

        Propagation::Proceed
    });

    view.add_controller(keys);
}

fn insert_link(buffer: &gtk::TextBuffer) {
    const URL: &str = "https://";

    buffer.begin_user_action();

    if let Some((start, end)) = buffer.selection_bounds() {
        let first = start.offset();
        let last = end.offset();

        let label = buffer.text(&start, &end, true);

        if label.contains(['\n', '\r', '[', ']', '\\']) {
            buffer.end_user_action();
            return;
        }

        buffer.insert(&mut buffer.iter_at_offset(last), &format!("]({URL})"));

        buffer.insert(&mut buffer.iter_at_offset(first), "[");

        let url_start = last + 3;
        let url_end = url_start + URL.len() as i32;

        buffer.select_range(
            &buffer.iter_at_offset(url_end),
            &buffer.iter_at_offset(url_start),
        );
    } else {
        let position = buffer.cursor_position();

        buffer.insert(
            &mut buffer.iter_at_offset(position),
            "[Link text](https://)",
        );

        buffer.select_range(
            &buffer.iter_at_offset(position + 10),
            &buffer.iter_at_offset(position + 1),
        );
    }

    buffer.end_user_action();
}

// Only allow ordinary web URLs to open externally.

pub(super) fn allowed_web_url(url: &str) -> bool {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }

    let Ok(uri) = gtk::glib::Uri::parse(url, gtk::glib::UriFlags::NONE) else {
        return false;
    };

    matches!(uri.scheme().as_str(), "http" | "https")
        && uri.host().is_some_and(|host| !host.is_empty())
}

pub(super) fn link_at_offset(text: &str, position: usize) -> Option<String> {
    use pulldown_cmark::{Event, Options, Parser, Tag};

    Parser::new_ext(
        text,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )
    .into_offset_iter()
    .find_map(|(event, range)| {
        if let Event::Start(Tag::Link { dest_url, .. }) = event
            && range.start <= position
            && position < range.end
            && allowed_web_url(dest_url.as_ref())
        {
            return Some(dest_url.into_string());
        }

        None
    })
}

pub(super) fn link_message(view: &gtk::TextView, message: &str, detail: &str) {
    let dialog = gtk::AlertDialog::builder()
        .message(message)
        .detail(detail)
        .modal(true)
        .build();

    let parent = view
        .root()
        .and_then(|root| root.downcast::<gtk::Window>().ok());

    dialog.show(parent.as_ref());
}

fn table_template(columns: usize, rows: usize) -> String {
    let columns = columns.clamp(1, 8);
    let rows = rows.clamp(1, 20);

    let mut result = String::new();

    for column in 1..=columns {
        result.push_str(&format!("| Column {column} "));
    }

    result.push_str("|\n");

    for _ in 0..columns {
        result.push_str("| -------- ");
    }

    result.push_str("|\n");

    for _ in 0..rows {
        for _ in 0..columns {
            result.push_str("|          ");
        }

        result.push_str("|\n");
    }

    result
}

const MAX_TABLE_COLUMNS: usize = 8;
const MAX_TABLE_ROWS: usize = 49;

type TableEntries = Vec<Vec<gtk::Entry>>;

fn table_source(cells: &[Vec<String>], alignments: &[String]) -> String {
    let mut result = String::new();

    for (index, row) in cells.iter().enumerate() {
        result.push('|');

        for cell in row {
            result.push(' ');
            result.push_str(cell.trim());
            result.push_str(" |");
        }

        result.push('\n');

        if index == 0 {
            result.push('|');

            for column in 0..row.len() {
                let alignment = alignments.get(column).map_or("---", String::as_str);

                result.push(' ');
                result.push_str(alignment);
                result.push_str(" |");
            }

            result.push('\n');
        }
    }

    result.pop();
    result
}

fn table_at_character(text: &str, offset: i32) -> Option<std::ops::Range<i32>> {
    use pulldown_cmark::{Event, Options, Parser, Tag};

    let byte = text
        .char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(text.len()))
        .nth(usize::try_from(offset).ok()?)?;

    Parser::new_ext(
        text,
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH,
    )
    .into_offset_iter()
    .find_map(|(event, range)| {
        if matches!(event, Event::Start(Tag::Table(_))) && range.start <= byte && byte < range.end {
            let body = text.get(range.clone())?.trim_end_matches(['\n', '\r']);

            let first = text[..range.start].chars().count() as i32;

            let last = first + body.chars().count() as i32;

            return Some(first..last);
        }

        None
    })
}

fn rebuild_table_entries(
    grid: &gtk::Grid,
    entries: &std::cell::RefCell<TableEntries>,
    values: &std::cell::RefCell<Vec<Vec<String>>>,
    rows: usize,
    columns: usize,
) {
    {
        let entries = entries.borrow();
        let mut values = values.borrow_mut();

        for (i, row) in entries.iter().enumerate() {
            for (j, entry) in row.iter().enumerate() {
                values[i][j] = entry.text().to_string();
            }
        }
    }

    while let Some(child) = grid.first_child() {
        grid.remove(&child);
    }

    let values = values.borrow();

    let mut next = Vec::new();

    for (i, row) in values.iter().take(rows).enumerate() {
        let mut new_row = Vec::new();

        for (j, value) in row.iter().take(columns).enumerate() {
            let entry = gtk::Entry::new();

            entry.set_text(value);
            entry.set_width_chars(13);
            entry.set_hexpand(true);
            entry.set_size_request(110, 40);
            entry.set_max_length(120);

            if i == 0 {
                entry.add_css_class("heading");
                entry.set_placeholder_text(Some("Heading"));
            } else {
                entry.set_placeholder_text(Some("Cell"));
            }

            grid.attach(&entry, j as i32, i as i32, 1, 1);

            new_row.push(entry);
        }

        next.push(new_row);
    }

    entries.replace(next);
}

// Preserve unchanged portions of existing text.

fn replace_table_fragment(buffer: &gtk::TextBuffer, offset: i32, old: &str, new: &str) {
    if old == new {
        return;
    }

    let old_chars: Vec<_> = old.chars().collect();
    let new_chars: Vec<_> = new.chars().collect();

    let prefix = old_chars
        .iter()
        .zip(&new_chars)
        .take_while(|(a, b)| a == b)
        .count();

    let suffix = old_chars[prefix..]
        .iter()
        .rev()
        .zip(new_chars[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();

    let mut start = buffer.iter_at_offset(offset + prefix as i32);

    let mut end = buffer.iter_at_offset(offset + (old_chars.len() - suffix) as i32);

    buffer.delete(&mut start, &mut end);

    let replacement: String = new_chars[prefix..new_chars.len() - suffix].iter().collect();

    buffer.insert(&mut start, &replacement);
}

fn replace_existing_table(buffer: &gtk::TextBuffer, offset: i32, old: &str, new: &str) {
    let old_lines: Vec<_> = old.split('\n').collect();

    let new_lines: Vec<_> = new.split('\n').collect();

    if old_lines.len() == new_lines.len() {
        let mut position = offset;
        let mut changes = Vec::new();

        for (before, after) in old_lines.iter().zip(&new_lines) {
            changes.push((position, *before, *after));

            position += before.chars().count() as i32 + 1;
        }

        // Edit backwards so earlier offsets remain valid.
        for (position, before, after) in changes.into_iter().rev() {
            replace_table_fragment(buffer, position, before, after);
        }
    } else {
        replace_table_fragment(buffer, offset, old, new);
    }
}

pub(super) fn edit_table_at(view: &gtk::TextView, offset: i32) {
    use std::cell::RefCell;
    use std::rc::Rc;

    if !view.is_editable() {
        return;
    }

    let buffer = view.buffer();

    let document = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), true)
        .to_string();

    if document.len() > 256 * 1024 {
        link_message(
            view,
            "Document too large",
            "The graphical table editor is limited to 256 KiB documents.",
        );
        return;
    }

    let existing = table_at_character(&document, offset);

    let mut original_table = String::new();

    let mut parsed = if let Some(range) = &existing {
        original_table = buffer
            .text(
                &buffer.iter_at_offset(range.start),
                &buffer.iter_at_offset(range.end),
                true,
            )
            .to_string();

        let Some(rows) = super::markdown::simple_table(&original_table) else {
            link_message(
                view,
                "Complex Markdown table",
                "Edit this table using its original Markdown syntax.",
            );
            return;
        };

        rows
    } else {
        let template = table_template(3, 3);

        let Some(rows) = super::markdown::simple_table(&template) else {
            return;
        };

        rows
    };

    let alignments = parsed.remove(1);

    let columns = parsed[0].len();
    let rows = parsed.len().saturating_sub(1).max(1);

    let mut initial = vec![vec![String::new(); MAX_TABLE_COLUMNS]; MAX_TABLE_ROWS + 1];

    for (i, row) in parsed.iter().enumerate() {
        for (j, value) in row.iter().enumerate() {
            initial[i][j] = value.clone();
        }
    }

    let values = Rc::new(RefCell::new(initial));

    let entries = Rc::new(RefCell::new(TableEntries::new()));

    let dialog = gtk::Window::builder()
        .title(if existing.is_some() {
            "Edit table"
        } else {
            "Create table"
        })
        .modal(true)
        .destroy_with_parent(true)
        .default_width(620)
        .default_height(440)
        .build();

    if let Some(parent) = view
        .root()
        .and_then(|root| root.downcast::<gtk::Window>().ok())
    {
        dialog.set_transient_for(Some(&parent));
    }

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);

    dialog.set_child(Some(&content));

    content.set_spacing(12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 12);

    let row_count = gtk::SpinButton::with_range(1.0, MAX_TABLE_ROWS as f64, 1.0);

    let column_count = gtk::SpinButton::with_range(1.0, MAX_TABLE_COLUMNS as f64, 1.0);

    row_count.set_value(rows as f64);
    column_count.set_value(columns as f64);

    row_count.set_size_request(100, 44);
    column_count.set_size_request(100, 44);

    controls.append(&gtk::Label::new(Some("Rows")));

    controls.append(&row_count);

    controls.append(&gtk::Label::new(Some("Columns")));

    controls.append(&column_count);
    content.append(&controls);

    let hint = gtk::Label::new(Some(
        "The first row contains headings. \
         Reducing dimensions removes cells when applied.",
    ));

    hint.set_wrap(true);
    hint.set_xalign(0.0);
    content.append(&hint);

    let grid = gtk::Grid::new();

    grid.set_row_spacing(6);
    grid.set_column_spacing(6);
    grid.set_hexpand(true);

    let scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .min_content_height(220)
        .child(&grid)
        .build();

    content.append(&scroll);

    let error = gtk::Label::new(None);

    error.set_wrap(true);
    error.set_xalign(0.0);
    error.add_css_class("error");

    content.append(&error);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);

    actions.set_halign(gtk::Align::End);
    actions.set_margin_top(6);

    let cancel = gtk::Button::with_label("Cancel");

    cancel.set_size_request(110, 44);

    let apply = gtk::Button::with_label(if existing.is_some() {
        "Apply changes"
    } else {
        "Insert table"
    });

    apply.set_size_request(140, 44);
    apply.add_css_class("suggested-action");

    actions.append(&cancel);
    actions.append(&apply);

    content.append(&actions);

    {
        let weak_dialog = dialog.downgrade();

        cancel.connect_clicked(move |_| {
            if let Some(dialog) = weak_dialog.upgrade() {
                dialog.close();
            }
        });
    }

    rebuild_table_entries(&grid, &entries, &values, rows + 1, columns);

    // Resizing preserves entries until changes are applied.
    // Weak widget references avoid ownership cycles.

    let resize = {
        let grid = grid.downgrade();
        let row_count = row_count.downgrade();
        let column_count = column_count.downgrade();
        let entries = Rc::clone(&entries);
        let values = Rc::clone(&values);

        Rc::new(move || {
            let Some(grid) = grid.upgrade() else {
                return;
            };

            let Some(rows) = row_count.upgrade() else {
                return;
            };

            let Some(columns) = column_count.upgrade() else {
                return;
            };

            rebuild_table_entries(
                &grid,
                &entries,
                &values,
                rows.value_as_int() as usize + 1,
                columns.value_as_int() as usize,
            );
        })
    };

    {
        let resize = Rc::clone(&resize);

        row_count.connect_value_changed(move |_| {
            resize();
        });
    }

    column_count.connect_value_changed(move |_| {
        resize();
    });

    let weak_view = view.downgrade();

    let weak_dialog = dialog.downgrade();

    apply.connect_clicked(move |_| {
        let Some(dialog) = weak_dialog.upgrade() else {
            return;
        };

        let Some(view) = weak_view.upgrade() else {
            dialog.close();
            return;
        };

        let buffer = view.buffer();

        let current = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);

        if current.as_str() != document || !view.is_editable() {
            error.set_label("The document changed. Close and reopen the editor.");
            return;
        }

        let cells: Vec<Vec<String>> = entries
            .borrow()
            .iter()
            .map(|row| row.iter().map(|entry| entry.text().to_string()).collect())
            .collect();

        let new_source = table_source(&cells, &alignments);

        if cells.iter().flatten().any(|cell| cell.contains('|'))
            || super::markdown::simple_table(&new_source).is_none()
        {
            error.set_label(
                "Use plain text in cells. Markdown pipes \
                 and complex formatting are not supported here.",
            );
            return;
        }

        buffer.begin_user_action();

        if let Some(range) = &existing {
            replace_existing_table(&buffer, range.start, &original_table, &new_source);

            let end = range.start + new_source.chars().count() as i32;

            let mut position = buffer.iter_at_offset(end);

            // Move outside the table when possible.
            if position.forward_line() {
                buffer.place_cursor(&position);
            } else if range.start > 0 {
                buffer.place_cursor(&buffer.iter_at_offset(range.start - 1));
            } else {
                buffer.place_cursor(&position);
            }
        } else {
            let mut position = buffer.iter_at_offset(offset.clamp(0, buffer.char_count()));

            if !position.ends_line() {
                position.forward_to_line_end();
            }

            buffer.insert(&mut position, &format!("\n\n{new_source}\n\n"));

            buffer.place_cursor(&position);
        }

        buffer.end_user_action();

        dialog.close();
        view.grab_focus();
    });

    dialog.present();
}

fn insert_divider(buffer: &gtk::TextBuffer) {
    let mut position = if let Some((_, end)) = buffer.selection_bounds() {
        end
    } else {
        buffer.iter_at_offset(buffer.cursor_position())
    };

    if !position.ends_line() {
        position.forward_to_line_end();
    }

    let marker = if position.starts_line() {
        "\n---\n\n"
    } else {
        "\n\n---\n\n"
    };

    buffer.begin_user_action();

    buffer.insert(&mut position, marker);
    buffer.place_cursor(&position);

    buffer.end_user_action();
}

fn insert_advanced_block(buffer: &gtk::TextBuffer, opening: &str, closing: &str) {
    let position = if let Some((_, end)) = buffer.selection_bounds() {
        end
    } else {
        buffer.iter_at_offset(buffer.cursor_position())
    };

    let mut end = position;

    if !end.ends_line() {
        end.forward_to_line_end();
    }

    let offset = end.offset();

    let content = format!("\n\n{opening}{closing}\n\n");

    buffer.begin_user_action();

    buffer.insert(&mut end, &content);

    let cursor = offset + 2 + opening.chars().count() as i32;

    buffer.place_cursor(&buffer.iter_at_offset(cursor));

    buffer.end_user_action();
}

fn equation_at_offset(text: &str, position: usize) -> Option<String> {
    use pulldown_cmark::{Event, Options, Parser};

    Parser::new_ext(
        text,
        Options::ENABLE_MATH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS,
    )
    .into_offset_iter()
    .find_map(|(event, range)| {
        if !range.contains(&position) {
            return None;
        }

        match event {
            Event::InlineMath(formula) | Event::DisplayMath(formula) => Some(formula.into_string()),
            _ => None,
        }
    })
}

pub(super) fn load_math_svg(svg: &str) -> Result<gtk::gdk_pixbuf::Pixbuf, gtk::glib::Error> {
    use gtk::gdk_pixbuf::prelude::PixbufLoaderExt;

    let loader = gtk::gdk_pixbuf::PixbufLoader::with_type("svg")?;

    loader.connect_size_prepared(|loader, width, height| {
        if width <= 0 || height <= 0 {
            return;
        }

        let scale = 3.0_f64
            .min(1600.0 / f64::from(width))
            .min(480.0 / f64::from(height));

        loader.set_size(
            (f64::from(width) * scale).round().max(1.0) as i32,
            (f64::from(height) * scale).round().max(1.0) as i32,
        );
    });

    loader.write(svg.as_bytes())?;
    loader.close()?;

    loader.pixbuf().ok_or_else(|| {
        gtk::glib::Error::new(
            gtk::gio::IOErrorEnum::Failed,
            "No rendered image was produced",
        )
    })
}

fn preview_equation(view: &gtk::TextView) {
    let buffer = view.buffer();

    let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);

    if text.len() > 256 * 1024 {
        link_message(
            view,
            "Document too large",
            "Select an equation in a smaller document.",
        );
        return;
    }

    let cursor = buffer.iter_at_offset(buffer.cursor_position());

    let before = buffer.text(&buffer.start_iter(), &cursor, true);

    let formula = if let Some((start, end)) = buffer.selection_bounds() {
        let selection = buffer.text(&start, &end, true);

        Some(selection.trim().trim_matches('$').trim().to_owned())
    } else {
        equation_at_offset(text.as_str(), before.len())
    };

    let Some(formula) = formula else {
        link_message(
            view,
            "No equation selected",
            "Place the cursor inside $...$ or $$...$$.",
        );
        return;
    };

    if formula.is_empty() || formula.len() > 1024 {
        link_message(
            view,
            "Unsupported equation",
            "Use a nonempty expression under 1024 bytes.",
        );
        return;
    }

    let font = match latex_rust::MathFont::stix_two_math() {
        Ok(font) => font,
        Err(error) => {
            link_message(view, "Cannot load mathematical font", &format!("{error:?}"));
            return;
        }
    };

    let svg = match latex_rust::latex_to_svg(&formula, &font, &latex_rust::SvgOptions::new()) {
        Ok(svg) => svg,
        Err(error) => {
            link_message(view, "Cannot render equation", &format!("{error:?}"));
            return;
        }
    };

    let pixbuf = load_math_svg(&svg);

    let pixbuf = match pixbuf {
        Ok(image) => image,
        Err(error) => {
            link_message(view, "Cannot display equation", &error.to_string());
            return;
        }
    };

    let window = gtk::Window::builder()
        .title("Equation preview")
        .modal(true)
        .destroy_with_parent(true)
        .default_width(620)
        .default_height(340)
        .build();

    if let Some(parent) = view
        .root()
        .and_then(|root| root.downcast::<gtk::Window>().ok())
    {
        window.set_transient_for(Some(&parent));
    }

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);

    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let preview = gtk::DrawingArea::new();

    preview.set_content_height(180);
    preview.set_hexpand(true);
    preview.set_vexpand(true);

    preview.set_draw_func(move |_, cr, width, height| {
        // White preview surface keeps black mathematical
        // glyphs readable in both application themes.

        cr.set_source_rgb(1.0, 1.0, 1.0);
        let _ = cr.paint();

        let w = f64::from(pixbuf.width());
        let h = f64::from(pixbuf.height());

        if w <= 0.0 || h <= 0.0 {
            return;
        }

        let scale = ((f64::from(width) - 24.0) / w)
            .min((f64::from(height) - 24.0) / h)
            .clamp(0.01, 4.0);

        cr.translate(
            (f64::from(width) - w * scale) / 2.0,
            (f64::from(height) - h * scale) / 2.0,
        );

        cr.scale(scale, scale);

        gtk::gdk::prelude::GdkCairoContextExt::set_source_pixbuf(cr, &pixbuf, 0.0, 0.0);

        let _ = cr.paint();
    });

    content.append(&preview);

    let source = gtk::Label::new(Some(&formula));

    source.set_wrap(true);
    source.set_selectable(true);
    content.append(&source);

    let close = gtk::Button::with_label("Done");
    close.set_size_request(-1, 44);
    close.add_css_class("suggested-action");

    let weak = window.downgrade();

    close.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });

    content.append(&close);

    window.set_child(Some(&content));
    window.present();
}

fn code_at_offset(text: &str, position: usize) -> Option<String> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

    let mut inside = false;
    let mut result = String::new();

    for (event, range) in
        Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS).into_offset_iter()
    {
        match event {
            Event::Start(Tag::CodeBlock(_)) if range.contains(&position) => {
                inside = true;
            }

            Event::Text(content) if inside => {
                result.push_str(&content);
            }

            Event::End(TagEnd::CodeBlock) if inside => {
                return Some(result);
            }

            _ => {}
        }
    }

    None
}

fn copy_code_at_cursor(view: &gtk::TextView) {
    let buffer = view.buffer();

    if buffer.char_count() > 262_144 {
        return;
    }

    let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);

    if text.len() > 256 * 1024 {
        return;
    }

    let before = buffer.text(
        &buffer.start_iter(),
        &buffer.iter_at_offset(buffer.cursor_position()),
        true,
    );

    if let Some(code) = code_at_offset(text.as_str(), before.len()) {
        view.clipboard().set_text(&code);
    } else {
        link_message(
            view,
            "No code block selected",
            "Place the cursor inside a code block first.",
        );
    }
}

fn wrap_selection(buffer: &gtk::TextBuffer, marker: &str) {
    let length = marker.chars().count() as i32;

    buffer.begin_user_action();

    if let Some((start, end)) = buffer.selection_bounds() {
        let first = start.offset();
        let last = end.offset();

        // Insert closing delimiter first, preserving
        // the original selected text and its marks.
        buffer.insert(&mut buffer.iter_at_offset(last), marker);

        buffer.insert(&mut buffer.iter_at_offset(first), marker);

        buffer.select_range(
            &buffer.iter_at_offset(last + length),
            &buffer.iter_at_offset(first + length),
        );
    } else {
        let position = buffer.cursor_position();

        buffer.insert(
            &mut buffer.iter_at_offset(position),
            &format!("{marker}{marker}"),
        );

        buffer.place_cursor(&buffer.iter_at_offset(position + length));
    }

    buffer.end_user_action();
}

// Recognize existing Markdown block markers without
// removing indentation or altering the line's contents.

fn prefix_length(text: &str) -> usize {
    for prefix in [
        "- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "* [X] ", "+ [ ] ", "+ [x] ", "+ [X] ",
        "###### ", "##### ", "#### ", "### ", "## ", "# ", "> ", "- ", "* ", "+ ",
    ] {
        if text.starts_with(prefix) {
            return prefix.len();
        }
    }

    let digits = text.bytes().take_while(u8::is_ascii_digit).count();

    if digits > 0 && text[digits..].starts_with(". ") {
        return digits + 2;
    }

    0
}

fn format_lines(buffer: &gtk::TextBuffer, block: Block) {
    let (first, last) = if let Some((start, end)) = buffer.selection_bounds() {
        let first = start.line();
        let mut last = end.line();

        if end.line_offset() == 0 && last > first {
            last -= 1;
        }

        (first, last)
    } else {
        let cursor = buffer.iter_at_offset(buffer.cursor_position());

        (cursor.line(), cursor.line())
    };

    buffer.begin_user_action();

    // Work backwards to keep subsequent offsets stable.
    for line in (first..=last).rev() {
        let Some(start) = buffer.iter_at_line(line) else {
            continue;
        };

        let mut end = buffer.iter_at_offset(start.offset());

        if !end.ends_line() {
            end.forward_to_line_end();
        }

        let text = buffer.text(&start, &end, true);

        let trimmed = text.trim_start_matches([' ', '\t']);

        let indentation = text.len() - trimmed.len();
        let existing = prefix_length(trimmed);

        let prefix = block.prefix((line - first) as usize);

        if trimmed.get(..existing) == Some(prefix.as_str()) {
            continue;
        }

        let position = start.offset() + indentation as i32;

        if existing > 0 {
            buffer.delete(
                &mut buffer.iter_at_offset(position),
                &mut buffer.iter_at_offset(position + existing as i32),
            );
        }

        buffer.insert(&mut buffer.iter_at_offset(position), &prefix);
    }

    buffer.end_user_action();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continues_unordered_lists() {
        for marker in ["-", "*", "+"] {
            let line = format!("{marker} Physics");

            assert_eq!(list_prefix(&line), Some((2, format!("{marker} "))),);
        }
    }

    #[test]
    fn continues_numbered_lists() {
        assert_eq!(list_prefix("1. Introduction"), Some((3, "2. ".into())),);

        assert_eq!(list_prefix("19. Conclusion"), Some((4, "20. ".into())),);

        assert_eq!(list_prefix("9) Example"), Some((3, "10) ".into())),);
    }

    #[test]
    fn continues_checklists_unchecked() {
        for marker in ["[ ]", "[x]", "[X]"] {
            let line = format!("- {marker} Revision");

            assert_eq!(list_prefix(&line), Some((6, "- [ ] ".into())),);
        }
    }

    #[test]
    fn continuation_preserves_indentation() {
        assert_eq!(list_prefix("  - Nested item"), Some((4, "  - ".into())),);

        assert_eq!(list_prefix("\t2. Nested item"), Some((4, "\t3. ".into())),);
    }

    #[test]
    fn continuation_supports_unicode() {
        assert_eq!(list_prefix("- Échantillonnage"), Some((2, "- ".into())),);

        assert_eq!(list_prefix("1. العربية"), Some((3, "2. ".into())),);
    }

    #[test]
    fn recognizes_empty_list_items() {
        for line in ["- ", "1. ", "- [ ] ", "  + "] {
            let (end, _) = list_prefix(line).unwrap();

            assert!(line[end..].trim().is_empty());
        }
    }

    #[test]
    fn continuation_preserves_normal_paragraphs() {
        for line in ["Ordinary text", "# Heading", "42 apples", "-word", "12.5"] {
            assert!(list_prefix(line).is_none());
        }
    }

    #[test]
    fn continuation_ignores_code_blocks() {
        let text = "```\n- example\n```\n";

        assert!(literal_markdown(text, text.find("- example").unwrap(),));

        assert!(!literal_markdown("- example", 0));
        assert!(literal_markdown("- - -", 0));
    }

    #[test]
    fn generates_extended_heading_prefixes() {
        assert_eq!(Block::Heading3.prefix(0), "### ");
        assert_eq!(Block::Heading4.prefix(0), "#### ");
        assert_eq!(Block::Heading5.prefix(0), "##### ");
        assert_eq!(Block::Heading6.prefix(0), "###### ");
    }

    #[test]
    fn supports_quote_formatting() {
        assert_eq!(Block::Quote.prefix(0), "> ");
        assert_eq!(prefix_length("> Quoted text"), 2);
    }

    #[test]
    fn accepts_web_links() {
        assert!(allowed_web_url("https://example.com"));
        assert!(allowed_web_url("http://example.com/page"));
    }

    #[test]
    fn rejects_non_web_links() {
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,test",
            "ftp://example.com",
            "https://",
            "https://exa mple.com",
        ] {
            assert!(!allowed_web_url(url));
        }
    }

    #[test]
    fn finds_link_under_cursor() {
        let text = "Visit [Example](https://example.com)";

        assert_eq!(link_at_offset(text, 8), Some("https://example.com".into()),);

        assert_eq!(link_at_offset(text, 0), None);
    }

    #[test]
    fn generates_markdown_table() {
        let table = table_template(3, 3);
        let lines: Vec<_> = table.lines().collect();

        assert_eq!(lines.len(), 5);

        for line in lines {
            assert_eq!(line.matches('|').count(), 4);
        }
    }

    #[test]
    fn table_dimensions_are_bounded() {
        let table = table_template(100, 100);

        assert_eq!(table.lines().count(), 22);

        assert_eq!(table.lines().next().unwrap().matches('|').count(), 9,);
    }

    #[test]
    fn table_editor_preserves_column_alignment() {
        let cells = vec![
            vec!["Name".into(), "Mass".into()],
            vec!["Rotor".into(), "85 t".into()],
        ];

        let source = table_source(&cells, &[":---".into(), "---:".into()]);

        assert!(source.contains("| :--- | ---: |"));
        assert!(source.contains("| Rotor | 85 t |"));
    }

    #[test]
    fn table_editor_serializes_unicode_cells() {
        let cells = vec![vec!["Matière".into()], vec!["Énergie".into()]];

        let source = table_source(&cells, &[]);

        assert!(super::super::markdown::simple_table(&source).is_some());
    }

    #[test]
    fn table_editor_finds_unicode_offsets() {
        let text = "Révision\n\n| A |\n| --- |\n| B |\n";

        let position = "Révision\n\n| ".chars().count() as i32;

        let range = table_at_character(text, position).unwrap();

        assert_eq!(range.start, "Révision\n\n".chars().count() as i32,);
    }

    #[test]
    fn copies_code_without_fences() {
        let text = "```python\nprint(42)\n```\n";

        assert_eq!(code_at_offset(text, 12), Some("print(42)\n".into()));
    }

    #[test]
    fn ignores_non_code_text_when_copying() {
        assert_eq!(code_at_offset("Ordinary paragraph", 4), None);
    }

    #[test]
    fn recognizes_heading_prefixes() {
        assert_eq!(prefix_length("# Title"), 2);
        assert_eq!(prefix_length("## Title"), 3);
        assert_eq!(prefix_length("### Title"), 4);
    }

    #[test]
    fn recognizes_list_prefixes() {
        assert_eq!(prefix_length("- Item"), 2);
        assert_eq!(prefix_length("12. Item"), 4);
        assert_eq!(prefix_length("- [x] Done"), 6);
    }

    #[test]
    fn preserves_ordinary_text() {
        assert_eq!(prefix_length("Hello"), 0);
        assert_eq!(prefix_length("#hashtag"), 0);
        assert_eq!(prefix_length("42 apples"), 0);
        assert_eq!(prefix_length("École"), 0);
    }

    #[test]
    fn generates_numbered_list_prefixes() {
        assert_eq!(Block::Ordered.prefix(0), "1. ");
        assert_eq!(Block::Ordered.prefix(4), "5. ");
        assert_eq!(Block::Checklist.prefix(0), "- [ ] ");
    }
}
