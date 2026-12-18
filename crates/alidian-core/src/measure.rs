//! Measurements: what they are, the numbers they give, how those are
//! written, and how they are drawn.

use crate::camera::Camera;
use crate::gizmo::{Overlay, Vertex};
use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Point,
    Distance,
    Path,
    Area,
    Height,
    Angle,
    Slope,
}

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::Point, Kind::Distance, Kind::Path, Kind::Area, Kind::Height, Kind::Angle, Kind::Slope];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Point => "point",
            Kind::Distance => "distance",
            Kind::Path => "path",
            Kind::Area => "area",
            Kind::Height => "height",
            Kind::Angle => "angle",
            Kind::Slope => "slope",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Point => "Point",
            Kind::Distance => "Distance",
            Kind::Path => "Path",
            Kind::Area => "Area",
            Kind::Height => "Height",
            Kind::Angle => "Angle",
            Kind::Slope => "Slope",
        }
    }

    pub fn parse(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// Points a measurement of this kind takes before it finishes itself.
    /// `None` for kinds that grow until told to stop.
    pub fn takes(self) -> Option<usize> {
        match self {
            Kind::Point => Some(1),
            Kind::Distance | Kind::Height | Kind::Slope => Some(2),
            Kind::Angle => Some(3),
            Kind::Path | Kind::Area => None,
        }
    }

    /// Fewest points that make a measurement of this kind.
    pub fn needs(self) -> usize {
        match self {
            Kind::Path => 2,
            Kind::Area => 3,
            other => other.takes().unwrap_or(1),
        }
    }

    /// What to say when there are too few points to finish.
    pub fn too_few(self) -> &'static str {
        match self {
            Kind::Area => "An area needs at least three corners.",
            Kind::Path => "A path needs at least two points.",
            _ => "Click the remaining points first.",
        }
    }

    /// What the next click is for, given how many points are placed.
    pub fn hint(self, placed: usize) -> &'static str {
        match (self, placed) {
            (Kind::Point, _) => "Click a point.",
            (Kind::Distance | Kind::Height | Kind::Slope, 0) => "Click the first point.",
            (Kind::Distance | Kind::Height | Kind::Slope, _) => "Click the second point.",
            (Kind::Angle, 0) => "Click a point on the first arm.",
            (Kind::Angle, 1) => "Click the corner.",
            (Kind::Angle, _) => "Click a point on the second arm.",
            (Kind::Path, 0) | (Kind::Area, 0) => "Click the first point.",
            (Kind::Path, _) => "Click the next point. Enter finishes.",
            (Kind::Area, _) => "Click the next corner. Enter finishes.",
        }
    }
}

/// The numbers a measurement gives, in metres, square metres and degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Values {
    /// Length in space; for an area, the length of its outline.
    pub length: Option<f64>,
    /// Length as seen on a map.
    pub horizontal: Option<f64>,
    pub vertical: Option<f64>,
    /// Area of the surface itself.
    pub area: Option<f64>,
    /// Area as seen on a map.
    pub plan_area: Option<f64>,
    pub angle_deg: Option<f64>,
    pub slope_pct: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Measure {
    pub id: u64,
    pub kind: Kind,
    /// World coordinates.
    pub points: Vec<[f64; 3]>,
    pub name: String,
}

fn v(p: [f64; 3]) -> DVec3 {
    DVec3::from_array(p)
}

fn level(d: DVec3) -> f64 {
    d.x.hypot(d.y)
}

impl Measure {
    pub fn new(id: u64, kind: Kind, points: Vec<[f64; 3]>) -> Measure {
        Measure { id, kind, points, name: String::new() }
    }

    pub fn values(&self) -> Values {
        let p: Vec<DVec3> = self.points.iter().map(|p| v(*p)).collect();
        let mut out = Values::default();
        let steps = || p.windows(2).map(|w| w[1] - w[0]);
        match self.kind {
            Kind::Point => {}
            Kind::Distance | Kind::Slope => {
                if let [a, b] = p[..] {
                    let d = b - a;
                    out.length = Some(d.length());
                    out.horizontal = Some(level(d));
                    out.vertical = Some(d.z);
                    if self.kind == Kind::Slope {
                        let run = level(d);
                        out.angle_deg = Some(d.z.atan2(run).to_degrees());
                        out.slope_pct = (run > 1e-12).then(|| d.z / run * 100.0);
                    }
                }
            }
            Kind::Height => {
                if let [a, b] = p[..] {
                    out.vertical = Some((b.z - a.z).abs());
                    out.horizontal = Some(level(b - a));
                }
            }
            Kind::Path => {
                out.length = Some(steps().map(DVec3::length).sum());
                out.horizontal = Some(steps().map(level).sum());
            }
            Kind::Area => {
                if let Some(&first) = p.first() {
                    // Work relative to the first corner: world coordinates
                    // are large and their products would lose precision.
                    let rel: Vec<DVec3> = p.iter().map(|q| *q - first).collect();
                    let n = rel.len();
                    let mut normal = DVec3::ZERO;
                    let mut outline = 0.0;
                    for i in 0..n {
                        let (a, b) = (rel[i], rel[(i + 1) % n]);
                        normal += a.cross(b);
                        outline += (b - a).length();
                    }
                    out.area = Some(normal.length() * 0.5);
                    out.plan_area = Some(normal.z.abs() * 0.5);
                    out.length = Some(outline);
                }
            }
            Kind::Angle => {
                if let [a, corner, b] = p[..] {
                    let (u, w) = (a - corner, b - corner);
                    if u.length() > 1e-12 && w.length() > 1e-12 {
                        out.angle_deg = Some((u.dot(w) / (u.length() * w.length())).clamp(-1.0, 1.0).acos().to_degrees());
                    }
                }
            }
        }
        out
    }

