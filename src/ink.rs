mod anchor;
mod eraser;
mod history;
mod selection;
mod text_history;

use history::{Action, Edit, Entry, History};
use text_history::{Capture, Delta};
pub(crate) mod storage;
mod touch;

use anchor::Anchors;

use gtk::cairo;
use gtk::prelude::*;
use touch::TouchInput;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

type Point = (f64, f64);
mod style;

use style::PenStyle;
pub(crate) use style::{PenColor, PenTool, Stroke};

type ChangeHandler = Box<dyn Fn()>;

#[derive(Clone, Default)]
struct ChangeSignal(Rc<RefCell<Option<ChangeHandler>>>);

impl ChangeSignal {
    fn emit(&self) {
        if let Some(callback) = self.0.borrow().as_ref() {
            callback();
        }
    }
}

#[derive(Default)]
struct Ink {
    strokes: Vec<Stroke>,
    active: Option<Stroke>,
    pending_erase: Option<Stroke>,
    pending_added: Option<usize>,
    selected: Vec<usize>,
    pending_selection: Option<Stroke>,
    pen: PenStyle,
    modified: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum SelectionAction {
    Grow,
    Shrink,
    Duplicate,
    Delete,
}

impl Ink {
    fn selection_drag(&self, path: &Stroke, offsets: &[f64]) -> Option<Point> {
        let bounds = selection::bounds(&self.strokes, offsets, &self.selected)?;

        let first = *path.points.first()?;
        let last = *path.points.last()?;

        if !bounds.contains(first) {
            return None;
        }

        Some((
            (last.0 - first.0).max(-bounds.left),
            (last.1 - first.1).max(-bounds.top),
        ))
    }

    fn transform_selection(
        &mut self,
        anchors: &mut Anchors,
        history: &mut History<anchor::Anchor>,
        scale: f64,
        delta: Point,
        duplicate: bool,
    ) {
        anchors.sync(&self.strokes);

        let offsets = anchors.offsets();

        let Some(bounds) = selection::bounds(&self.strokes, &offsets, &self.selected) else {
            return;
        };

        let mut entries = Vec::new();

        for &index in &self.selected {
            let Some(stroke) = self.strokes.get(index) else {
                return;
            };

            let transformed = selection::transformed(
                stroke,
                offsets.get(index).copied().unwrap_or(0.0),
                bounds.center(),
                scale,
                delta,
            );

            let Some(anchor) = anchors.fresh(&transformed) else {
                return;
            };

            entries.push(Entry {
                index: if duplicate {
                    self.strokes.len() + entries.len()
                } else {
                    index
                },
                stroke: transformed,
                anchor,
            });
        }

        if entries.is_empty() {
            return;
        }

        let next_selection: Vec<_> = entries.iter().map(|entry| entry.index).collect();

        let edit = if duplicate {
            Edit::Insert(entries)
        } else {
            Edit::Replace(entries)
        };

        let inverse = edit.apply_with(
            &mut self.strokes,
            anchors.marks_mut(),
            anchor::Anchor::freeze,
            anchor::Anchor::thaw,
        );

        history.record(inverse);

        self.selected = next_selection;
        self.modified = true;
    }

    fn finish_selection(&mut self, anchors: &mut Anchors, history: &mut History<anchor::Anchor>) {
        let Some(path) = self.pending_selection.take() else {
            return;
        };

        anchors.sync(&self.strokes);

        let offsets = anchors.offsets();

        if let Some(delta) = self.selection_drag(&path, &offsets) {
            if delta.0.hypot(delta.1) >= 3.0 {
                self.transform_selection(anchors, history, 1.0, delta, false);
            }
        } else {
            self.selected = selection::select(&path, &self.strokes, &offsets);
        }
    }

    fn begin(&mut self, point: Point) {
        self.active = Some(Stroke {
            points: vec![point],
            style: self.pen,
        });
    }

    fn extend(&mut self, point: Point) {
        if let Some(stroke) = &mut self.active
            && stroke.points.last() != Some(&point)
        {
            stroke.points.push(point);
        }
    }

    fn finish(&mut self) {
        if let Some(stroke) = self.active.take() {
            if stroke.style.tool == PenTool::Select {
                self.pending_selection = Some(stroke);
            } else if stroke.style.tool == PenTool::Eraser {
                self.pending_erase = Some(stroke);
            } else {
                self.pending_added = Some(self.strokes.len());
                self.strokes.push(stroke);
                self.modified = true;
            }
        }
    }

