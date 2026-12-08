use super::Stroke;
use super::storage::AnchorRecord;

use gtk::glib;
use gtk::prelude::*;

struct Anchor {
    mark: gtk::TextMark,
    original_y: f64,
}

pub(super) struct Anchors {
    view: glib::WeakRef<sourceview5::View>,
    adjustment: gtk::Adjustment,
    marks: Vec<Anchor>,
}

impl Anchors {
    pub(super) fn new(view: &sourceview5::View, adjustment: &gtk::Adjustment) -> Self {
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

        while self.marks.len() > strokes.len() {
            if let Some(anchor) = self.marks.pop() {
                buffer.delete_mark(&anchor.mark);
            }
        }

        let (_, buffer_top) = view.window_to_buffer_coords(gtk::TextWindowType::Widget, 0, 0);

        for stroke in strokes.iter().skip(self.marks.len()) {
            let y = stroke_center_y(stroke);

            let buffer_y = y - self.adjustment.value() + f64::from(buffer_top);

            let (iter, _) = view.line_at_y(buffer_y.round() as i32);

            let original_y = f64::from(view.iter_location(&iter).y());

            let mark = buffer.create_mark(None, &iter, false);

            self.marks.push(Anchor { mark, original_y });
        }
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
            });
        }
    }

    pub(super) fn remove_indices(&mut self, indices: &[usize]) {
        let buffer = self.view.upgrade().map(|view| view.buffer());

        for &index in indices.iter().rev() {
            if index < self.marks.len() {
                let anchor = self.marks.remove(index);

                if let Some(buffer) = &buffer {
                    buffer.delete_mark(&anchor.mark);
                }
            }
        }
    }

    pub(super) fn clear(&mut self) {
        if let Some(view) = self.view.upgrade() {
            let buffer = view.buffer();

            for anchor in self.marks.drain(..) {
                buffer.delete_mark(&anchor.mark);
            }
        } else {
            self.marks.clear();
        }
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
