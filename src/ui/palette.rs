use crate::ink::PenColor;

use gtk::cairo::LineCap;
use gtk::prelude::*;

#[derive(Clone, Copy)]
enum Preview {
    Color,
    Width,
}

pub(crate) fn decorate_selectors(color: &gtk::DropDown, width: &gtk::DropDown) {
    install(color, Preview::Color);
    install(width, Preview::Width);
}

fn install(dropdown: &gtk::DropDown, preview: Preview) {
    dropdown.set_factory(Some(&factory(preview, false)));
    dropdown.set_list_factory(Some(&factory(preview, true)));
}

fn factory(preview: Preview, popup: bool) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();

    factory.connect_bind(move |_, object| {
        let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
            return;
        };

        let Some(value) = item
            .item()
            .and_then(|object| object.downcast::<gtk::StringObject>().ok())
        else {
            return;
        };

        let name = value.string();

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);

        row.set_valign(gtk::Align::Center);

        if popup {
            row.set_size_request(-1, 36);
            row.set_margin_start(6);
            row.set_margin_end(6);
        }

        let sample = match preview {
            Preview::Color => color_sample(name.as_str()),
            Preview::Width => width_sample(name.as_str()),
        };

        row.append(&sample);

        let label = gtk::Label::new(Some(name.as_str()));

        label.set_xalign(0.0);
        label.set_hexpand(true);

        row.append(&label);

        item.set_child(Some(&row));
    });

    factory.connect_unbind(|_, object| {
        if let Some(item) = object.downcast_ref::<gtk::ListItem>() {
            item.set_child(None::<&gtk::Widget>);
        }
    });

    factory
}

fn color_sample(name: &str) -> gtk::DrawingArea {
    let color = match name {
        "Black" => PenColor::Black,
        "Blue" => PenColor::Blue,
        "Red" => PenColor::Red,
        "Green" => PenColor::Green,
        "Purple" => PenColor::Purple,
        "Yellow" => PenColor::Yellow,
        _ => PenColor::Blue,
    };

    let (r, g, b) = color.rgb();

    let area = gtk::DrawingArea::new();

    area.set_content_width(22);
    area.set_content_height(22);
    area.set_valign(gtk::Align::Center);
    area.set_can_target(false);

    area.set_draw_func(move |area, cr, width, height| {
        let x = f64::from(width) / 2.0;
        let y = f64::from(height) / 2.0;
        let radius = f64::from(width.min(height)) / 2.0 - 2.0;

        cr.arc(x, y, radius, 0.0, std::f64::consts::TAU);

        cr.set_source_rgb(r, g, b);

        let _ = cr.fill_preserve();

        let foreground = area.color();

        cr.set_source_rgba(
            f64::from(foreground.red()),
            f64::from(foreground.green()),
            f64::from(foreground.blue()),
            0.25,
        );

        cr.set_line_width(1.0);

        let _ = cr.stroke();
    });

    area
}

fn width_sample(name: &str) -> gtk::DrawingArea {
    let thickness = match name {
        "1 px" => 1.0,
        "3 px" => 3.0,
        "5 px" => 5.0,
        "8 px" => 8.0,
        _ => 3.0,
    };

    let area = gtk::DrawingArea::new();

    area.set_content_width(32);
    area.set_content_height(22);
    area.set_valign(gtk::Align::Center);
    area.set_can_target(false);

    area.set_draw_func(move |area, cr, width, height| {
        let color = area.color();

        cr.set_source_rgba(
            f64::from(color.red()),
            f64::from(color.green()),
            f64::from(color.blue()),
            f64::from(color.alpha()),
        );

        let y = f64::from(height) / 2.0;

        cr.set_line_width(thickness);
        cr.set_line_cap(LineCap::Round);

        cr.move_to(5.0, y);
        cr.line_to(f64::from(width) - 5.0, y);

        let _ = cr.stroke();
    });

    area
}