    fn erase_indices(&mut self, offsets: &[f64]) -> Vec<usize> {
        let Some(path) = self.pending_erase.take() else {
            return Vec::new();
        };

        self.strokes
            .iter()
            .enumerate()
            .filter_map(|(index, stroke)| {
                let offset = offsets.get(index).copied().unwrap_or(0.0);

                eraser::hits(&path, stroke, offset).then_some(index)
            })
            .collect()
    }

    fn cancel(&mut self) {
        self.active = None;
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.active.is_none()
    }
}

// The recorder holds weak references to the document state: buffer signal
// handlers must not keep an editor alive after its window closes.
struct TextRecorder {
    capture: Rc<RefCell<Capture>>,
    ink: Weak<RefCell<Ink>>,
    anchors: Weak<RefCell<Anchors>>,
    history: Weak<RefCell<History<anchor::Anchor>>>,
    changed: ChangeSignal,
}

impl TextRecorder {
    fn before_edit(&self, buffer: &gtk::TextBuffer, delta: Option<Delta>) {
        let mut capture = self.capture.borrow_mut();
        if capture.suspended {
            return;
        }
        if let (Some(ink), Some(anchors)) = (self.ink.upgrade(), self.anchors.upgrade()) {
            let mut anchors = anchors.borrow_mut();
            anchors.sync(&ink.borrow().strokes);
            if let Some(delta) = delta {
                capture.record(buffer, &anchors, delta);
            } else {
                capture.begin(buffer, &anchors);
            }
        }
    }

    fn finish(&self, buffer: &gtk::TextBuffer, grouped: bool) {
        let edit = {
            let mut capture = self.capture.borrow_mut();
            if capture.suspended || (!grouped && capture.grouped) {
                return;
            }
            let Some(anchors) = self.anchors.upgrade() else {
                return;
            };
            let anchors = anchors.borrow();
            capture.finish(buffer, &anchors)
        };
        if let (Some(edit), Some(history)) = (edit, self.history.upgrade()) {
            history.borrow_mut().record_text(edit);
            self.changed.emit();
        }
    }

    fn install(self: &Rc<Self>, buffer: &gtk::TextBuffer) {
        let recorder = Rc::clone(self);
        buffer.connect_begin_user_action(move |buffer| recorder.before_edit(buffer, None));

        let recorder = Rc::clone(self);
        buffer.connect_insert_text(move |buffer, iter, text| {
            if !text.is_empty() {
                recorder.before_edit(
                    buffer,
                    Some(Delta::Insert {
                        offset: iter.offset(),
                        text: text.to_owned(),
                    }),
                );
            }
        });

        let recorder = Rc::clone(self);
        buffer.connect_delete_range(move |buffer, start, end| {
            if start.offset() != end.offset() {
                recorder.before_edit(
                    buffer,
                    Some(Delta::Delete {
                        offset: start.offset(),
                        text: buffer.text(start, end, true).to_string(),
                    }),
                );
            }
        });

        let recorder = Rc::clone(self);
        buffer.connect_changed(move |buffer| recorder.finish(buffer, false));

        let recorder = Rc::clone(self);
        buffer.connect_end_user_action(move |buffer| recorder.finish(buffer, true));
    }
}

pub struct InkLayer {
    page: gtk::Box,
    canvas: gtk::DrawingArea,
    layout_pending: Rc<Cell<bool>>,
    layout_refresh_queued: Rc<Cell<bool>>,
    ink: Rc<RefCell<Ink>>,
    touch: TouchInput,
    changed: ChangeSignal,
    anchors: Rc<RefCell<Anchors>>,
    history: Rc<RefCell<History<anchor::Anchor>>>,
    text_capture: Rc<RefCell<Capture>>,
}

impl InkLayer {
    pub fn new(scroll: &gtk::ScrolledWindow, view: &gtk::TextView) -> Self {
        let ink = Rc::new(RefCell::new(Ink::default()));
        let changed = ChangeSignal::default();
        let layout_pending = Rc::new(Cell::new(false));
        let history = Rc::new(RefCell::new(History::default()));
        let text_capture = Rc::new(RefCell::new(Capture::default()));
        let adjustment = scroll.vadjustment();

        let anchors = Rc::new(RefCell::new(Anchors::new(view, &adjustment)));

        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::External);

