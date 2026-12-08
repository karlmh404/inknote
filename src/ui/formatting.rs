use gtk::prelude::*;

#[derive(Clone, Copy)]
enum Block {
    Heading1,
    Heading2,
    Bullet,
    Ordered,
    Checklist,
}

impl Block {
    fn prefix(self, index: usize) -> String {
        match self {
            Self::Heading1 => "# ".into(),
            Self::Heading2 => "## ".into(),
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
}

pub(crate) fn install(
    workspace: &gtk::Box,
    view: &sourceview5::View,
    type_button: &gtk::ToggleButton,
) {
    let toolbar = gtk::FlowBox::new();

    toolbar.set_selection_mode(gtk::SelectionMode::None);
    toolbar.set_min_children_per_line(1);
    toolbar.set_max_children_per_line(9);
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
    ];

    for (symbol, description, format) in controls {
        let button = gtk::Button::new();

        let label = gtk::Label::new(None);
        label.set_markup(symbol);

        button.set_child(Some(&label));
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
            }

            view.grab_focus();
        });

        toolbar.insert(&button, -1);
    }

    toolbar.set_visible(type_button.is_active());

    let weak = toolbar.downgrade();

    type_button.connect_toggled(move |button| {
        if let Some(toolbar) = weak.upgrade() {
            toolbar.set_visible(button.is_active());
        }
    });

    let previous = workspace.first_child();

    workspace.insert_child_after(&toolbar, previous.as_ref());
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
        "###### ", "##### ", "#### ", "### ", "## ", "# ", "- ", "* ", "+ ",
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