    /// Where the measurement's label belongs, in world coordinates.
    pub fn anchor(&self) -> Option<[f64; 3]> {
        let p = &self.points;
        match self.kind {
            Kind::Angle => p.get(1).copied(),
            Kind::Path if p.len() > 2 => p.get(p.len() / 2).copied(),
            _ => {
                let n = p.len();
                (n > 0).then(|| [0, 1, 2].map(|k| p.iter().map(|q| q[k]).sum::<f64>() / n as f64))
            }
        }
    }
}

// --- writing numbers ---------------------------------------------------------

const FEET_PER_METRE: f64 = 3.280_839_895;
/// Shown where there is no number to show.
const NONE: &str = "\u{2013}";

/// The unit and the number of decimals lengths are written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Units {
    pub feet: bool,
    pub decimals: u8,
}

impl Default for Units {
    fn default() -> Units {
        Units { feet: false, decimals: 3 }
    }
}

pub const MAX_DECIMALS: u8 = 6;

impl Units {
    pub fn sanitized(self) -> Units {
        Units { feet: self.feet, decimals: self.decimals.min(MAX_DECIMALS) }
    }

    fn write(value: f64, decimals: u8, unit: &str) -> String {
        if !value.is_finite() {
            return NONE.to_string();
        }
        format!("{value:.*}{unit}", usize::from(decimals))
    }

    /// Areas, angles and percentages never need more than two decimals.
    fn short(&self) -> u8 {
        self.decimals.min(2)
    }

    pub fn length(&self, metres: f64) -> String {
        if self.feet {
            Units::write(metres * FEET_PER_METRE, self.decimals, " ft")
        } else {
            Units::write(metres, self.decimals, " m")
        }
    }

    pub fn area(&self, square_metres: f64) -> String {
        if self.feet {
            Units::write(square_metres * FEET_PER_METRE * FEET_PER_METRE, self.short(), " ft\u{b2}")
        } else {
            Units::write(square_metres, self.short(), " m\u{b2}")
        }
    }

    pub fn angle(&self, degrees: f64) -> String {
        Units::write(degrees, self.short(), "\u{b0}")
    }

    pub fn percent(&self, value: f64) -> String {
        Units::write(value, self.short(), " %")
    }

    /// A world coordinate, always in the file's own unit.
    pub fn coordinate(&self, value: f64) -> String {
        Units::write(value, self.decimals, "")
    }

    /// The labelled values of a measurement, the most telling one first.
    pub fn describe(&self, m: &Measure) -> Vec<(&'static str, String)> {
        let val = m.values();
        let len = |x: Option<f64>| x.map_or(NONE.to_string(), |x| self.length(x));
        match m.kind {
            Kind::Point => match m.points.first() {
                Some(p) => vec![("X", self.coordinate(p[0])), ("Y", self.coordinate(p[1])), ("Z", self.coordinate(p[2]))],
                None => Vec::new(),
            },
            Kind::Distance => vec![("Length", len(val.length)), ("On the level", len(val.horizontal)), ("Rise", len(val.vertical))],
            Kind::Path => vec![("Length", len(val.length)), ("On the level", len(val.horizontal))],
            Kind::Area => vec![
                ("Area", val.area.map_or(NONE.to_string(), |a| self.area(a))),
                ("Area on a map", val.plan_area.map_or(NONE.to_string(), |a| self.area(a))),
                ("Outline", len(val.length)),
            ],
            Kind::Height => vec![("Height", len(val.vertical)), ("On the level", len(val.horizontal))],
            Kind::Angle => vec![("Angle", val.angle_deg.map_or(NONE.to_string(), |a| self.angle(a)))],
            Kind::Slope => vec![
                ("Slope", val.slope_pct.map_or(NONE.to_string(), |s| self.percent(s))),
                ("Angle", val.angle_deg.map_or(NONE.to_string(), |a| self.angle(a))),
                ("Length", len(val.length)),
                ("On the level", len(val.horizontal)),
                ("Rise", len(val.vertical)),
            ],
        }
    }