        let canvas = gtk::DrawingArea::new();
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        canvas.set_can_target(false);

        let overlay = gtk::Overlay::new();
        overlay.set_hexpand(true);
        overlay.set_vexpand(true);
        overlay.set_child(Some(scroll));
        overlay.add_overlay(&canvas);
        overlay.set_clip_overlay(&canvas, true);

        let scrollbar = gtk::Scrollbar::new(gtk::Orientation::Vertical, Some(&adjustment));

        let page = gtk::Box::new(gtk::Orientation::Horizontal, 0);

        page.append(&overlay);
        page.append(&scrollbar);

        {
            let ink = Rc::clone(&ink);
            let adjustment = adjustment.clone();

            let anchors = Rc::clone(&anchors);

            let layout_pending = Rc::clone(&layout_pending);

            let weak_view = view.downgrade();

            canvas.set_draw_func(move |canvas, cr, _, _| {
                if layout_pending.get() {
                    return;
                }

                if let Some(view) = weak_view.upgrade() {
                    crate::ui::draw_task_checkboxes(&view, canvas, cr);
                }

                cr.translate(0.0, -adjustment.value());

                if let Err(error) = render(cr, &ink.borrow(), &anchors.borrow().offsets()) {
                    eprintln!("Ink rendering failed: {error}");
                }
            });
        }

