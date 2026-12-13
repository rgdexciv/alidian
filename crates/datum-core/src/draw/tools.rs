//! The drawing tools: what each is called, what it asks for next, and how
//! the points placed with it become a shape.

use super::geom;
use super::Shape;
use glam::{DVec2, DVec3};

/// A box with no points inside is drawn this tall.
pub const DEFAULT_BOX_HEIGHT: f64 = 1.5;
/// The least height a box fitted to points is given.
pub const LEAST_BOX_HEIGHT: f64 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Polyline,
    Polygon,
    Cuboid,
    Arc,
    Spline,
    Edit,
    Cut,
}

impl ToolKind {
    pub const ALL: [ToolKind; 7] = [ToolKind::Polyline, ToolKind::Polygon, ToolKind::Cuboid, ToolKind::Arc, ToolKind::Spline, ToolKind::Edit, ToolKind::Cut];

    pub fn title(self) -> &'static str {
        match self {
            ToolKind::Polyline => "Line",
            ToolKind::Polygon => "Polygon",
            ToolKind::Cuboid => "Box",
            ToolKind::Arc => "Arc",
            ToolKind::Spline => "Curve",
            ToolKind::Edit => "Edit",
            ToolKind::Cut => "Cut",
        }
    }

    /// The command that picks the tool up.
    pub fn command(self) -> &'static str {
        match self {
            ToolKind::Polyline => "draw.polyline",
            ToolKind::Polygon => "draw.polygon",
            ToolKind::Cuboid => "draw.cuboid",
            ToolKind::Arc => "draw.arc",
            ToolKind::Spline => "draw.spline",
            ToolKind::Edit => "draw.edit",
            ToolKind::Cut => "draw.cut",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            ToolKind::Polyline => "polyline",
            ToolKind::Polygon => "polygon",
            ToolKind::Cuboid => "cuboid",
            ToolKind::Arc => "arc",
            ToolKind::Spline => "spline",
            ToolKind::Edit => "vertex",
            ToolKind::Cut => "cut",
        }
    }

    /// Points that finish the shape by themselves, when there is a set number.
    pub fn takes(self) -> Option<usize> {
        match self {
            ToolKind::Cuboid | ToolKind::Arc => Some(3),
            _ => None,
        }
    }

    /// What the tool wants next, with `placed` points down.
    pub fn hint(self, placed: usize) -> &'static str {
        match (self, placed) {
            (ToolKind::Polyline, 0) => "Click where the line starts.",
            (ToolKind::Polyline, 1) => "Click the next point.",
            (ToolKind::Polyline, _) => "Click more points; Enter or a double click finishes.",
            (ToolKind::Polygon, 0) => "Click the first corner.",
            (ToolKind::Polygon, 1 | 2) => "Click the next corner.",
            (ToolKind::Polygon, _) => "Click more corners; Enter, a double click or the first corner closes it.",
            (ToolKind::Cuboid, 0) => "Click one end of the box's long side.",
            (ToolKind::Cuboid, 1) => "Click the other end of that side.",
            (ToolKind::Cuboid, _) => "Click how far the box reaches sideways.",
            (ToolKind::Arc, 0) => "Click where the arc starts.",
            (ToolKind::Arc, 1) => "Click a point the arc passes through.",
            (ToolKind::Arc, _) => "Click where the arc ends.",
            (ToolKind::Spline, 0) => "Click where the curve starts.",
            (ToolKind::Spline, _) => "Click the points the curve passes through; Enter finishes.",
            (ToolKind::Edit, _) => "Click an object to select it, Shift for more. Drag a corner to move it; a middle handle adds one.",
            (ToolKind::Cut, 0) => "Click on a line where to cut it, or click the start of a cut across a polygon.",
            (ToolKind::Cut, _) => "Click the end of the cut, beyond the polygon's other side.",
        }
    }
}

