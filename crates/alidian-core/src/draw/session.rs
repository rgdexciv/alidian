//! The drawing in the session: the tool in hand, what is selected, where a
//! click lands, how clicks, drags and keys reach the tools, the commands,
//! and how objects are drawn over the cloud.

use super::geom::{self, cuboid_corners, Cut};
use super::ops;
use super::snap::{nearest_on_segment, to_angle, to_grid};
use super::tools::{self, ToolKind};
use super::{History, Ids, Object, ObjectId, Objects, Shape};
use crate::gizmo::{self, Overlay};
use crate::measure::Pen;
use crate::pick;
use crate::session::{split_key, Session};
use glam::{DVec2, DVec3, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

/// Points a line given by coordinates may have.
pub const MOST_LINE_POINTS: usize = 10_000;
/// Corners a polygon given by coordinates may have: its crossing check grows
/// with their square.
pub const MOST_POLYGON_CORNERS: usize = 2_000;
/// Points a curve given by coordinates may pass through: each span becomes
/// up to a thousand points.
pub const MOST_CURVE_POINTS: usize = 500;
/// Points a finished drawing given by coordinates may have.
pub const MOST_DRAWN_POINTS: usize = 50_000;

/// What snaps, how near counts, and how finely curves are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawSettings {
    /// All snapping on or off.
    pub snap: bool,
    pub vertex: bool,
    pub midpoint: bool,
    pub edge: bool,
    pub cloud: bool,
    /// Heights taken from the ground under each place.
    pub ground: bool,
    pub grid: bool,
    pub angle: bool,
    /// How near the pointer a place must be to snap, in pixels.
    pub tolerance_px: f32,
    pub angle_step: f64,
    /// How far a curve's chords may stray from it, in metres.
    pub curve_tolerance: f64,
}

impl Default for DrawSettings {
    fn default() -> DrawSettings {
        DrawSettings { snap: true, vertex: true, midpoint: true, edge: true, cloud: true, ground: false, grid: false, angle: false, tolerance_px: 10.0, angle_step: 15.0, curve_tolerance: 0.05 }
    }
}

impl DrawSettings {
    pub fn sanitized(self) -> DrawSettings {
        let d = DrawSettings::default();
        let within = |v: f64, lo: f64, hi: f64, or: f64| if v.is_finite() { v.clamp(lo, hi) } else { or };
        DrawSettings {
            tolerance_px: if self.tolerance_px.is_finite() { self.tolerance_px.clamp(2.0, 40.0) } else { d.tolerance_px },
            angle_step: within(self.angle_step, 1.0, 90.0, d.angle_step),
            curve_tolerance: within(self.curve_tolerance, 0.001, 1.0, d.curve_tolerance),
            ..self
        }
    }
}

/// Where a snapped place came from. Grid, angle and ground snapping adjust
/// the place found; they are not places of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Vertex,
    Midpoint,
    Edge,
    Cloud,
    /// On the working plane: no object or point near enough.
    Plane,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub point: DVec3,
    pub kind: SnapKind,
}

/// A press on a corner or a middle handle with the edit tool.
#[derive(Clone, Debug)]
pub(crate) struct Grab {
    view: usize,
    /// Where the pressed corner (or middle) was when the press began.
    start: DVec3,
    /// The objects the drag changes, as they were before it.
    before: Vec<Object>,
    /// The corner pressed on.
    corner: Option<(ObjectId, usize)>,
    /// The side whose middle was pressed: a corner goes in there.
    insert: Option<(ObjectId, usize)>,
    /// The press selected a corner that was not selected before.
    fresh: bool,
    /// Shift was held.
    add: bool,
    moved: bool,
}

#[derive(Debug)]
pub struct Drawing {
    pub objects: Objects,
    pub history: History,
    pub(crate) ids: Ids,
    pub selected: BTreeSet<ObjectId>,
    /// Selected corners: object and corner number.
    pub vertices: BTreeSet<(ObjectId, usize)>,
    pub tool: Option<ToolKind>,
    pub draft: Vec<DVec3>,
    pub hover: Option<Snap>,
    pub settings: DrawSettings,
    /// How far `draw.offset` moves a copy, in metres.
    pub offset: f64,
    pub(crate) grab: Option<Grab>,
    /// When and where the last click with a drawing tool was, for double clicks.
    last_click: Option<(f64, f32, f32)>,
    /// Fields of an opened project this version does not know, written back on saving.
    pub(crate) extra: serde_json::Map<String, Value>,
    /// The names of the steps an opened project was made with.
    pub(crate) earlier: Vec<String>,
    /// The project as it was before one was opened, for undoing the open.
    pub(crate) before_open: Option<String>,
    /// What the Draw panel's list shows: which groups are open, how many rows.
    pub(crate) listing: super::panels::Listing,
}

impl Default for Drawing {
    fn default() -> Drawing {
        Drawing {
            objects: Objects::default(),
            history: History::default(),
            ids: Ids::new(0),
            selected: BTreeSet::new(),
            vertices: BTreeSet::new(),
            tool: None,
            draft: Vec::new(),
            hover: None,
            settings: DrawSettings::default(),
            offset: 1.0,
            grab: None,
            last_click: None,
            extra: serde_json::Map::new(),
            before_open: None,
            earlier: Vec::new(),
            listing: super::panels::Listing::default(),
        }
    }
}

/// Two clicks closer in time than this, and in nearly one place, are a double click.
const DOUBLE_CLICK_MS: f64 = 350.0;
/// How far apart in pixels the two clicks of a double click may be.
const DOUBLE_CLICK_PX: f32 = 6.0;

pub(crate) const LINE: [u8; 4] = [242, 190, 70, 255];
pub(crate) const POLY: [u8; 4] = [86, 204, 168, 255];
pub(crate) const POLY_FILL: [u8; 4] = [86, 204, 168, 60];
pub(crate) const BOX: [u8; 4] = [118, 168, 255, 255];
const PICKED: [u8; 4] = [255, 255, 255, 255];
const HANDLE: [u8; 4] = [255, 255, 255, 230];
const MIDDLE: [u8; 4] = [255, 255, 255, 120];
const DRAFT: [u8; 4] = [255, 214, 120, 200];
const SNAP_MARK: [u8; 4] = [255, 92, 92, 255];
/// A review comment's pin: open, and resolved.
const ISSUE: [u8; 4] = [255, 176, 32, 255];
const ISSUE_DONE: [u8; 4] = [150, 154, 160, 200];
const LINK: [u8; 4] = [235, 235, 235, 170];

/// The corners of a shape, a box's eight among them.
pub(crate) fn corners(shape: &Shape) -> Vec<DVec3> {
    match shape {
        Shape::Polyline { points } | Shape::Polygon { points } => points.iter().map(|p| DVec3::from(*p)).collect(),
        Shape::Cuboid { center, size, yaw } => cuboid_corners(DVec3::from(*center), DVec3::from(*size), *yaw).to_vec(),
    }
}

/// The sides of a shape as pairs of corners.
pub(crate) fn sides(shape: &Shape) -> Vec<(DVec3, DVec3)> {
    let c = corners(shape);
    match shape {
        Shape::Polyline { .. } => c.windows(2).map(|w| (w[0], w[1])).collect(),
        Shape::Polygon { .. } => (0..c.len()).map(|i| (c[i], c[(i + 1) % c.len()])).collect(),
        Shape::Cuboid { .. } => super::export::BOX_EDGES.iter().filter_map(|&(a, b)| Some((*c.get(a)?, *c.get(b)?))).collect(),
    }
}

/// A line or polygon like `shape`, through other points.
fn with_points(shape: &Shape, points: Vec<DVec3>) -> Shape {
    let points = points.into_iter().map(|p| p.to_array()).collect();
    match shape {
        Shape::Polygon { .. } => Shape::Polygon { points },
        _ => Shape::Polyline { points },
    }
}

/// A side drawn in dashes 8 pixels long with 6 between.
fn dashed(pen: &mut Pen, camera: &crate::camera::Camera, height: f32, a: Vec3, b: Vec3, rgba: [u8; 4]) {
    let per_unit = camera.px_per_unit(height).max(1e-9);
    let middle = (a + b) * 0.5;
    let per_px = if camera.ortho { 1.0 / per_unit } else { (middle - camera.eye()).dot(camera.forward()).max(1e-4) / per_unit };
    let (dash, gap) = (8.0 * per_px, 6.0 * per_px);
    let len = (b - a).length();
    if !(len.is_finite() && len > 0.0 && dash > 0.0) {
        pen.segment(a, b, rgba);
        return;
    }
    let dir = (b - a) / len;
    let mut t = 0.0;
    for _ in 0..2000 {
        if t >= len {
            break;
        }
        let end = (t + dash).min(len);
        pen.segment(a + dir * t, a + dir * end, rgba);
        t = end + gap;
    }
}

fn dist(a: (f32, f32), x: f32, y: f32) -> f32 {
    ((a.0 - x).powi(2) + (a.1 - y).powi(2)).sqrt()
}

impl Session {
    /// The drawing, for reading.
    pub fn drawing(&self) -> &Drawing {
        &self.drawing
    }

    /// Ids made in this session start with this, from the page's random
    /// numbers, so they never clash with another session's.
    pub fn seed(&mut self, hi: u32, lo: u32) {
        self.drawing.ids = Ids::new(u64::from(hi) << 32 | u64::from(lo));
    }

