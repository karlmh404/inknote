use super::Point;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PenColor {
    Black,
    #[default]
    Blue,
    Red,
    Green,
    Purple,
}

impl PenColor {
    pub(super) fn rgb(self) -> (f64, f64, f64) {
        match self {
            Self::Black => (0.13, 0.13, 0.13),
            Self::Blue => (0.12, 0.42, 0.85),
            Self::Red => (0.82, 0.23, 0.22),
            Self::Green => (0.15, 0.50, 0.30),
            Self::Purple => (0.53, 0.27, 0.71),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct PenStyle {
    pub(super) color: PenColor,
    pub(super) width: u8,
}

impl Default for PenStyle {
    fn default() -> Self {
        Self {
            color: PenColor::Blue,
            width: 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "StrokeData")]
pub(crate) struct Stroke {
    pub(super) points: Vec<Point>,
    pub(super) style: PenStyle,
}

// Older notes stored strokes as arrays of points.
#[derive(Deserialize)]
#[serde(untagged)]
enum StrokeData {
    Styled { points: Vec<Point>, style: PenStyle },
    Legacy(Vec<Point>),
}

impl From<StrokeData> for Stroke {
    fn from(data: StrokeData) -> Self {
        match data {
            StrokeData::Styled { points, style } => Self { points, style },
            StrokeData::Legacy(points) => Self::from(points),
        }
    }
}

impl From<Vec<Point>> for Stroke {
    fn from(points: Vec<Point>) -> Self {
        Self {
            points,
            style: PenStyle::default(),
        }
    }
}

impl Stroke {
    pub(super) fn is_valid(&self) -> bool {
        !self.points.is_empty()
            && (1..=12).contains(&self.style.width)
            && self
                .points
                .iter()
                .all(|&(x, y)| x.is_finite() && y.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_stroke_gets_default_style() {
        let stroke: Stroke = serde_json::from_str("[[10.0,20.0]]").unwrap();

        assert_eq!(stroke.style, PenStyle::default());
        assert_eq!(stroke.points, vec![(10.0, 20.0)]);
    }

    #[test]
    fn styled_stroke_round_trip() {
        let stroke = Stroke {
            points: vec![(10.0, 20.0), (30.0, 40.0)],
            style: PenStyle {
                color: PenColor::Red,
                width: 8,
            },
        };

        let json = serde_json::to_string(&stroke).unwrap();
        let restored: Stroke = serde_json::from_str(&json).unwrap();

        assert_eq!(stroke, restored);
    }

    #[test]
    fn invalid_pen_width_is_rejected() {
        let mut stroke = Stroke::from(vec![(10.0, 20.0)]);
        stroke.style.width = 0;

        assert!(!stroke.is_valid());
    }
}
