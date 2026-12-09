use super::Stroke;
use super::storage::AnchorRecord;

use gtk::glib;
use gtk::prelude::*;

pub(super) struct Anchor {
    mark: gtk::TextMark,
    original_y: f64,
    frozen_offset: Option<i32>,
}

impl Anchor {
    // Marks of strokes held in undo/redo history must not drift when
    // earlier text edits are replayed. Restore their original offset when
    // the stroke returns to the document.
    pub(super) fn freeze(&mut self) {
        if let Some(buffer) = self.mark.buffer() {
            self.frozen_offset = Some(buffer.iter_at_mark(&self.mark).offset());
        }
    }

    pub(super) fn thaw(&mut self) {
        if let Some(offset) = self.frozen_offset.take()
            && let Some(buffer) = self.mark.buffer()
        {
            buffer.move_mark(&self.mark, &buffer.iter_at_offset(offset));
        }
    }
}

impl Drop for Anchor {
    fn drop(&mut self) {
        if let Some(buffer) = self.mark.buffer() {
            buffer.delete_mark(&self.mark);
        }
    }
}

pub(super) struct Anchors {
    view: glib::WeakRef<gtk::TextView>,
    adjustment: gtk::Adjustment,
    marks: Vec<Anchor>,
}

impl Anchors {
    pub(super) fn new(view: &gtk::TextView, adjustment: &gtk::Adjustment) -> Self {
        Self {
            view: view.downgrade(),
            adjustment: adjustment.clone(),
            marks: Vec::new(),
        }
    }

    pub(super) fn sync(&mut self, strokes: &[Stroke]) {
        let Some(view) = self.view.upgrade() else {
            return;
        };

        let buffer = view.buffer();

        self.marks.truncate(strokes.len());

        let (_, buffer_top) = view.window_to_buffer_coords(gtk::TextWindowType::Widget, 0, 0);

        for stroke in strokes.iter().skip(self.marks.len()) {
            let y = stroke_center_y(stroke);

            let buffer_y = y - self.adjustment.value() + f64::from(buffer_top);

            let (iter, _) = view.line_at_y(buffer_y.round() as i32);

            let original_y = f64::from(view.iter_location(&iter).y());

            let mark = buffer.create_mark(None, &iter, false);

            self.marks.push(Anchor {
                mark,
                original_y,
                frozen_offset: None,
            });
        }
    }

    pub(super) fn fresh(&self, stroke: &Stroke) -> Option<Anchor> {
        let view = self.view.upgrade()?;
        let mut temporary = Self::new(&view, &self.adjustment);

        temporary.sync(std::slice::from_ref(stroke));
        temporary.marks.pop()
    }

    pub(super) fn offsets(&self) -> Vec<f64> {
        let Some(view) = self.view.upgrade() else {
            return Vec::new();
        };

        let buffer = view.buffer();

        self.marks
            .iter()
            .map(|anchor| {
                let iter = buffer.iter_at_mark(&anchor.mark);

                let current_y = f64::from(view.iter_location(&iter).y());

                current_y - anchor.original_y
            })
            .collect()
    }

    pub(super) fn records(&self) -> Vec<AnchorRecord> {
        let Some(view) = self.view.upgrade() else {
            return Vec::new();
        };

        let buffer = view.buffer();

        self.marks
            .iter()
            .map(|anchor| {
                let iter = buffer.iter_at_mark(&anchor.mark);

                AnchorRecord {
                    char_offset: iter.offset(),
                    reference_y: f64::from(view.iter_location(&iter).y()),
                }
            })
            .collect()
    }

    pub(super) fn restore(&mut self, records: &[AnchorRecord]) {
        self.clear();

        let Some(view) = self.view.upgrade() else {
            return;
        };

        let buffer = view.buffer();

        for record in records {
            let iter = buffer.iter_at_offset(record.char_offset);

            let mark = buffer.create_mark(None, &iter, false);

            self.marks.push(Anchor {
                mark,
                original_y: record.reference_y,
                frozen_offset: None,
            });
        }
    }

    pub(super) fn positions(&self) -> Vec<i32> {
        let Some(view) = self.view.upgrade() else {
            return Vec::new();
        };
        let buffer = view.buffer();
        self.marks
            .iter()
            .map(|anchor| buffer.iter_at_mark(&anchor.mark).offset())
            .collect()
    }

    pub(super) fn restore_positions(&mut self, offsets: &[i32]) {
        let Some(view) = self.view.upgrade() else {
            return;
        };
        let buffer = view.buffer();
        debug_assert_eq!(self.marks.len(), offsets.len());
        for (anchor, &offset) in self.marks.iter().zip(offsets) {
            buffer.move_mark(&anchor.mark, &buffer.iter_at_offset(offset));
        }
    }

    pub(super) fn marks_mut(&mut self) -> &mut Vec<Anchor> {
        &mut self.marks
    }

    pub(super) fn clear(&mut self) {
        self.marks.clear();
    }
}

fn stroke_center_y(stroke: &Stroke) -> f64 {
    let Some(&(_, first_y)) = stroke.points.first() else {
        return 0.0;
    };

    let (min, max) = stroke
        .points
        .iter()
        .fold((first_y, first_y), |(min, max), &(_, y)| {
            (min.min(y), max.max(y))
        });

    min + (max - min) / 2.0
}

pub(super) fn translated(stroke: &Stroke, offset: f64) -> Stroke {
    Stroke {
        points: stroke
            .points
            .iter()
            .map(|&(x, y)| (x, y + offset))
            .collect(),
        style: stroke.style,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_of_stroke() {
        let stroke = Stroke::from(vec![(10.0, 20.0), (30.0, 60.0), (50.0, 40.0)]);

        assert_eq!(stroke_center_y(&stroke), 40.0);
    }

    #[test]
    fn translation_preserves_shape() {
        let stroke = Stroke::from(vec![(10.0, 20.0), (30.0, 40.0)]);

        assert_eq!(
            translated(&stroke, 100.0),
            Stroke::from(vec![(10.0, 120.0), (30.0, 140.0)]),
        );
    }

    #[test]
    fn negative_translation() {
        let stroke = Stroke::from(vec![(10.0, 100.0)]);

        assert_eq!(translated(&stroke, -50.0), Stroke::from(vec![(10.0, 50.0)]),);
    }
}
