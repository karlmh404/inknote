use super::{ChangeSignal, Ink, Point};

use gtk::prelude::*;
use gtk::{gdk, glib, graphene};

use std::cell::RefCell;
use std::rc::Rc;

struct TouchSession<Id> {
    contacts: Vec<(Id, Point)>,
    panning: bool,
}

impl<Id: Eq> TouchSession<Id> {
    fn new() -> Self {
        Self {
            contacts: Vec::new(),
            panning: false,
        }
    }

    fn begin(&mut self, id: Id, point: Point, scroll: f64, ink: &mut Ink) {
        if self.contacts.iter().any(|(active, _)| active == &id) {
            return;
        }

        self.contacts.push((id, point));

        if self.contacts.len() == 1 && !self.panning {
            ink.begin((point.0, point.1 + scroll));
        } else {
            self.panning = true;
            ink.cancel();
        }
    }

    fn update(&mut self, id: &Id, point: Point, scroll: f64, ink: &mut Ink) -> f64 {
        let count = self.contacts.len();

        let Some((_, previous)) = self.contacts.iter_mut().find(|(active, _)| active == id) else {
            return 0.0;
        };

        let delta_y = point.1 - previous.1;
        *previous = point;

        if self.panning {
            if count == 2 {
                return -delta_y / 2.0;
            }
        } else if count == 1 {
            ink.extend((point.0, point.1 + scroll));
        }

        0.0
    }

    fn end(&mut self, id: &Id, point: Option<Point>, scroll: f64, ink: &mut Ink) {
        let Some(index) = self.contacts.iter().position(|(active, _)| active == id) else {
            return;
        };

        if !self.panning && self.contacts.len() == 1 {
            if let Some((x, y)) = point {
                ink.extend((x, y + scroll));
            }

            ink.finish();
        }

        self.contacts.swap_remove(index);

        if self.contacts.is_empty() {
            self.panning = false;
        }
    }

    fn reset(&mut self) {
        self.contacts.clear();
        self.panning = false;
    }
}

pub(super) struct TouchInput {
    state: Rc<RefCell<TouchSession<gdk::EventSequence>>>,
}

impl TouchInput {
    pub(super) fn new(
        canvas: &gtk::DrawingArea,
        adjustment: &gtk::Adjustment,
        ink: &Rc<RefCell<Ink>>,
        changed: &ChangeSignal,
    ) -> Self {
        let state = Rc::new(RefCell::new(TouchSession::new()));

        let controller = gtk::EventControllerLegacy::new();

        controller.set_propagation_phase(gtk::PropagationPhase::Capture);

        {
            let state = Rc::clone(&state);
            let ink = Rc::clone(ink);
            let adjustment = adjustment.clone();
            let canvas = canvas.downgrade();
            let changed = changed.clone();

            controller.connect_event(move |_, event| {
                use gdk::EventType::*;

                let kind = event.event_type();

                if !matches!(kind, TouchBegin | TouchUpdate | TouchEnd | TouchCancel) {
                    if event.is_pointer_emulated()
                        && matches!(kind, ButtonPress | ButtonRelease | MotionNotify)
                    {
                        return glib::Propagation::Stop;
                    }

                    return glib::Propagation::Proceed;
                }

                let Some(canvas) = canvas.upgrade() else {
                    return glib::Propagation::Proceed;
                };

                let mut state = state.borrow_mut();
                let mut ink = ink.borrow_mut();

                let id = event.event_sequence();
                let scroll = adjustment.value();

                let point = event_position(event, &canvas);

                match kind {
                    TouchBegin => {
                        if let Some(point) = point {
                            state.begin(id, point, scroll, &mut ink);
                        }
                    }

                    TouchUpdate => {
                        if let Some(point) = point {
                            let delta = state.update(&id, point, scroll, &mut ink);

                            if delta != 0.0 {
                                adjustment.set_value(scroll + delta);
                            }
                        }
                    }

                    TouchEnd => {
                        state.end(&id, point, scroll, &mut ink);
                    }

                    TouchCancel => {
                        state.reset();
                        ink.cancel();
                    }

                    _ => {}
                }

                drop(ink);
                drop(state);

                if matches!(kind, TouchEnd | TouchCancel) {
                    changed.emit();
                }

                canvas.queue_draw();

                glib::Propagation::Stop
            });
        }

        canvas.add_controller(controller);

        Self { state }
    }

    pub(super) fn reset(&self) {
        self.state.borrow_mut().reset();
    }
}

fn event_position(event: &gdk::Event, canvas: &gtk::DrawingArea) -> Option<Point> {
    let (x, y) = event.position()?;

    let native = canvas.native()?;
    let (tx, ty) = native.surface_transform();

    let point = graphene::Point::new((x + tx) as f32, (y + ty) as f32);

    let local = native.compute_point(canvas, &point)?;

    Some((f64::from(local.x()), f64::from(local.y())))
}

#[cfg(test)]
mod tests {
    use super::super::Stroke;
    use super::*;

    #[test]
    fn single_finger_creates_stroke() {
        let mut touch = TouchSession::new();
        let mut ink = Ink::default();

        touch.begin(1, (10.0, 20.0), 100.0, &mut ink);
        touch.update(&1, (20.0, 30.0), 100.0, &mut ink);
        touch.end(&1, None, 100.0, &mut ink);

        assert_eq!(
            ink.strokes,
            vec![Stroke::from(vec![(10.0, 120.0), (20.0, 130.0)])],
        );
    }

    #[test]
    fn second_finger_cancels_unfinished_ink() {
        let mut touch = TouchSession::new();
        let mut ink = Ink::default();

        ink.begin((5.0, 5.0));
        ink.finish();

        touch.begin(1, (10.0, 20.0), 0.0, &mut ink);
        touch.begin(2, (50.0, 20.0), 0.0, &mut ink);

        assert!(ink.active.is_none());
        assert_eq!(ink.strokes.len(), 1);
        assert!(touch.panning);
    }

    #[test]
    fn two_fingers_scroll_without_creating_ink() {
        let mut touch = TouchSession::new();
        let mut ink = Ink::default();

        touch.begin(1, (10.0, 20.0), 100.0, &mut ink);
        touch.begin(2, (50.0, 20.0), 100.0, &mut ink);

        let first = touch.update(&1, (10.0, 40.0), 100.0, &mut ink);

        let second = touch.update(&2, (50.0, 40.0), 90.0, &mut ink);

        assert_eq!(first + second, -20.0);

        touch.end(&1, None, 80.0, &mut ink);
        touch.update(&2, (50.0, 60.0), 80.0, &mut ink);
        touch.end(&2, None, 80.0, &mut ink);

        assert!(ink.is_empty());
        assert!(!touch.panning);

        touch.begin(3, (20.0, 20.0), 80.0, &mut ink);
        touch.end(&3, None, 80.0, &mut ink);

        assert_eq!(ink.strokes.len(), 1);
    }
}