    /// The one value written next to the measurement in the view.
    pub fn label(&self, m: &Measure) -> String {
        match m.kind {
            Kind::Point => m.name.clone(),
            _ => self.describe(m).into_iter().next().map(|(_, text)| text).unwrap_or_default(),
        }
    }
}

// --- drawing -----------------------------------------------------------------

const LINE: [u8; 4] = [240, 196, 80, 255];
const DRAFT: [u8; 4] = [240, 196, 80, 170];
const FILL: [u8; 4] = [240, 196, 80, 36];
const HANDLE: [u8; 4] = [250, 250, 250, 255];
/// Half the width of a drawn line and half the side of a handle, in pixels.
const HALF_LINE_PX: f32 = 1.25;
const HALF_HANDLE_PX: f32 = 3.5;

/// Draws measurements for one view. Positions go out relative to the eye.
pub struct Pen<'a> {
    camera: &'a Camera,
    eye: Vec3,
    px_per_unit: f32,
    out: Overlay,
}

impl<'a> Pen<'a> {
    pub fn new(camera: &'a Camera, viewport_h: f32) -> Pen<'a> {
        Pen { camera, eye: camera.eye(), px_per_unit: camera.px_per_unit(viewport_h).max(1e-9), out: Overlay::default() }
    }

    /// World size of a pixel at a place.
    fn px(&self, at: Vec3) -> f32 {
        if self.camera.ortho {
            1.0 / self.px_per_unit
        } else {
            (at - self.eye).dot(self.camera.forward()).max(1e-4) / self.px_per_unit
        }
    }

    fn tri(&mut self, corners: [Vec3; 3], rgba: [u8; 4]) {
        for c in corners {
            self.out.tris.push(Vertex { pos: (c - self.eye).to_array(), rgba });
        }
    }

    /// A line of constant width on screen.
    pub fn segment(&mut self, a: Vec3, b: Vec3, rgba: [u8; 4]) {
        self.segment_px(a, b, rgba, HALF_LINE_PX);
    }

    /// A line `half_px` pixels either side of its middle, at any distance.
    pub fn segment_px(&mut self, a: Vec3, b: Vec3, rgba: [u8; 4], half_px: f32) {
        let along = b - a;
        let side = along.cross(self.camera.forward()).normalize_or(self.camera.right());
        let (wa, wb) = (side * (half_px * self.px(a)), side * (half_px * self.px(b)));
        self.tri([a - wa, a + wa, b + wb], rgba);
        self.tri([a - wa, b + wb, b - wb], rgba);
    }

    /// A small square that faces the view.
    pub fn handle(&mut self, at: Vec3, rgba: [u8; 4]) {
        self.square(at, rgba, HALF_HANDLE_PX);
    }

    fn square(&mut self, at: Vec3, rgba: [u8; 4], half_px: f32) {
        let r = half_px * self.px(at);
        let (x, y) = (self.camera.right() * r, self.camera.up() * r);
        self.tri([at - x - y, at + x - y, at + x + y], rgba);
        self.tri([at - x - y, at + x + y, at - x + y], rgba);
    }

    /// A round dot `half_px` pixels across its middle, facing the view.
    pub fn dot(&mut self, at: Vec3, rgba: [u8; 4], half_px: f32) {
        const SIDES: usize = 12;
        let r = half_px * self.px(at);
        let (x, y) = (self.camera.right() * r, self.camera.up() * r);
        let rim = |k: usize| {
            let a = k as f32 / SIDES as f32 * std::f32::consts::TAU;
            at + x * a.cos() + y * a.sin()
        };
        for k in 0..SIDES {
            self.tri([at, rim(k), rim(k + 1)], rgba);
        }
    }

    /// One measurement, finished or not. `closing` adds the pointer's place
    /// as a further point of a draft.
    pub fn measure(&mut self, kind: Kind, points: &[Vec3], draft: bool) {
        let colour = if draft { DRAFT } else { LINE };
        let closed = kind == Kind::Area && points.len() >= 3;
        if closed {
            // A light fill, fanned from the first corner. Good enough to show
            // which side is inside; the numbers do not depend on it.
            for pair in points[1..].windows(2) {
                self.tri([points[0], pair[0], pair[1]], FILL);
            }
        }
        for pair in points.windows(2) {
            self.segment(pair[0], pair[1], colour);
        }
        if closed {
            self.segment(points[points.len() - 1], points[0], colour);
        }
        for &p in points {
            self.handle(p, HANDLE);
        }
    }

    /// A filled triangle.
    pub fn fill(&mut self, corners: [Vec3; 3], rgba: [u8; 4]) {
        self.tri(corners, rgba);
    }

    pub fn finish(self) -> Overlay {
        self.out
    }
}

/// Text placed in a view.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// Canvas pixels from the top left.
    pub x: f32,
    pub y: f32,
    /// False when its place is behind the camera or outside its view.
    pub visible: bool,
    pub text: String,
}
