mod anchor;
mod eraser;
pub(crate) mod storage;
mod touch;

use anchor::Anchors;

use gtk::cairo;
use gtk::prelude::*;
use touch::TouchInput;

use std::cell::RefCell;
use std::rc::Rc;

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
    pen: PenStyle,
    modified: bool,
}

impl Ink {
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
            if stroke.style.tool == PenTool::Eraser {
                self.pending_erase = Some(stroke);
            } else {
                self.strokes.push(stroke);
                self.modified = true;
            }
        }
    }

    fn erase(&mut self, offsets: &[f64]) -> Vec<usize> {
        let Some(path) = self.pending_erase.take() else {
            return Vec::new();
        };

        let removed: Vec<usize> = self
            .strokes
            .iter()
            .enumerate()
            .filter_map(|(index, stroke)| {
                let offset = offsets.get(index).copied().unwrap_or(0.0);

                eraser::hits(&path, stroke, offset).then_some(index)
            })
            .collect();

        for &index in removed.iter().rev() {
            self.strokes.remove(index);
        }

        if !removed.is_empty() {
            self.modified = true;
        }

        removed
    }

    fn cancel(&mut self) {
        self.active = None;
    }

    fn undo(&mut self) {
        if self.active.take().is_none() && self.strokes.pop().is_some() {
            self.modified = true;
        }
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.active.is_none()
    }
}

pub struct InkLayer {
    page: gtk::Box,
    canvas: gtk::DrawingArea,
    ink: Rc<RefCell<Ink>>,
    touch: TouchInput,
    changed: ChangeSignal,
    anchors: Rc<RefCell<Anchors>>,
}

impl InkLayer {
    pub fn new(scroll: &gtk::ScrolledWindow, view: &sourceview5::View) -> Self {
        let ink = Rc::new(RefCell::new(Ink::default()));
        let changed = ChangeSignal::default();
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

            canvas.set_draw_func(move |_, cr, _, _| {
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

        {
            let ink = Rc::downgrade(&ink);
            let anchors = Rc::downgrade(&anchors);

            view.buffer().connect_begin_user_action(move |_| {
                if let (Some(ink), Some(anchors)) = (ink.upgrade(), anchors.upgrade()) {
                    anchors.borrow_mut().sync(&ink.borrow().strokes);
                }
            });
        }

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
            ink,
            touch,
            changed,
            anchors,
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
            self.ink.borrow_mut().cancel();
            self.canvas.queue_draw();
        }
    }

    pub fn set_pen_tool(&self, tool: PenTool) {
        self.ink.borrow_mut().pen.tool = tool;
    }

    pub fn set_pen_color(&self, color: PenColor) {
        self.ink.borrow_mut().pen.color = color;
    }

    pub fn set_pen_width(&self, width: u8) {
        self.ink.borrow_mut().pen.width = width;
    }

    pub fn undo(&self) {
        self.ink.borrow_mut().undo();
        self.canvas.queue_draw();
        self.changed.emit();
    }

    pub fn clear(&self) {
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

    pub fn is_modified(&self) -> bool {
        let ink = self.ink.borrow();
        ink.modified || ink.active.is_some()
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
        self.anchors.borrow_mut().clear();
        self.touch.reset();

        let pen = self.ink.borrow().pen;

        *self.ink.borrow_mut() = Ink {
            strokes,
            pen,
            active: None,
            modified: false,
            pending_erase: None,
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

        *self.changed.0.borrow_mut() = Some(Box::new(move || {
            if let (Some(ink), Some(anchors)) = (ink.upgrade(), anchors.upgrade()) {
                let mut ink = ink.borrow_mut();
                let mut anchors = anchors.borrow_mut();

                if ink.modified || ink.pending_erase.is_some() {
                    anchors.sync(&ink.strokes);
                }

                if ink.pending_erase.is_some() {
                    let offsets = anchors.offsets();
                    let removed = ink.erase(&offsets);

                    anchors.remove_indices(&removed);
                }
            }

            callback();
        }));
    }
}

fn render(cr: &cairo::Context, ink: &Ink, offsets: &[f64]) -> Result<(), cairo::Error> {
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);

    for (index, stroke) in ink.strokes.iter().chain(ink.active.iter()).enumerate() {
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
            cr.arc(x, y + offset, width / 2.0, 0.0, std::f64::consts::TAU);
            cr.fill()?;
            continue;
        }

        cr.move_to(x, y + offset);

        for &(x, y) in stroke.points.iter().skip(1) {
            cr.line_to(x, y + offset);
        }

        cr.stroke()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eraser_removes_only_matching_strokes() {
        let mut ink = Ink::default();

        ink.begin((20.0, 20.0));
        ink.finish();

        ink.begin((100.0, 100.0));
        ink.finish();

        ink.modified = false;
        ink.pen.tool = PenTool::Eraser;

        ink.begin((20.0, 20.0));
        ink.finish();

        assert_eq!(ink.strokes.len(), 2);

        let removed = ink.erase(&[0.0, 0.0]);

        assert_eq!(removed, vec![0]);
        assert_eq!(ink.strokes.len(), 1);
        assert_eq!(ink.strokes[0].points, vec![(100.0, 100.0)],);

        assert!(ink.modified);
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
    fn undo_removes_last_stroke() {
        let mut ink = Ink::default();

        ink.begin((10.0, 20.0));
        ink.finish();

        ink.begin((30.0, 40.0));
        ink.finish();

        ink.undo();

        assert_eq!(ink.strokes, vec![Stroke::from(vec![(10.0, 20.0)])],);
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
