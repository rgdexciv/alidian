//! Clipping: showing only the part of the cloud inside (or outside) boxes,
//! slabs, outlines and height ranges. A point is shown when it passes every
//! clip that is switched on. Everything here is in world coordinates.

use crate::gizmo::{Overlay, Vertex};
use crate::measure::Kind;
use crate::session::Session;
use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Clips of each kind the point shader can apply itself. The rest are
/// applied when points are handed to the GPU.
pub const GPU_BOXES: usize = 4;
pub const GPU_SLABS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keep {
    Inside,
    Outside,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    /// A box turned about the vertical by `yaw` radians.
    Box { center: [f64; 3], half: [f64; 3], yaw: f64 },
    /// Everything within half of `thickness` of a plane.
    Slab { point: [f64; 3], normal: [f64; 3], thickness: f64 },
    /// An outline on the map, optionally limited to a range of heights.
    Polygon { ring: Vec<[f64; 2]>, z: Option<(f64, f64)> },
    Height { min: f64, max: f64 },
}

impl Shape {
    pub fn kind(&self) -> &'static str {
        match self {
            Shape::Box { .. } => "box",
            Shape::Slab { .. } => "slab",
            Shape::Polygon { .. } => "polygon",
            Shape::Height { .. } => "height",
        }
    }

    fn title(&self) -> &'static str {
        match self {
            Shape::Box { .. } => "Box",
            Shape::Slab { .. } => "Slab",
            Shape::Polygon { .. } => "Outline",
            Shape::Height { .. } => "Height",
        }
    }

    /// Whether a point is inside the shape. `None` for a shape that encloses
    /// nothing sensible (a slab with no direction, an outline with fewer than
    /// three corners); such a shape clips nothing.
    pub fn inside(&self, p: [f64; 3]) -> Option<bool> {
        match self {
            Shape::Box { center, half, yaw } => {
                let (dx, dy, dz) = (p[0] - center[0], p[1] - center[1], p[2] - center[2]);
                let (sin, cos) = yaw.sin_cos();
                let along = dx * cos + dy * sin;
                let across = -dx * sin + dy * cos;
                Some(along.abs() <= half[0] && across.abs() <= half[1] && dz.abs() <= half[2])
            }
            Shape::Slab { point, normal, thickness } => {
                let n = DVec3::from_array(*normal);
                let length = n.length();
                if !(length > 1e-12) {
                    return None;
                }
                let off = (DVec3::from_array(p) - DVec3::from_array(*point)).dot(n) / length;
                Some(off.abs() <= thickness * 0.5)
            }
            Shape::Polygon { ring, z } => {
                if ring.len() < 3 {
                    return None;
                }
                if let Some((a, b)) = z {
                    if p[2] < a.min(*b) || p[2] > a.max(*b) {
                        return Some(false);
                    }
                }
                // Count crossings of a ray running east from the point.
                let mut inside = false;
                let mut j = ring.len() - 1;
                for i in 0..ring.len() {
                    let (a, b) = (ring[i], ring[j]);
                    if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                        inside = !inside;
                    }
                    j = i;
                }
                Some(inside)
            }
            Shape::Height { min, max } => Some(p[2] >= min.min(*max) && p[2] <= min.max(*max)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub name: String,
    pub shape: Shape,
    pub keep: Keep,
    pub on: bool,
}

impl Clip {
    /// Whether this clip lets a point show.
    pub fn shows(&self, p: [f64; 3]) -> bool {
        if !self.on {
            return true;
        }
        self.shape.inside(p).is_none_or(|inside| inside == (self.keep == Keep::Inside))
    }
}

/// Whether a point passes every clip.
pub fn contains(clips: &[Clip], p: [f64; 3]) -> bool {
    clips.iter().all(|clip| clip.shows(p))
}

// --- splitting the work between GPU and CPU ----------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuBox {
    /// Relative to the eye.
    pub center: [f32; 3],
    pub half: [f32; 3],
    /// Cosine and sine of the box's turn.
    pub turn: [f32; 2],
    pub inside: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuSlab {
    /// Unit length.
    pub normal: [f32; 3],
    /// A point of the middle plane, relative to the eye.
    pub point: [f32; 3],
    pub half: f32,
    pub inside: bool,
}

/// The clips the point shader applies, positioned relative to the eye.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuClips {
    pub boxes: Vec<GpuBox>,
    pub slabs: Vec<GpuSlab>,
    /// Lowest and highest height relative to the eye, and whether to keep
    /// what is inside.
    pub height: Option<([f32; 2], bool)>,
}

