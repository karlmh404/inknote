use gtk::cairo::{Context, LineCap, LineJoin};
use gtk::prelude::*;

#[derive(Clone, Copy)]
pub(crate) enum ToolIcon {
    Type,
    Pen,
    Highlight,
    Eraser,
    Undo,
    Redo,
}

pub(super) fn widget(icon: ToolIcon) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();

    area.set_content_width(22);
    area.set_content_height(22);
    area.set_halign(gtk::Align::Center);
    area.set_valign(gtk::Align::Center);
    area.set_can_target(false);

    area.set_draw_func(move |area, cr, width, height| {
        let color = area.color();
        let size = f64::from(width.min(height));

        cr.translate(
            (f64::from(width) - size) / 2.0,
            (f64::from(height) - size) / 2.0,
        );

        cr.scale(size / 24.0, size / 24.0);

        cr.set_source_rgba(
            f64::from(color.red()),
            f64::from(color.green()),
            f64::from(color.blue()),
            f64::from(color.alpha()),
        );

        cr.set_line_width(1.8);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);

        match icon {
            ToolIcon::Type => {
                line(cr, &[(5., 5.), (19., 5.)]);
                line(cr, &[(5., 5.), (5., 8.)]);
                line(cr, &[(19., 5.), (19., 8.)]);
                line(cr, &[(12., 5.), (12., 20.)]);
                line(cr, &[(9., 20.), (15., 20.)]);
            }

            ToolIcon::Pen => {
                line(
                    cr,
                    &[
                        (3., 3.),
                        (16., 7.),
                        (19., 14.),
                        (14., 19.),
                        (7., 16.),
                        (3., 3.),
                    ],
                );

                line(cr, &[(3., 3.), (11., 11.)]);

                cr.new_sub_path();
                cr.arc(12., 12., 2., 0., std::f64::consts::TAU);

                line(cr, &[(14., 19.), (17., 22.), (22., 17.), (19., 14.)]);
            }

            ToolIcon::Highlight => {
                line(
                    cr,
                    &[(14., 3.), (21., 10.), (12., 19.), (5., 12.), (14., 3.)],
                );

                line(cr, &[(5., 12.), (3., 17.), (7., 21.), (12., 19.)]);

                line(cr, &[(3., 22.), (12., 22.)]);
            }

            ToolIcon::Eraser => {
                line(
                    cr,
                    &[(3., 12.), (12., 3.), (21., 12.), (12., 21.), (3., 12.)],
                );

                line(cr, &[(7.5, 7.5), (16.5, 16.5)]);
                line(cr, &[(12., 21.), (22., 21.)]);
            }

            ToolIcon::Undo => {
                line(cr, &[(9., 4.), (3., 10.), (9., 16.)]);

                cr.move_to(3., 10.);
                cr.line_to(14., 10.);
                cr.curve_to(23., 10., 23., 21., 14., 21.);
            }

            ToolIcon::Redo => {
                line(cr, &[(15., 4.), (21., 10.), (15., 16.)]);

                cr.move_to(21., 10.);
                cr.line_to(10., 10.);
                cr.curve_to(1., 10., 1., 21., 10., 21.);
            }
        }

        let _ = cr.stroke();
    });

    area
}

fn line(cr: &Context, points: &[(f64, f64)]) {
    if let Some((&(x, y), remaining)) = points.split_first() {
        cr.move_to(x, y);

        for &(x, y) in remaining {
            cr.line_to(x, y);
        }
    }
}
