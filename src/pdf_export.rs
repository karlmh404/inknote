use gtk::prelude::*;
use gtk::{cairo, glib};
use std::time::Duration;

const PAGE_WIDTH: f64 = 595.28;
const PAGE_HEIGHT: f64 = 841.89;
const MARGIN: f64 = 24.0;
const MAX_PAGES: usize = 200;

fn find_text_view(widget: &gtk::Widget) -> Option<gtk::TextView> {
    if let Ok(view) = widget.clone().downcast::<gtk::TextView>() {
        return Some(view);
    }

    let mut child = widget.first_child();

    while let Some(current) = child {
        if let Some(view) = find_text_view(&current) {
            return Some(view);
        }

        child = current.next_sibling();
    }

    None
}

fn plan_pages(start: f64, end: f64, capacity: f64, breaks: &[f64]) -> Vec<(f64, f64)> {
    let mut pages = Vec::new();
    let mut position = start;

    while position < end - 0.01 {
        let limit = (position + capacity).min(end);

        let boundary = if limit >= end {
            end
        } else {
            breaks
                .iter()
                .copied()
                .filter(|&y| y > position + 1.0 && y <= limit)
                .max_by(f64::total_cmp)
                .unwrap_or(limit)
        };

        pages.push((position, boundary));
        position = boundary;

        if pages.len() > MAX_PAGES {
            return pages;
        }
    }

    // Avoid a nearly empty last page.
    // Balance the final two pages at a safe boundary.

    if pages.len() >= 2 {
        let n = pages.len();
        let last = pages[n - 1];

        if last.1 - last.0 < capacity * 0.25 {
            let previous = pages[n - 2];
            let combined = last.1 - previous.0;

            if combined <= capacity {
                pages[n - 2].1 = last.1;
                pages.pop();
            } else {
                let target = previous.0 + combined / 2.0;

                let minimum = last.1 - capacity;
                let maximum = previous.0 + capacity;

                if let Some(boundary) = breaks
                    .iter()
                    .copied()
                    .filter(|&y| y >= minimum && y <= maximum && y > previous.0 && y < last.1)
                    .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
                {
                    pages[n - 2].1 = boundary;
                    pages[n - 1].0 = boundary;
                }
            }
        }
    }

    pages
}

fn safe_breaks(view: &gtk::TextView, start: f64, end: f64, capacity: f64) -> Vec<f64> {
    use pulldown_cmark::{Event, Options, Parser, Tag};

    let buffer = view.buffer();

    let source = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);

    let mut offsets = source
        .char_indices()
        .map(|(byte, _)| byte)
        .collect::<Vec<_>>();

    offsets.push(source.len());

    let (_, origin_y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, 0);

    let options =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;

    let mut protected = Vec::<(f64, f64)>::new();
    let mut blocks = Vec::<(f64, f64, bool)>::new();

    for (event, range) in Parser::new_ext(&source, options).into_offset_iter() {
        let heading = matches!(event, Event::Start(Tag::Heading { .. }));

        let atomic = matches!(
            event,
            Event::Start(Tag::Table(_))
                | Event::Start(Tag::CodeBlock(_))
                | Event::Start(Tag::BlockQuote(_))
        );

        let paragraph = matches!(event, Event::Start(Tag::Paragraph | Tag::Item));

        if !heading && !atomic && !paragraph {
            continue;
        }

        let Ok(first_offset) = offsets.binary_search(&range.start) else {
            continue;
        };

        let Ok(last_offset) = offsets.binary_search(&range.end.min(source.len())) else {
            continue;
        };

        let first = buffer.iter_at_offset(first_offset as i32);

        let last = buffer.iter_at_offset(last_offset.saturating_sub(1) as i32);

        let (top, _) = view.line_yrange(&first);

        let (bottom, height) = view.line_yrange(&last);

        let top = start + f64::from(top + origin_y);

        let bottom = start + f64::from(bottom + height + origin_y);

        blocks.push((top, bottom, heading));

        if atomic && bottom - top < capacity {
            protected.push((top, bottom));
        }
    }

    blocks.sort_by(|a, b| a.0.total_cmp(&b.0));

    // Keep headings with the next content block.
    // Consecutive headings are handled together.

    for (index, &(top, bottom, heading)) in blocks.iter().enumerate() {
        if !heading {
            continue;
        }

        let mut group_end = bottom;

        for &(next_top, next_bottom, next_heading) in blocks.iter().skip(index + 1) {
            if next_top < bottom - 0.5 {
                continue;
            }

            let next_height = next_bottom - next_top;

            let atomic = protected
                .iter()
                .any(|&(a, b)| (a - next_top).abs() < 1.0 && (b - next_bottom).abs() < 1.0);

            group_end = if next_heading || atomic {
                next_bottom
            } else {
                next_top + next_height.min(90.0)
            };

            if !next_heading {
                break;
            }
        }

        if group_end - top < capacity {
            protected.push((top, group_end));
        }
    }

    // Blank writing areas may contain handwriting.
    // Keep consecutive blank lines together.

    let mut blank_start = None;
    let mut breaks = Vec::new();
    let mut iter = buffer.start_iter();

    for _ in 0..200_000 {
        let (y, height) = view.line_yrange(&iter);

        let top = start + f64::from(y + origin_y);

        let bottom = top + f64::from(height);

        let mut line_end = iter;

        if !line_end.ends_line() {
            line_end.forward_to_line_end();
        }

        let text = buffer.text(&iter, &line_end, true);

        if text.trim().is_empty() {
            blank_start.get_or_insert(top);
        } else if let Some(first) = blank_start.take()
            && top - first >= 40.0
            && top - first < capacity
        {
            protected.push((first, top));
        }

        if top > start && top < end {
            breaks.push(top);
        }

        if !iter.forward_line() {
            if let Some(first) = blank_start
                && bottom - first >= 40.0
                && bottom - first < capacity
            {
                protected.push((first, bottom));
            }

            break;
        }
    }

    // Include protected block boundaries,
    // then filter ALL candidates consistently.

    for &(top, _) in &protected {
        if top > start && top < end {
            breaks.push(top);
        }
    }

    breaks.retain(|&position| {
        !protected
            .iter()
            .any(|&(top, bottom)| position > top + 0.5 && position < bottom - 0.5)
    });

    breaks.sort_by(f64::total_cmp);

    breaks.dedup_by(|a, b| (*a - *b).abs() < 0.5);

    breaks
}

