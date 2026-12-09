use gtk::prelude::*;

use super::anchor::Anchors;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Delta {
    Insert { offset: i32, text: String },
    Delete { offset: i32, text: String },
}

impl Delta {
    fn operation(&self, redo: bool) -> (i32, &str, bool) {
        match self {
            Self::Insert { offset, text } => (*offset, text, redo),
            Self::Delete { offset, text } => (*offset, text, !redo),
        }
    }

    fn apply(&self, buffer: &gtk::TextBuffer, redo: bool) {
        let (offset, text, insert) = self.operation(redo);
        let mut start = buffer.iter_at_offset(offset);
        if insert {
            buffer.insert(&mut start, text);
        } else {
            let mut end = buffer.iter_at_offset(offset + text.chars().count() as i32);
            buffer.delete(&mut start, &mut end);
        }
    }
}

struct State {
    cursor: i32,
    selection: i32,
    anchors: Vec<i32>,
}

impl State {
    fn capture(buffer: &gtk::TextBuffer, anchors: &Anchors) -> Self {
        Self {
            cursor: buffer.cursor_position(),
            selection: buffer.iter_at_mark(&buffer.selection_bound()).offset(),
            anchors: anchors.positions(),
        }
    }

    fn restore(&self, buffer: &gtk::TextBuffer, anchors: &mut Anchors) {
        anchors.restore_positions(&self.anchors);
        buffer.select_range(
            &buffer.iter_at_offset(self.cursor),
            &buffer.iter_at_offset(self.selection),
        );
    }
}

pub(super) struct TextEdit {
    deltas: Vec<Delta>,
    before: State,
    after: State,
}

impl TextEdit {
    pub(super) fn apply(&self, buffer: &gtk::TextBuffer, anchors: &mut Anchors, redo: bool) {
        if redo {
            for delta in &self.deltas {
                delta.apply(buffer, true);
            }
            self.after.restore(buffer, anchors);
        } else {
            for delta in self.deltas.iter().rev() {
                delta.apply(buffer, false);
            }
            self.before.restore(buffer, anchors);
        }
    }
}

#[derive(Default)]
pub(super) struct Capture {
    pub(super) grouped: bool,
    pub(super) suspended: bool,
    before: Option<State>,
    deltas: Vec<Delta>,
}

impl Capture {
    pub(super) fn begin(&mut self, buffer: &gtk::TextBuffer, anchors: &Anchors) {
        if !self.suspended {
            self.grouped = true;
            self.before = Some(State::capture(buffer, anchors));
        }
    }

    pub(super) fn record(&mut self, buffer: &gtk::TextBuffer, anchors: &Anchors, delta: Delta) {
        if self.suspended {
            return;
        }
        if self.before.is_none() {
            self.before = Some(State::capture(buffer, anchors));
        }
        self.deltas.push(delta);
    }

    pub(super) fn finish(
        &mut self,
        buffer: &gtk::TextBuffer,
        anchors: &Anchors,
    ) -> Option<TextEdit> {
        if self.suspended {
            return None;
        }
        self.grouped = false;
        let before = self.before.take()?;
        let deltas = std::mem::take(&mut self.deltas);
        if deltas.is_empty() {
            return None;
        }
        Some(TextEdit {
            deltas,
            before,
            after: State::capture(buffer, anchors),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::history::{Action, Edit, History};

    fn state(cursor: i32) -> State {
        State {
            cursor,
            selection: cursor,
            anchors: Vec::new(),
        }
    }

    fn text_edit(text: &str) -> TextEdit {
        TextEdit {
            deltas: vec![Delta::Insert {
                offset: 0,
                text: text.into(),
            }],
            before: state(0),
            after: state(text.chars().count() as i32),
        }
    }

    #[test]
    fn mixed_history_preserves_chronology_in_both_directions() {
        let mut history = History::<usize>::default();
        history.record_text(text_edit("Heading"));
        history.record(Edit::Remove(vec![0]));
        history.record_text(text_edit("Paragraph"));

        let paragraph = history.take(false).unwrap();
        assert!(
            matches!(&paragraph, Action::Text(edit) if edit.deltas == text_edit("Paragraph").deltas)
        );
        history.finish(false, paragraph);
        let drawing = history.take(false).unwrap();
        assert!(matches!(&drawing, Action::Ink(_)));
        history.finish(false, drawing);
        let heading = history.take(false).unwrap();
        assert!(
            matches!(&heading, Action::Text(edit) if edit.deltas == text_edit("Heading").deltas)
        );
        history.finish(false, heading);
        assert!(!history.can_undo());

        assert!(matches!(history.take(true), Some(Action::Text(_))));
        assert!(matches!(history.take(true), Some(Action::Ink(_))));
        assert!(matches!(history.take(true), Some(Action::Text(_))));
        assert!(!history.can_redo());
    }

    #[test]
    fn either_kind_of_new_edit_discards_redo() {
        let mut history = History::<usize>::default();
        history.record(Edit::Remove(vec![0]));
        let drawing = history.take(false).unwrap();
        history.finish(false, drawing);
        history.record_text(text_edit("New text"));
        assert!(!history.can_redo());

        let text = history.take(false).unwrap();
        history.finish(false, text);
        history.record(Edit::Remove(vec![0]));
        assert!(!history.can_redo());
    }

    #[test]
    fn text_delta_reverses_insert_and_delete_with_unicode() {
        let insert = Delta::Insert {
            offset: 2,
            text: "é🙂".into(),
        };
        let delete = Delta::Delete {
            offset: 2,
            text: "é🙂".into(),
        };
        assert_eq!(insert.operation(true), (2, "é🙂", true));
        assert_eq!(insert.operation(false), (2, "é🙂", false));
        assert_eq!(delete.operation(true), (2, "é🙂", false));
        assert_eq!(delete.operation(false), (2, "é🙂", true));
        assert_eq!(insert.operation(false).1.chars().count(), 2);
    }
}