/// For each clip that is on and clips something: true when the GPU takes it.
fn routed(clips: &[Clip]) -> Vec<(&Clip, bool)> {
    let (mut boxes, mut slabs, mut heights) = (0, 0, 0);
    let mut out = Vec::new();
    for clip in clips.iter().filter(|c| c.on && c.shape.inside([0.0; 3]).is_some()) {
        let gpu = match clip.shape {
            Shape::Box { .. } => {
                boxes += 1;
                boxes <= GPU_BOXES
            }
            Shape::Slab { .. } => {
                slabs += 1;
                slabs <= GPU_SLABS
            }
            Shape::Height { .. } => {
                heights += 1;
                heights <= 1
            }
            Shape::Polygon { .. } => false,
        };
        out.push((clip, gpu));
    }
    out
}

/// The clips for the shader. `origin` is the world position of the session's
/// zero and `eye` the camera's eye in session coordinates.
pub fn for_gpu(clips: &[Clip], origin: [f64; 3], eye: Vec3) -> GpuClips {
    let rel = |p: [f64; 3]| [0, 1, 2].map(|k| (p[k] - origin[k]) as f32 - eye[k]);
    let mut out = GpuClips::default();
    for (clip, _) in routed(clips).into_iter().filter(|(_, gpu)| *gpu) {
        let inside = clip.keep == Keep::Inside;
        match &clip.shape {
            Shape::Box { center, half, yaw } => {
                let (sin, cos) = yaw.sin_cos();
                out.boxes.push(GpuBox { center: rel(*center), half: half.map(|h| h as f32), turn: [cos as f32, sin as f32], inside });
            }
            Shape::Slab { point, normal, thickness } => {
                let n = DVec3::from_array(*normal).normalize_or_zero();
                out.slabs.push(GpuSlab { normal: [n.x as f32, n.y as f32, n.z as f32], point: rel(*point), half: (*thickness * 0.5) as f32, inside });
            }
            Shape::Height { min, max } => {
                let base = origin[2] + f64::from(eye.z);
                out.height = Some(([(min.min(*max) - base) as f32, (min.max(*max) - base) as f32], inside));
            }
            Shape::Polygon { .. } => {}
        }
    }
    out
}

/// The clips that have to be applied point by point on the CPU.
pub fn for_cpu(clips: &[Clip]) -> Vec<&Clip> {
    routed(clips).into_iter().filter(|(_, gpu)| !*gpu).map(|(clip, _)| clip).collect()
}

// --- in a session -------------------------------------------------------------

const OUTLINE: [u8; 4] = [122, 188, 255, 230];
const OUTLINE_OFF: [u8; 4] = [122, 188, 255, 70];

fn vec3(args: &Value, name: &str) -> Result<Option<[f64; 3]>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value::<[f64; 3]>(v.clone()).ok().filter(|a| a.iter().all(|c| c.is_finite())).map(Some).ok_or_else(|| format!("\"{name}\" must be three numbers.")),
    }
}

fn num(args: &Value, name: &str) -> Result<Option<f64>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| format!("\"{name}\" must be a number.")),
    }
}

/// Angles are whole enough when shown: hide the dust of converting.
fn tidy(x: f64) -> f64 {
    (x * 1e9).round() / 1e9
}

impl Session {
    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    /// Whether a world position passes every clip.
    pub fn clip_shows(&self, world: [f64; 3]) -> bool {
        contains(&self.clips, world)
    }

    /// True when some clip has to be applied as points are handed to the GPU.
    pub fn needs_cpu_clip(&self) -> bool {
        self.hide_noise || !for_cpu(&self.clips).is_empty()
    }

