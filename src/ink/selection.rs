use super::{PenTool, Point, Stroke};

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Bounds {
    pub fn contains(self, point: Point) -> bool {
        point.0 >= self.left
            && point.0 <= self.right
            && point.1 >= self.top
            && point.1 <= self.bottom
    }

    pub fn center(self) -> Point {
        (
            (self.left + self.right) / 2.0,
            (self.top + self.bottom) / 2.0,
        )
    }
}

pub(super) fn bounds(strokes: &[Stroke], offsets: &[f64], selected: &[usize]) -> Option<Bounds> {
    let mut result: Option<Bounds> = None;

    for &index in selected {
        let stroke = strokes.get(index)?;
        let offset = offsets.get(index).copied().unwrap_or(0.0);

        let padding = stroke.style.render_width() / 2.0 + 8.0;

        for &(x, y) in &stroke.points {
            let y = y + offset;

            if let Some(b) = result.as_mut() {
                b.left = b.left.min(x - padding);
                b.right = b.right.max(x + padding);
                b.top = b.top.min(y - padding);
                b.bottom = b.bottom.max(y + padding);
            } else {
                result = Some(Bounds {
                    left: x - padding,
                    right: x + padding,
                    top: y - padding,
                    bottom: y + padding,
                });
            }
        }
    }

    result
}

fn inside_polygon(point: Point, path: &[Point]) -> bool {
    if path.len() < 3 {
        return false;
    }

    let mut inside = false;
    let mut previous = path[path.len() - 1];

    for &current in path {
        let (ax, ay) = previous;
        let (bx, by) = current;

        if (ay > point.1) != (by > point.1) && point.0 < (bx - ax) * (point.1 - ay) / (by - ay) + ax
        {
            inside = !inside;
        }

        previous = current;
    }

    inside
}

pub(super) fn select(path: &Stroke, strokes: &[Stroke], offsets: &[f64]) -> Vec<usize> {
    let mut edge = path.clone();
    edge.style.tool = PenTool::Eraser;

    if path.points.len() >= 3
        && let Some(&first) = path.points.first()
    {
        edge.points.push(first);
    }

    strokes
        .iter()
        .enumerate()
        .filter_map(|(index, stroke)| {
            let offset = offsets.get(index).copied().unwrap_or(0.0);

            let enclosed = stroke
                .points
                .iter()
                .any(|&(x, y)| inside_polygon((x, y + offset), &path.points));

            let hit = super::eraser::hits(&edge, stroke, offset);

            (enclosed || hit).then_some(index)
        })
        .collect()
}

pub(super) fn transformed(
    stroke: &Stroke,
    offset: f64,
    center: Point,
    scale: f64,
    delta: Point,
) -> Stroke {
    let mut result = stroke.clone();

    for point in &mut result.points {
        point.0 = center.0 + (point.0 - center.0) * scale + delta.0;

        point.1 = center.1 + (point.1 + offset - center.1) * scale + delta.1;
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_enclosed_strokes() {
        let path = Stroke::from(vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);

        let strokes = vec![
            Stroke::from(vec![(50.0, 50.0)]),
            Stroke::from(vec![(200.0, 200.0)]),
        ];

        assert_eq!(select(&path, &strokes, &[0.0, 0.0]), vec![0]);
    }

    #[test]
    fn selection_respects_anchor_offsets() {
        let path = Stroke::from(vec![(50.0, 100.0)]);
        let strokes = vec![Stroke::from(vec![(50.0, 20.0)])];

        assert_eq!(select(&path, &strokes, &[80.0]), vec![0]);
    }

    #[test]
    fn transformation_uses_document_coordinates() {
        let stroke = Stroke::from(vec![(10.0, 20.0)]);

        let result = transformed(&stroke, 30.0, (10.0, 50.0), 1.0, (15.0, 25.0));

        assert_eq!(result.points, vec![(25.0, 75.0)]);
    }

    #[test]
    fn resizing_preserves_stroke_style() {
        let stroke = Stroke::from(vec![(10.0, 20.0)]);

        let result = transformed(&stroke, 0.0, (0.0, 0.0), 2.0, (0.0, 0.0));

        assert_eq!(result.points, vec![(20.0, 40.0)]);
        assert_eq!(result.style, stroke.style);
    }
}