struct PrintStyle {
    widget: gtk::Widget,
    display: gtk::gdk::Display,
    provider: gtk::CssProvider,
}

impl PrintStyle {
    fn new(widget: &gtk::Widget) -> Self {
        let display = widget.display();
        let provider = gtk::CssProvider::new();

        provider.load_from_data(
            r#"
            .inknote-print,
            .inknote-print textview,
            .inknote-print textview text,
            .inknote-print scrolledwindow,
            .inknote-print viewport {
                background-color: #ffffff;
                background-image: none;
                color: #202124;
                box-shadow: none;
                border-color: transparent;
            }

            
            .inknote-print textview {
                font-family: "Noto Sans", sans-serif;
            }

            .inknote-print textview text selection {
                background-color: transparent;
                color: #202124;
            }

            .inknote-print scrollbar {
                opacity: 0;
            }
            "#,
        );

        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
        );

        widget.add_css_class("inknote-print");

        Self {
            widget: widget.clone(),
            display,
            provider,
        }
    }
}

impl Drop for PrintStyle {
    fn drop(&mut self) {
        self.widget.remove_css_class("inknote-print");

        gtk::style_context_remove_provider_for_display(&self.display, &self.provider);

        self.widget.queue_draw();
    }
}

struct RestoreScroll {
    adjustment: gtk::Adjustment,
    value: f64,
}

impl Drop for RestoreScroll {
    fn drop(&mut self) {
        self.adjustment.set_value(self.value);
    }
}