    /// Milliseconds since the session began, for the history.
    pub(crate) fn now(&self) -> u64 {
        self.clock_ms.max(0.0) as u64
    }

    fn local(&self, p: DVec3) -> Vec3 {
        self.to_local(p.to_array())
    }

    /// Whether an object shows now: one that belongs to a frame shows on that frame only.
    pub(crate) fn shown(&self, o: &Object) -> bool {
        let on_frame = match (o.frame, &self.recording) {
            (Some(frame), Some(rec)) => rec.current == frame,
            _ => true,
        };
        on_frame && self.track_shows(o)
    }

    /// Pick a drawing tool up, or put it down. Picking one up puts any
    /// measuring tool down and brings the Draw panel forward.
    pub(crate) fn take_draw_tool(&mut self, kind: Option<ToolKind>) {
        self.grab_release();
        if let Some(kind) = kind {
            self.take_tool(None);
            // A painting tool's options (label, brush, ground) are in the Labels panel.
            self.dock.show(if kind.paints() { "labels" } else { "draw" });
            self.touch("layout");
        }
        let d = &mut self.drawing;
        d.tool = kind;
        d.draft.clear();
        d.hover = None;
        d.grab = None;
        self.touch("draw");
    }

    /// Where a place is on the screen, in a view.
    fn screen(&self, view: usize, p: DVec3) -> Option<(f32, f32)> {
        let port = self.viewports().get(view)?;
        let r = port.rect;
        let (u, v) = port.camera.project(self.local(p), r[2] / r[3].max(1.0))?;
        Some((r[0] + u * r[2], r[1] + v * r[3]))
    }

    /// Every loaded point that no clip hides and that lies in one of the
    /// windows in plan (lowest and highest corner), in world coordinates.
    /// Every loaded part of the shown scenes counts, whatever the view shows,
    /// and parts whose cube misses every window are not read at all.
    pub(crate) fn points_near(&self, windows: &[(DVec2, DVec2)], mut each: impl FnMut(DVec3)) {
        if windows.is_empty() {
            return;
        }
        let shown = self.recording.as_ref().map(|r| r.shown_scenes());
        for key in self.loaded_keys() {
            let (scene_id, node_id) = split_key(key);
            if shown.as_ref().is_some_and(|s| !s.contains(&scene_id)) {
                continue;
            }
            let (Some(held), Some(scene)) = (self.node(key), self.scene(scene_id)) else {
                continue;
            };
            let o = scene.tree.origin;
            if let Some(node) = scene.tree.nodes.get(node_id as usize) {
                let lo = DVec2::new(o[0] + f64::from(node.min[0]), o[1] + f64::from(node.min[1]));
                let hi = lo + DVec2::splat(f64::from(node.size));
                if !windows.iter().any(|(a, b)| lo.x <= b.x && hi.x >= a.x && lo.y <= b.y && hi.y >= a.y) {
                    continue;
                }
            }
            for p in &held.points.pos {
                let w = [o[0] + f64::from(p[0]), o[1] + f64::from(p[1]), o[2] + f64::from(p[2])];
                let plan = DVec2::new(w[0], w[1]);
                if windows.iter().any(|(a, b)| plan.cmpge(*a).all() && plan.cmple(*b).all()) && self.clip_shows(w) {
                    each(DVec3::from(w));
                }
            }
        }
    }

