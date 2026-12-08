use super::{Point, Stroke};

fn segments(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().skip(1).chain(points.last().copied()))
}

fn distance_squared(a: Point, b: Point) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;

    dx * dx + dy * dy
}

fn point_segment_distance(point: Point, a: Point, b: Point) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;

    let length = dx * dx + dy * dy;

    if length == 0.0 {
        return distance_squared(point, a);
    }

    let t = (((point.0 - a.0) * dx + (point.1 - a.1) * dy) / length).clamp(0.0, 1.0);

    distance_squared(point, (a.0 + t * dx, a.1 + t * dy))
}

fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

fn opposite(a: f64, b: f64) -> bool {
    (a < 0.0 && b > 0.0) || (a > 0.0 && b < 0.0)
}

fn segment_distance(a: Point, b: Point, c: Point, d: Point) -> f64 {
    if opposite(cross(a, b, c), cross(a, b, d)) && opposite(cross(c, d, a), cross(c, d, b)) {
        return 0.0;
    }

    point_segment_distance(a, c, d)
        .min(point_segment_distance(b, c, d))
        .min(point_segment_distance(c, a, b))
        .min(point_segment_distance(d, a, b))
}

pub(super) fn hits(eraser: &Stroke, stroke: &Stroke, offset: f64) -> bool {
    let radius = (eraser.style.render_width() + stroke.style.render_width()) / 2.0;

    let threshold = radius * radius;

    segments(&eraser.points).any(|(a, b)| {
        segments(&stroke.points).any(|(c, d)| {
            let c = (c.0, c.1 + offset);
            let d = (d.0, d.1 + offset);

            // Reject distant segments before precise testing.
            if a.0.min(b.0) > c.0.max(d.0) + radius
                || c.0.min(d.0) > a.0.max(b.0) + radius
                || a.1.min(b.1) > c.1.max(d.1) + radius
                || c.1.min(d.1) > a.1.max(b.1) + radius
            {
                return false;
            }

            segment_distance(a, b, c, d) <= threshold
        })
    })
}

#[cfg(test)]
mod tests {
    use super::super::PenTool;
    use super::*;

    fn eraser(points: Vec<Point>) -> Stroke {
        let mut stroke = Stroke::from(points);
        stroke.style.tool = PenTool::Eraser;
        stroke
    }

    #[test]
    fn crossing_strokes_are_detected() {
        let stroke = Stroke::from(vec![(0.0, 50.0), (100.0, 50.0)]);

        let path = eraser(vec![(50.0, 0.0), (50.0, 100.0)]);

        assert!(hits(&path, &stroke, 0.0));
    }

    #[test]
    fn distant_strokes_are_preserved() {
        let stroke = Stroke::from(vec![(0.0, 0.0), (100.0, 0.0)]);

        let path = eraser(vec![(0.0, 50.0), (100.0, 50.0)]);

        assert!(!hits(&path, &stroke, 0.0));
    }

    #[test]
    fn individual_dots_can_be_erased() {
        let stroke = Stroke::from(vec![(20.0, 20.0)]);
        let path = eraser(vec![(20.0, 20.0)]);

        assert!(hits(&path, &stroke, 0.0));
    }

    #[test]
    fn anchored_positions_are_respected() {
        let stroke = Stroke::from(vec![(20.0, 20.0)]);
        let path = eraser(vec![(20.0, 100.0)]);

        assert!(!hits(&path, &stroke, 0.0));
        assert!(hits(&path, &stroke, 80.0));
    }

    #[test]
    fn highlighter_width_is_respected() {
        let mut stroke = Stroke::from(vec![(20.0, 20.0)]);

        stroke.style.tool = PenTool::Highlighter;
        stroke.style.width = 8;

        let path = eraser(vec![(20.0, 38.0)]);

        assert!(hits(&path, &stroke, 0.0));
    }
}
