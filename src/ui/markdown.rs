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

const TASK_GUTTER: i32 = 26;
const TASK_INDENT: i32 = 20;
const MAX_TASK_DEPTH: usize = 8;

fn task_line_start(text: &str, marker: usize) -> usize {
    text.get(..marker)
        .and_then(|before| before.rfind('\n'))
        .map_or(0, |index| index + 1)
}

fn task_depth(text: &str, marker: usize) -> usize {
    let Some(prefix) = text.get(task_line_start(text, marker)..marker) else {
        return 0;
    };

    let mut columns = 0usize;

    for character in prefix.chars() {
        match character {
            ' ' => columns += 1,
            '\t' => columns += 4 - columns % 4,
            _ => break,
        }
    }

    (columns / 2).min(MAX_TASK_DEPTH)
}

fn task_prefix_start(text: &str, marker_start: usize) -> usize {
    let Some(before) = text.get(..marker_start) else {
        return marker_start;
    };

    let line = before.rsplit('\n').next().unwrap_or("");

    let prefix = line.trim_start_matches([' ', '\t']);

    if matches!(prefix.as_bytes().first(), Some(b'-' | b'*' | b'+'))
        && prefix.len() > 1
        && prefix[1..].chars().all(|c| matches!(c, ' ' | '\t'))
    {
        marker_start - prefix.len()
    } else {
        marker_start
    }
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
            .invisible(true)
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

struct TaskBox {
    offset: i32,
    checked: bool,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn visit_visible_tasks(
    view: &sourceview5::View,
    tag: &gtk::TextTag,
    mut visit: impl FnMut(TaskBox),
) {
    let buffer = view.buffer();
    let visible = view.visible_rect();

    let (mut start, _) = view.line_at_y(visible.y());

    start.set_line_offset(0);

    let (last, _) = view.line_at_y(visible.y() + visible.height());

    loop {
        if !start.has_tag(tag) && !start.forward_to_tag_toggle(Some(tag)) {
            break;
        }

        if start.is_end() || start.line() > last.line() {
            break;
        }

        let mut end = start;
        end.forward_to_tag_toggle(Some(tag));

        if end.offset() <= start.offset() {
            break;
        }

        let offset = end.offset() - 3;

        if offset >= start.offset() {
            let marker = buffer.text(&buffer.iter_at_offset(offset), &end, true);

            if toggle_value(marker.as_str()).is_some() {
                let mut line_start = start;
                line_start.set_line_offset(0);

                let marker_start = buffer.iter_at_offset(offset);

                let prefix = buffer.text(&line_start, &marker_start, true);

                let depth = task_depth(prefix.as_str(), prefix.len());

                // Use the reserved margin, not hidden glyph positions.
                let gutter_x = view.left_margin() + TASK_INDENT * depth as i32;

                // Find the actual visible task text.
                let mut body = end;

                while !body.is_end() && !body.ends_line() && matches!(body.char(), ' ' | '\t') {
                    if !body.forward_char() {
                        break;
                    }
                }

                let first = view.iter_location(&body);

                let (x, y) =
                    view.buffer_to_window_coords(gtk::TextWindowType::Widget, gutter_x, first.y());

                visit(TaskBox {
                    offset,
                    checked: marker.as_str() != "[ ]",
                    x: f64::from(x),
                    y: f64::from(y),
                    width: 18.0,
                    height: f64::from(first.height()),
                });
            }
        }

        start = end;
    }
}

fn rounded_square(cr: &gtk::cairo::Context, x: f64, y: f64, size: f64) {
    use std::f64::consts::PI;

    let r = 3.5;

    cr.new_path();

    cr.arc(x + size - r, y + r, r, -PI / 2.0, 0.0);

    cr.arc(x + size - r, y + size - r, r, 0.0, PI / 2.0);

    cr.arc(x + r, y + size - r, r, PI / 2.0, PI);

    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);

    cr.close_path();
}

pub(crate) fn draw_task_checkboxes(
    view: &sourceview5::View,
    canvas: &gtk::DrawingArea,
    cr: &gtk::cairo::Context,
) {
    let Some(tag) = view.buffer().tag_table().lookup("ink-md-task") else {
        return;
    };

    let Some(origin) = view.compute_point(canvas, &gtk::graphene::Point::new(0.0, 0.0)) else {
        return;
    };

    if cr.save().is_err() {
        return;
    }

    cr.translate(f64::from(origin.x()), f64::from(origin.y()));

    let color = view.color();

    visit_visible_tasks(view, &tag, |item| {
        let size = 18.0;

        let x = item.x + 2.0;
        let y = item.y + (item.height - size) / 2.0;

        rounded_square(cr, x, y, size);

        if item.checked {
            // Teal checked state.
            cr.set_source_rgb(0.20, 0.48, 0.43);
            let _ = cr.fill();

            // White checkmark.
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(2.0);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.set_line_join(gtk::cairo::LineJoin::Round);

            cr.move_to(x + 4.0, y + 9.0);
            cr.line_to(x + 7.5, y + 12.5);
            cr.line_to(x + 14.0, y + 5.5);

            let _ = cr.stroke();
        } else {
            // Follow the current light/dark theme.
            cr.set_source_rgba(
                f64::from(color.red()),
                f64::from(color.green()),
                f64::from(color.blue()),
                0.65,
            );

            cr.set_line_width(1.5);
            let _ = cr.stroke();
        }
    });

    let _ = cr.restore();
}

fn task_at_position(view: &sourceview5::View, tag: &gtk::TextTag, x: f64, y: f64) -> Option<i32> {
    if !view.is_editable() {
        return None;
    }

    let mut best: Option<(i32, f64)> = None;

    visit_visible_tasks(view, tag, |item| {
        let center_y = item.y + item.height / 2.0;
        let distance = (y - center_y).abs();

        // Larger touch area than the visible square.
        let half_height = (item.height / 2.0 + 5.0).max(15.0);

        if x >= item.x - 8.0
            && x <= item.x + item.width + 7.0
            && distance <= half_height
            && best.is_none_or(|(_, previous)| distance < previous)
        {
            best = Some((item.offset, distance));
        }
    });

    best.map(|(offset, _)| offset)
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
            if (x - start_x).hypot(y - start_y) > 14.0 {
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

    let task_layout: Vec<_> = (0..=MAX_TASK_DEPTH)
        .map(|depth| {
            gtk::TextTag::builder()
                .name(format!("ink-md-task-layout-{depth}"))
                .left_margin(view.left_margin() + TASK_GUTTER + TASK_INDENT * depth as i32)
                .pixels_above_lines(6)
                .pixels_below_lines(6)
                .build()
        })
        .collect();

    for tag in &task_layout {
        buffer.tag_table().add(tag);
    }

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

            for tag in tags.iter().chain(task_layout.iter()) {
                buffer.remove_tag(tag, &start, &end);
            }

            let candidates = if spans.is_empty() {
                Vec::new()
            } else {
                let offsets = byte_offsets(text.as_str());

                for span in &spans {
                    let bytes = if span.style == Style::Task {
                        let prefix = task_prefix_start(text.as_str(), span.range.start);

                        let first = if prefix < span.range.start {
                            task_line_start(text.as_str(), span.range.start)
                        } else {
                            prefix
                        };

                        first..span.range.end
                    } else {
                        span.range.clone()
                    };

                    let Some(range) = character_range(&offsets, &bytes) else {
                        continue;
                    };

                    if span.style == Style::Task {
                        let depth = task_depth(text.as_str(), span.range.start);

                        let mut first = buffer.iter_at_offset(range.start);

                        first.set_line_offset(0);

                        let mut last = first;

                        if !last.forward_line() {
                            last = buffer.end_iter();
                        }

                        buffer.apply_tag(&task_layout[depth], &first, &last);
                    }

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
    fn checkbox_markers_remain_in_markdown() {
        assert!(marker_ranges(Style::Task, "[ ]").is_empty());

        assert!(marker_ranges(Style::Task, "[x]").is_empty());
    }

    #[test]
    fn graphical_tasks_include_unordered_bullets() {
        for marker in ["-", "*", "+"] {
            let text = format!("{marker} [ ] Revision");
            assert_eq!(task_prefix_start(&text, 2), 0);
        }
    }

    #[test]
    fn graphical_tasks_preserve_indentation() {
        let text = "  - [ ] Nested task";

        assert_eq!(task_prefix_start(text, 4), 2);
    }

    #[test]
    fn graphical_tasks_preserve_numbering() {
        let text = "1. [ ] First task";

        assert_eq!(task_prefix_start(text, 3), 3);
    }

    #[test]
    fn graphical_tasks_support_unicode_documents() {
        let text = "Révision\n- [ ] العربية";
        let marker = text.find("[ ]").unwrap();

        assert_eq!(task_prefix_start(text, marker), marker - 2,);
    }

    #[test]
    fn task_layout_recognizes_nested_levels() {
        for (text, expected) in [
            ("- [ ] Task", 0),
            ("  - [ ] Task", 1),
            ("    - [ ] Task", 2),
            ("      - [ ] Task", 3),
            ("\t- [ ] Task", 2),
        ] {
            let marker = text.find("[ ]").unwrap();

            assert_eq!(task_depth(text, marker), expected,);
        }
    }

    #[test]
    fn task_layout_supports_unicode_before_tasks() {
        let text = "Révision\n  - [ ] العربية";
        let marker = text.find("[ ]").unwrap();

        assert_eq!(task_depth(text, marker), 1);

        assert_eq!(&text[task_line_start(text, marker)..marker], "  - ",);
    }

    #[test]
    fn task_layout_bounds_deep_indentation() {
        let text = format!("{}- [ ] Task", " ".repeat(100));

        assert_eq!(task_depth(&text, text.find("[ ]").unwrap()), MAX_TASK_DEPTH,);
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
