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
    Heading4,
    Heading5,
    Heading6,
    Quote,
    Bold,
    Italic,
    Strike,
    Code,
    Task,
    Rule,
    Link,
    TableHeader,
    TableRow,
    TableBlock,
    CodeBlock,
    MathBlock,
    MathInline,
}

#[derive(Debug, PartialEq, Eq)]
struct Span {
    style: Style,
    range: Range<usize>,
}

fn parse(text: &str) -> Vec<Span> {
    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_TABLES
        | Options::ENABLE_MATH;

    let mut spans = Vec::new();

    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        let style = match event {
            Event::Start(Tag::Heading { level, .. }) => match level {
                HeadingLevel::H1 => Style::Heading1,
                HeadingLevel::H2 => Style::Heading2,
                HeadingLevel::H3 => Style::Heading3,
                HeadingLevel::H4 => Style::Heading4,
                HeadingLevel::H5 => Style::Heading5,
                HeadingLevel::H6 => Style::Heading6,
            },

            Event::Start(Tag::BlockQuote(_)) => Style::Quote,
            Event::Start(Tag::Strong) => Style::Bold,
            Event::Start(Tag::Emphasis) => Style::Italic,
            Event::Start(Tag::Strikethrough) => Style::Strike,

            Event::Code(_) => Style::Code,

            Event::TaskListMarker(_) => Style::Task,
            Event::Rule => Style::Rule,
            Event::Start(Tag::TableHead) => Style::TableHeader,
            Event::Start(Tag::TableRow) => Style::TableRow,
            Event::Start(Tag::Table(_)) => Style::TableBlock,
            Event::Start(Tag::Link { .. }) => Style::Link,
            Event::Start(Tag::CodeBlock(_)) => Style::CodeBlock,
            Event::DisplayMath(_) => Style::MathBlock,
            Event::InlineMath(_) => Style::MathInline,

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

fn create_tags(buffer: &gtk::TextBuffer) -> [gtk::TextTag; 20] {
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
            .name("ink-md-h4")
            .weight(600)
            .scale(1.08)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-h5")
            .weight(600)
            .scale(1.0)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-h6")
            .weight(500)
            .scale(0.95)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-quote")
            .style(gtk::pango::Style::Italic)
            .paragraph_background_rgba(&gtk::gdk::RGBA::new(0.35, 0.50, 0.48, 0.09))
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
        gtk::TextTag::builder().name("ink-md-task").build(),
        gtk::TextTag::builder()
            .name("ink-md-rule")
            .pixels_above_lines(12)
            .pixels_below_lines(0)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-link")
            .underline(gtk::pango::Underline::Single)
            .foreground_rgba(&gtk::gdk::RGBA::new(0.20, 0.52, 0.65, 1.0))
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-table-header")
            .family("monospace")
            .weight(400)
            .pixels_above_lines(14)
            .pixels_below_lines(0)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-table-row")
            .family("monospace")
            .weight(400)
            .pixels_above_lines(14)
            .pixels_below_lines(0)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-table-block")
            .family("monospace")
            .pixels_above_lines(14)
            .pixels_below_lines(0)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-code-block")
            .family("monospace")
            .pixels_above_lines(2)
            .pixels_below_lines(0)
            .build(),
        gtk::TextTag::builder()
            .name("ink-md-math-block")
            .pixels_above_lines(3)
            .pixels_below_lines(0)
            .build(),
        gtk::TextTag::builder().name("ink-md-math-inline").build(),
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
        Style::Heading1
        | Style::Heading2
        | Style::Heading3
        | Style::Heading4
        | Style::Heading5
        | Style::Heading6 => {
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

        Style::Quote => {
            let Some(rest) = text.strip_prefix('>') else {
                return Vec::new();
            };

            let body = rest.trim_start_matches([' ', '\t']);
            let end = text.len() - body.len();

            if body.is_empty() || body.starts_with('>') {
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

        Style::Link => {
            if !text.starts_with('[') || !text.ends_with(')') {
                return Vec::new();
            }

            let Some(separator) = text.find("](") else {
                return Vec::new();
            };

            if separator <= 1 {
                return Vec::new();
            }

            let label = &text[1..separator];

            if label.contains(['[', ']', '\\']) {
                return Vec::new();
            }

            return vec![0..1, separator..text.len()];
        }

        Style::Rule => {
            return std::iter::once(0..text.len()).collect();
        }
        Style::Task
        | Style::TableHeader
        | Style::TableRow
        | Style::TableBlock
        | Style::CodeBlock
        | Style::MathBlock
        | Style::MathInline => return Vec::new(),
    };

    let size = marker.len();

    if text.len() <= size * 2 || !text.starts_with(marker) || !text.ends_with(marker) {
        return Vec::new();
    }

    vec![0..size, text.len() - size..text.len()]
}

pub(super) fn simple_table(text: &str) -> Option<Vec<Vec<String>>> {
    let mut rows = Vec::new();

    for line in text.lines() {
        let line = line.trim();

        let inner = line.strip_prefix('|')?.strip_suffix('|')?;

        let cells: Vec<String> = inner
            .split('|')
            .map(|cell| cell.trim().to_owned())
            .collect();

        if cells.is_empty() || cells.len() > 8 {
            return None;
        }

        if cells.iter().any(|cell| {
            cell.len() > 120
                || cell.chars().any(|c| c.is_control())
                || cell.contains(['\\', '`', '[', ']', '*', '_', '~', '<', '>', '&'])
        }) {
            return None;
        }

        rows.push(cells);
    }

    if rows.len() < 2 || rows.len() > 51 {
        return None;
    }

    let columns = rows[0].len();

    if rows.iter().any(|row| row.len() != columns) {
        return None;
    }

    if !rows[1].iter().all(|cell| {
        let marker = cell.trim_matches(':');

        !marker.is_empty() && marker.bytes().all(|b| b == b'-')
    }) {
        return None;
    }

    Some(rows)
}

struct Conceal {
    owner: Range<i32>,
    markers: Vec<Range<i32>>,
}

fn fenced_code(text: &str) -> Option<(&str, Range<usize>, usize)> {
    let text = text.trim_end_matches(['\n', '\r']);
    let first_end = text.find('\n')?;
    let opening = text[..first_end].trim();
    let marker = opening.chars().next()?;

    if !matches!(marker, '`' | '~') {
        return None;
    }

    let count = opening.chars().take_while(|c| *c == marker).count();

    if count < 3 {
        return None;
    }

    let language = opening[count..].trim();
    let closing_start = text.rfind('\n')? + 1;

    if closing_start <= first_end {
        return None;
    }

    let closing = text[closing_start..].trim();

    if closing.len() < count || !closing.chars().all(|c| c == marker) {
        return None;
    }

    Some((language, first_end + 1..closing_start, closing_start))
}

fn highlight_code_blocks(
    buffer: &gtk::TextBuffer,
    text: &str,
    spans: &[Span],
    dark: bool,
) -> Vec<gtk::TextTag> {
    use std::collections::HashMap;
    use syntect::easy::HighlightLines;
    use syntect::highlighting::ThemeSet;
    use syntect::parsing::SyntaxSet;

    thread_local! {
        static SYNTAXES: SyntaxSet =
            SyntaxSet::load_defaults_newlines();

        static THEMES: ThemeSet =
            ThemeSet::load_defaults();
    }

    let mut colors = HashMap::new();
    let mut budget = 32_768usize;
    let mut runs = 0usize;

    let offsets = byte_offsets(text);

    for span in spans {
        if span.style != Style::CodeBlock {
            continue;
        }

        let Some(raw) = text.get(span.range.clone()) else {
            continue;
        };

        let Some((language, body, _)) = fenced_code(raw) else {
            continue;
        };

        if language.is_empty() || body.len() > budget {
            continue;
        }

        let language = language.split_whitespace().next().unwrap_or("");

        budget -= body.len();

        SYNTAXES.with(|syntaxes| {
            THEMES.with(|themes| {
                let Some(syntax) = syntaxes.find_syntax_by_token(language) else {
                    return;
                };

                let theme_name = if dark {
                    "base16-ocean.dark"
                } else {
                    "InspiredGitHub"
                };

                let Some(theme) = themes.themes.get(theme_name) else {
                    return;
                };

                let mut highlighter = HighlightLines::new(syntax, theme);

                let mut position = span.range.start + body.start;

                for line in raw[body.clone()].split_inclusive('\n') {
                    if runs >= 4096 {
                        break;
                    }

                    let Ok(parts) = highlighter.highlight_line(line, syntaxes) else {
                        break;
                    };

                    for (style, part) in parts {
                        let start = position;
                        position += part.len();

                        if runs >= 4096 {
                            break;
                        }

                        let Some(range) = character_range(&offsets, &(start..position)) else {
                            continue;
                        };

                        let fg = style.foreground;
                        let key = (fg.r, fg.g, fg.b);

                        let tag = colors.entry(key).or_insert_with(|| {
                            let color = gtk::gdk::RGBA::new(
                                f32::from(fg.r) / 255.0,
                                f32::from(fg.g) / 255.0,
                                f32::from(fg.b) / 255.0,
                                1.0,
                            );

                            let tag = gtk::TextTag::builder().foreground_rgba(&color).build();

                            buffer.tag_table().add(&tag);
                            tag
                        });

                        buffer.apply_tag(
                            tag,
                            &buffer.iter_at_offset(range.start),
                            &buffer.iter_at_offset(range.end),
                        );

                        runs += 1;
                    }
                }
            });
        });
    }

    colors.into_values().collect()
}

fn display_math_formula(raw: &str) -> Option<&str> {
    let raw = raw.trim_end_matches(['\n', '\r']);

    let body = raw.strip_prefix("$$")?.strip_suffix("$$")?;

    // Only standalone multiline display equations.
    if !body.starts_with('\n') || !body.ends_with('\n') {
        return None;
    }

    let formula = body.trim();

    if formula.is_empty() || formula.len() > 1024 || formula.lines().count() > 20 {
        return None;
    }

    Some(formula)
}

type MathImage = gtk::gdk_pixbuf::Pixbuf;

type MathCache = std::collections::VecDeque<(String, Option<MathImage>)>;

thread_local! {
    static MATH_CACHE: RefCell<MathCache> =
        const {
            RefCell::new(std::collections::VecDeque::new())
        };
}

fn math_image(formula: &str) -> Option<MathImage> {
    MATH_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();

        if let Some(index) = cache.iter().position(|(source, _)| source == formula) {
            let item = cache.remove(index)?;
            let image = item.1.clone();

            cache.push_back(item);

            return image;
        }

        let image = (|| {
            let font = latex_rust::MathFont::stix_two_math().ok()?;

            let svg =
                latex_rust::latex_to_svg(formula, &font, &latex_rust::SvgOptions::new()).ok()?;

            super::formatting::load_math_svg(&svg).ok()
        })();

        if cache.len() >= 12 {
            cache.pop_front();
        }

        cache.push_back((formula.to_owned(), image.clone()));

        image
    })
}

fn conceal_ranges(text: &str, spans: &[Span], offsets: &[usize]) -> Vec<Conceal> {
    spans
        .iter()
        .filter_map(|span| {
            if span.style == Style::MathBlock {
                return None;
            }

            if span.style == Style::CodeBlock {
                let content = text.get(span.range.clone())?;
                let (_, body, closing) = fenced_code(content)?;

                let content_end = content.trim_end_matches(['\n', '\r']).len();

                let first = character_range(
                    offsets,
                    &(span.range.start..span.range.start + body.start - 1),
                )?;

                let last = character_range(
                    offsets,
                    &(span.range.start + closing..span.range.start + content_end),
                )?;

                return Some(Conceal {
                    owner: character_range(offsets, &span.range)?,
                    markers: vec![first, last],
                });
            }

            if span.style == Style::TableBlock {
                let content = text.get(span.range.clone())?;

                // Only render standalone tables.
                if span.range.start > 0 && text.as_bytes()[span.range.start - 1] != b'\n' {
                    return None;
                }

                simple_table(content)?;

                let mut position = span.range.start;
                let mut markers = Vec::new();

                for line in content.split_inclusive('\n') {
                    let body = line.trim_end_matches(['\n', '\r']);

                    if !body.is_empty() {
                        markers.push(character_range(
                            offsets,
                            &(position..position + body.len()),
                        )?);
                    }

                    position += line.len();
                }

                return Some(Conceal {
                    owner: character_range(offsets, &span.range)?,
                    markers,
                });
            }

            if span.style == Style::Task {
                let prefix = task_prefix_start(text, span.range.start);

                let first = if prefix < span.range.start {
                    task_line_start(text, span.range.start)
                } else {
                    prefix
                };

                let marker = character_range(offsets, &(first..span.range.end))?;

                return Some(Conceal {
                    owner: character_range(offsets, &span.range)?,
                    markers: vec![marker],
                });
            }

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
    editing_layout: gtk::TextTag,
    typing: Cell<bool>,
    queued: Cell<bool>,
    candidates: RefCell<Vec<Conceal>>,
    applied: RefCell<Vec<Range<i32>>>,
}

fn merge_hidden_ranges(mut ranges: Vec<Range<i32>>) -> Vec<Range<i32>> {
    ranges.retain(|range| range.start < range.end);
    ranges.sort_unstable_by_key(|range| range.start);

    let mut merged: Vec<Range<i32>> = Vec::new();

    for range in ranges {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }

    merged
}

// Return the portions of base not covered by cuts.
// Both inputs are sorted, non-overlapping ranges.

fn subtract_hidden_ranges(base: &[Range<i32>], cuts: &[Range<i32>]) -> Vec<Range<i32>> {
    let mut result = Vec::new();
    let mut index = 0;

    for range in base {
        let mut cursor = range.start;

        while index < cuts.len() && cuts[index].end <= cursor {
            index += 1;
        }

        while index < cuts.len() && cuts[index].start < range.end {
            let cut = &cuts[index];

            if cursor < cut.start {
                result.push(cursor..cut.start.min(range.end));
            }

            cursor = cursor.max(cut.end);

            if cursor >= range.end {
                break;
            }

            index += 1;
        }

        if cursor < range.end {
            result.push(cursor..range.end);
        }
    }

    result
}

// Read actual tag positions after text edits.
// Cached offsets may have moved after insertion
// or deletion.

fn current_hidden_ranges(buffer: &gtk::TextBuffer, tag: &gtk::TextTag) -> Vec<Range<i32>> {
    let mut ranges = Vec::new();
    let mut start = buffer.start_iter();

    while !start.is_end() {
        if !start.has_tag(tag) && !start.forward_to_tag_toggle(Some(tag)) {
            break;
        }

        if start.is_end() {
            break;
        }

        let mut end = start;

        if !end.forward_to_tag_toggle(Some(tag)) {
            end = buffer.end_iter();
        }

        if end.offset() <= start.offset() {
            break;
        }

        ranges.push(start.offset()..end.offset());
        start = end;
    }

    ranges
}

fn inline_formula(raw: &str) -> Option<&str> {
    let formula = raw.strip_prefix('$')?.strip_suffix('$')?;

    if formula.trim().is_empty()
        || formula.len() > 80
        || formula.contains(['\n', '\r', '$'])
        || formula.chars().any(|c| c.is_control())
    {
        return None;
    }

    Some(formula)
}

const INLINE_MATH_SCALE: f64 = 0.34;
const DISPLAY_MATH_SCALE: f64 = 0.55;

fn sync_math_tag(buffer: &gtk::TextBuffer, tag: &gtk::TextTag, desired: Vec<Range<i32>>) -> bool {
    let desired = merge_hidden_ranges(desired);

    let existing = current_hidden_ranges(buffer, tag);

    let remove = subtract_hidden_ranges(&existing, &desired);

    let add = subtract_hidden_ranges(&desired, &existing);

    let changed = !remove.is_empty() || !add.is_empty();

    for range in remove {
        buffer.remove_tag(
            tag,
            &buffer.iter_at_offset(range.start),
            &buffer.iter_at_offset(range.end),
        );
    }

    for range in add {
        buffer.apply_tag(
            tag,
            &buffer.iter_at_offset(range.start),
            &buffer.iter_at_offset(range.end),
        );
    }

    changed
}

fn sync_math_metric_tags(
    buffer: &gtk::TextBuffer,
    prefix: &str,
    desired: std::collections::BTreeMap<i32, Vec<Range<i32>>>,
    create: impl Fn(&str, i32) -> gtk::TextTag,
) -> bool {
    let table = buffer.tag_table();

    let mut existing = Vec::new();

    table.foreach(|tag| {
        if let Some(name) = tag.name()
            && let Some(suffix) = name.strip_prefix(prefix)
            && let Ok(value) = suffix.parse::<i32>()
        {
            existing.push((value, tag.clone()));
        }
    });

    let mut changed = false;

    for (value, tag) in existing {
        if !desired.contains_key(&value) {
            changed |= sync_math_tag(buffer, &tag, Vec::new());

            table.remove(&tag);
        }
    }

    for (value, ranges) in desired {
        let name = format!("{prefix}{value}");

        let tag = if let Some(tag) = table.lookup(&name) {
            tag
        } else {
            let tag = create(&name, value);
            table.add(&tag);
            tag
        };

        changed |= sync_math_tag(buffer, &tag, ranges);
    }

    changed
}

fn inline_math_dimensions(image: &MathImage) -> (f64, f64) {
    let natural_height = f64::from(image.height().max(1)) * INLINE_MATH_SCALE;

    if natural_height > 19.0 {
        // Fractions, radicals and taller expressions.
        (0.65, 36.0)
    } else {
        // Ordinary inline symbols and equations.
        (INLINE_MATH_SCALE, 17.0)
    }
}

fn display_math_scale(image: &MathImage) -> f64 {
    let width = f64::from(image.width().max(1));
    let height = f64::from(image.height());

    if height / width > 0.65 {
        // Compact but tall expressions, including matrices.
        0.78
    } else {
        DISPLAY_MATH_SCALE
    }
}

fn sync_inline_math(buffer: &gtk::TextBuffer, active: &Range<i32>, typing: bool) -> bool {
    let table = buffer.tag_table();

    let Some(semantic) = table.lookup("ink-md-math-inline") else {
        return false;
    };

    let presentation = if let Some(tag) = table.lookup("ink-md-math-presentation") {
        tag
    } else {
        let tag = gtk::TextTag::builder()
            .name("ink-md-math-presentation")
            .foreground_rgba(&gtk::gdk::RGBA::new(0.0, 0.0, 0.0, 0.0001))
            .allow_breaks(false)
            .build();

        table.add(&tag);
        tag
    };

    let mut desired = Vec::new();
    let mut tall_lines = Vec::new();

    let mut sizes = std::collections::BTreeMap::<i32, Vec<Range<i32>>>::new();

    let context = pangocairo::FontMap::default().create_context();

    let layout = gtk::pango::Layout::new(&context);

    let mut font = gtk::pango::FontDescription::from_string("Monospace 10");

    font.set_size(10 * gtk::pango::SCALE);

    layout.set_font_description(Some(&font));

    for range in current_hidden_ranges(buffer, &semantic) {
        if typing && range.start < active.end && range.end > active.start {
            continue;
        }

        let raw = buffer.text(
            &buffer.iter_at_offset(range.start),
            &buffer.iter_at_offset(range.end),
            true,
        );

        let Some(formula) = inline_formula(raw.as_str()) else {
            continue;
        };

        let Some(image) = math_image(formula) else {
            continue;
        };

        desired.push(range.clone());

        // Preserve the existing safe layout for
        // complex bidirectional source expressions.
        if !raw.is_ascii() {
            continue;
        }

        layout.set_text(raw.as_str());

        let (natural_width, _) = layout.pixel_size();

        if natural_width <= 0 {
            continue;
        }

        let (max_scale, max_height) = inline_math_dimensions(&image);

        let scale = max_scale.min(max_height / f64::from(image.height().max(1)));

        let target_width = f64::from(image.width()) * scale + 4.0;

        if max_height > 17.0 {
            let mut first = buffer.iter_at_offset(range.start);

            first.set_line_offset(0);

            let mut last = first;

            if !last.forward_line() {
                last = buffer.end_iter();
            }

            tall_lines.push(first.offset()..last.offset());
        }

        let size = (100.0 * target_width / f64::from(natural_width))
            .round()
            .clamp(10.0, 120.0) as i32;

        sizes.entry(size).or_default().push(range);
    }

    let changed = sync_math_tag(buffer, &presentation, desired);

    let metrics_changed =
        sync_math_metric_tags(buffer, "ink-md-inline-size-", sizes, |name, size| {
            gtk::TextTag::builder()
                .name(name)
                .family("monospace")
                .size_points(f64::from(size) / 10.0)
                .scale(1.0)
                .build()
        });

    let mut padding = std::collections::BTreeMap::new();

    if !tall_lines.is_empty() {
        padding.insert(20, tall_lines);
    }

    let height_changed =
        sync_math_metric_tags(buffer, "ink-md-inline-height-", padding, |name, pixels| {
            gtk::TextTag::builder()
                .name(name)
                .pixels_above_lines(pixels)
                .pixels_below_lines(0)
                .build()
        });

    changed || metrics_changed || height_changed
}

fn sync_display_math(buffer: &gtk::TextBuffer, active: &Range<i32>, typing: bool) -> bool {
    let table = buffer.tag_table();

    let Some(semantic) = table.lookup("ink-md-math-block") else {
        return false;
    };

    let presentation = if let Some(tag) = table.lookup("ink-md-display-presentation") {
        tag
    } else {
        let tag = gtk::TextTag::builder()
            .name("ink-md-display-presentation")
            .foreground_rgba(&gtk::gdk::RGBA::new(0.0, 0.0, 0.0, 0.0001))
            .size_points(1.0)
            .scale(1.0)
            .pixels_above_lines(0)
            .pixels_below_lines(0)
            .build();

        table.add(&tag);
        tag
    };

    let mut desired = Vec::new();

    let mut padding = std::collections::BTreeMap::<i32, Vec<Range<i32>>>::new();

    for range in current_hidden_ranges(buffer, &semantic) {
        if typing && range.start < active.end && range.end > active.start {
            continue;
        }

        let first = buffer.iter_at_offset(range.start);

        if !first.starts_line() {
            continue;
        }

        let raw = buffer.text(&first, &buffer.iter_at_offset(range.end), true);

        let Some(formula) = display_math_formula(raw.as_str()) else {
            continue;
        };

        let Some(image) = math_image(formula) else {
            continue;
        };

        let image_height = (f64::from(image.height()) * display_math_scale(&image)).ceil() as i32;

        // Reserve height based on the actual equation,
        // with a small amount of surrounding whitespace.
        let target_height = (image_height + 12).clamp(30, 112);

        let extra = target_height.clamp(30, 112);

        let mut next = first;

        if !next.forward_line() {
            continue;
        }

        desired.push(range);

        padding
            .entry(extra)
            .or_default()
            .push(first.offset()..next.offset());
    }

    let changed = sync_math_tag(buffer, &presentation, desired);

    let metrics_changed = sync_math_metric_tags(
        buffer,
        "ink-md-display-padding-",
        padding,
        |name, pixels| {
            gtk::TextTag::builder()
                .name(name)
                .pixels_above_lines(pixels)
                .pixels_below_lines(0)
                .build()
        },
    );

    changed || metrics_changed
}

impl Visibility {
    fn sync_editing_layout(&self, buffer: &gtk::TextBuffer, active: &Range<i32>) -> bool {
        let mut desired = Vec::new();

        if self.typing.get()
            && let Some(task) = buffer.tag_table().lookup("ink-md-task")
        {
            for range in current_hidden_ranges(buffer, &task) {
                if range.end <= active.start || range.start >= active.end {
                    continue;
                }

                let mut first = buffer.iter_at_offset(range.start);

                first.set_line_offset(0);

                let mut last = first;

                if !last.forward_line() {
                    last = buffer.end_iter();
                }

                desired.push(first.offset()..last.offset());
            }
        }

        let desired = merge_hidden_ranges(desired);

        let existing = current_hidden_ranges(buffer, &self.editing_layout);

        let remove = subtract_hidden_ranges(&existing, &desired);

        let add = subtract_hidden_ranges(&desired, &existing);

        let changed = !remove.is_empty() || !add.is_empty();

        for range in remove {
            buffer.remove_tag(
                &self.editing_layout,
                &buffer.iter_at_offset(range.start),
                &buffer.iter_at_offset(range.end),
            );
        }

        for range in add {
            buffer.apply_tag(
                &self.editing_layout,
                &buffer.iter_at_offset(range.start),
                &buffer.iter_at_offset(range.end),
            );
        }

        changed
    }

    fn update(&self, buffer: &gtk::TextBuffer, force: bool) -> bool {
        let active = active_range(buffer);
        let limit = buffer.char_count();

        let ranges = merge_hidden_ranges(
            self.candidates
                .borrow()
                .iter()
                .filter(|item| {
                    !self.typing.get()
                        || item.owner.end <= active.start
                        || item.owner.start >= active.end
                })
                .flat_map(|item| item.markers.iter().cloned())
                .map(|range| range.start.clamp(0, limit)..range.end.clamp(0, limit))
                .collect(),
        );

        let changed = *self.applied.borrow() != ranges;

        if !force && !changed {
            let inline_changed = sync_inline_math(buffer, &active, self.typing.get());

            let layout_changed = self.sync_editing_layout(buffer, &active);

            let display_changed = sync_display_math(buffer, &active, self.typing.get());

            return inline_changed || layout_changed || display_changed;
        }

        let existing = current_hidden_ranges(buffer, &self.tag);

        let remove = subtract_hidden_ranges(&existing, &ranges);

        let add = subtract_hidden_ranges(&ranges, &existing);

        let modified = !remove.is_empty() || !add.is_empty();

        // Reveal only the ranges that need revealing.

        for range in remove {
            buffer.remove_tag(
                &self.tag,
                &buffer.iter_at_offset(range.start),
                &buffer.iter_at_offset(range.end),
            );
        }

        // Conceal only newly inactive ranges.

        for range in add {
            buffer.apply_tag(
                &self.tag,
                &buffer.iter_at_offset(range.start),
                &buffer.iter_at_offset(range.end),
            );
        }

        self.applied.replace(ranges);

        let editing_changed = self.sync_editing_layout(buffer, &active);

        let inline_changed = sync_inline_math(buffer, &active, self.typing.get());

        let display_changed = sync_display_math(buffer, &active, self.typing.get());

        changed || modified || editing_changed || inline_changed || display_changed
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

fn visit_visible_tasks(view: &gtk::TextView, tag: &gtk::TextTag, mut visit: impl FnMut(TaskBox)) {
    let buffer = view.buffer();

    let Some(hidden) = buffer.tag_table().lookup("ink-md-hidden") else {
        return;
    };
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

        if offset >= start.offset() && buffer.iter_at_offset(offset).has_tag(&hidden) {
            let marker = buffer.text(&buffer.iter_at_offset(offset), &end, true);

            if toggle_value(marker.as_str()).is_some() {
                let mut line_start = start;
                line_start.set_line_offset(0);

                let marker_start = buffer.iter_at_offset(offset);

                let prefix = buffer.text(&line_start, &marker_start, true);

                let depth = task_depth(prefix.as_str(), prefix.len());

                // Use the reserved margin, not hidden glyph positions.

                let gutter_x = view.left_margin() + TASK_INDENT * depth as i32;

                // Use a normal text position after the marker.
                let mut body = end;

                while !body.is_end() && !body.ends_line() && matches!(body.char(), ' ' | '\t') {
                    if !body.forward_char() {
                        break;
                    }
                }

                let rect = view.iter_location(&body);

                let (x, y) =
                    view.buffer_to_window_coords(gtk::TextWindowType::Widget, gutter_x, rect.y());

                visit(TaskBox {
                    offset,
                    checked: marker.as_str() != "[ ]",
                    x: f64::from(x),
                    y: f64::from(y),
                    width: 18.0,
                    height: f64::from(rect.height()),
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

fn draw_horizontal_rules(
    view: &gtk::TextView,
    canvas: &gtk::DrawingArea,
    cr: &gtk::cairo::Context,
) {
    let buffer = view.buffer();

    let Some(tag) = buffer.tag_table().lookup("ink-md-rule") else {
        return;
    };

    let Some(hidden) = buffer.tag_table().lookup("ink-md-hidden") else {
        return;
    };

    let Some(origin) = view.compute_point(canvas, &gtk::graphene::Point::new(0.0, 0.0)) else {
        return;
    };

    if cr.save().is_err() {
        return;
    }

    cr.translate(f64::from(origin.x()), f64::from(origin.y()));

    let visible = view.visible_rect();

    let (mut start, _) = view.line_at_y(visible.y());
    start.set_line_offset(0);

    let (last, _) = view.line_at_y(visible.y() + visible.height());

    let color = view.color();

    cr.set_source_rgba(
        f64::from(color.red()),
        f64::from(color.green()),
        f64::from(color.blue()),
        0.30,
    );

    cr.set_line_width(1.0);

    loop {
        if !start.has_tag(&tag) && !start.forward_to_tag_toggle(Some(&tag)) {
            break;
        }

        if start.is_end() || start.line() > last.line() {
            break;
        }

        let mut end = start;

        if !end.forward_to_tag_toggle(Some(&tag)) {
            end = buffer.end_iter();
        }

        if end.offset() <= start.offset() {
            break;
        }

        if start.has_tag(&hidden) {
            let (line_y, height) = view.line_yrange(&start);

            let (x1, y) = view.buffer_to_window_coords(
                gtk::TextWindowType::Widget,
                view.left_margin(),
                line_y + height / 2,
            );

            let (x2, _) = view.buffer_to_window_coords(
                gtk::TextWindowType::Widget,
                visible.x() + visible.width() - view.right_margin(),
                line_y,
            );

            if x2 > x1 {
                let y = f64::from(y) + 0.5;

                cr.move_to(f64::from(x1), y);
                cr.line_to(f64::from(x2), y);

                let _ = cr.stroke();
            }
        }

        start = end;
    }

    let _ = cr.restore();
}

#[derive(Clone, Debug)]
struct LinkTarget {
    offset: i32,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    pencil: bool,
}

fn visible_link_targets(view: &gtk::TextView) -> Vec<LinkTarget> {
    if !view.is_editable() {
        return Vec::new();
    }

    let buffer = view.buffer();

    let Some(tag) = buffer.tag_table().lookup("ink-md-link") else {
        return Vec::new();
    };

    let Some(hidden) = buffer.tag_table().lookup("ink-md-hidden") else {
        return Vec::new();
    };

    let visible = view.visible_rect();

    let (mut start, _) = view.line_at_y(visible.y());
    start.set_line_offset(0);

    let (last, _) = view.line_at_y(visible.y() + visible.height());

    let mut targets = Vec::new();

    while !start.is_end() {
        if !start.has_tag(&tag) && !start.forward_to_tag_toggle(Some(&tag)) {
            break;
        }

        if start.is_end() || start.line() > last.line() {
            break;
        }

        let mut end = start;

        if !end.forward_to_tag_toggle(Some(&tag)) {
            end = buffer.end_iter();
        }

        if end.offset() <= start.offset() {
            break;
        }

        // Raw Markdown on the active editing line
        // must remain ordinary editable text.
        if start.has_tag(&hidden) {
            let raw = buffer.text(&start, &end, true);

            if let Some(separator) = raw.find("](")
                && raw.starts_with('[')
                && separator > 1
            {
                let label_end = start.offset() + raw[..separator].chars().count() as i32;

                let first_offset = start.offset() + 1;

                let mut row: Option<LinkTarget> = None;

                // Measure only actual visible label characters.
                for offset in first_offset..label_end {
                    let iter = buffer.iter_at_offset(offset);

                    if iter.has_tag(&hidden) {
                        continue;
                    }

                    let rect = view.iter_location(&iter);

                    if rect.width() == 0 {
                        continue;
                    }

                    let (x, y) = view.buffer_to_window_coords(
                        gtk::TextWindowType::Widget,
                        rect.x(),
                        rect.y(),
                    );

                    let left = f64::from(x.min(x + rect.width()));

                    let right = f64::from(x.max(x + rect.width()));

                    let top = f64::from(y);
                    let bottom = top + f64::from(rect.height());

                    if let Some(current) = row.as_mut()
                        && (current.top - top).abs() < 3.0
                    {
                        current.left = current.left.min(left);
                        current.right = current.right.max(right);
                        current.bottom = current.bottom.max(bottom);
                    } else {
                        if let Some(previous) = row.take() {
                            targets.push(previous);
                        }

                        row = Some(LinkTarget {
                            offset: first_offset,
                            left,
                            right,
                            top,
                            bottom,
                            pencil: false,
                        });
                    }
                }

                if let Some(mut item) = row.take() {
                    // Show an adjacent pencil only when there
                    // is sufficient free space after the link.

                    let mut line_end = end;

                    if !line_end.ends_line() {
                        line_end.forward_to_line_end();
                    }

                    let remaining = buffer.text(&end, &line_end, true);

                    let (right_edge, _) = view.buffer_to_window_coords(
                        gtk::TextWindowType::Widget,
                        visible.x() + visible.width() - view.right_margin(),
                        visible.y(),
                    );

                    item.pencil =
                        remaining.trim().is_empty() && item.right + 44.0 <= f64::from(right_edge);

                    targets.push(item);
                }
            }
        }

        start = end;
    }

    targets
}

fn draw_link_pencils(view: &gtk::TextView, canvas: &gtk::DrawingArea, cr: &gtk::cairo::Context) {
    if !view.is_editable() {
        return;
    }

    let Some(origin) = view.compute_point(canvas, &gtk::graphene::Point::new(0.0, 0.0)) else {
        return;
    };

    if cr.save().is_err() {
        return;
    }

    cr.translate(f64::from(origin.x()), f64::from(origin.y()));

    let color = view.color();

    cr.set_source_rgba(
        f64::from(color.red()),
        f64::from(color.green()),
        f64::from(color.blue()),
        0.60,
    );

    cr.set_line_width(1.4);
    cr.set_line_join(gtk::cairo::LineJoin::Round);
    cr.set_line_cap(gtk::cairo::LineCap::Round);

    for item in visible_link_targets(view) {
        if !item.pencil {
            continue;
        }

        let x = item.right + 15.0;
        let y = (item.top + item.bottom) / 2.0 - 6.0;

        // Small outlined pencil.
        cr.new_path();
        cr.move_to(x, y + 9.0);
        cr.line_to(x + 8.0, y + 1.0);
        cr.line_to(x + 11.0, y + 4.0);
        cr.line_to(x + 3.0, y + 12.0);
        cr.line_to(x - 1.0, y + 13.0);
        cr.close_path();

        cr.move_to(x + 6.0, y + 3.0);
        cr.line_to(x + 9.0, y + 6.0);

        let _ = cr.stroke();
    }

    let _ = cr.restore();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkAction {
    Open,
    Edit,
}

fn link_hit(view: &gtk::TextView, x: f64, y: f64) -> Option<(i32, LinkAction)> {
    for item in visible_link_targets(view) {
        if y < item.top - 3.0 || y > item.bottom + 3.0 {
            continue;
        }

        if item.pencil && x >= item.right + 5.0 && x <= item.right + 44.0 {
            return Some((item.offset, LinkAction::Edit));
        }

        if x >= item.left && x <= item.right {
            return Some((item.offset, LinkAction::Open));
        }
    }

    None
}

fn url_at_character(buffer: &gtk::TextBuffer, offset: i32) -> Option<String> {
    if !(0..buffer.char_count()).contains(&offset) || buffer.char_count() > MAX_BYTES as i32 {
        return None;
    }

    let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);

    if text.len() > MAX_BYTES {
        return None;
    }

    let prefix = buffer.text(&buffer.start_iter(), &buffer.iter_at_offset(offset), true);

    super::formatting::link_at_offset(text.as_str(), prefix.len())
}

fn launch_web_link(view: &gtk::TextView, url: &str) {
    if !super::formatting::allowed_web_url(url) {
        return;
    }

    if let Err(error) =
        gtk::gio::AppInfo::launch_default_for_uri(url, gtk::gio::AppLaunchContext::NONE)
    {
        super::formatting::link_message(view, "Cannot open link", &error.to_string());
    }
}

fn edit_link(view: &gtk::TextView, offset: i32) {
    let buffer = view.buffer();

    if (0..buffer.char_count()).contains(&offset) {
        buffer.place_cursor(&buffer.iter_at_offset(offset));

        view.grab_focus();
    }
}

fn show_link_menu(view: &gtk::TextView, offset: i32, url: String, x: f64, y: f64) {
    let popup = gtk::Popover::new();

    popup.set_parent(view);

    popup.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
        x.round() as i32,
        y.round() as i32,
        1,
        1,
    )));

    let content = gtk::Box::new(gtk::Orientation::Vertical, 4);

    content.set_margin_top(6);
    content.set_margin_bottom(6);
    content.set_margin_start(6);
    content.set_margin_end(6);

    for (index, label) in ["Open link", "Edit link", "Copy URL"]
        .into_iter()
        .enumerate()
    {
        let button = gtk::Button::with_label(label);

        button.set_size_request(150, 44);
        button.add_css_class("flat");

        let weak_view = view.downgrade();
        let weak_popup = popup.downgrade();
        let url = url.clone();

        button.connect_clicked(move |_| {
            if let Some(popup) = weak_popup.upgrade() {
                popup.popdown();
            }

            let Some(view) = weak_view.upgrade() else {
                return;
            };

            match index {
                0 => launch_web_link(&view, &url),
                1 => {
                    // Verify that the link still exists.
                    if url_at_character(&view.buffer(), offset).as_deref() == Some(url.as_str()) {
                        edit_link(&view, offset);
                    }
                }
                2 => view.clipboard().set_text(&url),
                _ => {}
            }
        });

        content.append(&button);
    }

    popup.set_child(Some(&content));

    popup.connect_closed(|popup| {
        popup.unparent();
    });

    popup.popup();
}

fn install_link_interaction(view: &gtk::TextView) {
    use std::time::{Duration, Instant};

    let click = gtk::GestureClick::new();

    click.set_button(1);

    click.set_propagation_phase(gtk::PropagationPhase::Capture);

    let pressed = Rc::new(Cell::new(None));

    {
        let weak = view.downgrade();
        let pressed = Rc::clone(&pressed);

        click.connect_pressed(move |gesture, _, x, y| {
            pressed.set(None);

            let Some(view) = weak.upgrade() else {
                return;
            };

            if let Some((offset, action)) = link_hit(&view, x, y) {
                pressed.set(Some((offset, action, x, y, Instant::now())));

                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
    }

    {
        let pressed = Rc::clone(&pressed);

        click.connect_stopped(move |_| {
            pressed.set(None);
        });
    }

    {
        let weak = view.downgrade();

        click.connect_released(move |_, _, x, y| {
            let Some((offset, action, start_x, start_y, started)) = pressed.take() else {
                return;
            };

            if (x - start_x).hypot(y - start_y) > 12.0 {
                return;
            }

            let Some(view) = weak.upgrade() else {
                return;
            };

            if link_hit(&view, x, y) != Some((offset, action)) {
                return;
            }

            if action == LinkAction::Edit {
                edit_link(&view, offset);
                return;
            }

            let Some(url) = url_at_character(&view.buffer(), offset) else {
                return;
            };

            if started.elapsed() >= Duration::from_millis(450) {
                show_link_menu(&view, offset, url, x, y);
            } else {
                launch_web_link(&view, &url);
            }
        });
    }

    view.add_controller(click);
}

fn table_font(header: bool) -> gtk::pango::FontDescription {
    let mut font = gtk::pango::FontDescription::from_string("Sans");

    font.set_absolute_size(14.0 * f64::from(gtk::pango::SCALE));

    font.set_weight(if header {
        gtk::pango::Weight::Semibold
    } else {
        gtk::pango::Weight::Normal
    });

    font
}

fn table_widths(view: &gtk::TextView, rows: &[Vec<String>]) -> Vec<f64> {
    let mut widths = vec![68.0_f64; rows[0].len()];

    let layout = view.create_pango_layout(None);

    layout.set_single_paragraph_mode(true);

    for (index, row) in rows.iter().enumerate() {
        if index == 1 {
            continue;
        }

        layout.set_font_description(Some(&table_font(index == 0)));

        for (column, cell) in row.iter().enumerate() {
            layout.set_text(cell);

            let (width, _) = layout.pixel_size();

            widths[column] = widths[column].max(f64::from(width) + 24.0);
        }
    }

    // Reserve room for the edit control in both modes.
    let available = f64::from(
        (view.visible_rect().width() - view.left_margin() - view.right_margin() - 44).max(1),
    );

    let total: f64 = widths.iter().sum();

    if total > available {
        for width in &mut widths {
            *width *= available / total;
        }
    }

    widths
}

fn draw_table_pencil(cr: &gtk::cairo::Context, x: f64, y: f64) {
    cr.set_line_width(1.5);
    cr.set_line_join(gtk::cairo::LineJoin::Round);

    cr.new_path();
    cr.move_to(x, y + 9.0);
    cr.line_to(x + 9.0, y);
    cr.line_to(x + 12.0, y + 3.0);
    cr.line_to(x + 3.0, y + 12.0);
    cr.line_to(x - 1.0, y + 13.0);
    cr.close_path();

    cr.move_to(x + 7.0, y + 2.0);
    cr.line_to(x + 10.0, y + 5.0);

    let _ = cr.stroke();
}

fn draw_graphical_tables(
    view: &gtk::TextView,
    canvas: &gtk::DrawingArea,
    cr: &gtk::cairo::Context,
) {
    let buffer = view.buffer();

    let Some(tag) = buffer.tag_table().lookup("ink-md-table-block") else {
        return;
    };

    let Some(hidden) = buffer.tag_table().lookup("ink-md-hidden") else {
        return;
    };

    let Some(origin) = view.compute_point(canvas, &gtk::graphene::Point::new(0.0, 0.0)) else {
        return;
    };

    if cr.save().is_err() {
        return;
    }

    cr.translate(f64::from(origin.x()), f64::from(origin.y()));

    let visible = view.visible_rect();

    let (left, top) =
        view.buffer_to_window_coords(gtk::TextWindowType::Widget, visible.x(), visible.y());

    cr.rectangle(
        f64::from(left),
        f64::from(top),
        f64::from(visible.width()),
        f64::from(visible.height()),
    );

    cr.clip();

    let color = view.color();

    let rgb = (
        f64::from(color.red()),
        f64::from(color.green()),
        f64::from(color.blue()),
    );

    let layout = view.create_pango_layout(None);

    layout.set_single_paragraph_mode(true);
    layout.set_ellipsize(gtk::pango::EllipsizeMode::End);

    for range in current_hidden_ranges(&buffer, &tag) {
        let first = buffer.iter_at_offset(range.start);
        let last = buffer.iter_at_offset(range.end);

        if !first.has_tag(&hidden) {
            continue;
        }

        let (table_y, _) = view.line_yrange(&first);
        let (last_y, last_height) = view.line_yrange(&last);

        if last_y + last_height < visible.y() || table_y > visible.y() + visible.height() {
            continue;
        }

        let raw = buffer.text(&first, &last, true);

        let Some(rows) = simple_table(raw.as_str()) else {
            continue;
        };

        let mut geometry = Vec::new();

        for index in 0..rows.len() {
            let Some(iter) = buffer.iter_at_line(first.line() + index as i32) else {
                break;
            };

            if !iter.has_tag(&hidden) {
                break;
            }

            geometry.push(view.line_yrange(&iter));
        }

        if geometry.len() != rows.len() {
            continue;
        }

        let widths = table_widths(view, &rows);
        let table_width: f64 = widths.iter().sum();

        let (x, _) =
            view.buffer_to_window_coords(gtk::TextWindowType::Widget, view.left_margin(), table_y);

        let x = f64::from(x);

        for (index, row) in rows.iter().enumerate() {
            if index == 1 {
                continue;
            }

            // Use one physical row for the graphical header.
            // The first source line becomes top whitespace.
            let (line_y, height) = geometry[if index == 0 { 1 } else { index }];

            if line_y + height < visible.y() || line_y > visible.y() + visible.height() {
                continue;
            }

            let (_, y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, line_y);

            let y = f64::from(y);
            let height = f64::from(height);

            if height <= 0.0 {
                continue;
            }

            if index == 0 {
                cr.set_source_rgba(0.22, 0.50, 0.45, 0.13);

                cr.rectangle(x, y, table_width, height);

                let _ = cr.fill();
            }

            layout.set_font_description(Some(&table_font(index == 0)));

            let mut cell_x = x;

            for (column, cell) in row.iter().enumerate() {
                let width = widths[column];

                cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 0.24);

                cr.set_line_width(1.0);

                cr.rectangle(cell_x, y, width, height);

                let _ = cr.stroke();

                if cr.save().is_ok() {
                    let content_width = (width - 20.0).max(1.0);

                    cr.rectangle(cell_x + 10.0, y, content_width, height);

                    cr.clip();

                    layout.set_width((content_width * f64::from(gtk::pango::SCALE)) as i32);

                    // Respect Markdown column alignment.
                    let alignment = &rows[1][column];

                    layout.set_alignment(
                        if alignment.starts_with(':') && alignment.ends_with(':') {
                            gtk::pango::Alignment::Center
                        } else if alignment.ends_with(':') {
                            gtk::pango::Alignment::Right
                        } else {
                            gtk::pango::Alignment::Left
                        },
                    );

                    layout.set_text(cell);

                    let (_, text_height) = layout.pixel_size();

                    cr.set_source_rgb(rgb.0, rgb.1, rgb.2);

                    cr.move_to(cell_x + 10.0, y + (height - f64::from(text_height)) / 2.0);

                    pangocairo::functions::show_layout(cr, &layout);

                    let _ = cr.restore();
                }

                cell_x += width;
            }

            if index == 0 && view.is_editable() {
                cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 0.60);

                draw_table_pencil(cr, x + table_width + 15.0, y + height / 2.0 - 6.0);
            }
        }
    }

    let _ = cr.restore();
}

// Shared table geometry for touchscreen editing.

fn table_edit_hit(view: &gtk::TextView, x: f64, y: f64) -> Option<i32> {
    if !view.is_editable() {
        return None;
    }

    let buffer = view.buffer();

    let tag = buffer.tag_table().lookup("ink-md-table-block")?;

    let hidden = buffer.tag_table().lookup("ink-md-hidden")?;

    for range in current_hidden_ranges(&buffer, &tag) {
        let first = buffer.iter_at_offset(range.start);

        if !first.has_tag(&hidden) {
            continue;
        }

        let Some(header) = buffer.iter_at_line(first.line() + 1) else {
            continue;
        };

        if !header.has_tag(&hidden) {
            continue;
        }

        let (line_y, height) = view.line_yrange(&header);

        let (left, top) =
            view.buffer_to_window_coords(gtk::TextWindowType::Widget, view.left_margin(), line_y);

        let top = f64::from(top);

        if y < top || y > top + f64::from(height) {
            continue;
        }

        let raw = buffer.text(&first, &buffer.iter_at_offset(range.end), true);

        let Some(rows) = simple_table(raw.as_str()) else {
            continue;
        };

        let width: f64 = table_widths(view, &rows).iter().sum();

        let edge = f64::from(left) + width;

        if x >= edge + 4.0 && x <= edge + 42.0 {
            return Some(range.start);
        }
    }

    None
}

fn install_table_interaction(view: &gtk::TextView) {
    let click = gtk::GestureClick::new();

    click.set_button(1);

    click.set_propagation_phase(gtk::PropagationPhase::Capture);

    let pressed = Rc::new(Cell::new(None));

    {
        let pressed = Rc::clone(&pressed);
        let weak = view.downgrade();

        click.connect_pressed(move |gesture, _, x, y| {
            pressed.set(None);

            let Some(view) = weak.upgrade() else {
                return;
            };

            if let Some(offset) = table_edit_hit(&view, x, y) {
                pressed.set(Some((offset, x, y)));

                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
    }

    {
        let pressed = Rc::clone(&pressed);

        click.connect_stopped(move |_| {
            pressed.set(None);
        });
    }

    {
        let weak = view.downgrade();

        click.connect_released(move |_, _, x, y| {
            let Some((offset, start_x, start_y)) = pressed.take() else {
                return;
            };

            if (x - start_x).hypot(y - start_y) > 12.0 {
                return;
            }

            let Some(view) = weak.upgrade() else {
                return;
            };

            if table_edit_hit(&view, x, y) == Some(offset) {
                super::formatting::edit_table_at(&view, offset);
            }
        });
    }

    view.add_controller(click);
}

thread_local! {
    static COPY_FEEDBACK:
        RefCell<Option<(String, std::time::Instant)>> =
        const { RefCell::new(None) };

    static COPY_CANVAS:
        RefCell<Option<gtk::glib::WeakRef<gtk::DrawingArea>>> =
        const { RefCell::new(None) };
}

fn redraw_copy_feedback() {
    COPY_CANVAS.with(|canvas| {
        if let Some(canvas) = canvas.borrow().as_ref().and_then(|weak| weak.upgrade()) {
            canvas.queue_draw();
        }
    });
}

fn show_copy_feedback(code: &str) {
    let now = std::time::Instant::now();

    COPY_FEEDBACK.with(|feedback| {
        feedback.replace(Some((code.to_owned(), now)));
    });

    redraw_copy_feedback();

    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
        COPY_FEEDBACK.with(|feedback| {
            let expired = feedback
                .borrow()
                .as_ref()
                .is_some_and(|(_, started)| *started == now);

            if expired {
                feedback.replace(None);
            }
        });

        redraw_copy_feedback();
    });
}

fn code_was_copied(code: &str) -> bool {
    COPY_FEEDBACK.with(|feedback| {
        feedback
            .borrow()
            .as_ref()
            .is_some_and(|(previous, started)| {
                previous == code && started.elapsed() < std::time::Duration::from_millis(1500)
            })
    })
}

fn code_copy_bounds(view: &gtk::TextView, first: &gtk::TextIter) -> (f64, f64, f64, f64) {
    let visible = view.visible_rect();
    let (line_y, height) = view.line_yrange(first);

    let (right, top) = view.buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        visible.x() + visible.width() - view.right_margin(),
        line_y,
    );

    (
        f64::from(right) - 72.0,
        f64::from(top),
        72.0,
        f64::from(height),
    )
}

fn code_copy_hit(view: &gtk::TextView, x: f64, y: f64) -> Option<String> {
    if !view.is_editable() {
        return None;
    }

    let buffer = view.buffer();

    let tag = buffer.tag_table().lookup("ink-md-code-block")?;

    let hidden = buffer.tag_table().lookup("ink-md-hidden")?;

    for range in current_hidden_ranges(&buffer, &tag) {
        let first = buffer.iter_at_offset(range.start);

        if !first.has_tag(&hidden) {
            continue;
        }

        let (left, top, width, height) = code_copy_bounds(view, &first);

        if x < left || x > left + width || y < top || y > top + height {
            continue;
        }

        let raw = buffer.text(&first, &buffer.iter_at_offset(range.end), true);

        if let Some((_, body, _)) = fenced_code(raw.as_str()) {
            return Some(raw[body].to_owned());
        }
    }

    None
}

fn install_code_copy(view: &gtk::TextView) {
    let click = gtk::GestureClick::new();

    click.set_button(1);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);

    let pressed = Rc::new(RefCell::new(None));

    {
        let weak = view.downgrade();
        let pressed = Rc::clone(&pressed);

        click.connect_pressed(move |gesture, _, x, y| {
            pressed.replace(None);

            let Some(view) = weak.upgrade() else {
                return;
            };

            if let Some(code) = code_copy_hit(&view, x, y) {
                pressed.replace(Some((code, x, y)));

                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
    }

    {
        let pressed = Rc::clone(&pressed);

        click.connect_stopped(move |_| {
            pressed.replace(None);
        });
    }

    {
        let weak = view.downgrade();

        click.connect_released(move |_, _, x, y| {
            let Some((code, start_x, start_y)) = pressed.borrow_mut().take() else {
                return;
            };

            if (x - start_x).hypot(y - start_y) > 12.0 {
                return;
            }

            let Some(view) = weak.upgrade() else {
                return;
            };

            if code_copy_hit(&view, x, y).as_deref() == Some(code.as_str()) {
                view.clipboard().set_text(&code);
                show_copy_feedback(&code);
            }
        });
    }

    view.add_controller(click);
}

fn draw_advanced_blocks(view: &gtk::TextView, canvas: &gtk::DrawingArea, cr: &gtk::cairo::Context) {
    COPY_CANVAS.with(|current| {
        current.replace(Some(canvas.downgrade()));
    });

    let buffer = view.buffer();

    let Some(hidden) = buffer.tag_table().lookup("ink-md-hidden") else {
        return;
    };

    let Some(origin) = view.compute_point(canvas, &gtk::graphene::Point::new(0.0, 0.0)) else {
        return;
    };

    if cr.save().is_err() {
        return;
    }

    cr.translate(f64::from(origin.x()), f64::from(origin.y()));

    let visible = view.visible_rect();

    let (left, top) =
        view.buffer_to_window_coords(gtk::TextWindowType::Widget, visible.x(), visible.y());

    cr.rectangle(
        f64::from(left),
        f64::from(top),
        f64::from(visible.width()),
        f64::from(visible.height()),
    );

    cr.clip();

    let color = view.color();

    for name in ["ink-md-quote", "ink-md-code-block"] {
        let Some(tag) = buffer.tag_table().lookup(name) else {
            continue;
        };

        for range in current_hidden_ranges(&buffer, &tag) {
            let first = buffer.iter_at_offset(range.start);

            let last = buffer.iter_at_offset(range.end.saturating_sub(1));

            let (start_y, _) = view.line_yrange(&first);

            let (end_y, end_height) = view.line_yrange(&last);

            if end_y + end_height < visible.y() || start_y > visible.y() + visible.height() {
                continue;
            }

            let (x, y) = view.buffer_to_window_coords(
                gtk::TextWindowType::Widget,
                view.left_margin(),
                start_y,
            );

            let x = f64::from(x);
            let y = f64::from(y);

            let height = f64::from(end_y + end_height - start_y);

            if height <= 0.0 {
                continue;
            }

            if name == "ink-md-quote" {
                cr.set_source_rgba(0.22, 0.50, 0.45, 0.85);

                cr.rectangle(x + 3.0, y + 2.0, 3.0, (height - 4.0).max(0.0));

                let _ = cr.fill();
                continue;
            }

            // Continuous, theme-compatible block background.
            let block_width =
                f64::from((visible.width() - view.left_margin() - view.right_margin()).max(1));

            cr.set_source_rgba(0.40, 0.45, 0.45, 0.065);

            cr.rectangle(x, y, block_width, height);
            let _ = cr.fill();

            if !first.has_tag(&hidden) {
                continue;
            }

            let raw = buffer.text(&first, &buffer.iter_at_offset(range.end), true);

            let Some((language, body, _)) = fenced_code(raw.as_str()) else {
                continue;
            };

            let label = if language.is_empty() {
                "Code"
            } else {
                language
            };

            let layout = view.create_pango_layout(None);

            let font = gtk::pango::FontDescription::from_string("Sans 10");

            layout.set_font_description(Some(&font));
            layout.set_text(label);
            layout.set_single_paragraph_mode(true);
            layout.set_ellipsize(gtk::pango::EllipsizeMode::End);

            let width = (visible.width() - view.left_margin() - view.right_margin() - 100).max(1);

            layout.set_width(width * gtk::pango::SCALE);

            let (_, text_height) = layout.pixel_size();

            let (_, first_height) = view.line_yrange(&first);

            cr.set_source_rgba(
                f64::from(color.red()),
                f64::from(color.green()),
                f64::from(color.blue()),
                0.65,
            );

            cr.move_to(
                x + 5.0,
                y + (f64::from(first_height) - f64::from(text_height)) / 2.0,
            );

            pangocairo::functions::show_layout(cr, &layout);

            if view.is_editable() {
                let (left, top, width, height) = code_copy_bounds(view, &first);

                let copied = code_was_copied(&raw[body]);

                if copied {
                    cr.set_source_rgb(0.23, 0.60, 0.44);
                }

                layout.set_text(if copied { "✓ Copied" } else { "Copy" });
                layout.set_width(-1);

                let (tw, th) = layout.pixel_size();

                cr.move_to(
                    left + (width - f64::from(tw)) / 2.0,
                    top + (height - f64::from(th)) / 2.0,
                );

                pangocairo::functions::show_layout(cr, &layout);
            }
        }
    }

    let _ = cr.restore();
}

struct MathTarget {
    offset: i32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    image: MathImage,
}

fn visible_math_targets(view: &gtk::TextView) -> Vec<MathTarget> {
    let buffer = view.buffer();

    let Some(tag) = buffer.tag_table().lookup("ink-md-math-block") else {
        return Vec::new();
    };

    let Some(hidden) = buffer.tag_table().lookup("ink-md-display-presentation") else {
        return Vec::new();
    };

    let visible = view.visible_rect();

    let width = f64::from((visible.width() - view.left_margin() - view.right_margin()).max(1));

    let mut targets = Vec::new();

    for range in current_hidden_ranges(&buffer, &tag) {
        let first = buffer.iter_at_offset(range.start);

        if !first.has_tag(&hidden) {
            continue;
        }

        let last = buffer.iter_at_offset(range.end.saturating_sub(1));

        let (top, _) = view.line_yrange(&first);

        let (bottom, last_height) = view.line_yrange(&last);

        if bottom + last_height < visible.y() || top > visible.y() + visible.height() {
            continue;
        }

        let raw = buffer.text(&first, &buffer.iter_at_offset(range.end), true);

        let Some(formula) = display_math_formula(raw.as_str()) else {
            continue;
        };

        let Some(image) = math_image(formula) else {
            continue;
        };

        let height = f64::from(bottom + last_height - top);

        if height <= 0.0 {
            continue;
        }

        let (x, y) =
            view.buffer_to_window_coords(gtk::TextWindowType::Widget, view.left_margin(), top);

        targets.push(MathTarget {
            offset: range.start,
            x: f64::from(x),
            y: f64::from(y),
            width,
            height,
            image,
        });
    }

    targets
}

fn draw_inline_math(view: &gtk::TextView, canvas: &gtk::DrawingArea, cr: &gtk::cairo::Context) {
    let buffer = view.buffer();

    let Some(tag) = buffer.tag_table().lookup("ink-md-math-presentation") else {
        return;
    };

    let Some(origin) = view.compute_point(canvas, &gtk::graphene::Point::new(0.0, 0.0)) else {
        return;
    };

    if cr.save().is_err() {
        return;
    }

    cr.translate(f64::from(origin.x()), f64::from(origin.y()));

    let visible = view.visible_rect();
    let color = view.color();

    let (left, top) =
        view.buffer_to_window_coords(gtk::TextWindowType::Widget, visible.x(), visible.y());

    cr.rectangle(
        f64::from(left),
        f64::from(top),
        f64::from(visible.width()),
        f64::from(visible.height()),
    );

    cr.clip();

    for range in current_hidden_ranges(&buffer, &tag) {
        let first = buffer.iter_at_offset(range.start);

        let (line_y, line_height) = view.line_yrange(&first);

        if line_y + line_height < visible.y() || line_y > visible.y() + visible.height() {
            continue;
        }

        let raw = buffer.text(&first, &buffer.iter_at_offset(range.end), true);

        let mut rows: Vec<(i32, i32, i32, i32, String)> = Vec::new();

        // Measure the real source character rectangles.
        for offset in range.clone() {
            let iter = buffer.iter_at_offset(offset);
            let rect = view.iter_location(&iter);

            let x1 = rect.x().min(rect.x() + rect.width());

            let x2 = rect.x().max(rect.x() + rect.width());

            let y = rect.y();
            let height = rect.height();

            if let Some(row) = rows.last_mut()
                && (row.0 - y).abs() <= 2
            {
                row.1 = row.1.min(x1);
                row.2 = row.2.max(x2);
                row.3 = row.3.max(height);
                row.4.push(iter.char());
            } else {
                rows.push((y, x1, x2, height, iter.char().into()));
            }
        }

        // If GTK wraps the expression, paint its
        // original source rather than lose content.
        let image = if rows.len() == 1 {
            inline_formula(raw.as_str()).and_then(math_image)
        } else {
            None
        };

        if let Some(image) = image {
            let (y, left, right, height, _) = &rows[0];

            let available_width = f64::from(right - left);

            let (max_scale, max_height) = inline_math_dimensions(&image);

            let available_height = max_height;

            let w = f64::from(image.width());
            let h = f64::from(image.height());

            if available_width > 0.0 && w > 0.0 && h > 0.0 {
                let scale = (available_width / w)
                    .min(available_height / h)
                    .min(max_scale);

                let (x, y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, *left, *y);

                let x = f64::from(x) + (available_width - w * scale) / 2.0;

                let mut center = f64::from(y) + f64::from(*height) / 2.0;

                if max_height > 17.0 {
                    let (line_y, line_height) = view.line_yrange(&first);

                    let (_, line_top) =
                        view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, line_y);

                    if line_height <= 55 {
                        center = f64::from(line_top) + f64::from(line_height) / 2.0;
                    }
                }

                let y = center - h * scale / 2.0;

                if cr.save().is_ok() {
                    cr.translate(x, y);
                    cr.scale(scale, scale);

                    cr.push_group();

                    gtk::gdk::prelude::GdkCairoContextExt::set_source_pixbuf(cr, &image, 0.0, 0.0);

                    let _ = cr.paint();

                    if let Ok(mask) = cr.pop_group() {
                        cr.set_source_rgba(
                            f64::from(color.red()),
                            f64::from(color.green()),
                            f64::from(color.blue()),
                            f64::from(color.alpha()),
                        );

                        let _ = cr.mask(&mask);
                    }

                    let _ = cr.restore();

                    continue;
                }
            }
        }

        // Readable fallback for wrapped or invalid
        // expressions, without modifying the buffer.
        for (y, left, _, height, source) in rows {
            let layout = view.create_pango_layout(Some(&source));

            let (_, text_height) = layout.pixel_size();

            let (x, y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, left, y);

            cr.set_source_rgb(
                f64::from(color.red()),
                f64::from(color.green()),
                f64::from(color.blue()),
            );

            cr.move_to(
                f64::from(x),
                f64::from(y) + f64::from(height - text_height) / 2.0,
            );

            pangocairo::functions::show_layout(cr, &layout);
        }
    }

    let _ = cr.restore();
}

fn draw_math_blocks(view: &gtk::TextView, canvas: &gtk::DrawingArea, cr: &gtk::cairo::Context) {
    let targets = visible_math_targets(view);

    if targets.is_empty() {
        return;
    }

    let Some(origin) = view.compute_point(canvas, &gtk::graphene::Point::new(0.0, 0.0)) else {
        return;
    };

    if cr.save().is_err() {
        return;
    }

    cr.translate(f64::from(origin.x()), f64::from(origin.y()));

    let visible = view.visible_rect();

    let (left, top) =
        view.buffer_to_window_coords(gtk::TextWindowType::Widget, visible.x(), visible.y());

    cr.rectangle(
        f64::from(left),
        f64::from(top),
        f64::from(visible.width()),
        f64::from(visible.height()),
    );

    cr.clip();

    let color = view.color();

    for item in targets {
        let w = f64::from(item.image.width());
        let h = f64::from(item.image.height());

        if w <= 0.0 || h <= 0.0 {
            continue;
        }

        let available_width = (item.width - 24.0).max(1.0);

        let available_height = (item.height - 10.0).clamp(1.0, 96.0);

        let scale = (available_width / w)
            .min(available_height / h)
            .min(display_math_scale(&item.image));

        let x = item.x + (item.width - w * scale) / 2.0;

        let y = item.y + (item.height - h * scale) / 2.0;

        if cr.save().is_err() {
            continue;
        }

        cr.translate(x, y);
        cr.scale(scale, scale);

        // Use the rendered glyphs as an alpha mask.
        // This follows the current light/dark theme.

        cr.push_group();

        gtk::gdk::prelude::GdkCairoContextExt::set_source_pixbuf(cr, &item.image, 0.0, 0.0);

        let _ = cr.paint();

        if let Ok(mask) = cr.pop_group() {
            cr.set_source_rgba(
                f64::from(color.red()),
                f64::from(color.green()),
                f64::from(color.blue()),
                f64::from(color.alpha()),
            );

            let _ = cr.mask(&mask);
        }

        let _ = cr.restore();
    }

    let _ = cr.restore();
}

fn math_hit(view: &gtk::TextView, x: f64, y: f64) -> Option<i32> {
    if !view.is_editable() {
        return None;
    }

    visible_math_targets(view)
        .into_iter()
        .find(|item| {
            x >= item.x && x <= item.x + item.width && y >= item.y && y <= item.y + item.height
        })
        .map(|item| item.offset)
}

fn install_math_interaction(view: &gtk::TextView) {
    let click = gtk::GestureClick::new();

    click.set_button(1);

    click.set_propagation_phase(gtk::PropagationPhase::Capture);

    let pressed = Rc::new(Cell::new(None));

    {
        let weak = view.downgrade();
        let pressed = Rc::clone(&pressed);

        click.connect_pressed(move |gesture, _, x, y| {
            pressed.set(None);

            let Some(view) = weak.upgrade() else {
                return;
            };

            if let Some(offset) = math_hit(&view, x, y) {
                pressed.set(Some((offset, x, y)));

                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
    }

    {
        let pressed = Rc::clone(&pressed);

        click.connect_stopped(move |_| {
            pressed.set(None);
        });
    }

    {
        let weak = view.downgrade();

        click.connect_released(move |_, _, x, y| {
            let Some((offset, start_x, start_y)) = pressed.take() else {
                return;
            };

            if (x - start_x).hypot(y - start_y) > 12.0 {
                return;
            }

            let Some(view) = weak.upgrade() else {
                return;
            };

            if math_hit(&view, x, y) != Some(offset) {
                return;
            }

            let buffer = view.buffer();

            if offset < buffer.char_count() {
                buffer.place_cursor(&buffer.iter_at_offset(offset));

                view.grab_focus();
            }
        });
    }

    view.add_controller(click);
}

pub(crate) fn draw_task_checkboxes(
    view: &gtk::TextView,
    canvas: &gtk::DrawingArea,
    cr: &gtk::cairo::Context,
) {
    draw_horizontal_rules(view, canvas, cr);
    draw_advanced_blocks(view, canvas, cr);
    draw_math_blocks(view, canvas, cr);
    draw_inline_math(view, canvas, cr);
    draw_graphical_tables(view, canvas, cr);
    draw_link_pencils(view, canvas, cr);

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

fn task_at_position(view: &gtk::TextView, tag: &gtk::TextTag, x: f64, y: f64) -> Option<i32> {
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

fn install_task_interaction(view: &gtk::TextView, tag: &gtk::TextTag) {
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
    view: &gtk::TextView,
    type_button: &gtk::ToggleButton,
    layout_changed: impl Fn() + 'static,
) {
    // GTK invisible-text hit-testing workaround.
    let spacing = view.pixels_below_lines();
    view.set_pixels_above_lines(view.pixels_above_lines() + spacing);
    view.set_pixels_below_lines(0);

    let buffer = view.buffer();

    if let Ok(source) = buffer.clone().downcast::<sourceview5::Buffer>() {
        source.set_highlight_syntax(false);
    }

    let tags = create_tags(&buffer);

    tags[Style::Quote as usize].set_left_margin(view.left_margin() + 16);

    let task_layout: Vec<_> = (0..=MAX_TASK_DEPTH)
        .map(|depth| {
            gtk::TextTag::builder()
                .name(format!("ink-md-task-layout-{depth}"))
                .left_margin(view.left_margin() + TASK_GUTTER + TASK_INDENT * depth as i32)
                .pixels_above_lines(12)
                .pixels_below_lines(0)
                .build()
        })
        .collect();

    for tag in &task_layout {
        buffer.tag_table().add(tag);
    }

    install_task_interaction(view, &tags[Style::Task as usize]);
    install_link_interaction(view);
    install_table_interaction(view);
    install_code_copy(view);
    install_math_interaction(view);

    let hidden = gtk::TextTag::builder()
        .name("ink-md-hidden")
        .invisible(true)
        .build();

    buffer.tag_table().add(&hidden);

    let editing_layout = gtk::TextTag::builder()
        .name("ink-md-task-editing")
        .left_margin(view.left_margin())
        .build();

    buffer.tag_table().add(&editing_layout);

    let visibility = Rc::new(Visibility {
        tag: hidden,
        editing_layout,
        typing: Cell::new(type_button.is_active()),
        queued: Cell::new(false),
        candidates: RefCell::new(Vec::new()),
        applied: RefCell::new(Vec::new()),
    });

    let layout_changed = Rc::new(layout_changed);
    let refresh_pending = Rc::new(Cell::new(false));

    // Reparse only when document text changes.

    {
        let visibility = Rc::clone(&visibility);
        let notify = Rc::clone(&layout_changed);
        let previous = RefCell::new(Vec::<Span>::new());

        let syntax_tags = RefCell::new(Vec::<gtk::TextTag>::new());

        let weak_editor = view.downgrade();

        let refresh = Rc::new(move |buffer: &gtk::TextBuffer| {
            for tag in syntax_tags.borrow_mut().drain(..) {
                buffer.tag_table().remove(&tag);
            }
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

                    let style = span.style;

                    buffer.apply_tag(
                        &tags[style as usize],
                        &buffer.iter_at_offset(range.start),
                        &buffer.iter_at_offset(range.end),
                    );
                }

                conceal_ranges(text.as_str(), &spans, &offsets)
            };

            if spans.iter().any(|span| span.style == Style::CodeBlock) {
                let dark = weak_editor.upgrade().is_some_and(|view| {
                    let color = view.color();

                    color.red() * 0.2126 + color.green() * 0.7152 + color.blue() * 0.0722 > 0.5
                });

                syntax_tags.replace(highlight_code_blocks(buffer, text.as_str(), &spans, dark));
            }

            visibility.candidates.replace(candidates);

            let visibility_changed = visibility.update(buffer, true);

            previous.replace(spans);

            if changed || visibility_changed {
                notify();
            }
        });

        refresh(&buffer);

        let pending = Rc::clone(&refresh_pending);

        buffer.connect_changed(move |buffer| {
            if pending.replace(true) {
                return;
            }

            let weak = buffer.downgrade();
            let pending = Rc::clone(&pending);
            let refresh = Rc::clone(&refresh);

            gtk::glib::idle_add_local_once(move || {
                pending.set(false);

                if let Some(buffer) = weak.upgrade() {
                    refresh(&buffer);
                }
            });
        });
    }

    // Wait until pointer interaction has settled before
    // changing the visible Markdown layout.

    {
        let visibility = Rc::clone(&visibility);
        let notify = Rc::clone(&layout_changed);
        let pending = Rc::clone(&refresh_pending);

        let pointer_down = Rc::new(Cell::new(false));

        let timer = Rc::new(RefCell::new(None::<gtk::glib::SourceId>));

        let schedule = {
            let weak = buffer.downgrade();
            let visibility = Rc::clone(&visibility);
            let notify = Rc::clone(&notify);
            let pending = Rc::clone(&pending);
            let pointer_down = Rc::clone(&pointer_down);
            let timer = Rc::clone(&timer);

            Rc::new(move || {
                visibility.queued.set(true);

                // Cancel the previous pending visibility update.
                if let Some(source) = timer.borrow_mut().take() {
                    source.remove();
                }

                // Do not change text visibility during a gesture.
                if pointer_down.get() {
                    return;
                }

                let weak = weak.clone();
                let visibility = Rc::clone(&visibility);
                let notify = Rc::clone(&notify);
                let pending = Rc::clone(&pending);
                let pointer_down = Rc::clone(&pointer_down);
                let timer_for_callback = Rc::clone(&timer);

                let source = gtk::glib::timeout_add_local_once(
                    std::time::Duration::from_millis(120),
                    move || {
                        timer_for_callback.borrow_mut().take();

                        if pointer_down.get() {
                            return;
                        }

                        visibility.queued.set(false);

                        if !pending.get()
                            && let Some(buffer) = weak.upgrade()
                            && visibility.update(&buffer, false)
                        {
                            notify();
                        }
                    },
                );

                timer.replace(Some(source));
            })
        };

        // Observe native pointer events without consuming them.
        let events = gtk::EventControllerLegacy::new();

        events.set_propagation_phase(gtk::PropagationPhase::Capture);

        {
            let pointer_down = Rc::clone(&pointer_down);
            let visibility = Rc::clone(&visibility);
            let schedule = Rc::clone(&schedule);

            events.connect_event(move |_, event| {
                use gtk::gdk::EventType;
                use gtk::glib::Propagation;

                match event.event_type() {
                    EventType::ButtonPress | EventType::TouchBegin => {
                        pointer_down.set(true);

                        if visibility.queued.get() {
                            schedule();
                        }
                    }

                    EventType::ButtonRelease | EventType::TouchEnd | EventType::TouchCancel => {
                        pointer_down.set(false);

                        if visibility.queued.get() {
                            schedule();
                        }
                    }

                    _ => {}
                }

                Propagation::Proceed
            });
        }

        view.add_controller(events);

        buffer.connect_mark_set(move |_, _, mark| {
            if matches!(mark.name().as_deref(), Some("insert" | "selection_bound")) {
                schedule();
            }
        });
    }

    // Update syntax visibility when switching tools.

    {
        let buffer = buffer.downgrade();

        let pending = Rc::clone(&refresh_pending);

        type_button.connect_toggled(move |button| {
            visibility.typing.set(button.is_active());

            if !pending.get()
                && let Some(buffer) = buffer.upgrade()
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
    fn recognizes_all_six_heading_levels() {
        let spans = parse(
            "# One\n\n## Two\n\n### Three\n\n\
             #### Four\n\n##### Five\n\n###### Six",
        );

        let styles: Vec<_> = spans.iter().map(|span| span.style).collect();

        assert_eq!(
            styles,
            vec![
                Style::Heading1,
                Style::Heading2,
                Style::Heading3,
                Style::Heading4,
                Style::Heading5,
                Style::Heading6,
            ],
        );
    }

    #[test]
    fn conceals_extended_heading_markers() {
        for (style, text, length) in [
            (Style::Heading4, "#### Detail", 5),
            (Style::Heading5, "##### Detail", 6),
            (Style::Heading6, "###### Detail", 7),
        ] {
            assert_eq!(
                marker_ranges(style, text),
                std::iter::once(0..length).collect::<Vec<_>>(),
            );
        }
    }

    #[test]
    fn recognizes_blockquotes() {
        let spans = parse("> Newton's second law");

        assert!(spans.iter().any(|span| span.style == Style::Quote));
    }

    #[test]
    fn conceals_simple_quote_prefix() {
        assert_eq!(
            marker_ranges(Style::Quote, "> Révision"),
            std::iter::once(0..2).collect::<Vec<_>>(),
        );

        assert!(marker_ranges(Style::Quote, "> First\n> Second",).is_empty());
    }

    #[test]
    fn task_markers_use_standard_concealment() {
        let text = "- [ ] Review the course";
        let spans = parse(text);
        let offsets = byte_offsets(text);

        let concealed = conceal_ranges(text, &spans, &offsets);

        assert_eq!(concealed.len(), 1);
        assert_eq!(concealed[0].markers.len(), 1);
        assert_eq!(concealed[0].markers[0], 0..5);
    }

    #[test]
    fn nested_task_conceals_raw_indentation() {
        let text = "- [ ] Parent\n  - [x] Child";
        let spans = parse(text);
        let offsets = byte_offsets(text);

        let concealed = conceal_ranges(text, &spans, &offsets);

        assert_eq!(concealed.len(), 2);

        let child = text.find("  - [x]").unwrap() as i32;

        assert_eq!(concealed[1].markers[0], child..child + 7,);
    }

    #[test]
    fn numbered_tasks_preserve_number_markers() {
        let text = "1. [ ] Review";
        let spans = parse(text);
        let offsets = byte_offsets(text);

        let concealed = conceal_ranges(text, &spans, &offsets);

        assert_eq!(concealed.len(), 1);
        assert_eq!(concealed[0].markers[0], 3..6);
    }

    #[test]
    fn hidden_ranges_merge_overlaps() {
        assert_eq!(
            merge_hidden_ranges(vec![8..12, 0..3, 2..5, 5..7]),
            vec![0..7, 8..12],
        );
    }

    #[test]
    fn hidden_ranges_reveal_only_changed_sections() {
        assert_eq!(
            subtract_hidden_ranges(&[0..5, 10..15, 20..25], &[0..5, 20..25],),
            std::iter::once(10..15).collect::<Vec<_>>(),
        );
    }

    #[test]
    fn hidden_ranges_handle_partial_overlaps() {
        assert_eq!(
            subtract_hidden_ranges(std::slice::from_ref(&(0..20)), &[3..7, 10..15],),
            vec![0..3, 7..10, 15..20],
        );
    }

    #[test]
    fn unchanged_hidden_ranges_require_no_operations() {
        let ranges = vec![0..5, 10..15];

        assert!(subtract_hidden_ranges(&ranges, &ranges,).is_empty());
    }

    #[test]
    fn recognizes_horizontal_rules() {
        for marker in ["---", "***", "___", "* * *"] {
            let spans = parse(marker);

            assert_eq!(spans.len(), 1);
            assert_eq!(spans[0].style, Style::Rule);
        }
    }

    #[test]
    fn horizontal_rules_use_live_concealment() {
        assert_eq!(
            marker_ranges(Style::Rule, "---"),
            std::iter::once(0..3).collect::<Vec<_>>(),
        );
    }

    #[test]
    fn horizontal_rules_are_not_parsed_inside_code() {
        let spans = parse("```\n---\n```\n");

        assert!(spans.iter().all(|span| span.style != Style::Rule));
    }

    #[test]
    fn setext_headings_are_not_horizontal_rules() {
        let spans = parse("Heading\n---");

        assert!(spans.iter().all(|span| span.style != Style::Rule));
    }

    #[test]
    fn recognizes_markdown_links() {
        let spans = parse("[Example](https://example.com)");

        assert!(spans.iter().any(|span| span.style == Style::Link));
    }

    #[test]
    fn conceals_simple_link_syntax() {
        let text = "[Example](https://example.com)";

        assert_eq!(marker_ranges(Style::Link, text), vec![0..1, 8..text.len()],);
    }

    #[test]
    fn preserves_complex_link_syntax() {
        assert!(marker_ranges(Style::Link, "[Nested [label]](https://example.com)",).is_empty());
    }

    #[test]
    fn recognizes_markdown_tables() {
        let spans = parse(
            "| Name | Value |\n\
             | ---- | ----- |\n\
             | Mass | 85 |\n\
             | Speed | 14 |\n",
        );

        assert_eq!(
            spans
                .iter()
                .filter(|span| { span.style == Style::TableHeader })
                .count(),
            1,
        );

        assert_eq!(
            spans
                .iter()
                .filter(|span| { span.style == Style::TableRow })
                .count(),
            2,
        );
    }

    #[test]
    fn tables_are_not_parsed_inside_code() {
        let spans = parse(
            "```\n\
             | A | B |\n\
             | --- | --- |\n\
             | C | D |\n\
             ```",
        );

        assert!(
            spans
                .iter()
                .all(|span| { !matches!(span.style, Style::TableHeader | Style::TableRow) })
        );
    }

    #[test]
    fn table_markers_remain_editable() {
        assert!(marker_ranges(Style::TableRow, "| Mass | 85 |",).is_empty());
    }

    #[test]
    fn graphical_table_accepts_rectangular_rows() {
        let table = simple_table(
            "| Name | Mass |\n\
             | --- | --- |\n\
             | Rotor | 85 t |",
        )
        .unwrap();

        assert_eq!(table.len(), 3);
        assert_eq!(table[2][1], "85 t");
    }

    #[test]
    fn graphical_table_rejects_irregular_rows() {
        assert!(
            simple_table(
                "| A | B |\n\
                 | --- | --- |\n\
                 | C |"
            )
            .is_none()
        );
    }

    #[test]
    fn graphical_table_preserves_complex_source() {
        assert!(
            simple_table(
                "| Name | Value |\n\
                 | --- | --- |\n\
                 | **Rotor** | 85 |"
            )
            .is_none()
        );
    }

    #[test]
    fn graphical_table_never_conceals_newlines() {
        let text = "| A | B |\n| --- | --- |\n| C | D |\n";

        let spans = parse(text);
        let offsets = byte_offsets(text);
        let concealed = conceal_ranges(text, &spans, &offsets);

        assert!(!concealed.is_empty());

        for item in concealed {
            for range in item.markers {
                let marker: String = text
                    .chars()
                    .skip(range.start as usize)
                    .take((range.end - range.start) as usize)
                    .collect();

                assert!(!marker.contains('\n'));
            }
        }
    }

    #[test]
    fn graphical_tables_support_unicode() {
        let rows = simple_table(
            "| Matière | Valeur |\n\
             | --- | --- |\n\
             | Énergie | 25 °C |\n\
             | العربية | 你好 |",
        )
        .unwrap();

        assert_eq!(rows[2][0], "Énergie");
        assert_eq!(rows[3][0], "العربية");
    }

    #[test]
    fn recognizes_fenced_code_metadata() {
        let text = "```python\nprint(42)\n```";
        let (language, body, _) = fenced_code(text).unwrap();

        assert_eq!(language, "python");
        assert_eq!(&text[body], "print(42)\n");
    }

    #[test]
    fn supports_tilde_code_fences() {
        assert!(fenced_code("~~~rust\nlet x = 1;\n~~~").is_some());
    }

    #[test]
    fn incomplete_code_fences_remain_raw() {
        assert!(fenced_code("```python\nprint(42)").is_none());
    }

    #[test]
    fn recognizes_display_mathematics() {
        let spans = parse("$$\nF = ma\n$$");

        assert!(spans.iter().any(|span| span.style == Style::MathBlock));
    }

    #[test]
    fn extracts_standalone_equations() {
        assert_eq!(display_math_formula("$$\nF = ma\n$$"), Some("F = ma"),);

        assert!(display_math_formula("$F = ma$").is_none());
    }

    #[test]
    fn mathematics_inside_code_stays_code() {
        let spans = parse("```\n$$\nF=ma\n$$\n```");

        assert!(spans.iter().all(|span| span.style != Style::MathBlock));
    }

    #[test]
    fn recognizes_inline_math() {
        let spans = parse("Angular frequency: $\\omega = 2\\pi f$.");

        assert_eq!(
            spans
                .iter()
                .filter(|span| { span.style == Style::MathInline })
                .count(),
            1,
        );
    }

    #[test]
    fn inline_math_inside_code_stays_code() {
        let spans = parse("`$F=ma$`");

        assert!(spans.iter().all(|span| { span.style != Style::MathInline }));
    }

    #[test]
    fn recognizes_multiple_inline_equations() {
        let spans = parse("Force $F$ and mass $m$.");

        assert_eq!(
            spans
                .iter()
                .filter(|span| { span.style == Style::MathInline })
                .count(),
            2,
        );
    }

    #[test]
    fn inline_formula_extracts_source() {
        assert_eq!(inline_formula("$F=ma$"), Some("F=ma"),);

        assert_eq!(inline_formula("$\\omega=2\\pi f$"), Some("\\omega=2\\pi f"),);
    }

    #[test]
    fn inline_formula_rejects_invalid_delimiters() {
        for source in ["", "$$", "$F", "$F\nma$", "$$F=ma$$"] {
            assert!(inline_formula(source).is_none());
        }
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
