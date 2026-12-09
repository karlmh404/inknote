mod formatting;
mod markdown;

pub(crate) use markdown::draw_task_checkboxes;
pub(crate) use markdown::install as install_live_markdown;
mod icons;

pub(crate) use formatting::install as install_formatting;
mod palette;

pub(crate) use palette::decorate_selectors;

pub(crate) use icons::ToolIcon;
pub(crate) use icons::widget as icon_widget;

use gtk::prelude::*;

use std::cell::Cell;
use std::rc::Rc;

pub(crate) fn decorate_header(
    button: &impl IsA<gtk::Button>,
    label: &str,
    icon: ToolIcon,
    show_label: bool,
) {
    let button: &gtk::Button = button.as_ref();

    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);

    content.set_halign(gtk::Align::Center);
    content.set_valign(gtk::Align::Center);

    content.append(&icons::widget(icon));

    if show_label {
        content.append(&gtk::Label::new(Some(label)));
    }

    button.set_child(Some(&content));
    button.set_size_request(44, 44);
    button.set_focus_on_click(false);
    button.set_tooltip_text(Some(label));

    button.update_property(&[gtk::accessible::Property::Label(label)]);
}

pub(crate) fn decorate_tool(button: &impl IsA<gtk::Button>, label: &str, icon: ToolIcon) {
    let button: &gtk::Button = button.as_ref();

    button.add_css_class("ink-tool");
    button.set_focus_on_click(false);
    button.set_tooltip_text(Some(label));

    let content = gtk::Box::new(gtk::Orientation::Vertical, 3);

    content.set_halign(gtk::Align::Center);

    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);

    frame.add_css_class("ink-tool-icon");
    frame.set_halign(gtk::Align::Center);
    frame.set_valign(gtk::Align::Center);
    frame.set_size_request(44, 44);

    let image = icons::widget(icon);
    image.set_hexpand(true);
    image.set_vexpand(true);

    frame.append(&image);

    let caption = gtk::Label::new(Some(label));
    caption.add_css_class("ink-tool-label");

    content.append(&frame);
    content.append(&caption);

    button.set_child(Some(&content));
}

pub(crate) fn tool_button(
    label: &str,
    icon: ToolIcon,
    group: &gtk::ToggleButton,
) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::new();

    button.set_group(Some(group));
    decorate_tool(&button, label, icon);

    button
}

pub(crate) fn focus_toggle(toolbars: &gtk::Box, sidebar: &gtk::ToggleButton) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::new();

    decorate_header(&button, "Focus mode (F8)", ToolIcon::Focus, false);

    button.add_css_class("ink-header-action");

    let toolbars = toolbars.downgrade();
    let sidebar = sidebar.downgrade();

    let previous_sidebar = Cell::new(false);

    button.connect_toggled(move |button| {
        let (Some(toolbars), Some(sidebar)) = (toolbars.upgrade(), sidebar.upgrade()) else {
            return;
        };

        if button.is_active() {
            previous_sidebar.set(sidebar.is_active());

            sidebar.set_active(false);
            sidebar.set_sensitive(false);
            toolbars.set_visible(false);
        } else {
            sidebar.set_sensitive(true);

            sidebar.set_active(previous_sidebar.get());

            toolbars.set_visible(true);
        }
    });

    button
}

pub(crate) fn workspace(layout: &gtk::Paned, controls: &[&gtk::Widget]) -> (gtk::Box, gtk::Box) {
    let toolbar = gtk::FlowBox::new();

    toolbar.set_selection_mode(gtk::SelectionMode::None);

    toolbar.set_orientation(gtk::Orientation::Horizontal);

    toolbar.set_min_children_per_line(1);
    toolbar.set_max_children_per_line(10);
    toolbar.set_homogeneous(false);
    toolbar.set_column_spacing(8);
    toolbar.set_row_spacing(6);

    toolbar.set_margin_top(6);
    toolbar.set_margin_bottom(6);
    toolbar.set_margin_start(10);
    toolbar.set_margin_end(10);

    toolbar.set_vexpand(false);
    toolbar.add_css_class("ink-toolbar");
    toolbar.set_halign(gtk::Align::Center);

    let provider = gtk::CssProvider::new();

    provider.load_from_data(include_str!("ui/toolbar.css"));

    gtk::style_context_add_provider_for_display(
        &toolbar.display(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    for &control in controls {
        control.set_halign(gtk::Align::Center);
        control.set_valign(gtk::Align::Center);
        toolbar.insert(control, -1);
    }

    layout.set_hexpand(true);
    layout.set_vexpand(true);

    let workspace = gtk::Box::new(gtk::Orientation::Vertical, 0);

    let toolbars = gtk::Box::new(gtk::Orientation::Vertical, 0);

    toolbars.append(&toolbar);
    workspace.append(&toolbars);

    workspace.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    workspace.append(layout);

    (workspace, toolbars)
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
