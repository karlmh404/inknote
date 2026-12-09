use gtk::prelude::*;
use sourceview5::prelude::BufferExt as _;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag};

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

// Keep full-document styling bounded on low-power devices.
const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Heading1,
    Heading2,
    Heading3,
    Bold,
    Italic,
    Strike,
    Code,
    Task,
    CodeBlock,
}

#[derive(Debug, PartialEq, Eq)]
struct Span {
    style: Style,
    range: Range<usize>,
}

fn parse(text: &str) -> Vec<Span> {
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;

    let mut spans = Vec::new();

    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        let style = match event {
            Event::Start(Tag::Heading { level, .. }) => match level {
                HeadingLevel::H1 => Style::Heading1,
                HeadingLevel::H2 => Style::Heading2,
                _ => Style::Heading3,
            },

            Event::Start(Tag::Strong) => Style::Bold,
            Event::Start(Tag::Emphasis) => Style::Italic,
            Event::Start(Tag::Strikethrough) => Style::Strike,

            Event::Code(_) => Style::Code,

            Event::TaskListMarker(_) => Style::Task,
            Event::Start(Tag::CodeBlock(_)) => Style::CodeBlock,

            _ => continue,
        };

        let Some(content) = text.get(range.clone()) else {
            continue;
        };

        let end = range.start + content.trim_end_matches(['\n', '\r']).len();

        if end > range.start {
            spans.push(Span {
                style,
                range: range.start..end,
            });
        }
    }

    spans
}

// Markdown parser positions use UTF-8 bytes.
// GTK TextBuffer positions use Unicode characters.

fn byte_offsets(text: &str) -> Vec<usize> {
    text.char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(text.len()))
        .collect()
}

fn character_range(offsets: &[usize], range: &Range<usize>) -> Option<Range<i32>> {
    let start = offsets.binary_search(&range.start).ok()?;
    let end = offsets.binary_search(&range.end).ok()?;

    Some(i32::try_from(start).ok()?..i32::try_from(end).ok()?)
}

fn create_tags(buffer: &gtk::TextBuffer) -> [gtk::TextTag; 8] {
    let tags = [
        gtk::TextTag::builder()
            .name("ink-md-h1")
            .weight(700)
            .scale(1.65)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-h2")
            .weight(650)
            .scale(1.35)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-h3")
            .weight(600)
            .scale(1.15)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-bold")
            .weight(700)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-italic")
            .style(gtk::pango::Style::Italic)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-strike")
            .strikethrough(true)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-code")
            .family("monospace")
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-task")
            .family("monospace")
            .weight(700)
            .build(),
    ];

    let table = buffer.tag_table();

    for tag in &tags {
        table.add(tag);
    }

    tags
}

// Conceal only delimiters recognized by the Markdown parser.

fn marker_ranges(style: Style, text: &str) -> Vec<Range<usize>> {
    // Keep multiline and complex constructs editable.
    if text.contains(['\n', '\r']) {
        return Vec::new();
    }

    let marker = match style {
        Style::Heading1 | Style::Heading2 | Style::Heading3 => {
            let count = text.bytes().take_while(|&b| b == b'#').count();

            if count == 0
                || count > 6
                || !matches!(text.as_bytes().get(count).copied(), Some(b' ' | b'\t'))
            {
                return Vec::new();
            }

            let end = text.len() - text[count..].trim_start_matches([' ', '\t']).len();

            if end == text.len() {
                return Vec::new();
            }

            return std::iter::once(0..end).collect();
        }

        Style::Bold => {
            if text.starts_with("**") {
                "**"
            } else {
                "__"
            }
        }

        Style::Italic => {
            if text.starts_with('*') {
                "*"
            } else {
                "_"
            }
        }

        Style::Strike => "~~",

        Style::Code => {
            let opening = text.bytes().take_while(|&b| b == b'`').count();

            let closing = text.bytes().rev().take_while(|&b| b == b'`').count();

            if opening == 0 || opening != closing || text.len() <= opening + closing {
                return Vec::new();
            }

            &text[..opening]
        }

        Style::Task | Style::CodeBlock => return Vec::new(),
    };

    let size = marker.len();

    if text.len() <= size * 2 || !text.starts_with(marker) || !text.ends_with(marker) {
        return Vec::new();
    }

    vec![0..size, text.len() - size..text.len()]
}

struct Conceal {
    owner: Range<i32>,
    markers: Vec<Range<i32>>,
}