/// A line or polygon with its repeated corners taken out, or why it is no
/// longer one: a line needs two different corners; a polygon three that do
/// not lie on one line, with sides that do not cross.
pub fn clean(shape: &Shape) -> Result<Shape, String> {
    match shape {
        Shape::Polyline { points } => {
            let pts = geom::dedup(&points.iter().map(|p| DVec3::from(*p)).collect::<Vec<_>>(), 1e-6);
            if pts.len() < 2 {
                return Err("a line needs two different corners".into());
            }
            Ok(Shape::Polyline { points: pts.iter().map(|p| p.to_array()).collect() })
        }
        Shape::Polygon { points } => {
            let mut pts = geom::dedup(&points.iter().map(|p| DVec3::from(*p)).collect::<Vec<_>>(), 1e-6);
            if pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length() <= 1e-6 {
                pts.pop();
            }
            if pts.len() < 3 {
                return Err("a polygon needs three different corners".into());
            }
            if geom::self_crossing(&pts, true) {
                return Err("its sides would cross".into());
            }
            if geom::area(&pts.iter().map(|p| p.truncate()).collect::<Vec<DVec2>>()).abs() <= 1e-9 {
                return Err("its corners would lie on one line".into());
            }
            Ok(Shape::Polygon { points: pts.iter().map(|p| p.to_array()).collect() })
        }
        Shape::Cuboid { size, .. } if size.iter().any(|v| !(v.is_finite() && *v > 0.0)) => Err("a box needs some size in every direction".into()),
        Shape::Cuboid { .. } => Ok(shape.clone()),
    }
}

/// Turn the points placed with a drawing tool into a shape. `span` gives the
/// lowest and highest height of the cloud's points over a footprint (four
/// corners in plan), when there are any; boxes are fitted to it.
pub fn finish(kind: ToolKind, placed: &[DVec3], tolerance: f64, span: &dyn Fn(&[DVec3; 4]) -> Option<(f64, f64)>) -> Result<Shape, String> {
    let points = geom::dedup(placed, 1e-6);
    let arrays = |pts: &[DVec3]| pts.iter().map(|p| p.to_array()).collect::<Vec<_>>();
    match kind {
        ToolKind::Polyline => {
            if points.len() < 2 {
                return Err("A line needs two different points.".into());
            }
            Ok(Shape::Polyline { points: arrays(&points) })
        }
        ToolKind::Polygon => {
            let mut points = points;
            if points.len() > 2 && (points[0] - points[points.len() - 1]).length() <= 1e-6 {
                points.pop();
            }
            if points.len() < 3 {
                return Err("A polygon needs three different corners.".into());
            }
            if geom::self_crossing(&points, true) {
                return Err("The outline crosses itself. Draw it so its sides do not cross.".into());
            }
            if geom::area(&points.iter().map(|p| p.truncate()).collect::<Vec<DVec2>>()) <= 1e-9 {
                return Err("These corners lie on one line, so they enclose nothing.".into());
            }
            Ok(Shape::Polygon { points: arrays(&points) })
        }
        ToolKind::Cuboid => {
            let [a, b, c] = <[DVec3; 3]>::try_from(placed.get(..3).ok_or("A box needs three clicks.")?).map_err(|_| "A box needs three clicks.")?;
            let along = (b - a).truncate();
            let length = along.length();
            if length < 1e-3 {
                return Err("A box needs some length: click two different ends.".into());
            }
            let dir = along / length;
            let side = DVec2::new(-dir.y, dir.x);
            let width = (c - a).truncate().dot(side);
            if width.abs() < 1e-3 {
                return Err("A box needs some width: click away from its first side.".into());
            }
            let middle = a.truncate() + dir * (length / 2.0) + side * (width / 2.0);
            let footprint = [0.0, 1.0, 2.0, 3.0].map(|k: f64| {
                let (u, w) = ([-0.5, 0.5, 0.5, -0.5][k as usize], [-0.5, -0.5, 0.5, 0.5][k as usize]);
                let p = middle + dir * (u * length) + side * (w * width.abs()) * width.signum();
                DVec3::new(p.x, p.y, 0.0)
            });
            let (low, height) = match span(&footprint) {
                Some((lo, hi)) if hi.is_finite() && lo.is_finite() && hi >= lo => (lo, (hi - lo).max(LEAST_BOX_HEIGHT)),
                _ => (a.z.min(b.z).min(c.z), DEFAULT_BOX_HEIGHT),
            };
            Ok(Shape::Cuboid { center: [middle.x, middle.y, low + height / 2.0], size: [length, width.abs(), height], yaw: dir.y.atan2(dir.x) })
        }
        ToolKind::Arc => {
            let [a, m, b] = <[DVec3; 3]>::try_from(placed.get(..3).ok_or("An arc needs three clicks.")?).map_err(|_| "An arc needs three clicks.")?;
            Ok(Shape::Polyline { points: arrays(&geom::arc(a, m, b, tolerance)?) })
        }
        ToolKind::Spline => {
            if points.len() < 2 {
                return Err("A curve needs two different points.".into());
            }
            Ok(Shape::Polyline { points: arrays(&geom::spline(&points, tolerance)) })
        }
        ToolKind::Edit | ToolKind::Cut => Err("This tool changes shapes; it does not make them.".into()),
    }
}