pub(crate) async fn capture(
    widget: &gtk::Widget,
    adjustment: &gtk::Adjustment,
) -> Result<Vec<u8>, String> {
    let _restore = RestoreScroll {
        adjustment: adjustment.clone(),
        value: adjustment.value(),
    };

    let _print_style = PrintStyle::new(widget);

    let paintable = gtk::WidgetPaintable::new(Some(widget));

    adjustment.set_value(adjustment.lower());
    widget.queue_draw();

    glib::timeout_future(Duration::from_millis(180)).await;

    let width = f64::from(widget.width());
    let height = f64::from(widget.height());

    if width < 50.0 || height < 50.0 {
        return Err("The document is not visible.".into());
    }

    let scale = (PAGE_WIDTH - MARGIN * 2.0) / width;

    let page_capacity = (PAGE_HEIGHT - MARGIN * 2.0) / scale;

    let viewport = height.min(adjustment.page_size());

    if viewport <= 1.0 || page_capacity <= 1.0 {
        return Err("Invalid document layout.".into());
    }

    let start = adjustment.lower();
    let end = adjustment.upper();

    let view = find_text_view(widget).ok_or_else(|| "Document text view not found.".to_owned())?;

    let breaks = safe_breaks(&view, start, end, page_capacity);

    let page_ranges = plan_pages(start, end, page_capacity, &breaks);

    let pages = page_ranges.len();

    if pages > MAX_PAGES {
        return Err("Document exceeds the 200-page export limit.".into());
    }

    let surface = cairo::PdfSurface::for_stream(PAGE_WIDTH, PAGE_HEIGHT, Vec::<u8>::new())
        .map_err(|error| error.to_string())?;

    let cr = cairo::Context::new(&surface).map_err(|error| error.to_string())?;

    for (page, &(page_start, page_end)) in page_ranges.iter().enumerate() {
        let mut position = page_start;

        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.paint().map_err(|error| error.to_string())?;

        while position < page_end - 0.01 {
            let amount = (page_end - position).min(viewport);

            adjustment.set_value(position);
            widget.queue_draw();

            glib::timeout_future(Duration::from_millis(180)).await;

            if !widget.is_mapped()
                || f64::from(widget.width()) != width
                || f64::from(widget.height()) != height
                || (adjustment.upper() - end).abs() > 2.0
            {
                return Err("Document layout changed during export.".into());
            }

            let actual = adjustment.value();
            let crop = position - actual;

            if crop < -1.0 || crop + amount > viewport + 2.0 {
                return Err("Unable to capture complete document.".into());
            }

            let snapshot = gtk::Snapshot::new();

            paintable.snapshot(&snapshot, width, height);

            let node = snapshot
                .to_node()
                .ok_or_else(|| "No document content.".to_owned())?;

            cr.save().map_err(|error| error.to_string())?;

            cr.translate(MARGIN, MARGIN + (position - page_start) * scale);

            cr.scale(scale, scale);

            cr.rectangle(0.0, 0.0, width, amount);

            cr.clip();
            cr.translate(0.0, -crop);

            node.draw(&cr);

            cr.restore().map_err(|error| error.to_string())?;

            position += amount;
        }

        cr.set_source_rgb(0.45, 0.45, 0.45);
        cr.set_font_size(8.0);

        cr.move_to(PAGE_WIDTH - MARGIN - 40.0, PAGE_HEIGHT - 10.0);

        cr.show_text(&format!("{} / {}", page + 1, pages))
            .map_err(|error| error.to_string())?;

        cr.show_page().map_err(|error| error.to_string())?;
    }

    drop(cr);

    let stream = surface
        .finish_output_stream()
        .map_err(|error| error.to_string())?;

    stream
        .downcast::<Vec<u8>>()
        .map(|bytes| *bytes)
        .map_err(|_| "Cannot finalize PDF.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_paragraph_boundaries() {
        let pages = plan_pages(0.0, 180.0, 100.0, &[30.0, 60.0, 90.0, 120.0, 150.0]);

        assert_eq!(pages, vec![(0.0, 90.0), (90.0, 180.0)]);
    }

    #[test]
    fn short_documents_use_one_page() {
        assert_eq!(plan_pages(0.0, 75.0, 100.0, &[]), vec![(0.0, 75.0)]);
    }

    #[test]
    fn oversized_blocks_make_progress() {
        assert_eq!(
            plan_pages(0.0, 250.0, 100.0, &[]),
            vec![(0.0, 100.0), (100.0, 200.0), (200.0, 250.0),]
        );
    }

    #[test]
    fn no_extra_page_at_exact_boundary() {
        assert_eq!(plan_pages(0.0, 200.0, 100.0, &[]).len(), 2);
    }
}

#[cfg(test)]
mod final_pagination_tests {
    use super::*;

    #[test]
    fn balances_small_final_page() {
        let pages = plan_pages(
            0.0,
            210.0,
            100.0,
            &[
                20.0, 40.0, 60.0, 80.0, 100.0, 120.0, 140.0, 160.0, 180.0, 200.0,
            ],
        );

        assert_eq!(pages.first().unwrap().0, 0.0);
        assert_eq!(pages.last().unwrap().1, 210.0);

        for pair in pages.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
        }

        for &(start, end) in &pages {
            assert!(end > start);
            assert!(end - start <= 100.0);
        }
    }

    #[test]
    fn preserves_protected_block() {
        let pages = plan_pages(0.0, 180.0, 100.0, &[30.0, 60.0, 120.0, 150.0]);

        assert_eq!(pages[0], (0.0, 60.0));
    }

    #[test]
    fn no_missing_or_overlapping_pages() {
        let pages = plan_pages(
            0.0,
            380.0,
            100.0,
            &[50.0, 90.0, 140.0, 180.0, 230.0, 270.0, 320.0, 360.0],
        );

        assert_eq!(pages.first().unwrap().0, 0.0);
        assert_eq!(pages.last().unwrap().1, 380.0);

        for pair in pages.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
        }
    }
}
