use super::Stroke;
use super::text_history::TextEdit;

const HISTORY_LIMIT: usize = 100;

pub(super) struct Entry<A> {
    pub(super) index: usize,
    pub(super) stroke: Stroke,
    pub(super) anchor: A,
}

pub(super) enum Edit<A> {
    Remove(Vec<usize>),
    Insert(Vec<Entry<A>>),
    Replace(Vec<Entry<A>>),
}

impl<A> Edit<A> {
    #[cfg(test)]
    pub(super) fn apply(self, strokes: &mut Vec<Stroke>, anchors: &mut Vec<A>) -> Self {
        self.apply_with(strokes, anchors, |_| {}, |_| {})
    }

    pub(super) fn apply_with(
        self,
        strokes: &mut Vec<Stroke>,
        anchors: &mut Vec<A>,
        freeze: impl Fn(&mut A),
        thaw: impl Fn(&mut A),
    ) -> Self {
        assert_eq!(strokes.len(), anchors.len());

        match self {
            Self::Replace(entries) => {
                let mut inverse = Vec::new();

                for mut entry in entries {
                    thaw(&mut entry.anchor);

                    let stroke = std::mem::replace(&mut strokes[entry.index], entry.stroke);

                    let mut anchor = std::mem::replace(&mut anchors[entry.index], entry.anchor);

                    freeze(&mut anchor);

                    inverse.push(Entry {
                        index: entry.index,
                        stroke,
                        anchor,
                    });
                }

                Self::Replace(inverse)
            }
            Self::Remove(indices) => {
                let mut entries = Vec::with_capacity(indices.len());

                for index in indices.into_iter().rev() {
                    let mut anchor = anchors.remove(index);
                    freeze(&mut anchor);
                    entries.push(Entry {
                        index,
                        stroke: strokes.remove(index),
                        anchor,
                    });
                }

                entries.reverse();

                Self::Insert(entries)
            }

            Self::Insert(entries) => {
                let mut indices = Vec::with_capacity(entries.len());

                for mut entry in entries {
                    thaw(&mut entry.anchor);
                    indices.push(entry.index);

                    strokes.insert(entry.index, entry.stroke);
                    anchors.insert(entry.index, entry.anchor);
                }

                Self::Remove(indices)
            }
        }
    }
}

pub(super) enum Action<A> {
    Ink(Edit<A>),
    Text(TextEdit),
}

pub(super) struct History<A> {
    undo: Vec<Action<A>>,
    redo: Vec<Action<A>>,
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
        self.record_action(Action::Ink(inverse));
    }

    pub(super) fn record_text(&mut self, edit: TextEdit) {
        self.record_action(Action::Text(edit));
    }

    fn record_action(&mut self, action: Action<A>) {
        self.redo.clear();

        if self.undo.len() == HISTORY_LIMIT {
            self.undo.remove(0);
        }

        self.undo.push(action);
    }

    pub(super) fn take(&mut self, redo: bool) -> Option<Action<A>> {
        if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        }
    }

    pub(super) fn finish(&mut self, redo: bool, action: Action<A>) {
        if redo {
            self.undo.push(action);
        } else {
            self.redo.push(action);
        }
    }

    #[cfg(test)]
    fn step(&mut self, redo: bool, strokes: &mut Vec<Stroke>, anchors: &mut Vec<A>) -> bool {
        let Some(Action::Ink(edit)) = self.take(redo) else {
            return false;
        };
        self.finish(redo, Action::Ink(edit.apply(strokes, anchors)));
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
    fn transformed_strokes_restore_original_anchors() {
        let mut strokes = vec![stroke(10.0)];
        let mut anchors = vec![100];
        let mut history = History::default();

        let inverse = Edit::Replace(vec![Entry {
            index: 0,
            stroke: stroke(50.0),
            anchor: 200,
        }])
        .apply(&mut strokes, &mut anchors);

        history.record(inverse);

        assert_eq!(strokes, vec![stroke(50.0)]);
        assert_eq!(anchors, vec![200]);

        assert!(history.step(false, &mut strokes, &mut anchors));
        assert_eq!(strokes, vec![stroke(10.0)]);
        assert_eq!(anchors, vec![100]);

        assert!(history.step(true, &mut strokes, &mut anchors));
        assert_eq!(strokes, vec![stroke(50.0)]);
        assert_eq!(anchors, vec![200]);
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
