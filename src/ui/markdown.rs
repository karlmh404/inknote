use gtk::prelude::*;
use sourceview5::prelude::BufferExt as _;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag};

use std::cell::RefCell;
use std::ops::Range;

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

            Event::Code(_) | Event::Start(Tag::CodeBlock(_)) => Style::Code,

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

fn create_tags(buffer: &gtk::TextBuffer) -> [gtk::TextTag; 7] {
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
    ];

    let table = buffer.tag_table();

    for tag in &tags {
        table.add(tag);
    }

    tags
}

pub(crate) fn install(view: &sourceview5::View, layout_changed: impl Fn() + 'static) {
    let buffer = view.buffer();

    // Replace code-editor syntax colors with document styling.
    if let Ok(source) = buffer.clone().downcast::<sourceview5::Buffer>() {
        source.set_highlight_syntax(false);
    }

    let tags = create_tags(&buffer);
    let previous = RefCell::new(Vec::<Span>::new());

    let refresh = move |buffer: &gtk::TextBuffer| {
        let start = buffer.start_iter();
        let end = buffer.end_iter();

        let text = buffer.text(&start, &end, true);

        let spans = if text.len() <= MAX_BYTES {
            parse(text.as_str())
        } else {
            Vec::new()
        };

        if spans.is_empty() && previous.borrow().is_empty() {
            return;
        }

        let changed = *previous.borrow() != spans;

        // Remove only tags owned by this module.
        for tag in &tags {
            buffer.remove_tag(tag, &start, &end);
        }

        if !spans.is_empty() {
            let offsets = byte_offsets(text.as_str());

            for span in &spans {
                let Some(range) = character_range(&offsets, &span.range) else {
                    continue;
                };

                buffer.apply_tag(
                    &tags[span.style as usize],
                    &buffer.iter_at_offset(range.start),
                    &buffer.iter_at_offset(range.end),
                );
            }
        }

        previous.replace(spans);

        if changed {
            layout_changed();
        }
    };

    refresh(&buffer);
    buffer.connect_changed(refresh);
}

#[cfg(test)]
mod tests {
    use super::*;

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
