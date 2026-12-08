use super::Stroke;

const HISTORY_LIMIT: usize = 100;

pub(super) struct Entry<A> {
    index: usize,
    stroke: Stroke,
    anchor: A,
}

pub(super) enum Edit<A> {
    Remove(Vec<usize>),
    Insert(Vec<Entry<A>>),
}

impl<A> Edit<A> {
    pub(super) fn apply(self, strokes: &mut Vec<Stroke>, anchors: &mut Vec<A>) -> Self {
        assert_eq!(strokes.len(), anchors.len());

        match self {
            Self::Remove(indices) => {
                let mut entries = Vec::with_capacity(indices.len());

                for index in indices.into_iter().rev() {
                    entries.push(Entry {
                        index,
                        stroke: strokes.remove(index),
                        anchor: anchors.remove(index),
                    });
                }

                entries.reverse();

                Self::Insert(entries)
            }

            Self::Insert(entries) => {
                let mut indices = Vec::with_capacity(entries.len());

                for entry in entries {
                    indices.push(entry.index);

                    strokes.insert(entry.index, entry.stroke);
                    anchors.insert(entry.index, entry.anchor);
                }

                Self::Remove(indices)
            }
        }
    }
}

pub(super) struct History<A> {
    undo: Vec<Edit<A>>,
    redo: Vec<Edit<A>>,
}

impl<A> Default for History<A> {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl<A> History<A> {
    pub(super) fn record(&mut self, inverse: Edit<A>) {
        self.redo.clear();

        if self.undo.len() == HISTORY_LIMIT {
            self.undo.remove(0);
        }

        self.undo.push(inverse);
    }

    pub(super) fn step(
        &mut self,
        redo: bool,
        strokes: &mut Vec<Stroke>,
        anchors: &mut Vec<A>,
    ) -> bool {
        let (source, destination) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };

        let Some(edit) = source.pop() else {
            return false;
        };

        destination.push(edit.apply(strokes, anchors));

        true
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(x: f64) -> Stroke {
        Stroke::from(vec![(x, 20.0)])
    }

    #[test]
    fn drawing_can_be_undone_and_redone() {
        let mut history = History::default();
        let mut strokes = vec![stroke(10.0)];
        let mut anchors = vec![42];

        history.record(Edit::Remove(vec![0]));

        assert!(history.step(false, &mut strokes, &mut anchors));
        assert!(strokes.is_empty());
        assert!(anchors.is_empty());

        assert!(history.step(true, &mut strokes, &mut anchors));
        assert_eq!(strokes, vec![stroke(10.0)]);
        assert_eq!(anchors, vec![42]);
    }

    #[test]
    fn multiple_erased_strokes_restore_in_order() {
        let mut history = History::default();

        let original = vec![stroke(10.0), stroke(20.0), stroke(30.0)];

        let mut strokes = original.clone();
        let mut anchors = vec![100, 200, 300];

        let inverse = Edit::Remove(vec![0, 2]).apply(&mut strokes, &mut anchors);

        history.record(inverse);

        assert_eq!(strokes, vec![stroke(20.0)]);
        assert_eq!(anchors, vec![200]);

        assert!(history.step(false, &mut strokes, &mut anchors));
        assert_eq!(strokes, original);
        assert_eq!(anchors, vec![100, 200, 300]);

        assert!(history.step(true, &mut strokes, &mut anchors));
        assert_eq!(strokes, vec![stroke(20.0)]);
        assert_eq!(anchors, vec![200]);
    }

    #[test]
    fn new_action_clears_redo() {
        let mut history = History::default();
        let mut strokes = vec![stroke(10.0)];
        let mut anchors = vec![1];

        history.record(Edit::Remove(vec![0]));

        history.step(false, &mut strokes, &mut anchors);

        assert!(history.can_redo());

        strokes.push(stroke(50.0));
        anchors.push(2);

        history.record(Edit::Remove(vec![0]));

        assert!(!history.can_redo());
        assert!(history.can_undo());
    }

    #[test]
    fn history_has_a_fixed_limit() {
        let mut history = History::<usize>::default();

        for index in 0..150 {
            history.record(Edit::Remove(vec![index]));
        }

        assert_eq!(history.undo.len(), HISTORY_LIMIT);
    }

    #[test]
    fn clearing_history_removes_both_directions() {
        let mut history = History::default();
        let mut strokes = vec![stroke(10.0)];
        let mut anchors = vec![1];

        history.record(Edit::Remove(vec![0]));
        history.step(false, &mut strokes, &mut anchors);

        history.clear();

        assert!(!history.can_undo());
        assert!(!history.can_redo());
    }
}
