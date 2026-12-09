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
    toolbar.set_max_children_per_line(14);
    toolbar.set_column_spacing(4);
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
        ("▦", "Insert table", Format::InsertTable),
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
                    insert_table(&buffer);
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

fn insert_table(buffer: &gtk::TextBuffer) {
    let mut position = if let Some((_, end)) = buffer.selection_bounds() {
        end
    } else {
        buffer.iter_at_offset(buffer.cursor_position())
    };

    if !position.ends_line() {
        position.forward_to_line_end();
    }

    let offset = position.offset();

    let prefix = if position.starts_line() { "\n" } else { "\n\n" };

    let table = table_template(3, 3);

    let content = format!("{prefix}{table}\n");

    buffer.begin_user_action();

    buffer.insert(&mut position, &content);

    // Select the first heading for immediate editing.

    let first = offset + prefix.len() as i32 + 2;

    buffer.select_range(
        &buffer.iter_at_offset(first + 8),
        &buffer.iter_at_offset(first),
    );

    buffer.end_user_action();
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