fn conceal_ranges(text: &str, spans: &[Span], offsets: &[usize]) -> Vec<Conceal> {
    spans
        .iter()
        .filter_map(|span| {
            let content = text.get(span.range.clone())?;

            let markers: Vec<_> = marker_ranges(span.style, content)
                .into_iter()
                .filter_map(|range| {
                    character_range(
                        offsets,
                        &(span.range.start + range.start..span.range.start + range.end),
                    )
                })
                .collect();

            if markers.is_empty() {
                return None;
            }

            Some(Conceal {
                owner: character_range(offsets, &span.range)?,
                markers,
            })
        })
        .collect()
}

// Reveal every line touched by the cursor or selection.

fn active_range(buffer: &gtk::TextBuffer) -> Range<i32> {
    let (first, last) = if let Some((start, end)) = buffer.selection_bounds() {
        (start.line(), end.line())
    } else {
        let line = buffer.iter_at_offset(buffer.cursor_position()).line();

        (line, line)
    };

    let start = buffer
        .iter_at_line(first)
        .unwrap_or_else(|| buffer.start_iter())
        .offset();

    let end = buffer
        .iter_at_line(last + 1)
        .unwrap_or_else(|| buffer.end_iter())
        .offset();

    start..end
}

struct Visibility {
    tag: gtk::TextTag,
    typing: Cell<bool>,
    queued: Cell<bool>,
    candidates: RefCell<Vec<Conceal>>,
    applied: RefCell<Vec<Range<i32>>>,
}

impl Visibility {
    fn update(&self, buffer: &gtk::TextBuffer, force: bool) -> bool {
        let active = active_range(buffer);

        let ranges: Vec<_> = self
            .candidates
            .borrow()
            .iter()
            .filter(|item| {
                !self.typing.get()
                    || item.owner.end <= active.start
                    || item.owner.start >= active.end
            })
            .flat_map(|item| item.markers.iter().cloned())
            .collect();

        let changed = *self.applied.borrow() != ranges;

        if !force && !changed {
            return false;
        }

        buffer.remove_tag(&self.tag, &buffer.start_iter(), &buffer.end_iter());

        for range in &ranges {
            buffer.apply_tag(
                &self.tag,
                &buffer.iter_at_offset(range.start),
                &buffer.iter_at_offset(range.end),
            );
        }

        self.applied.replace(ranges);

        changed
    }
}

fn toggle_value(marker: &str) -> Option<&'static str> {
    match marker {
        "[ ]" => Some("x"),
        "[x]" | "[X]" => Some(" "),
        _ => None,
    }
}

fn task_at_position(view: &sourceview5::View, tag: &gtk::TextTag, x: f64, y: f64) -> Option<i32> {
    if !view.is_editable() {
        return None;
    }

    let (x, y) = view.window_to_buffer_coords(
        gtk::TextWindowType::Widget,
        x.round() as i32,
        y.round() as i32,
    );

    let (iter, _) = view.iter_at_position(x, y)?;

    // Only parser-recognized task markers are interactive.
    if !iter.has_tag(tag) {
        return None;
    }

    let buffer = view.buffer();
    let offset = iter.offset();

    // All three characters of [ ] or [x] are tappable.
    for start in offset.saturating_sub(2).max(0)..=offset {
        if start + 3 > buffer.char_count() {
            continue;
        }

        let first = buffer.iter_at_offset(start);
        let last = buffer.iter_at_offset(start + 3);

        if !first.has_tag(tag) {
            continue;
        }

        let marker = buffer.text(&first, &last, true);

        if toggle_value(marker.as_str()).is_some() {
            return Some(start);
        }
    }

    None
}

fn toggle_task(buffer: &gtk::TextBuffer, offset: i32) -> bool {
    if offset < 0 || offset + 3 > buffer.char_count() {
        return false;
    }

    let first = buffer.iter_at_offset(offset);
    let last = buffer.iter_at_offset(offset + 3);

    let marker = buffer.text(&first, &last, true);

    let Some(value) = toggle_value(marker.as_str()) else {
        return false;
    };

    let mut start = buffer.iter_at_offset(offset + 1);
    let mut end = buffer.iter_at_offset(offset + 2);

    // One checkbox toggle is one unified history operation.
    buffer.begin_user_action();

    buffer.delete(&mut start, &mut end);
    buffer.insert(&mut start, value);

    buffer.end_user_action();

    true
}

