mod touch;

use gtk::cairo;
use gtk::prelude::*;
use touch::TouchInput;

use std::cell::RefCell;
use std::rc::Rc;

type Point = (f64, f64);
type Stroke = Vec<Point>;

#[derive(Default)]
struct Ink {
    strokes: Vec<Stroke>,
    active: Option<Stroke>,
}

impl Ink {
    fn begin(&mut self, point: Point) {
        self.active = Some(vec![point]);
    }

    fn extend(&mut self, point: Point) {
        if let Some(stroke) = &mut self.active
            && stroke.last() != Some(&point)
        {
            stroke.push(point);
        }
    }

    fn finish(&mut self) {
        if let Some(stroke) = self.active.take() {
            self.strokes.push(stroke);
        }
    }

    fn cancel(&mut self) {
        self.active = None;
    }

    fn undo(&mut self) {
        if self.active.take().is_none() {
            self.strokes.pop();
        }
    }

    fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.active.is_none()
    }
}

pub struct InkLayer {
    page: gtk::Box,
    canvas: gtk::DrawingArea,
    ink: Rc<RefCell<Ink>>,
    touch: TouchInput,
}

impl InkLayer {
    pub fn new(scroll: &gtk::ScrolledWindow) -> Self {
        let ink = Rc::new(RefCell::new(Ink::default()));
        let adjustment = scroll.vadjustment();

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

            canvas.set_draw_func(move |_, cr, _, _| {
                cr.translate(0.0, -adjustment.value());

                if let Err(error) = render(cr, &ink.borrow()) {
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

            drag.connect_drag_end(move |gesture, dx, dy| {
                let mut ink = ink.borrow_mut();

                if let Some((x, y)) = gesture.start_point() {
                    ink.extend((x + dx, y + dy + adjustment.value()));
                }

                ink.finish();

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

        let touch = TouchInput::new(&canvas, &adjustment, &ink);

        Self {
            page,
            canvas,
            ink,
            touch,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.page
    }

    pub fn set_drawing(&self, enabled: bool) {
        self.canvas.set_can_target(enabled);

        if !enabled {
            self.touch.reset();
            self.ink.borrow_mut().cancel();
            self.canvas.queue_draw();
        }
    }

    pub fn undo(&self) {
        self.ink.borrow_mut().undo();
        self.canvas.queue_draw();
    }

    pub fn clear(&self) {
        self.touch.reset();
        *self.ink.borrow_mut() = Ink::default();
        self.canvas.queue_draw();
    }

    pub fn has_ink(&self) -> bool {
        !self.ink.borrow().is_empty()
    }
}

fn render(cr: &cairo::Context, ink: &Ink) -> Result<(), cairo::Error> {
    cr.set_source_rgb(0.12, 0.42, 0.85);
    cr.set_line_width(3.0);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);

    for stroke in ink.strokes.iter().chain(ink.active.iter()) {
        let Some(&(x, y)) = stroke.first() else {
            continue;
        };

        if stroke.len() == 1 {
            cr.arc(x, y, 1.5, 0.0, std::f64::consts::TAU);
            cr.fill()?;
            continue;
        }

        cr.move_to(x, y);

        for &(x, y) in stroke.iter().skip(1) {
            cr.line_to(x, y);
        }

        cr.stroke()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_stroke() {
        let mut ink = Ink::default();

        ink.begin((10.0, 20.0));
        ink.extend((30.0, 40.0));
        ink.finish();

        assert_eq!(ink.strokes, vec![vec![(10.0, 20.0), (30.0, 40.0)]],);
    }

    #[test]
    fn undo_removes_last_stroke() {
        let mut ink = Ink::default();

        ink.begin((10.0, 20.0));
        ink.finish();

        ink.begin((30.0, 40.0));
        ink.finish();

        ink.undo();

        assert_eq!(ink.strokes, vec![vec![(10.0, 20.0)]],);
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

        assert_eq!(ink.strokes[0].len(), 1);
    }
}
