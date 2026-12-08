use gtk::prelude::*;

use std::cell::Cell;
use std::rc::Rc;

pub(crate) fn workspace(layout: &gtk::Paned, controls: &[&gtk::Widget]) -> gtk::Box {
    let toolbar = gtk::FlowBox::new();

    toolbar.set_selection_mode(gtk::SelectionMode::None);

    toolbar.set_orientation(gtk::Orientation::Horizontal);

    toolbar.set_min_children_per_line(1);
    toolbar.set_max_children_per_line(6);
    toolbar.set_homogeneous(false);
    toolbar.set_column_spacing(6);
    toolbar.set_row_spacing(6);

    toolbar.set_margin_top(6);
    toolbar.set_margin_bottom(6);
    toolbar.set_margin_start(10);
    toolbar.set_margin_end(10);

    toolbar.set_vexpand(false);
    toolbar.add_css_class("toolbar");

    for &control in controls {
        toolbar.insert(control, -1);
    }

    layout.set_hexpand(true);
    layout.set_vexpand(true);

    let workspace = gtk::Box::new(gtk::Orientation::Vertical, 0);

    workspace.append(&toolbar);

    workspace.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    workspace.append(layout);

    workspace
}

pub(crate) fn sidebar_toggle(
    layout: &gtk::Paned,
    initial_width: i32,
) -> (gtk::ToggleButton, Rc<Cell<i32>>) {
    let button = gtk::ToggleButton::with_label("Notebook");

    button.set_active(true);
    button.set_focus_on_click(false);

    button.set_tooltip_text(Some("Show or hide the notebook sidebar (F9)"));

    let width = Rc::new(Cell::new(initial_width.clamp(180, 600)));

    {
        let width = Rc::clone(&width);

        layout.connect_position_notify(move |layout| {
            let visible = layout.start_child().is_some_and(|child| child.is_visible());

            if visible && layout.position() >= 180 {
                width.set(layout.position().clamp(180, 600));
            }
        });
    }

    {
        let layout = layout.downgrade();
        let width = Rc::clone(&width);

        button.connect_toggled(move |button| {
            let Some(layout) = layout.upgrade() else {
                return;
            };

            let Some(sidebar) = layout.start_child() else {
                return;
            };

            if button.is_active() {
                let position = width.get();

                sidebar.set_visible(true);
                layout.set_position(position);
            } else {
                sidebar.set_visible(false);
            }
        });
    }

    (button, width)
}