fn install_task_interaction(view: &sourceview5::View, tag: &gtk::TextTag) {
    let click = gtk::GestureClick::new();

    click.set_button(1);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);

    let pressed = Rc::new(Cell::new(None));

    {
        let pressed = Rc::clone(&pressed);
        let weak = view.downgrade();
        let tag = tag.clone();

        click.connect_pressed(move |gesture, _, x, y| {
            pressed.set(None);

            let Some(view) = weak.upgrade() else {
                return;
            };

            if let Some(offset) = task_at_position(&view, &tag, x, y) {
                pressed.set(Some((offset, x, y)));

                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
    }

    {
        let weak = view.downgrade();
        let tag = tag.clone();

        click.connect_released(move |_, _, x, y| {
            let Some((offset, start_x, start_y)) = pressed.take() else {
                return;
            };

            // Do not toggle when the finger has moved.
            if (x - start_x).hypot(y - start_y) > 10.0 {
                return;
            }

            let Some(view) = weak.upgrade() else {
                return;
            };

            if task_at_position(&view, &tag, x, y) == Some(offset) {
                toggle_task(&view.buffer(), offset);
            }
        });
    }

    view.add_controller(click);
}

pub(crate) fn install(
    view: &sourceview5::View,
    type_button: &gtk::ToggleButton,
    layout_changed: impl Fn() + 'static,
) {
    let buffer = view.buffer();

    if let Ok(source) = buffer.clone().downcast::<sourceview5::Buffer>() {
        source.set_highlight_syntax(false);
    }

    let tags = create_tags(&buffer);

    install_task_interaction(view, &tags[Style::Task as usize]);

    let hidden = gtk::TextTag::builder()
        .name("ink-md-hidden")
        .invisible(true)
        .build();

    buffer.tag_table().add(&hidden);

    let visibility = Rc::new(Visibility {
        tag: hidden,
        typing: Cell::new(type_button.is_active()),
        queued: Cell::new(false),
        candidates: RefCell::new(Vec::new()),
        applied: RefCell::new(Vec::new()),
    });

    let layout_changed = Rc::new(layout_changed);

    // Reparse only when document text changes.

    {
        let visibility = Rc::clone(&visibility);
        let notify = Rc::clone(&layout_changed);
        let previous = RefCell::new(Vec::<Span>::new());

        let refresh = move |buffer: &gtk::TextBuffer| {
            let start = buffer.start_iter();
            let end = buffer.end_iter();

            // Include hidden Markdown characters.
            let text = buffer.text(&start, &end, true);

            let spans = if text.len() <= MAX_BYTES {
                parse(text.as_str())
            } else {
                Vec::new()
            };

            let changed = *previous.borrow() != spans;

            for tag in &tags {
                buffer.remove_tag(tag, &start, &end);
            }

            let candidates = if spans.is_empty() {
                Vec::new()
            } else {
                let offsets = byte_offsets(text.as_str());

                for span in &spans {
                    let Some(range) = character_range(&offsets, &span.range) else {
                        continue;
                    };

                    let style = match span.style {
                        Style::CodeBlock => Style::Code,
                        other => other,
                    };

                    buffer.apply_tag(
                        &tags[style as usize],
                        &buffer.iter_at_offset(range.start),
                        &buffer.iter_at_offset(range.end),
                    );
                }

                conceal_ranges(text.as_str(), &spans, &offsets)
            };

            visibility.candidates.replace(candidates);

            let visibility_changed = visibility.update(buffer, true);

            previous.replace(spans);

            if changed || visibility_changed {
                notify();
            }
        };

        refresh(&buffer);
        buffer.connect_changed(refresh);
    }

    // Cursor movement does not require another Markdown parse.

    {
        let visibility = Rc::clone(&visibility);
        let notify = Rc::clone(&layout_changed);

        buffer.connect_mark_set(move |buffer, _, mark| {
            if !matches!(mark.name().as_deref(), Some("insert" | "selection_bound"))
                || visibility.queued.replace(true)
            {
                return;
            }

            let weak = buffer.downgrade();
            let visibility = Rc::clone(&visibility);
            let notify = Rc::clone(&notify);

            gtk::glib::idle_add_local_once(move || {
                visibility.queued.set(false);

                if let Some(buffer) = weak.upgrade()
                    && visibility.update(&buffer, false)
                {
                    notify();
                }
            });
        });
    }

    // Update syntax visibility when switching tools.

    {
        let buffer = buffer.downgrade();

        type_button.connect_toggled(move |button| {
            visibility.typing.set(button.is_active());

            if let Some(buffer) = buffer.upgrade()
                && visibility.update(&buffer, false)
            {
                layout_changed();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkbox_values_toggle_in_both_directions() {
        assert_eq!(toggle_value("[ ]"), Some("x"));
        assert_eq!(toggle_value("[x]"), Some(" "));
        assert_eq!(toggle_value("[X]"), Some(" "));
        assert_eq!(toggle_value("[a]"), None);
    }

    #[test]
    fn recognizes_markdown_checkboxes() {
        let text = "- [ ] Mechanics\n- [x] Robotics\n";

        let tasks: Vec<_> = parse(text)
            .into_iter()
            .filter(|span| span.style == Style::Task)
            .collect();

        assert_eq!(tasks.len(), 2);

        assert_eq!(&text[tasks[0].range.clone()], "[ ]",);

        assert_eq!(&text[tasks[1].range.clone()], "[x]",);
    }

    #[test]
    fn ignores_checkbox_like_plain_text() {
        let text = "Ordinary [ ] text and `[x]` code.";

        assert!(parse(text).iter().all(|span| span.style != Style::Task));
    }

    #[test]
    fn ignores_checkboxes_inside_code_blocks() {
        let text = "```\n- [ ] Example\n```\n";

        assert!(parse(text).iter().all(|span| span.style != Style::Task));
    }

    #[test]
    fn checkbox_offsets_support_unicode() {
        let text = "Échantillonnage\n\n- [ ] Révision\n";

        let offsets = byte_offsets(text);

        let task = parse(text)
            .into_iter()
            .find(|span| span.style == Style::Task)
            .unwrap();

        let range = character_range(&offsets, &task.range).unwrap();

        assert_eq!(range.end - range.start, 3);

        assert_eq!(
            text.chars()
                .skip(range.start as usize)
                .take(3)
                .collect::<String>(),
            "[ ]",
        );
    }

    #[test]
    fn checkbox_markers_remain_visible() {
        assert!(marker_ranges(Style::Task, "[ ]").is_empty());

        assert!(marker_ranges(Style::Task, "[x]").is_empty());
    }

    #[test]
    fn hides_heading_prefix() {
        let ranges = marker_ranges(Style::Heading1, "# Title");

        assert_eq!(ranges.len(), 1);
        assert_eq!(ranges[0], 0..2);
    }

    #[test]
    fn hides_inline_markers() {
        assert_eq!(marker_ranges(Style::Bold, "**Bold**"), vec![0..2, 6..8],);

        assert_eq!(marker_ranges(Style::Italic, "*Text*"), vec![0..1, 5..6],);
    }

    #[test]
    fn handles_unicode_markers() {
        let text = "**سلام**";

        let spans = parse(text);
        let offsets = byte_offsets(text);

        let hidden = conceal_ranges(text, &spans, &offsets);

        assert_eq!(hidden.len(), 1);
        assert_eq!(hidden[0].markers, vec![0..2, 6..8],);
    }

    #[test]
    fn preserves_code_blocks() {
        assert!(marker_ranges(Style::CodeBlock, "`literal`").is_empty());

        assert_eq!(marker_ranges(Style::Code, "`code`"), vec![0..1, 5..6],);
    }

    #[test]
    fn recognizes_heading_levels() {
        let spans = parse("# Main\n\n## Section\n\n### Detail\n");

        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].style, Style::Heading1);
        assert_eq!(spans[1].style, Style::Heading2);
        assert_eq!(spans[2].style, Style::Heading3);
    }

    #[test]
    fn recognizes_inline_formatting() {
        let spans = parse("**Bold** *Italic* ~~Removed~~ `code`");

        assert_eq!(spans.len(), 4);
        assert_eq!(spans[0].style, Style::Bold);
        assert_eq!(spans[1].style, Style::Italic);
        assert_eq!(spans[2].style, Style::Strike);
        assert_eq!(spans[3].style, Style::Code);
    }

    #[test]
    fn code_does_not_parse_inner_markdown() {
        let spans = parse("`**not bold**`");

        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].style, Style::Code);
    }

    #[test]
    fn plain_text_needs_no_formatting() {
        assert!(parse("Ordinary text.").is_empty());
    }

    #[test]
    fn unicode_offsets_remain_correct() {
        let text = "é **سلام**";
        let offsets = byte_offsets(text);
        let spans = parse(text);

        assert_eq!(spans.len(), 1);

        assert_eq!(character_range(&offsets, &spans[0].range), Some(2..10),);
    }

    #[test]
    fn invalid_byte_boundary_is_rejected() {
        let offsets = byte_offsets("é");

        assert_eq!(character_range(&offsets, &(1..2)), None,);
    }
}
