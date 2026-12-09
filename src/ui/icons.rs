use gtk::cairo::{Context, LineCap, LineJoin};
use gtk::prelude::*;

pub(crate) const ICON_SIZE: i32 = 22;
const ICON_STROKE: f64 = 1.8;

#[derive(Clone, Copy)]
pub(crate) enum ToolIcon {
    Type,
    Pen,
    Highlight,
    Eraser,
    Undo,
    Redo,
    NewNote,
    NewFolder,
    Rename,
    Trash,
    Sidebar,
    Open,
    Save,
    Autosave,
    Focus,
}

pub(crate) fn widget(icon: ToolIcon) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();

    area.set_content_width(ICON_SIZE);
    area.set_content_height(ICON_SIZE);
    area.set_size_request(ICON_SIZE, ICON_SIZE);
    area.set_halign(gtk::Align::Center);
    area.set_valign(gtk::Align::Center);
    area.set_can_target(false);

    area.set_draw_func(move |area, cr, width, height| {
        let color = area.color();
        let size = f64::from(width.min(height).min(ICON_SIZE));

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

        cr.set_line_width(ICON_STROKE);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);

        match icon {
            ToolIcon::NewNote => {
                line(
                    cr,
                    &[
                        (5., 3.),
                        (14., 3.),
                        (19., 8.),
                        (19., 21.),
                        (5., 21.),
                        (5., 3.),
                    ],
                );
                line(cr, &[(14., 3.), (14., 8.), (19., 8.)]);
                line(cr, &[(9., 14.), (15., 14.)]);
                line(cr, &[(12., 11.), (12., 17.)]);
            }

            ToolIcon::NewFolder => {
                line(
                    cr,
                    &[
                        (3., 6.),
                        (9., 6.),
                        (12., 9.),
                        (21., 9.),
                        (21., 20.),
                        (3., 20.),
                        (3., 6.),
                    ],
                );
                line(cr, &[(9., 14.), (15., 14.)]);
                line(cr, &[(12., 11.), (12., 17.)]);
            }

            ToolIcon::Rename => {
                line(
                    cr,
                    &[
                        (4., 15.),
                        (16., 3.),
                        (21., 8.),
                        (9., 20.),
                        (3., 21.),
                        (4., 15.),
                    ],
                );
                line(cr, &[(13., 6.), (18., 11.)]);
            }

            ToolIcon::Trash => {
                line(cr, &[(3., 6.), (21., 6.)]);
                line(cr, &[(9., 6.), (9., 3.), (15., 3.), (15., 6.)]);
                line(cr, &[(6., 6.), (7., 21.), (17., 21.), (18., 6.)]);
                line(cr, &[(10., 10.), (10., 17.)]);
                line(cr, &[(14., 10.), (14., 17.)]);
            }

            ToolIcon::Sidebar => {
                line(cr, &[(3., 4.), (21., 4.), (21., 20.), (3., 20.), (3., 4.)]);

                line(cr, &[(9., 4.), (9., 20.)]);
                line(cr, &[(5., 8.), (7., 8.)]);
                line(cr, &[(5., 12.), (7., 12.)]);
            }

            ToolIcon::Open => {
                line(
                    cr,
                    &[
                        (3., 19.),
                        (3., 5.),
                        (9., 5.),
                        (12., 8.),
                        (20., 8.),
                        (20., 11.),
                    ],
                );

                line(
                    cr,
                    &[(3., 19.), (6., 11.), (22., 11.), (19., 19.), (3., 19.)],
                );
            }

            ToolIcon::Save => {
                line(
                    cr,
                    &[
                        (4., 3.),
                        (17., 3.),
                        (21., 7.),
                        (21., 21.),
                        (3., 21.),
                        (3., 3.),
                        (4., 3.),
                    ],
                );

                line(cr, &[(7., 3.), (7., 9.), (16., 9.), (16., 3.)]);

                line(cr, &[(7., 21.), (7., 14.), (17., 14.), (17., 21.)]);
            }

            ToolIcon::Autosave => {
                cr.new_sub_path();
                cr.arc(12., 12., 9., 0., std::f64::consts::TAU);

                line(cr, &[(12., 6.), (12., 12.), (16., 14.)]);
            }

            ToolIcon::Focus => {
                line(cr, &[(3., 9.), (3., 3.), (9., 3.)]);

                line(cr, &[(15., 3.), (21., 3.), (21., 9.)]);

                line(cr, &[(21., 15.), (21., 21.), (15., 21.)]);

                line(cr, &[(9., 21.), (3., 21.), (3., 15.)]);
            }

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
                cr.move_to(3., 13.);
                cr.line_to(14., 2.8);
                cr.curve_to(15., 1.8, 16., 2., 17., 3.);
                cr.line_to(22., 8.);
                cr.curve_to(23., 9., 23., 10., 22., 11.);
                cr.line_to(12., 21.);
                cr.line_to(9., 21.);
                cr.line_to(3., 15.);
                cr.curve_to(2.4, 14.4, 2.4, 13.6, 3., 13.);
                cr.close_path();

                line(cr, &[(7.5, 8.8), (16., 17.)]);
                line(cr, &[(11., 21.), (22., 21.)]);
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