    /// Whether a point goes to the GPU: it passes the clips the GPU does not
    /// do, and is not noise while noise is hidden.
    pub fn cpu_point_shows(&self, world: [f64; 3], class: u8) -> bool {
        !(self.hide_noise && matches!(class, 7 | 18)) && self.cpu_clip_shows(world)
    }

    /// Whether a world position passes the clips the GPU does not do.
    pub fn cpu_clip_shows(&self, world: [f64; 3]) -> bool {
        for_cpu(&self.clips).iter().all(|clip| clip.shows(world))
    }

    /// The clips for the shader, as seen from an eye in session coordinates.
    pub fn gpu_clips(&self, eye: Vec3) -> GpuClips {
        for_gpu(&self.clips, self.origin(), eye)
    }

    /// The open scenes' box in world coordinates, or a small box around what
    /// the camera looks at when nothing is open.
    pub(crate) fn world_bounds(&self) -> ([f64; 3], [f64; 3]) {
        let o = self.origin();
        match self.scene_bounds() {
            Some((min, max)) => ([0, 1, 2].map(|k| o[k] + f64::from(min[k])), [0, 1, 2].map(|k| o[k] + f64::from(max[k]))),
            None => {
                let t = self.camera.target;
                ([0, 1, 2].map(|k| o[k] + f64::from(t[k]) - 1.0), [0, 1, 2].map(|k| o[k] + f64::from(t[k]) + 1.0))
            }
        }
    }

    fn add_clip(&mut self, shape: Shape) {
        self.next_clip += 1;
        let nth = self.clips.iter().filter(|c| c.shape.kind() == shape.kind()).count() + 1;
        self.clips.push(Clip { id: self.next_clip, name: format!("{} {nth}", shape.title()), shape, keep: Keep::Inside, on: true });
        self.touch("clip");
    }

    fn clip_mut(&mut self, args: &Value) -> Result<&mut Clip, String> {
        let id = args.get("id").and_then(Value::as_u64).ok_or("This needs a whole number called \"id\".")?;
        self.clips.iter_mut().find(|c| c.id == id).ok_or_else(|| format!("There is no clip {id}."))
    }