    /// The ground under each place in plan: the 10th percentile height of
    /// the points within a metre, or `None` where there are none. One pass
    /// over the points, however many places.
    pub fn grounds_at(&self, places: &[DVec2]) -> Vec<Option<f64>> {
        let cell = |p: DVec2| (p.x.floor() as i64, p.y.floor() as i64);
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in places.iter().enumerate() {
            if p.is_finite() {
                cells.entry(cell(*p)).or_default().push(i);
            }
        }
        let mut heights: Vec<Vec<f64>> = vec![Vec::new(); places.len()];
        let windows: Vec<(DVec2, DVec2)> = places.iter().filter(|p| p.is_finite()).map(|p| (*p - DVec2::ONE, *p + DVec2::ONE)).collect();
        self.points_near(&windows, |w| {
            let (cx, cy) = cell(w.truncate());
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for &i in cells.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                        if (w.truncate() - places[i]).length_squared() <= 1.0 {
                            heights[i].push(w.z);
                        }
                    }
                }
            }
        });
        heights
            .into_iter()
            .map(|mut h| {
                if h.is_empty() {
                    return None;
                }
                h.sort_by(f64::total_cmp);
                h.get(h.len() / 10).copied()
            })
            .collect()
    }

    pub fn ground_at(&self, at: DVec2) -> Option<f64> {
        self.grounds_at(&[at]).into_iter().next().flatten()
    }

    /// The lowest and highest of the points standing over a footprint (5th
    /// and 95th percentile), when there are at least five.
    fn height_span(&self, footprint: &[DVec3; 4]) -> Option<(f64, f64)> {
        let ring: Vec<DVec2> = footprint.iter().map(|p| p.truncate()).collect();
        let inside = |q: DVec2| {
            let mut sign = 0.0;
            for i in 0..4 {
                let s = (ring[(i + 1) % 4] - ring[i]).perp_dot(q - ring[i]);
                if s != 0.0 {
                    if sign != 0.0 && s.signum() != sign {
                        return false;
                    }
                    sign = s.signum();
                }
            }
            true
        };
        let mut heights: Vec<f64> = Vec::new();
        let (lo, hi) = ring.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        self.points_near(&[(lo, hi)], |w| {
            if inside(w.truncate()) {
                heights.push(w.z);
            }
        });
        if heights.len() < 5 {
            return None;
        }
        heights.sort_by(f64::total_cmp);
        Some((heights[heights.len() / 20], heights[heights.len() * 19 / 20]))
    }

    /// Where a click at (`x`, `y`) in `view` lands: on a drawn corner, a
    /// side's middle, a side, or a cloud point within the snap reach;
    /// otherwise on the working plane (the height of `from`, else the ground
    /// under the pointer). Grid, angle and ground snapping then adjust it.
    pub fn snap(&self, view: usize, x: f32, y: f32, from: Option<DVec3>) -> Option<Snap> {
        self.snap_skipping(view, x, y, from, &[])
    }

    /// As `snap`, leaving out the corners in `skip` and the sides of their objects.
    fn snap_skipping(&self, view: usize, x: f32, y: f32, from: Option<DVec3>, skip: &[(ObjectId, usize)]) -> Option<Snap> {
        if !(x.is_finite() && y.is_finite()) {
            return None;
        }
        let port = self.viewports().get(view)?;
        let set = self.drawing.settings;
        let reach = set.tolerance_px;
        let near = |p: DVec3| self.screen(view, p).map(|s| dist(s, x, y)).filter(|d| *d <= reach);
        let offer = |d: f32, snap: Snap, found: &mut Option<(f32, Snap)>| {
            if found.is_none_or(|(best, _)| d < best) {
                *found = Some((d, snap));
            }
        };
        let objects: Vec<&Object> = self.drawing.objects.iter().filter(|o| self.shown(o)).collect();
        let mut found: Option<(f32, Snap)> = None;
        if set.snap && set.vertex {
            for o in &objects {
                for (i, c) in corners(&self.shape_now(o)).into_iter().enumerate() {
                    if skip.iter().any(|(id, k)| *id == o.id && *k == i) {
                        continue;
                    }
                    if let Some(d) = near(c) {
                        offer(d, Snap { point: c, kind: SnapKind::Vertex }, &mut found);
                    }
                }
            }
        }
        let moving = |o: &Object| skip.iter().any(|(id, _)| *id == o.id);
        if found.is_none() && set.snap && set.midpoint {
            for o in objects.iter().filter(|o| !moving(o)) {
                for (a, b) in sides(&self.shape_now(o)) {
                    if let Some(d) = near((a + b) / 2.0) {
                        offer(d, Snap { point: (a + b) / 2.0, kind: SnapKind::Midpoint }, &mut found);
                    }
                }
            }
        }
        if found.is_none() && set.snap && set.edge {
            let at = DVec2::new(f64::from(x), f64::from(y));
            for o in objects.iter().filter(|o| !moving(o)) {
                for (a, b) in sides(&self.shape_now(o)) {
                    let (Some(sa), Some(sb)) = (self.screen(view, a), self.screen(view, b)) else {
                        continue;
                    };
                    let (t, q) = nearest_on_segment(at, DVec2::new(f64::from(sa.0), f64::from(sa.1)), DVec2::new(f64::from(sb.0), f64::from(sb.1)));
                    let d = (q - at).length() as f32;
                    if d <= reach {
                        // The share along the side on screen is not the share in the
                        // world when the view is in perspective: take the place on
                        // the side nearest the pointer's ray instead.
                        let point = self.on_side_under(view, x, y, a, b).unwrap_or(a + (b - a) * t);
                        offer(d, Snap { point, kind: SnapKind::Edge }, &mut found);
                    }
                }
            }
        }
        if found.is_none() && set.snap && set.cloud {
            if let Some(hit) = pick::pick(self, view, x, y, reach) {
                found = Some((0.0, Snap { point: DVec3::from(hit.world), kind: SnapKind::Cloud }));
            }
        }
        let mut snap = match found {
            Some((_, s)) => s,
            None => self.on_plane(view, x, y, from)?,
        };
        if set.snap && set.grid && matches!(snap.kind, SnapKind::Plane | SnapKind::Cloud) {
            let origin = DVec3::from(self.origin());
            snap.point = to_grid(snap.point - origin, f64::from(gizmo::grid_spacing(port.camera.dist))) + origin;
        }
        if set.snap && set.angle {
            if let Some(f) = from {
                snap.point = to_angle(f, snap.point, set.angle_step);
            }
        }
        if set.snap && set.ground && snap.kind != SnapKind::Vertex {
            if let Some(z) = self.ground_at(snap.point.truncate()) {
                snap.point.z = z;
            }
        }
        snap.point.is_finite().then_some(snap)
    }

    /// The place on the side from `a` to `b` nearest the pointer's ray.
    fn on_side_under(&self, view: usize, x: f32, y: f32, a: DVec3, b: DVec3) -> Option<DVec3> {
        let port = self.viewports().get(view)?;
        let r = port.rect;
        let (o, d) = port.camera.ray((x - r[0]) / r[2].max(1.0), (y - r[1]) / r[3].max(1.0), r[2] / r[3].max(1.0));
        let (o, d) = (o.as_dvec3() + DVec3::from(self.origin()), d.as_dvec3());
        let (u, w) = (b - a, a - o);
        let (uu, ud, dd, uw, dw) = (u.dot(u), u.dot(d), d.dot(d), u.dot(w), d.dot(w));
        let den = uu * dd - ud * ud;
        if !(den.is_finite() && den.abs() > 1e-12) {
            return None;
        }
        let share = ((ud * dw - dd * uw) / den).clamp(0.0, 1.0);
        let p = a + u * share;
        p.is_finite().then_some(p)
    }

    /// Where the pointer's ray meets the working plane: level with `from`,
    /// or with nothing placed yet, the ground under the pointer. `None` when
    /// the ray runs along the plane or away from it.
    fn on_plane(&self, view: usize, x: f32, y: f32, from: Option<DVec3>) -> Option<Snap> {
        let port = self.viewports().get(view)?;
        let r = port.rect;
        let (o, d) = port.camera.ray((x - r[0]) / r[2].max(1.0), (y - r[1]) / r[3].max(1.0), r[2] / r[3].max(1.0));
        let origin = self.origin();
        let meet = |height: f64| -> Option<DVec3> {
            if d.z.abs() < 1e-6 {
                return None;
            }
            let t = ((height - origin[2]) as f32 - o.z) / d.z;
            if !(t.is_finite() && t > 0.0) {
                return None;
            }
            let hit = o + d * t;
            let p = DVec3::new(f64::from(hit.x) + origin[0], f64::from(hit.y) + origin[1], height);
            p.is_finite().then_some(p)
        };
        let point = match from {
            Some(f) => meet(f.z)?,
            None => {
                let first = meet(f64::from(self.ground()) + origin[2])?;
                match self.ground_at(first.truncate()) {
                    Some(z) => meet(z).unwrap_or(first),
                    None => first,
                }
            }
        };
        Some(Snap { point, kind: SnapKind::Plane })
    }

    /// The pointer moved with a drawing tool in hand.
    pub(crate) fn draw_hover(&mut self, view: Option<usize>, x: f32, y: f32) {
        if self.drawing.tool.is_none_or(|k| k == ToolKind::Edit || k.paints()) {
            return;
        }
        let from = self.drawing.draft.last().copied();
        self.drawing.hover = view.and_then(|v| self.snap(v, x, y, from));
    }

    /// A click in a view with a drawing tool in hand. False when no drawing
    /// tool is in hand, so the click is someone else's.
    pub(crate) fn draw_click(&mut self, view: usize, x: f32, y: f32, add: bool) -> bool {
        // A link waiting for its object takes the click, whatever the tool.
        if self.labels.linking.is_some() {
            let target = self.object_at(view, x, y);
            self.link_click(target);
            return true;
        }
        let Some(kind) = self.drawing.tool else {
            return false;
        };
        match kind {
            ToolKind::Edit => self.edit_click(view, x, y, add),
            ToolKind::Cut => self.cut_click(view, x, y),
            ToolKind::Brush | ToolKind::Lasso | ToolKind::Rect => {}
            _ => self.place(kind, view, x, y),
        }
        true
    }

    /// Place a point with a tool that draws.
    fn place(&mut self, kind: ToolKind, view: usize, x: f32, y: f32) {
        let now = self.clock_ms;
        let double = self.drawing.last_click.is_some_and(|(t, px, py)| now - t < DOUBLE_CLICK_MS && dist((px, py), x, y) < DOUBLE_CLICK_PX);
        self.drawing.last_click = Some((now, x, y));
        let open_ended = matches!(kind, ToolKind::Polyline | ToolKind::Polygon | ToolKind::Spline);
        if double && open_ended && self.drawing.draft.len() >= 2 {
            self.finish_or_say();
            return;
        }
        // A polygon closes on its first corner.
        if kind == ToolKind::Polygon && self.drawing.draft.len() >= 3 {
            let first = self.drawing.draft[0];
            if self.screen(view, first).is_some_and(|s| dist(s, x, y) <= self.drawing.settings.tolerance_px) {
                self.finish_or_say();
                return;
            }
        }
        let from = self.drawing.draft.last().copied();
        match self.snap(view, x, y, from) {
            Some(snap) => {
                self.drawing.draft.push(snap.point);
                if kind.takes() == Some(self.drawing.draft.len()) {
                    self.finish_or_say();
                }
                self.touch("draw");
            }
            None => self.say("Nothing to draw on there. Click on the cloud, or lower in the view."),
        }
    }

    fn finish_or_say(&mut self) {
        if let Err(message) = self.finish_draw() {
            self.say(&message);
            // A tool that takes a set number of points starts again.
            if self.drawing.tool.and_then(ToolKind::takes).is_some() {
                self.drawing.draft.clear();
            }
            self.touch("draw");
        }
    }

    /// Turn the points placed with the tool in hand into an object.
    pub(crate) fn finish_draw(&mut self) -> Result<(), String> {
        let kind = self.drawing.tool.ok_or("No drawing tool is in hand.")?;
        let shape = tools::finish(kind, &self.drawing.draft, self.drawing.settings.curve_tolerance, &|fp: &[DVec3; 4]| self.height_span(fp))?;
        self.add_drawn(kind, shape)
    }

    /// A shape made with a tool becomes an object: named after its label or
    /// the tool, labelled with the label picked, followed through frames when
    /// a box is drawn where frames have positions, as one step.
    pub(crate) fn add_drawn(&mut self, kind: ToolKind, shape: Shape) -> Result<(), String> {
        let class = self.picked_for(kind).cloned();
        self.add_object(kind, shape, class, None)?;
        self.drawing.draft.clear();
        self.drawing.vertices.clear();
        Ok(())
    }

    /// A drawing from coordinates, as an agent gives it: the shape, and a
    /// name and a label (by id or name) when given. The tool in hand and what
    /// it has placed are left as they are. The new object's id comes back.
    pub(crate) fn draw_add(&mut self, args: &Value) -> Result<String, String> {
        let shape = args.get("shape").filter(|s| s.is_object()).ok_or("This needs \"shape\": an object with its \"kind\" and its points, or a box's \"center\" and \"size\".")?;
        let kind = match shape.get("kind").and_then(Value::as_str) {
            Some("polyline") => ToolKind::Polyline,
            Some("polygon") => ToolKind::Polygon,
            Some("arc") => ToolKind::Arc,
            Some("spline") => ToolKind::Spline,
            Some("cuboid") => ToolKind::Cuboid,
            _ => return Err("A shape's \"kind\" is polyline, polygon, arc, spline or cuboid.".into()),
        };
        let made = if kind == ToolKind::Cuboid {
            let center = crate::tool::world_point(shape.get("center"), "center")?;
            let size = crate::tool::world_point(shape.get("size"), "size").ok().filter(|s| s.iter().all(|v| *v > 0.0)).ok_or("A box needs some size in every direction: \"size\" is its length, width and height, each above zero.")?;
            let yaw = match shape.get("yaw") {
                None | Some(Value::Null) => 0.0,
                Some(v) => v.as_f64().filter(|d| d.is_finite()).ok_or("A box's \"yaw\" is its heading in degrees.")?.to_radians(),
            };
            Shape::Cuboid { center, size, yaw }
        } else {
            let most = match kind {
                ToolKind::Polygon => MOST_POLYGON_CORNERS,
                ToolKind::Spline => MOST_CURVE_POINTS,
                ToolKind::Arc => 3,
                _ => MOST_LINE_POINTS,
            };
            let placed: Vec<DVec3> = crate::tool::world_points(shape.get("points"), "points", most)?.into_iter().map(DVec3::from).collect();
            let made = tools::finish(kind, &placed, self.drawing.settings.curve_tolerance, &|_| None)?;
            if let Shape::Polyline { points } | Shape::Polygon { points } = &made {
                if points.len() > MOST_DRAWN_POINTS {
                    return Err(format!("That would make a drawing of {} points; at most {MOST_DRAWN_POINTS} are made from coordinates. Give fewer points, or a coarser curve with draw.tolerance.", points.len()));
                }
            }
            made
        };
        let class = match args.get("label").and_then(Value::as_str).map(str::trim).filter(|l| !l.is_empty()) {
            None => None,
            Some(wanted) => {
                let c = self.labels.taxonomy.classes.iter().find(|c| c.id == wanted).or_else(|| self.labels.taxonomy.classes.iter().find(|c| c.name.eq_ignore_ascii_case(wanted))).ok_or_else(|| format!("There is no label \"{wanted}\": the labels topic lists them."))?;
                let fits = crate::annotate::session::geometry_of_tool(kind) == Some(c.geometry);
                if !fits {
                    let what = |g: crate::annotate::Geometry| match g {
                        crate::annotate::Geometry::Line => "line",
                        crate::annotate::Geometry::Polygon => "polygon",
                        crate::annotate::Geometry::Box => "box",
                        crate::annotate::Geometry::Points => "points",
                    };
                    let drawn = crate::annotate::session::geometry_of_tool(kind).map_or("shape", what);
                    return Err(format!("{} is a {} label; a {drawn} cannot take it.", c.name, what(c.geometry)));
                }
                Some(c.clone())
            }
        };
        let name = args.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(80).collect::<String>());
        self.add_object(kind, made, class, name).map(|id| id.0)
    }

    /// Add an object as one step and select it.
    fn add_object(&mut self, kind: ToolKind, shape: Shape, class: Option<crate::annotate::LabelClass>, name: Option<String>) -> Result<ObjectId, String> {
        // Named after its label, or the tool: "Car 3" follows the highest car number in use.
        let title = class.as_ref().map_or_else(|| kind.title().to_string(), |c| c.name.clone());
        let nth = self.drawing.objects.iter().filter_map(|o| o.name.strip_prefix(title.as_str())?.strip_prefix(' ')?.parse::<usize>().ok()).max().unwrap_or(0) + 1;
        let frame = self.recording.as_ref().filter(|r| !r.has_poses()).map(|r| r.current);
        let id = self.drawing.ids.next();
        let mut object = Object::new(id.clone(), name.unwrap_or_else(|| format!("{title} {nth}")), shape, frame);
        if let Some(c) = &class {
            object.label = Some(c.id.clone());
            crate::annotate::fill_defaults(&mut object.attrs, &c.attrs);
        }
        self.start_track(&mut object);
        let step = match kind {
            ToolKind::Polygon => "Draw polygon",
            ToolKind::Cuboid => "Draw box",
            ToolKind::Arc => "Draw arc",
            ToolKind::Spline => "Draw curve",
            _ => "Draw line",
        };
        let logged = self.logs_itself().then(|| json!({ "shape": object.shape, "name": object.name, "label": object.label }));
        let name = object.name.clone();
        self.step(step, vec![(id.clone(), Some(object))])?;
        if let Some(args) = logged {
            self.note_step("draw.add", &args, &name);
        }
        self.drawing.selected = [id.clone()].into();
        self.touch("draw");
        Ok(id)
    }

    /// Escape, Enter and Backspace with a drawing tool in hand. True when used.
    pub(crate) fn draw_key(&mut self, chord: &str) -> bool {
        if chord == "Escape" && self.labels.linking.take().is_some() {
            self.say("Linking stopped.");
            self.touch_all(&["labels", "draw"]);
            return true;
        }
        let Some(kind) = self.drawing.tool else {
            return false;
        };
        let d = &mut self.drawing;
        match chord {
            "Escape" if kind == ToolKind::Edit && (!d.selected.is_empty() || !d.vertices.is_empty()) => {
                d.selected.clear();
                d.vertices.clear();
            }
            "Escape" if d.draft.is_empty() => self.take_draw_tool(None),
            "Escape" => d.draft.clear(),
            "Enter" if d.draft.is_empty() => return false,
            "Enter" => self.finish_or_say(),
            "Backspace" if !d.draft.is_empty() => {
                d.draft.pop();
            }
            _ => return false,
        }
        self.touch("draw");
        true
    }

    /// The selected object's corner under the pointer.
    fn corner_at(&self, view: usize, x: f32, y: f32) -> Option<(ObjectId, usize)> {
        let reach = self.drawing.settings.tolerance_px;
        let mut best: Option<(f32, (ObjectId, usize))> = None;
        for o in self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id) && self.shown(o)) {
            for (i, p) in o.shape.points().iter().enumerate() {
                if let Some(d) = self.screen(view, DVec3::from(*p)).map(|s| dist(s, x, y)) {
                    if d <= reach && best.as_ref().is_none_or(|(b, _)| d < *b) {
                        best = Some((d, (o.id.clone(), i)));
                    }
                }
            }
        }
        best.map(|(_, hit)| hit)
    }

    /// The middle handle of a selected line or polygon under the pointer:
    /// the object, and the corner its side starts at.
    fn middle_at(&self, view: usize, x: f32, y: f32) -> Option<(ObjectId, usize)> {
        let reach = self.drawing.settings.tolerance_px;
        for o in self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id) && self.shown(o)) {
            if matches!(o.shape, Shape::Cuboid { .. }) {
                continue;
            }
            for (i, (a, b)) in sides(&o.shape).into_iter().enumerate() {
                if self.screen(view, (a + b) / 2.0).is_some_and(|s| dist(s, x, y) <= reach) {
                    return Some((o.id.clone(), i));
                }
            }
        }
        None
    }

    /// The place on a line nearest the pointer's ray, on the side of it
    /// that passes nearest the pointer on screen.
    fn on_line_under(&self, view: usize, x: f32, y: f32, points: &[DVec3]) -> Option<DVec3> {
        let at = DVec2::new(f64::from(x), f64::from(y));
        let mut best: Option<(f64, DVec3, DVec3)> = None;
        for w in points.windows(2) {
            let (Some(sa), Some(sb)) = (self.screen(view, w[0]), self.screen(view, w[1])) else {
                continue;
            };
            let (_, q) = nearest_on_segment(at, DVec2::new(f64::from(sa.0), f64::from(sa.1)), DVec2::new(f64::from(sb.0), f64::from(sb.1)));
            let d = (q - at).length();
            if best.as_ref().is_none_or(|(bd, _, _)| d < *bd) {
                best = Some((d, w[0], w[1]));
            }
        }
        let (_, a, b) = best?;
        self.on_side_under(view, x, y, a, b)
    }

    /// The object whose outline passes nearest the pointer, within reach.
    fn object_at(&self, view: usize, x: f32, y: f32) -> Option<ObjectId> {
        let reach = f64::from(self.drawing.settings.tolerance_px);
        let at = DVec2::new(f64::from(x), f64::from(y));
        let mut best: Option<(f64, ObjectId)> = None;
        for o in self.drawing.objects.iter().filter(|o| self.shown(o)) {
            for (a, b) in sides(&self.shape_now(o)) {
                let (Some(sa), Some(sb)) = (self.screen(view, a), self.screen(view, b)) else {
                    continue;
                };
                let (_, q) = nearest_on_segment(at, DVec2::new(f64::from(sa.0), f64::from(sa.1)), DVec2::new(f64::from(sb.0), f64::from(sb.1)));
                let d = (q - at).length();
                if d <= reach && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                    best = Some((d, o.id.clone()));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// A click with the edit tool, not on a handle: select the object under
    /// the pointer (Shift adds or takes away), or nothing.
    fn edit_click(&mut self, view: usize, x: f32, y: f32, add: bool) {
        let hit = self.object_at(view, x, y);
        let d = &mut self.drawing;
        match (hit, add) {
            (Some(id), true) => {
                if !d.selected.remove(&id) {
                    d.selected.insert(id);
                }
            }
            (Some(id), false) => {
                d.selected = [id].into();
                d.vertices.clear();
            }
            (None, true) => {}
            (None, false) => {
                d.selected.clear();
                d.vertices.clear();
            }
        }
        self.touch("draw");
    }

    /// On a press with the edit tool: true when it is on a corner or a
    /// middle handle of a selected object, which the drag then moves.
    pub(crate) fn grab(&mut self, view: usize, x: f32, y: f32, add: bool) -> bool {
        if self.drawing.tool != Some(ToolKind::Edit) {
            return false;
        }
        if let Some(corner) = self.corner_at(view, x, y) {
            let Some(start) = self.drawing.objects.get(&corner.0).and_then(|o| o.shape.points().get(corner.1).copied()) else {
                return false;
            };
            if let Some(Err(why)) = self.drawing.objects.get(&corner.0).map(|o| self.editable(o)) {
                self.say(&why);
                return true;
            }
            let fresh = !self.drawing.vertices.contains(&corner);
            if fresh {
                if !add {
                    self.drawing.vertices.clear();
                }
                self.drawing.vertices.insert(corner.clone());
            }
            let ids: BTreeSet<ObjectId> = self.drawing.vertices.iter().map(|(id, _)| id.clone()).collect();
            let before = ids.iter().filter_map(|id| self.drawing.objects.get(id).cloned()).collect();
            self.drawing.grab = Some(Grab { view, start: DVec3::from(start), before, corner: Some(corner), insert: None, fresh, add, moved: false });
            self.touch("draw");
            return true;
        }
        if let Some((id, side)) = self.middle_at(view, x, y) {
            let Some(o) = self.drawing.objects.get(&id).cloned() else {
                return false;
            };
            if let Err(why) = self.editable(&o) {
                self.say(&why);
                return true;
            }
            let Some(&(a, b)) = sides(&o.shape).get(side) else {
                return false;
            };
            self.drawing.grab = Some(Grab { view, start: (a + b) / 2.0, before: vec![o], corner: None, insert: Some((id, side)), fresh: false, add, moved: false });
            return true;
        }
        false
    }

    /// The objects a grab would leave, `delta` from where it began.
    fn dragged(&self, grab: &Grab, delta: DVec3) -> Vec<Object> {
        grab.before
            .iter()
            .map(|o| {
                let mut points: Vec<DVec3> = o.shape.points().iter().map(|p| DVec3::from(*p)).collect();
                match &grab.insert {
                    Some((id, side)) if *id == o.id => points.insert((side + 1).min(points.len()), grab.start + delta),
                    _ => {
                        for (id, i) in &self.drawing.vertices {
                            if *id == o.id {
                                if let Some(p) = points.get_mut(*i) {
                                    *p += delta;
                                }
                            }
                        }
                    }
                }
                Object { shape: with_points(&o.shape, points), ..o.clone() }
            })
            .collect()
    }

    /// The pointer moved while holding a corner or a middle handle.
    pub(crate) fn grab_move(&mut self, x: f32, y: f32) {
        let Some(mut grab) = self.drawing.grab.take() else {
            return;
        };
        let skip: Vec<(ObjectId, usize)> = match &grab.insert {
            Some((id, side)) => vec![(id.clone(), side + 1)],
            None => self.drawing.vertices.iter().cloned().collect(),
        };
        if let Some(snap) = self.snap_skipping(grab.view, x, y, Some(grab.start), &skip) {
            grab.moved = true;
            for o in self.dragged(&grab, snap.point - grab.start) {
                let id = o.id.clone();
                self.drawing.objects.set(&id, Some(o));
            }
            self.drawing.hover = Some(snap);
        }
        self.drawing.grab = Some(grab);
    }

    /// The pointer let go of a corner or a middle handle. A drag is one
    /// step; a click on a middle handle puts a corner there; a click on a
    /// corner chooses it (Shift takes a chosen one away).
    pub(crate) fn grab_release(&mut self) {
        let Some(grab) = self.drawing.grab.take() else {
            return;
        };
        self.drawing.hover = None;
        if grab.moved || grab.insert.is_some() {
            let after: Vec<Object> = if grab.moved { grab.before.iter().filter_map(|o| self.drawing.objects.get(&o.id).cloned()).collect() } else { self.dragged(&grab, DVec3::ZERO) };
            // Put the objects back as they were, then make the change one step.
            for o in &grab.before {
                self.drawing.objects.set(&o.id, Some(o.clone()));
            }
            let mut cleaned = Vec::with_capacity(after.len());
            for o in after {
                match tools::clean(&o.shape) {
                    Ok(shape) => {
                        if shape.points().len() != o.shape.points().len() {
                            self.drawing.vertices.clear();
                        }
                        cleaned.push(Object { shape, ..o });
                    }
                    Err(why) => {
                        self.say(&format!("{} was left as it was: {why}.", o.name));
                        self.touch("draw");
                        return;
                    }
                }
            }
            let after = cleaned;
            let name = if grab.insert.is_some() { "Insert corner" } else { "Move corners" };
            if let Err(why) = self.step(name, after.into_iter().map(|o| (o.id.clone(), Some(o))).collect()) {
                self.say(&why);
            }
            let d = &mut self.drawing;
            if let Some((id, side)) = grab.insert {
                d.vertices = [(id, side + 1)].into();
            }
        } else if let Some(corner) = grab.corner {
            let d = &mut self.drawing;
            if !grab.fresh {
                if grab.add {
                    d.vertices.remove(&corner);
                } else {
                    d.vertices = [corner].into();
                }
            }
        }
        self.touch("draw");
    }

    fn cut_click(&mut self, view: usize, x: f32, y: f32) {
        let Some(snap) = self.snap(view, x, y, self.drawing.draft.last().copied()) else {
            self.say("Nothing there to cut.");
            return;
        };
        if self.drawing.draft.is_empty() {
            // On a line: cut it in two right there.
            let line = self.object_at(view, x, y).and_then(|id| self.drawing.objects.get(&id).cloned()).filter(|o| matches!(o.shape, Shape::Polyline { .. }));
            if let Some(o) = line {
                let points: Vec<DVec3> = o.shape.points().iter().map(|p| DVec3::from(*p)).collect();
                let at = self.on_line_under(view, x, y, &points).unwrap_or(snap.point);
                match geom::split_polyline(&points, at) {
                    Some((first, second)) => {
                        let other = self.drawing.ids.next();
                        let changes = vec![
                            (o.id.clone(), Some(Object { shape: with_points(&o.shape, first), ..o.clone() })),
                            (other.clone(), Some(Object { id: other, name: format!("{} (2)", o.name), shape: with_points(&o.shape, second), links: Vec::new(), track: None, ..o.clone() })),
                        ];
                        if let Err(why) = self.step("Cut line", changes) {
                            self.say(&why);
                        }
                    }
                    None => self.say("A line is cut between its ends, not at one."),
                }
                self.touch("draw");
                return;
            }
            self.drawing.draft.push(snap.point);
            self.touch("draw");
            return;
        }
        let start = self.drawing.draft[0];
        self.drawing.draft.clear();
        let polygons: Vec<Object> = self.drawing.objects.iter().filter(|o| matches!(o.shape, Shape::Polygon { .. }) && self.shown(o)).cloned().collect();
        let mut done = false;
        let mut outside = false;
        for o in polygons {
            let points: Vec<DVec3> = o.shape.points().iter().map(|p| DVec3::from(*p)).collect();
            let cut = geom::cut_polygon(&points, start, snap.point);
            outside |= matches!(cut, Cut::Outside);
            if let Cut::Two(a, b) = cut {
                let other = self.drawing.ids.next();
                let changes = vec![(o.id.clone(), Some(Object { shape: with_points(&o.shape, a), ..o.clone() })), (other.clone(), Some(Object { id: other, name: format!("{} (2)", o.name), shape: with_points(&o.shape, b), links: Vec::new(), track: None, ..o.clone() }))];
                if let Err(why) = self.step("Cut polygon", changes) {
                    self.say(&why);
                }
                done = true;
                break;
            }
        }
        if !done {
            self.say(if outside { "That cut runs outside the polygon between its crossings; cut across the polygon itself." } else { "A cut must cross a polygon's outline exactly twice." });
        }
        self.touch("draw");
    }

    /// The objects selected, and those whose corners are selected.
    fn chosen(&self) -> Vec<Object> {
        let mut ids: BTreeSet<ObjectId> = self.drawing.selected.clone();
        ids.extend(self.drawing.vertices.iter().map(|(id, _)| id.clone()));
        self.drawing.objects.iter().filter(|o| ids.contains(&o.id)).cloned().collect()
    }

    /// The corners a height change applies to: the selected corners of an
    /// object, or all of them when none of its corners is selected.
    fn corners_to_change(&self, o: &Object) -> Vec<usize> {
        let mine: Vec<usize> = self.drawing.vertices.iter().filter(|(id, _)| *id == o.id).map(|(_, i)| *i).collect();
        if mine.is_empty() {
            (0..o.shape.points().len()).collect()
        } else {
            mine
        }
    }

    /// Change the heights of the chosen corners as one step. Returns how
    /// many corners `height` had no answer for; they keep their height.
    fn set_heights(&mut self, step: &str, height: &dyn Fn(DVec3) -> Option<f64>) -> Result<usize, String> {
        let chosen: Vec<Object> = self.chosen().into_iter().filter(|o| !matches!(o.shape, Shape::Cuboid { .. })).collect();
        if chosen.is_empty() {
            return Err("Select a line, a polygon or some corners first.".into());
        }
        let mut changes = Vec::new();
        let mut missed = 0;
        for o in chosen {
            let change = self.corners_to_change(&o);
            let mut points: Vec<DVec3> = o.shape.points().iter().map(|p| DVec3::from(*p)).collect();
            for i in change {
                if let Some(p) = points.get_mut(i) {
                    match height(*p) {
                        Some(z) if z.is_finite() => p.z = z,
                        _ => missed += 1,
                    }
                }
            }
            changes.push((o.id.clone(), Some(Object { shape: with_points(&o.shape, points), ..o })));
        }
        self.step(step, changes)?;
        Ok(missed)
    }

    /// Run a drawing command. `None` when `id` is not one.
    pub(crate) fn draw_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        // A corner held mid-drag is let go first, so its move is one step of its own.
        if self.drawing.grab.is_some() && (id.starts_with("draw.") || id.starts_with("edit.") || id.starts_with("snap.")) {
            self.grab_release();
        }
        let number = |name: &str| args.get(name).and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or_else(|| format!("This needs a number called \"{name}\"."));
        let tool = ToolKind::ALL.iter().copied().find(|k| k.command() == id);
        let result = if let Some(kind) = tool {
            // As with measuring, the key of the tool in hand keeps it in hand.
            self.take_draw_tool(Some(kind));
            Ok(())
        } else {
            match id {
                "draw.finish" => self.finish_draw(),
                // Backspace, for a hand with no keyboard.
                "draw.back" => {
                    if self.drawing.tool.is_some() && self.drawing.draft.pop().is_some() {
                        self.touch("draw");
                        Ok(())
                    } else {
                        Err("There is no point to take back.".into())
                    }
                }
                "edit.undo" | "edit.redo" if self.undo_allowed(id == "edit.redo").is_err() => self.undo_allowed(id == "edit.redo"),
                "edit.undo" if self.drawing.history.next_undo_is_mark() && self.drawing.before_open.is_some() => self.undo_open(),
                "edit.undo" => match self.drawing.history.undo(&mut self.drawing.objects) {
                    Some(name) => {
                        self.log(&format!("Undo {name}"), Vec::new());
                        self.say(&format!("Undone: {name}."));
                        self.tidy_selection();
                        Ok(())
                    }
                    None => Err("There is nothing to undo.".into()),
                },
                "edit.redo" => match self.drawing.history.redo(&mut self.drawing.objects) {
                    Some(name) => {
                        self.log(&format!("Redo {name}"), Vec::new());
                        self.say(&format!("Done again: {name}."));
                        self.tidy_selection();
                        Ok(())
                    }
                    None => Err("There is nothing to do again.".into()),
                },
                "edit.undo_to" => number("step").and_then(|n| {
                    let n = n.max(0.0) as usize;
                    self.steps_allowed(n)?;
                    self.go_to_step(n);
                    Ok(())
                }),
                "draw.delete" => self.delete_selection(),
                "draw.select" => self.select(args),
                "draw.select_all" => {
                    let shown: BTreeSet<ObjectId> = self.drawing.objects.iter().filter(|o| self.shown(o)).map(|o| o.id.clone()).collect();
                    self.drawing.selected = shown;
                    self.drawing.vertices.clear();
                    Ok(())
                }
                "draw.clear" => {
                    if self.drawing.objects.is_empty() {
                        Err("Nothing is drawn yet.".into())
                    } else {
                        // With tasks, only what may be changed here is cleared.
                        let changes: Vec<(ObjectId, Option<Object>)> = self.drawing.objects.iter().filter(|o| self.editable(o).is_ok()).map(|o| (o.id.clone(), None)).collect();
                        if changes.is_empty() {
                            return Some(Err("Nothing drawn here belongs to the open task.".into()));
                        }
                        let result = self.step("New drawing", changes).map(|_| ());
                        let d = &mut self.drawing;
                        d.selected.clear();
                        d.vertices.clear();
                        d.draft.clear();
                        if result.is_ok() {
                            self.say("A new drawing: Undo brings back what was drawn.");
                        }
                        result
                    }
                }
                "draw.select_none" => {
                    self.drawing.selected.clear();
                    self.drawing.vertices.clear();
                    Ok(())
                }
                "draw.rename" => self.rename(args),
                "draw.update" => self.update_box(args),
                "draw.merge" => self.merge(),
                "draw.clone" => self.clone_selection(),
                "draw.offset" => {
                    let distance = number("distance").unwrap_or(self.drawing.offset);
                    self.offset_selection(distance)
                }
                "draw.offset_distance" => number("m").map(|m| self.drawing.offset = m.clamp(-1000.0, 1000.0)),
                "draw.z_set" => number("z").and_then(|z| self.set_heights("Set height", &|_| Some(z)).map(|_| ())),
                "draw.z_ground" => self.to_ground(),
                "draw.flatten" => self.flatten(args),
                "draw.tolerance" => number("m").map(|m| self.drawing.settings.curve_tolerance = m.clamp(0.001, 1.0)),
                "snap.toggle" => {
                    let on = !self.drawing.settings.snap;
                    self.drawing.settings.snap = on;
                    self.say(if on { "Snapping on." } else { "Snapping off." });
                    Ok(())
                }
                "snap.set" => self.snap_set(args),
                "snap.tolerance" => number("px").map(|px| self.drawing.settings.tolerance_px = (px as f32).clamp(2.0, 40.0)),
                "snap.angle" => number("deg").map(|deg| self.drawing.settings.angle_step = deg.clamp(1.0, 90.0)),
                _ => return None,
            }
        };
        if result.is_ok() {
            self.touch_all(&["draw", "settings"]);
        }
        Some(result)
    }

    /// Undo or redo until the first `n` steps are done.
    fn go_to_step(&mut self, n: usize) {
        self.log(&format!("Go to step {n}"), Vec::new());
        // An open project's first step is the open itself, undone whole.
        let marked = self.drawing.before_open.is_some();
        let d = &mut self.drawing;
        let done = d.history.steps().iter().filter(|s| !s.undone).count();
        if n < done {
            d.history.undo_to(&mut d.objects, n.max(usize::from(marked)));
            if n == 0 && marked {
                let _ = self.undo_open();
            }
        } else {
            for _ in done..n {
                if d.history.redo(&mut d.objects).is_none() {
                    break;
                }
            }
        }
        self.tidy_selection();
    }

    fn snap_set(&mut self, args: &Value) -> Result<(), String> {
        let (Some(kind), Some(on)) = (args.get("kind").and_then(Value::as_str), args.get("on").and_then(Value::as_bool)) else {
            return Err("This needs a \"kind\" and \"on\".".into());
        };
        let s = &mut self.drawing.settings;
        let flag = match kind {
            "vertex" => &mut s.vertex,
            "midpoint" => &mut s.midpoint,
            "edge" => &mut s.edge,
            "cloud" => &mut s.cloud,
            "ground" => &mut s.ground,
            "grid" => &mut s.grid,
            "angle" => &mut s.angle,
            other => return Err(format!("There is no snapping to \"{other}\".")),
        };
        *flag = on;
        Ok(())
    }

    fn select(&mut self, args: &Value) -> Result<(), String> {
        let id = ObjectId(args.get("id").and_then(Value::as_str).ok_or("This needs the \"id\" of an object.")?.to_string());
        if self.drawing.objects.get(&id).is_none() {
            return Err("There is no such object.".into());
        }
        let add = args.get("add").and_then(Value::as_bool).unwrap_or(false);
        let d = &mut self.drawing;
        if add {
            if !d.selected.remove(&id) {
                d.selected.insert(id);
            }
        } else {
            d.selected = [id].into();
            d.vertices.clear();
        }
        Ok(())
    }

    fn rename(&mut self, args: &Value) -> Result<(), String> {
        let id = ObjectId(args.get("id").and_then(Value::as_str).ok_or("This needs the \"id\" of an object.")?.to_string());
        let name: String = args.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("").chars().take(80).collect();
        if name.is_empty() {
            return Err("An object needs a name.".into());
        }
        let o = self.drawing.objects.get(&id).cloned().ok_or("There is no such object.")?;
        self.step("Rename", vec![(id, Some(Object { name, ..o }))])?;
        Ok(())
    }

    /// The frame changed: objects it hides are let go, and a drawing begun
    /// on the last frame is dropped, so nothing unseen is changed.
    /// Undo opening a project: the project before it comes back whole, its
    /// drawing, painted points and label list together.
    fn undo_open(&mut self) -> Result<(), String> {
        let before = self.drawing.before_open.take().ok_or("There is nothing to undo.")?;
        self.project_load(&before, false)?;
        self.log("Undo Open project", Vec::new());
        self.say("Undone: Open project.");
        Ok(())
    }

    pub(crate) fn drawing_frame_changed(&mut self) {
        self.grab_release();
        if !self.labels.proposals.is_empty() {
            self.labels.proposals.clear();
            self.touch("labels");
        }
        let hidden: Vec<ObjectId> = self.drawing.objects.iter().filter(|o| !self.shown(o)).map(|o| o.id.clone()).collect();
        let d = &mut self.drawing;
        d.selected.retain(|id| !hidden.contains(id));
        d.vertices.retain(|(id, _)| !hidden.contains(id));
        if self.recording.as_ref().is_some_and(|r| !r.has_poses()) {
            d.draft.clear();
        }
        self.touch("draw");
    }

    /// Drop selected objects and corners that no longer exist.
    fn tidy_selection(&mut self) {
        let d = &mut self.drawing;
        let objects = &d.objects;
        d.selected.retain(|id| objects.get(id).is_some());
        d.vertices.retain(|(id, i)| objects.get(id).is_some_and(|o| *i < o.shape.points().len()));
    }

    fn delete_selection(&mut self) -> Result<(), String> {
        let mut changes: Vec<(ObjectId, Option<Object>)> = Vec::new();
        let mut gone = Vec::new();
        let name = if !self.drawing.vertices.is_empty() {
            for o in self.chosen() {
                let mine: BTreeSet<usize> = self.drawing.vertices.iter().filter(|(id, _)| *id == o.id).map(|(_, i)| *i).collect();
                if mine.is_empty() {
                    continue;
                }
                let left: Vec<DVec3> = o.shape.points().iter().enumerate().filter(|(i, _)| !mine.contains(i)).map(|(_, p)| DVec3::from(*p)).collect();
                let least = if matches!(o.shape, Shape::Polygon { .. }) { 3 } else { 2 };
                if left.len() < least {
                    gone.push(o.name.clone());
                    changes.push((o.id.clone(), None));
                } else {
                    let shape = tools::clean(&with_points(&o.shape, left)).map_err(|why| format!("Taking those corners away would spoil {}: {why}.", o.name))?;
                    changes.push((o.id.clone(), Some(Object { shape, ..o })));
                }
            }
            "Delete corners"
        } else if !self.drawing.selected.is_empty() {
            changes = self.drawing.selected.iter().map(|id| (id.clone(), None)).collect();
            "Delete"
        } else {
            return Err("Nothing is selected to delete.".into());
        };
        self.mend_links(&mut changes, None);
        self.step(name, changes)?;
        let d = &mut self.drawing;
        d.vertices.clear();
        self.tidy_selection();
        if !gone.is_empty() {
            self.say(&format!("{} had too few corners left, so it was deleted; Undo brings it back.", gone.join(", ")));
        }
        Ok(())
    }

    fn update_box(&mut self, args: &Value) -> Result<(), String> {
        let id = ObjectId(args.get("id").and_then(Value::as_str).ok_or("This needs the \"id\" of a box.")?.to_string());
        let o = self.drawing.objects.get(&id).cloned().ok_or("There is no such object.")?;
        let Shape::Cuboid { mut center, mut size, mut yaw } = *self.shape_now(&o) else {
            return Err("Only a box has a length, width, height and heading.".into());
        };
        let before = (center, size, yaw);
        let get = |name: &str| args.get(name).and_then(Value::as_f64).filter(|v| v.is_finite());
        for (k, name) in ["size_x", "size_y", "size_z"].iter().enumerate() {
            if let Some(v) = get(name) {
                if v <= 0.0 {
                    return Err("A box needs some size in every direction.".into());
                }
                // A box keeps its floor when it grows taller.
                if k == 2 {
                    center[2] += (v - size[2]) / 2.0;
                }
                size[k] = v;
            }
        }
        if let Some(deg) = get("yaw") {
            yaw = deg.to_radians();
        }
        for (k, name) in ["cx", "cy", "cz"].iter().enumerate() {
            if let Some(v) = get(name) {
                center[k] = v;
            }
        }
        if let (Some(mut track), Some(frame)) = (o.track.clone(), self.recording.as_ref().map(|r| r.current)) {
            // Sizes are the object's own, on every key; a place or heading is this frame's key.
            for key in track.keys.values_mut() {
                key.size = size;
            }
            let moved = (center, yaw) != (before.0, before.2);
            if moved || track.keys.contains_key(&frame) {
                track.keys.insert(frame, crate::annotate::track::BoxPose { center, size, yaw });
            }
            let step = if moved { "Key frame" } else { "Change box" };
            self.step(step, vec![(id, Some(Object { track: Some(track), shape: Shape::Cuboid { center, size, yaw }, ..o }))])?;
            return Ok(());
        }
        self.step("Change box", vec![(id, Some(Object { shape: Shape::Cuboid { center, size, yaw }, ..o }))])?;
        Ok(())
    }

    fn merge(&mut self) -> Result<(), String> {
        let chosen = self.chosen();
        let lines: Vec<&Object> = chosen.iter().filter(|o| matches!(o.shape, Shape::Polyline { .. })).collect();
        let polygons: Vec<&Object> = chosen.iter().filter(|o| matches!(o.shape, Shape::Polygon { .. })).collect();
        let pts = |o: &Object| o.shape.points().iter().map(|p| DVec3::from(*p)).collect::<Vec<_>>();
        let (keep, gone, shape, step) = match (&lines[..], polygons.len()) {
            ([a, b], 0) => {
                // Ends within the snap reach, in metres at the main view's scale.
                let h = self.viewports().first().map_or(800.0, |p| p.rect[3]);
                let reach = f64::from(self.drawing.settings.tolerance_px / self.camera.px_per_unit(h).max(1e-9));
                let joined = ops::merge_lines(&pts(a), &pts(b), reach.max(0.01))?;
                (*a, vec![b.id.clone()], with_points(&a.shape, joined), "Join lines")
            }
            ([], n) if n >= 2 => {
                let outlines: Vec<Vec<DVec3>> = polygons.iter().map(|o| pts(o)).collect();
                let joined = ops::union(&outlines)?;
                (polygons[0], polygons[1..].iter().map(|o| o.id.clone()).collect(), with_points(&polygons[0].shape, joined), "Join polygons")
            }
            _ => return Err("Select two lines, or two or more polygons, to join.".into()),
        };
        let mut changes = vec![(keep.id.clone(), Some(Object { shape, ..keep.clone() }))];
        changes.extend(gone.into_iter().map(|id| (id, None)));
        let keep_id = keep.id.clone();
        // Links to what was joined in now go to what it was joined to.
        self.mend_links(&mut changes, Some(&keep_id));
        self.step(step, changes)?;
        let d = &mut self.drawing;
        d.selected = [keep_id].into();
        d.vertices.clear();
        Ok(())
    }

    fn clone_selection(&mut self) -> Result<(), String> {
        let chosen = self.chosen();
        if chosen.is_empty() {
            return Err("Select something to copy.".into());
        }
        let mut changes = Vec::new();
        let mut made = BTreeSet::new();
        for o in chosen {
            let id = self.drawing.ids.next();
            made.insert(id.clone());
            changes.push((id.clone(), Some(Object { id, name: format!("{} copy", o.name), ..o })));
        }
        self.step("Copy", changes)?;
        let d = &mut self.drawing;
        d.selected = made;
        d.vertices.clear();
        Ok(())
    }

    fn offset_selection(&mut self, distance: f64) -> Result<(), String> {
        let chosen: Vec<Object> = self.chosen().into_iter().filter(|o| !matches!(o.shape, Shape::Cuboid { .. })).collect();
        if chosen.is_empty() {
            return Err("Select a line or polygon to offset.".into());
        }
        let mut changes = Vec::new();
        let mut made = BTreeSet::new();
        for o in chosen {
            let pts: Vec<DVec3> = o.shape.points().iter().map(|p| DVec3::from(*p)).collect();
            let closed = matches!(o.shape, Shape::Polygon { .. });
            // Offsets go to the left of the way a line runs; for a polygon,
            // positive is outward whichever way round it was drawn.
            let anticlockwise = closed && geom::signed_area(&pts.iter().map(|p| p.truncate()).collect::<Vec<_>>()) > 0.0;
            let moved = geom::offset(&pts, if anticlockwise { -distance } else { distance }, closed)?;
            let id = self.drawing.ids.next();
            made.insert(id.clone());
            changes.push((id.clone(), Some(Object { id, name: format!("{} offset", o.name), shape: with_points(&o.shape, moved), links: Vec::new(), track: None, ..o })));
        }
        self.step("Offset", changes)?;
        let d = &mut self.drawing;
        d.selected = made;
        d.vertices.clear();
        Ok(())
    }

    /// Put the chosen corners on the ground under them. Corners with no
    /// points under them keep their height and are named; when none has
    /// any, nothing changes.
    fn to_ground(&mut self) -> Result<(), String> {
        let chosen: Vec<Object> = self.chosen().into_iter().filter(|o| !matches!(o.shape, Shape::Cuboid { .. })).collect();
        let mut places = Vec::new();
        let mut names = Vec::new();
        for o in &chosen {
            for i in self.corners_to_change(o) {
                if let Some(p) = o.shape.points().get(i) {
                    places.push(DVec3::from(*p));
                    names.push(format!("{} corner {}", o.name, i + 1));
                }
            }
        }
        if places.is_empty() {
            return Err("Select a line, a polygon or some corners first.".into());
        }
        let grounds = self.grounds_at(&places.iter().map(|p| p.truncate()).collect::<Vec<_>>());
        let bare: Vec<&str> = names.iter().zip(&grounds).filter(|(_, g)| g.is_none()).map(|(n, _)| n.as_str()).collect();
        let named = |list: &[&str]| match list.len() {
            0..=3 => list.join(", "),
            n => format!("{} and {} more", list[..3].join(", "), n - 3),
        };
        if bare.len() == places.len() {
            return Err(format!("No points are loaded under {}, so no height was changed.", named(&bare)));
        }
        let said = (!bare.is_empty()).then(|| format!("No points are loaded under {}, so it kept its height.", named(&bare)));
        let lookup: Vec<(DVec3, Option<f64>)> = places.into_iter().zip(grounds).collect();
        let height = move |p: DVec3| lookup.iter().find(|(q, _)| *q == p).and_then(|(_, z)| *z);
        self.set_heights("Height to ground", &height)?;
        if let Some(message) = said {
            self.say(&message);
        }
        Ok(())
    }

    fn flatten(&mut self, args: &Value) -> Result<(), String> {
        if args.get("plane").and_then(Value::as_bool) == Some(true) {
            let mut pts: Vec<DVec3> = Vec::new();
            for o in self.chosen().iter().filter(|o| !matches!(o.shape, Shape::Cuboid { .. })) {
                pts.extend(self.corners_to_change(o).into_iter().filter_map(|i| o.shape.points().get(i).copied().map(DVec3::from)));
            }
            let (a, b, c) = geom::fit_plane(&pts).ok_or("A plane needs three corners that do not lie on one line.")?;
            self.set_heights("Flatten to a plane", &move |p| Some(a * p.x + b * p.y + c)).map(|_| ())
        } else {
            let z = args.get("z").and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or("This needs a height \"z\", or \"plane\": true.")?;
            self.set_heights("Flatten", &move |_| Some(z)).map(|_| ())
        }
    }

    /// Put copies of objects from another project here, as one step Undo
    /// takes back: each gets an id of this project's, links between the copies
    /// follow them (links to objects not copied go), and what tied them to
    /// that project (a recording's frame or track, a task) is let go. `labels`
    /// says which label each takes here. How many were put in.
    pub(crate) fn objects_paste(&mut self, objects: Vec<Object>, labels: &std::collections::BTreeMap<String, String>, from: &str) -> Result<usize, String> {
        let renamed: HashMap<ObjectId, ObjectId> = objects.iter().map(|o| (o.id.clone(), self.drawing.ids.next())).collect();
        let mut changes = Vec::with_capacity(objects.len());
        for o in objects {
            let id = renamed[&o.id].clone();
            let mut copy = Object::new(id.clone(), o.name, o.shape, None);
            copy.label = o.label.and_then(|l| labels.get(&l).cloned());
            copy.attrs = o.attrs;
            copy.links = o.links.into_iter().filter_map(|l| Some(super::Link { kind: l.kind, to: renamed.get(&l.to)?.clone() })).collect();
            changes.push((id, Some(copy)));
        }
        let n = changes.len();
        if !self.step(&format!("Copy from {from}"), changes)? {
            return Ok(0);
        }
        self.touch_all(&["draw", "labels"]);
        self.say(&format!("Copied {n} object{} from {from}: Undo takes {} back.", if n == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" }));
        Ok(n)
    }

    /// Every drawn object, the one being drawn, the snap mark and the edit
    /// handles, for one view.
    pub fn draw_overlay(&self, view: usize) -> Overlay {
        let Some(port) = self.viewports().get(view) else {
            return Overlay::default();
        };
        let mut pen = Pen::new(&port.camera, port.rect[3]);
        let d = &self.drawing;
        let editing = d.tool == Some(ToolKind::Edit);
        // What an agent is still drawing in is kept out of sight until its trace ends.
        for o in d.objects.iter().filter(|o| self.shown(o) && !self.show_hides(&o.id)) {
            let picked = d.selected.contains(&o.id);
            let class = self.class_of(o);
            let mut colour = match (picked, class, &o.shape) {
                (true, ..) => PICKED,
                (false, Some(c), _) => [c.color[0], c.color[1], c.color[2], 255],
                (false, None, Shape::Polyline { .. }) => LINE,
                (false, None, Shape::Polygon { .. }) => POLY,
                (false, None, Shape::Cuboid { .. }) => BOX,
            };
            let mut fill = class.map_or(POLY_FILL, |c| [c.color[0], c.color[1], c.color[2], POLY_FILL[3]]);
            // Another task's objects show at half strength: seen, not changed here.
            if self.editable(o).is_err() {
                colour[3] /= 2;
                fill[3] /= 2;
            }
            let dashes = class.is_some_and(|c| c.style == crate::annotate::LineStyle::Dashed);
            if let Shape::Polygon { points } = &o.shape {
                let plan: Vec<DVec2> = points.iter().map(|p| DVec2::new(p[0], p[1])).collect();
                let local: Vec<Vec3> = points.iter().map(|p| self.to_local(*p)).collect();
                for [a, b, c] in geom::triangulate(&plan) {
                    if let (Some(a), Some(b), Some(c)) = (local.get(a), local.get(b), local.get(c)) {
                        pen.fill([*a, *b, *c], fill);
                    }
                }
            }
            let now = self.shape_now(o);
            for (a, b) in sides(&now) {
                if dashes {
                    dashed(&mut pen, &port.camera, port.rect[3], self.local(a), self.local(b), colour);
                } else {
                    pen.segment(self.local(a), self.local(b), colour);
                }
            }
            if let Shape::Cuboid { center, size, yaw } = *now {
                // A tick from the middle to the front shows the heading.
                let c = DVec3::from(center);
                let ahead = DVec3::new(yaw.cos(), yaw.sin(), 0.0) * (size[0] / 2.0);
                pen.segment(self.local(c), self.local(c + ahead), colour);
            }
            if editing && picked {
                for (i, p) in o.shape.points().iter().enumerate() {
                    let on = d.vertices.contains(&(o.id.clone(), i));
                    pen.handle(self.to_local(*p), if on { SNAP_MARK } else { HANDLE });
                }
                if !matches!(o.shape, Shape::Cuboid { .. }) {
                    for (a, b) in sides(&o.shape) {
                        pen.handle(self.local((a + b) / 2.0), MIDDLE);
                    }
                }
            }
        }
        // Proposals, dashed, until they are accepted or rejected.
        for (edges, colour) in self.proposal_paths() {
            for (a, b) in edges {
                dashed(&mut pen, &port.camera, port.rect[3], self.local(a), self.local(b), colour);
            }
        }
        // The links of the selection, as dashed lines between middles.
        for o in d.objects.iter().filter(|o| d.selected.contains(&o.id) && self.shown(o)) {
            let from = corners(&o.shape).iter().fold(DVec3::ZERO, |a, p| a + *p) / corners(&o.shape).len().max(1) as f64;
            for l in &o.links {
                if let Some(t) = d.objects.get(&l.to).filter(|t| self.shown(t)) {
                    let c = corners(&t.shape);
                    let to = c.iter().fold(DVec3::ZERO, |a, p| a + *p) / c.len().max(1) as f64;
                    dashed(&mut pen, &port.camera, port.rect[3], self.local(from), self.local(to), LINK);
                }
            }
        }
        // A painting stroke under way, as its path (a lasso closed, a box as its rectangle).
        if let Some(stroke) = &self.labels.stroke {
            let path: Vec<Vec3> = match (stroke.kind, stroke.screen.first(), stroke.screen.last()) {
                (ToolKind::Rect, Some(a), Some(b)) => [(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1), (a.0, a.1)].iter().filter_map(|(x, y)| self.snap(stroke.view, *x, *y, None)).map(|s| self.local(s.point)).collect(),
                _ => stroke.world.iter().map(|p| self.local(*p)).collect(),
            };
            for w in path.windows(2) {
                pen.segment(w[0], w[1], DRAFT);
            }
            if let (ToolKind::Lasso, Some(a), Some(b)) = (stroke.kind, path.first(), path.last()) {
                if path.len() > 2 {
                    pen.segment(*b, *a, DRAFT);
                }
            }
        }
        if let Some(kind) = d.tool.filter(|k| *k != ToolKind::Edit && !k.paints()) {
            let mut points: Vec<Vec3> = d.draft.iter().map(|p| self.local(*p)).collect();
            if let Some(h) = d.hover {
                points.push(self.local(h.point));
            }
            for w in points.windows(2) {
                pen.segment(w[0], w[1], DRAFT);
            }
            if kind == ToolKind::Polygon && points.len() >= 3 {
                pen.segment(points[points.len() - 1], points[0], DRAFT);
            }
            for p in &points {
                pen.handle(*p, DRAFT);
            }
        }
        if let Some(h) = d.hover.filter(|h| h.kind != SnapKind::Plane) {
            pen.handle(self.local(h.point), SNAP_MARK);
        }
        // The place marked in the photos.
        if let Some(m) = self.labels.marked {
            pen.handle(self.local(m), SNAP_MARK);
        }
        // The open task's review comments: open issues bright, resolved ones dim.
        for (at, open) in self.comment_pins() {
            pen.handle(self.local(at), if open { ISSUE } else { ISSUE_DONE });
        }
        pen.finish()
    }

    pub(crate) fn draw_snapshot(&self) -> Value {
        let d = &self.drawing;
        let objects: Vec<Value> = d
            .objects
            .iter()
            .map(|o| {
                let length: f64 = sides(&o.shape).iter().map(|(a, b)| (*b - *a).length()).sum();
                let area = match &o.shape {
                    Shape::Polygon { points } => geom::area(&points.iter().map(|p| DVec2::new(p[0], p[1])).collect::<Vec<_>>()).abs(),
                    Shape::Cuboid { size, .. } => size[0] * size[1],
                    Shape::Polyline { .. } => 0.0,
                };
                json!({
                    "id": o.id.0,
                    "name": o.name,
                    "kind": o.shape.title().to_lowercase(),
                    "corners": corners(&o.shape).len(),
                    "length": length,
                    "area": area,
                    "frame": o.frame,
                    "label": o.label,
                    "attrs": o.attrs,
                    "frame_attrs": o.frame_attrs,
                    "links": o.links,
                    "track": o.track,
                    "task": o.task,
                    "now": *self.shape_now(o),
                    "points": o.shape.points(),
                    "shape": o.shape,
                })
            })
            .collect();
        json!({
            "tool": d.tool.map(ToolKind::title),
            "hint": d.tool.map(|k| k.hint(d.draft.len())),
            "draft": d.draft.len(),
            "hover": d.hover.map(|h| format!("{:?}", h.kind).to_lowercase()),
            "selected": d.selected.iter().map(|id| id.0.clone()).collect::<Vec<_>>(),
            "vertices": d.vertices.len(),
            "objects": objects,
            "settings": d.settings,
            "offset": d.offset,
            "can_undo": d.history.can_undo(),
            "can_redo": d.history.can_redo(),
            "steps": d.history.steps().iter().map(|s| json!({ "name": s.name, "at": s.at, "undone": s.undone })).collect::<Vec<_>>(),
        })
    }
}