        {
            let canvas = canvas.downgrade();

            adjustment.connect_value_changed(move |_| {
                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }

        {
            let canvas = canvas.downgrade();

            adjustment.connect_changed(move |_| {
                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }

        let drag = gtk::GestureDrag::new();
        drag.set_button(1);

        {
            let ink = Rc::clone(&ink);
            let canvas = canvas.downgrade();
            let adjustment = adjustment.clone();

            drag.connect_drag_begin(move |gesture, x, y| {
                gesture.set_state(gtk::EventSequenceState::Claimed);

                ink.borrow_mut().begin((x, y + adjustment.value()));

                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }

        {
            let ink = Rc::clone(&ink);
            let canvas = canvas.downgrade();
            let adjustment = adjustment.clone();

            drag.connect_drag_update(move |gesture, dx, dy| {
                if let Some((x, y)) = gesture.start_point() {
                    ink.borrow_mut()
                        .extend((x + dx, y + dy + adjustment.value()));
                }

                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }

        {
            let ink = Rc::clone(&ink);
            let canvas = canvas.downgrade();
            let adjustment = adjustment.clone();

            let changed = changed.clone();

            drag.connect_drag_end(move |gesture, dx, dy| {
                let mut ink = ink.borrow_mut();

                if let Some((x, y)) = gesture.start_point() {
                    ink.extend((x + dx, y + dy + adjustment.value()));
                }

                ink.finish();
                drop(ink);
                changed.emit();

                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }

        {
            let ink = Rc::clone(&ink);
            let canvas = canvas.downgrade();

            drag.connect_cancel(move |_, _| {
                ink.borrow_mut().cancel();

                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }

        drag.set_propagation_phase(gtk::PropagationPhase::Bubble);
        canvas.add_controller(drag);

        let touch = TouchInput::new(&canvas, &adjustment, &ink, &changed);

        Rc::new(TextRecorder {
            capture: Rc::clone(&text_capture),
            ink: Rc::downgrade(&ink),
            anchors: Rc::downgrade(&anchors),
            history: Rc::downgrade(&history),
            changed: changed.clone(),
        })
        .install(&view.buffer());

        {
            let canvas = canvas.downgrade();

            view.buffer().connect_changed(move |_| {
                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }

        Self {
            page,
            canvas,
            layout_pending,
            layout_refresh_queued: Rc::new(Cell::new(false)),
            ink,
            touch,
            changed,
            anchors,
            history,
            text_capture,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.page
    }

    pub fn set_drawing(&self, enabled: bool) {
        self.anchors.borrow_mut().sync(&self.ink.borrow().strokes);

        self.canvas.set_can_target(enabled);

        if !enabled {
            self.touch.reset();
            {
                let mut ink = self.ink.borrow_mut();
                ink.cancel();
                ink.selected.clear();
                ink.pending_selection = None;
            }
            self.canvas.queue_draw();
        }
    }

    pub fn set_pen_tool(&self, tool: PenTool) {
        self.touch.reset();

        let mut ink = self.ink.borrow_mut();

        ink.cancel();
        ink.selected.clear();
        ink.pending_selection = None;
        ink.pen.tool = tool;

        self.canvas.queue_draw();
    }

    pub(crate) fn selection_action(&self, action: SelectionAction) {
        {
            let mut ink = self.ink.borrow_mut();

            if ink.pen.tool != PenTool::Select || ink.active.is_some() || ink.selected.is_empty() {
                return;
            }

            let mut anchors = self.anchors.borrow_mut();
            let mut history = self.history.borrow_mut();

            anchors.sync(&ink.strokes);

            match action {
                SelectionAction::Grow => {
                    ink.transform_selection(&mut anchors, &mut history, 1.2, (0.0, 0.0), false);
                }
                SelectionAction::Shrink => {
                    ink.transform_selection(
                        &mut anchors,
                        &mut history,
                        1.0 / 1.2,
                        (0.0, 0.0),
                        false,
                    );
                }
                SelectionAction::Duplicate => {
                    ink.transform_selection(&mut anchors, &mut history, 1.0, (24.0, 24.0), true);
                }
                SelectionAction::Delete => {
                    let indices = std::mem::take(&mut ink.selected);

                    let inverse = Edit::Remove(indices).apply_with(
                        &mut ink.strokes,
                        anchors.marks_mut(),
                        anchor::Anchor::freeze,
                        anchor::Anchor::thaw,
                    );

                    history.record(inverse);
                    ink.modified = true;
                }
            }
        }

        self.canvas.queue_draw();
        self.changed.emit();
    }

    pub fn set_pen_color(&self, color: PenColor) {
        self.ink.borrow_mut().pen.color = color;
    }

    pub fn set_pen_width(&self, width: u8) {
        self.ink.borrow_mut().pen.width = width;
    }

    pub fn undo(&self, buffer: &gtk::TextBuffer) {
        self.step_history(buffer, false);
    }

    pub fn redo(&self, buffer: &gtk::TextBuffer) {
        self.step_history(buffer, true);
    }

    pub fn can_undo(&self) -> bool {
        self.history.borrow().can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.borrow().can_redo()
    }

    fn step_history(&self, buffer: &gtk::TextBuffer, redo: bool) {
        if self.has_active_stroke() || self.text_capture.borrow().grouped {
            return;
        }
        let Some(action) = self.history.borrow_mut().take(redo) else {
            return;
        };
        self.ink.borrow_mut().selected.clear();
        self.text_capture.borrow_mut().suspended = true;
        let inverse = match action {
            Action::Ink(edit) => {
                self.touch.reset();
                let mut ink = self.ink.borrow_mut();
                let mut anchors = self.anchors.borrow_mut();
                anchors.sync(&ink.strokes);
                let inverse = edit.apply_with(
                    &mut ink.strokes,
                    anchors.marks_mut(),
                    anchor::Anchor::freeze,
                    anchor::Anchor::thaw,
                );
                ink.modified = true;
                Action::Ink(inverse)
            }
            Action::Text(edit) => {
                // The text signals run synchronously. Capture is suspended and
                // no history borrow is held while replaying the transaction.
                edit.apply(buffer, &mut self.anchors.borrow_mut(), redo);
                buffer.set_modified(true);
                self.refresh_visible_after_layout();
                Action::Text(edit)
            }
        };
        self.text_capture.borrow_mut().suspended = false;
        self.history.borrow_mut().finish(redo, inverse);
        self.canvas.queue_draw();
        self.changed.emit();
    }

    pub fn replace_text(&self, buffer: &gtk::TextBuffer, text: &str) {
        self.history.borrow_mut().clear();
        *self.text_capture.borrow_mut() = Capture::default();
        self.text_capture.borrow_mut().suspended = true;
        buffer.set_text(text);
        self.text_capture.borrow_mut().suspended = false;
    }

    pub fn clear(&self) {
        *self.text_capture.borrow_mut() = Capture::default();
        self.history.borrow_mut().clear();
        self.anchors.borrow_mut().clear();
        self.touch.reset();
        {
            let mut ink = self.ink.borrow_mut();
            let pen = ink.pen;

            *ink = Ink {
                pen,
                ..Ink::default()
            };
        }
        self.canvas.queue_draw();
        self.changed.emit();
    }

    pub fn refresh_after_layout(&self) {
        self.schedule_layout_refresh(true);
    }

    pub fn refresh_visible_after_layout(&self) {
        self.schedule_layout_refresh(false);
    }

    fn schedule_layout_refresh(&self, hide_ink: bool) {
        if hide_ink {
            self.layout_pending.set(true);
        }

        self.canvas.queue_draw();

        if self.layout_refresh_queued.replace(true) {
            return;
        }

        let pending = Rc::clone(&self.layout_pending);
        let queued = Rc::clone(&self.layout_refresh_queued);

        self.canvas.add_tick_callback(move |canvas, clock| {
            let pending = Rc::clone(&pending);
            let queued = Rc::clone(&queued);
            let canvas = canvas.downgrade();

            let handler = Rc::new(RefCell::new(None));
            let disconnect = Rc::clone(&handler);

            let id = clock.connect_after_paint(move |clock| {
                pending.set(false);
                queued.set(false);

                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }

                if let Some(id) = disconnect.borrow_mut().take() {
                    clock.disconnect(id);
                }
            });

            handler.replace(Some(id));

            gtk::glib::ControlFlow::Break
        });
    }

    pub fn has_active_stroke(&self) -> bool {
        self.ink.borrow().active.is_some()
    }

    pub fn is_modified(&self) -> bool {
        let ink = self.ink.borrow();
        ink.modified
            || ink
                .active
                .as_ref()
                .is_some_and(|stroke| stroke.style.tool != PenTool::Select)
    }

    pub fn snapshot(&self) -> (Vec<Stroke>, Vec<storage::AnchorRecord>) {
        self.anchors.borrow_mut().sync(&self.ink.borrow().strokes);

        let strokes = self.strokes();
        let records = self.anchors.borrow().records();

        (strokes, records)
    }

    fn strokes(&self) -> Vec<Stroke> {
        let offsets = self.anchors.borrow().offsets();

        self.ink
            .borrow()
            .strokes
            .iter()
            .enumerate()
            .map(|(index, stroke)| {
                let offset = offsets.get(index).copied().unwrap_or(0.0);

                anchor::translated(stroke, offset)
            })
            .collect()
    }

    pub fn load(&self, strokes: Vec<Stroke>, records: Option<Vec<storage::AnchorRecord>>) {
        *self.text_capture.borrow_mut() = Capture::default();
        self.history.borrow_mut().clear();
        self.anchors.borrow_mut().clear();
        self.touch.reset();

        let pen = self.ink.borrow().pen;

        *self.ink.borrow_mut() = Ink {
            strokes,
            pen,
            active: None,
            modified: false,
            pending_erase: None,
            pending_added: None,
            selected: Vec::new(),
            pending_selection: None,
        };

        if let Some(records) = records {
            self.anchors.borrow_mut().restore(&records);
        }

        self.canvas.queue_draw();
        self.changed.emit();
    }

    pub fn mark_saved(&self) {
        self.ink.borrow_mut().modified = false;
        self.changed.emit();
    }

    pub fn connect_changed(&self, callback: impl Fn() + 'static) {
        let ink = Rc::downgrade(&self.ink);
        let anchors = Rc::downgrade(&self.anchors);
        let history = Rc::downgrade(&self.history);

        *self.changed.0.borrow_mut() = Some(Box::new(move || {
            if let (Some(ink), Some(anchors), Some(history)) =
                (ink.upgrade(), anchors.upgrade(), history.upgrade())
            {
                let mut ink = ink.borrow_mut();
                let mut anchors = anchors.borrow_mut();
                let mut history = history.borrow_mut();

                if ink.pending_selection.is_some() {
                    ink.finish_selection(&mut anchors, &mut history);
                }

                if ink.pending_added.is_some() || ink.pending_erase.is_some() {
                    anchors.sync(&ink.strokes);
                }

                if let Some(index) = ink.pending_added.take() {
                    history.record(Edit::Remove(vec![index]));
                }

                if ink.pending_erase.is_some() {
                    let offsets = anchors.offsets();
                    let indices = ink.erase_indices(&offsets);

                    if !indices.is_empty() {
                        let inverse = Edit::Remove(indices).apply_with(
                            &mut ink.strokes,
                            anchors.marks_mut(),
                            anchor::Anchor::freeze,
                            anchor::Anchor::thaw,
                        );

                        history.record(inverse);
                        ink.modified = true;
                    }
                }
            }

            callback();
        }));
    }
}

fn render(cr: &cairo::Context, ink: &Ink, offsets: &[f64]) -> Result<(), cairo::Error> {
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);

    let selection_path = ink
        .active
        .as_ref()
        .filter(|stroke| stroke.style.tool == PenTool::Select);

    let preview = selection_path.and_then(|path| ink.selection_drag(path, offsets));

    for (index, stroke) in ink.strokes.iter().chain(ink.active.iter()).enumerate() {
        if stroke.style.tool == PenTool::Select {
            continue;
        }

        let delta = if ink.selected.binary_search(&index).is_ok() {
            preview.unwrap_or((0.0, 0.0))
        } else {
            (0.0, 0.0)
        };
        let offset = offsets.get(index).copied().unwrap_or(0.0);
        let (r, g, b) = if stroke.style.tool == PenTool::Eraser {
            (0.5, 0.5, 0.5)
        } else {
            stroke.style.color.rgb()
        };
        let width = stroke.style.render_width();

        cr.set_source_rgba(r, g, b, stroke.style.opacity());
        cr.set_line_width(width);

        let Some(&(x, y)) = stroke.points.first() else {
            continue;
        };

        if stroke.points.len() == 1 {
            cr.arc(
                x + delta.0,
                y + offset + delta.1,
                width / 2.0,
                0.0,
                std::f64::consts::TAU,
            );
            cr.fill()?;
            continue;
        }

        cr.move_to(x + delta.0, y + offset + delta.1);

        for &(x, y) in stroke.points.iter().skip(1) {
            cr.line_to(x + delta.0, y + offset + delta.1);
        }

        cr.stroke()?;
    }

    if ink.pen.tool == PenTool::Select {
        cr.save()?;
        cr.set_source_rgba(0.20, 0.55, 0.47, 0.9);
        cr.set_line_width(1.5);
        cr.set_dash(&[6.0, 4.0], 0.0);

        if let Some(bounds) = selection::bounds(&ink.strokes, offsets, &ink.selected) {
            let (dx, dy) = preview.unwrap_or((0.0, 0.0));

            cr.rectangle(
                bounds.left + dx,
                bounds.top + dy,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
            );

            cr.stroke()?;
        }

        if preview.is_none()
            && let Some(path) = selection_path
            && let Some(&(x, y)) = path.points.first()
        {
            cr.move_to(x, y);

            for &(x, y) in path.points.iter().skip(1) {
                cr.line_to(x, y);
            }

            cr.stroke()?;
        }

        cr.restore()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eraser_identifies_only_matching_strokes() {
        let mut ink = Ink::default();

        ink.begin((20.0, 20.0));
        ink.finish();

        ink.begin((100.0, 100.0));
        ink.finish();

        ink.pen.tool = PenTool::Eraser;

        ink.begin((20.0, 20.0));
        ink.finish();

        let indices = ink.erase_indices(&[0.0, 0.0]);

        assert_eq!(indices, vec![0]);
        assert_eq!(ink.strokes.len(), 2);
        assert!(ink.pending_erase.is_none());
    }

    #[test]
    fn complete_stroke() {
        let mut ink = Ink::default();

        ink.begin((10.0, 20.0));
        ink.extend((30.0, 40.0));
        ink.finish();

        assert_eq!(
            ink.strokes,
            vec![Stroke::from(vec![(10.0, 20.0), (30.0, 40.0)])],
        );
    }

    #[test]
    fn completed_stroke_records_its_index() {
        let mut ink = Ink::default();

        ink.begin((10.0, 20.0));
        ink.finish();

        assert_eq!(ink.pending_added, Some(0));

        ink.begin((30.0, 40.0));
        ink.finish();

        assert_eq!(ink.pending_added, Some(1));
    }

    #[test]
    fn cancelled_stroke_is_discarded() {
        let mut ink = Ink::default();

        ink.begin((10.0, 20.0));
        ink.cancel();

        assert!(ink.is_empty());
    }

    #[test]
    fn duplicate_points_are_ignored() {
        let mut ink = Ink::default();

        ink.begin((10.0, 20.0));
        ink.extend((10.0, 20.0));
        ink.finish();

        assert_eq!(ink.strokes[0].points.len(), 1);
    }
}