    /// Run a clip command. `None` when `id` is not one.
    pub(crate) fn clip_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        Some(match id {
            "clip.box" => (|| {
                let (min, max) = self.world_bounds();
                let centre = vec3(args, "center")?.unwrap_or([0, 1, 2].map(|k| (min[k] + max[k]) * 0.5));
                // A quarter of the cloud across, and all of its height.
                let half = vec3(args, "half")?.unwrap_or([((max[0] - min[0]) * 0.25).max(0.5), ((max[1] - min[1]) * 0.25).max(0.5), (max[2] - min[2]) * 0.5 + 1.0]);
                if half.iter().any(|h| *h <= 0.0) {
                    return Err("A box needs some size in every direction.".into());
                }
                let yaw = num(args, "yaw")?.unwrap_or(0.0).to_radians();
                self.add_clip(Shape::Box { center: centre, half, yaw });
                Ok(())
            })(),
            "clip.slab" => (|| {
                let (min, max) = self.world_bounds();
                let point = vec3(args, "point")?.unwrap_or([0, 1, 2].map(|k| (min[k] + max[k]) * 0.5));
                // A standing slice across the view, a twentieth of the cloud thick.
                let across = self.camera.right();
                let normal = vec3(args, "normal")?.unwrap_or([f64::from(across.x), f64::from(across.y), 0.0]);
                let widest = (max[0] - min[0]).max(max[1] - min[1]).max(1.0);
                let thickness = num(args, "thickness")?.unwrap_or(widest / 20.0);
                if thickness <= 0.0 || DVec3::from_array(normal).length() < 1e-9 {
                    return Err("A slab needs a direction and some thickness.".into());
                }
                self.add_clip(Shape::Slab { point, normal, thickness });
                Ok(())
            })(),
            "clip.height" => (|| {
                let (min, max) = self.world_bounds();
                let third = (max[2] - min[2]) / 3.0;
                let lo = num(args, "min")?.unwrap_or(min[2] + third);
                let hi = num(args, "max")?.unwrap_or(max[2] - third);
                self.add_clip(Shape::Height { min: lo.min(hi), max: lo.max(hi) });
                Ok(())
            })(),
            "clip.polygon" => (|| {
                let ring: Vec<[f64; 2]> = args.get("ring").cloned().and_then(|v| serde_json::from_value(v).ok()).ok_or("This needs \"ring\": a list of x, y pairs.")?;
                if ring.len() < 3 || ring.iter().flatten().any(|c| !c.is_finite()) {
                    return Err("An outline needs at least three corners.".into());
                }
                self.add_clip(Shape::Polygon { ring, z: None });
                Ok(())
            })(),
            "clip.from_area" => (|| {
                let which = args.get("id").and_then(Value::as_u64).ok_or("This needs a whole number called \"id\".")?;
                let area = self.measures.iter().find(|m| m.id == which && m.kind == Kind::Area).ok_or_else(|| format!("There is no area measurement {which}."))?;
                let ring: Vec<[f64; 2]> = area.points.iter().map(|p| [p[0], p[1]]).collect();
                self.add_clip(Shape::Polygon { ring, z: None });
                Ok(())
            })(),
            "clip.update" => (|| {
                let (centre, half, point, normal) = (vec3(args, "center")?, vec3(args, "half")?, vec3(args, "point")?, vec3(args, "normal")?);
                let (yaw, thickness, lo, hi) = (num(args, "yaw")?, num(args, "thickness")?, num(args, "min")?, num(args, "max")?);
                // A box's full width, depth and height, one at a time from its fields.
                let size = [num(args, "size_x")?, num(args, "size_y")?, num(args, "size_z")?];
                let keep = match args.get("keep").and_then(Value::as_str) {
                    None => None,
                    Some("inside") => Some(Keep::Inside),
                    Some("outside") => Some(Keep::Outside),
                    Some(other) => return Err(format!("A clip keeps what is \"inside\" or \"outside\", not \"{other}\".")),
                };
                let name = args.get("name").and_then(Value::as_str).map(|n| n.trim().to_string());
                if name.as_deref() == Some("") {
                    return Err("A clip needs a name.".into());
                }
                let clip = self.clip_mut(args)?;
                // Work on a copy so a refused edit leaves the clip as it was.
                let mut edited = clip.clone();
                match &mut edited.shape {
                    Shape::Box { center: c, half: h, yaw: y } => {
                        *c = centre.unwrap_or(*c);
                        *h = half.unwrap_or(*h);
                        for (axis, full) in size.iter().enumerate() {
                            if let Some(full) = full {
                                h[axis] = full / 2.0;
                            }
                        }
                        *y = yaw.map_or(*y, f64::to_radians);
                        if h.iter().any(|v| *v <= 0.0) {
                            return Err("A box needs some size in every direction.".into());
                        }
                    }
                    Shape::Slab { point: p, normal: n, thickness: t } => {
                        *p = point.unwrap_or(*p);
                        *n = normal.unwrap_or(*n);
                        *t = thickness.unwrap_or(*t);
                        if *t <= 0.0 || DVec3::from_array(*n).length() < 1e-9 {
                            return Err("A slab needs a direction and some thickness.".into());
                        }
                    }
                    Shape::Height { min, max } => {
                        *min = lo.unwrap_or(*min);
                        *max = hi.unwrap_or(*max);
                    }
                    Shape::Polygon { z, .. } => {
                        if let (Some(lo), Some(hi)) = (lo, hi) {
                            *z = Some((lo.min(hi), lo.max(hi)));
                        }
                    }
                }
                edited.keep = keep.unwrap_or(edited.keep);
                edited.name = name.unwrap_or(edited.name);
                *clip = edited;
                self.touch("clip");
                Ok(())
            })(),
            "clip.toggle" => self.clip_mut(args).map(|clip| clip.on = !clip.on).map(|()| self.touch("clip")),
            "clip.invert" => self.clip_mut(args).map(|clip| clip.keep = if clip.keep == Keep::Inside { Keep::Outside } else { Keep::Inside }).map(|()| self.touch("clip")),
            "clip.delete" => {
                let id = args.get("id").and_then(Value::as_u64);
                self.clips.retain(|c| Some(c.id) != id);
                self.touch("clip");
                Ok(())
            }
            "clip.clear" => {
                self.clips.clear();
                self.touch("clip");
                Ok(())
            }
            _ => return None,
        })
    }

    /// What the clip panel shows.
    pub(crate) fn clip_snapshot(&self) -> Value {
        let items: Vec<Value> = self
            .clips
            .iter()
            .map(|clip| {
                let mut item = json!({ "id": clip.id, "name": clip.name, "kind": clip.shape.kind(), "keep": if clip.keep == Keep::Inside { "inside" } else { "outside" }, "on": clip.on });
                let extra = match &clip.shape {
                    Shape::Box { center, half, yaw } => json!({ "center": center, "half": half, "yaw": tidy(yaw.to_degrees()) }),
                    Shape::Slab { point, normal, thickness } => json!({ "point": point, "normal": normal, "thickness": thickness }),
                    Shape::Polygon { ring, z } => json!({ "corners": ring.len(), "z": z.map(|(a, b)| [a, b]) }),
                    Shape::Height { min, max } => json!({ "min": min, "max": max }),
                };
                if let (Some(item), Some(extra)) = (item.as_object_mut(), extra.as_object()) {
                    item.extend(extra.clone());
                }
                item
            })
            .collect();
        json!({ "items": items, "on_gpu": { "boxes": GPU_BOXES, "slabs": GPU_SLABS, "heights": 1 }, "hide_noise": self.hide_noise })
    }

    /// The outlines of the clips, for one view, relative to its eye.
    pub fn clip_overlay(&self, view: usize) -> Overlay {
        let mut out = Overlay::default();
        let Some(port) = self.viewports().get(view) else {
            return out;
        };
        let eye = port.camera.eye();
        let (min, max) = self.world_bounds();
        let mut line = |a: [f64; 3], b: [f64; 3], rgba: [u8; 4]| {
            out.lines.push(Vertex { pos: (self.to_local(a) - eye).to_array(), rgba });
            out.lines.push(Vertex { pos: (self.to_local(b) - eye).to_array(), rgba });
        };
        for clip in &self.clips {
            let colour = if clip.on { OUTLINE } else { OUTLINE_OFF };
            match &clip.shape {
                Shape::Box { center, half, yaw } => {
                    let (sin, cos) = yaw.sin_cos();
                    let corner = |sx: f64, sy: f64, sz: f64| {
                        let (x, y) = (sx * half[0], sy * half[1]);
                        [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos, center[2] + sz * half[2]]
                    };
                    for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].into_iter().zip([(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)]) {
                        line(corner(a.0, a.1, -1.0), corner(b.0, b.1, -1.0), colour);
                        line(corner(a.0, a.1, 1.0), corner(b.0, b.1, 1.0), colour);
                        line(corner(a.0, a.1, -1.0), corner(a.0, a.1, 1.0), colour);
                    }
                }
                Shape::Slab { point, normal, .. } => {
                    // The middle plane, drawn as a rectangle the size of the cloud.
                    let n = DVec3::from_array(*normal).normalize_or_zero();
                    let side = if n.z.abs() > 0.9 { DVec3::X } else { n.cross(DVec3::Z).normalize_or_zero() };
                    let up = side.cross(n).normalize_or_zero();
                    let reach = DVec3::from_array([max[0] - min[0], max[1] - min[1], max[2] - min[2]]).length() * 0.5;
                    let p = DVec3::from_array(*point);
                    let at = |a: f64, b: f64| (p + side * (a * reach) + up * (b * reach)).to_array();
                    let corners = [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)];
                    for k in 0..4 {
                        line(corners[k], corners[(k + 1) % 4], colour);
                    }
                }
                Shape::Polygon { ring, z } => {
                    let (lo, hi) = z.unwrap_or((min[2], max[2]));
                    for k in 0..ring.len() {
                        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                        line([a[0], a[1], lo], [b[0], b[1], lo], colour);
                        line([a[0], a[1], hi], [b[0], b[1], hi], colour);
                    }
                }
                Shape::Height { .. } => {}
            }
        }
        out
    }
}
