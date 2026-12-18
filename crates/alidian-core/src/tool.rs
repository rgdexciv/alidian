//! The tool in hand. For now that is a measuring tool or nothing; the tool
//! takes clicks (a press and release without a drag), a few keys, and draws
//! what it is making.

use crate::gizmo::Overlay;
use crate::measure::{Kind, Label, Measure, Pen};
use crate::pick;
use crate::session::Session;
use glam::Vec3;
use serde_json::Value;

/// Points one measurement may have.
pub const MOST_MEASURE_POINTS: usize = 10_000;

/// Points read from an agent's arguments: a list of x, y, z triples.
/// A coordinate's own check: a number no farther from zero than a project file can hold.
fn coordinate(x: f64) -> bool {
    x.is_finite() && x.abs() <= crate::draw::project::FARTHEST
}

const TOO_FAR: &str = "is farther than 1,000,000,000 from zero, which a project file cannot hold: give coordinates in metres";

pub(crate) fn world_points(v: Option<&Value>, name: &str, most: usize) -> Result<Vec<[f64; 3]>, String> {
    let list = v.and_then(Value::as_array).ok_or_else(|| format!("This needs \"{name}\": a list of points, each [x, y, z]."))?;
    if list.len() > most {
        return Err(format!("\"{name}\" may hold at most {most} points."));
    }
    list.iter()
        .map(|p| match p.as_array().map(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>()) {
            Some(Some(v)) if v.len() == 3 && v.iter().all(|x| coordinate(*x)) => Ok([v[0], v[1], v[2]]),
            Some(Some(v)) if v.len() == 3 && v.iter().all(|x| x.is_finite()) => Err(format!("A point of \"{name}\" {TOO_FAR}.")),
            _ => Err(format!("Every point of \"{name}\" is three numbers: x, y and z.")),
        })
        .collect()
}

/// One point, [x, y, z], from an agent's arguments.
pub(crate) fn world_point(v: Option<&Value>, name: &str) -> Result<[f64; 3], String> {
    match v.and_then(Value::as_array).map(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>()) {
        Some(Some(p)) if p.len() == 3 && p.iter().all(|x| coordinate(*x)) => Ok([p[0], p[1], p[2]]),
        Some(Some(p)) if p.len() == 3 && p.iter().all(|x| x.is_finite()) => Err(format!("\"{name}\" {TOO_FAR}.")),
        _ => Err(format!("This needs \"{name}\": three numbers, x, y and z.")),
    }
}

impl Session {
    pub fn measures(&self) -> &[Measure] {
        &self.measures
    }

    /// Every measurement as a comma-separated table.
    pub fn measures_csv(&self) -> String {
        crate::export::measures_csv(&self.measures, &self.units)
    }

    /// The clips as JSON, for the worker that writes an export.
    pub fn clips_json(&self) -> String {
        crate::export::clips_to_json(&self.clips)
    }

    /// A world position in the session's own coordinates.
    pub(crate) fn to_local(&self, world: [f64; 3]) -> Vec3 {
        let o = self.origin();
        Vec3::new((world[0] - o[0]) as f32, (world[1] - o[1]) as f32, (world[2] - o[2]) as f32)
    }

    /// Pick up a measuring tool, or put the tool down. Any measurement in
    /// progress is dropped.
    pub(crate) fn take_tool(&mut self, kind: Option<Kind>) {
        if kind.is_some() && self.drawing.tool.is_some() {
            self.take_draw_tool(None);
        }
        self.tool = kind;
        self.draft.clear();
        self.hover = None;
        self.touch("measure");
    }

    /// A click in a view: with a tool in hand, it places a point on the
    /// cloud.
    pub(crate) fn click(&mut self, view: usize, x: f32, y: f32) {
        let Some(kind) = self.tool else {
            return;
        };
        match pick::pick(self, view, x, y, pick::RADIUS_PX) {
            Some(hit) => {
                // A point read is also marked in the photos.
                if kind == Kind::Point {
                    self.labels.marked = Some(glam::DVec3::from(hit.world));
                    self.touch("labels");
                }
                self.draft.push(hit.world);
                if kind.takes() == Some(self.draft.len()) {
                    // Cannot fail: the draft has exactly what the kind takes.
                    let _ = self.finish_measure();
                }
                self.touch("measure");
            }
            None => self.say("No point there. Click on the cloud."),
        }
    }

    /// The pointer moved with no button down.
    pub(crate) fn tool_hover(&mut self, view: Option<usize>, x: f32, y: f32) {
        if self.tool.is_some() {
            self.hover = view.and_then(|view| pick::pick(self, view, x, y, pick::RADIUS_PX)).map(|hit| hit.world);
        }
    }

    /// Turn the points placed so far into a measurement.
    pub(crate) fn finish_measure(&mut self) -> Result<(), String> {
        let kind = self.tool.ok_or("No measuring tool is in hand.")?;
        if self.draft.len() < kind.needs() {
            return Err(kind.too_few().to_string());
        }
        let points = std::mem::take(&mut self.draft);
        self.measure_add(kind, points, None).map(|_| ())
    }

    /// Add a measurement of a kind from its points, in world coordinates,
    /// with a name or the kind's next ("Distance 3"). Its number comes back.
    pub fn measure_add(&mut self, kind: Kind, points: Vec<[f64; 3]>, name: Option<&str>) -> Result<u64, String> {
        if points.len() < kind.needs() {
            return Err(kind.too_few().to_string());
        }
        if let Some(n) = kind.takes().filter(|n| points.len() != *n) {
            return Err(format!("A {} measurement takes {n} point{}.", kind.id(), if n == 1 { "" } else { "s" }));
        }
        if points.len() > MOST_MEASURE_POINTS {
            return Err(format!("A measurement takes at most {MOST_MEASURE_POINTS} points."));
        }
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return Err("Every point needs three numbers: x, y and z.".into());
        }
        if points.iter().flatten().any(|v| !coordinate(*v)) {
            return Err(format!("A point {TOO_FAR}."));
        }
        self.next_measure += 1;
        let nth = self.measures.iter().filter(|m| m.kind == kind).count() + 1;
        let mut made = Measure::new(self.next_measure, kind, points);
        made.name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(given) => given.chars().take(80).collect(),
            None => format!("{} {nth}", kind.title()),
        };
        if self.logs_itself() {
            let label = self.units.label(&made);
            let args = serde_json::json!({ "kind": kind.id(), "points": made.points, "name": made.name });
            self.note_step("measure.add", &args, &format!("{}: {label}", made.name));
        }
        self.measures.push(made);
        self.touch("measure");
        Ok(self.next_measure)
    }

    /// Keys a tool in hand takes before anything else: Escape drops what is
    /// being made, then puts the tool down; Enter finishes; Backspace takes
    /// back a point. True when the key was used.
    pub(crate) fn tool_key(&mut self, chord: &str) -> bool {
        if self.tool.is_none() {
            return false;
        }
        match chord {
            "Escape" if self.draft.is_empty() => self.take_tool(None),
            "Escape" => {
                self.draft.clear();
                self.touch("measure");
            }
            "Enter" => {
                if let Err(message) = self.finish_measure() {
                    self.say(&message);
                }
            }
            "Backspace" => {
                self.draft.pop();
                self.touch("measure");
            }
            _ => return false,
        }
        true
    }

    /// Every measurement, and the one being made, drawn for one view.
    pub fn measure_overlay(&self, view: usize) -> Overlay {
        let Some(port) = self.viewports().get(view) else {
            return Overlay::default();
        };
        let mut pen = Pen::new(&port.camera, port.rect[3]);
        for m in &self.measures {
            let points: Vec<Vec3> = m.points.iter().map(|p| self.to_local(*p)).collect();
            pen.measure(m.kind, &points, false);
        }
        if let Some(kind) = self.tool {
            // What is being made runs on to the point under the pointer.
            let points: Vec<Vec3> = self.draft.iter().chain(self.hover.iter()).map(|p| self.to_local(*p)).collect();
            pen.measure(kind, &points, true);
        }
        pen.finish()
    }

    /// Everything drawn over the points in one view: the measurements, the
    /// clips' outlines and the drawings. Nothing while no cloud is open: the
    /// page hides the panels and the toolbar then, so what is drawn could be
    /// neither picked nor deleted. The project keeps it for the next cloud.
    pub fn view_overlay(&self, view: usize) -> Overlay {
        if self.scenes().next().is_none() {
            return Overlay::default();
        }
        let mut over = self.measure_overlay(view);
        for more in [self.clip_overlay(view), self.draw_overlay(view), self.show_view_overlay(view)] {
            over.lines.extend(more.lines);
            over.tris.extend(more.tris);
        }
        over
    }

    /// The value written beside each measurement, placed in every view:
    /// first all of the main view's labels, then each side view's. None while
    /// no cloud is open, as with what `view_overlay` draws.
    pub fn labels(&self) -> Vec<Label> {
        let mut out = Vec::new();
        if self.scenes().next().is_none() {
            return out;
        }
        for port in self.viewports() {
            let rect = port.rect;
            for m in &self.measures {
                let place = m.anchor().and_then(|world| port.camera.project(self.to_local(world), rect[2] / rect[3].max(1.0)));
                let text = self.units.label(m);
                out.push(match place {
                    Some((u, v)) => Label { x: rect[0] + u * rect[2], y: rect[1] + v * rect[3], visible: (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v), text },
                    None => Label { x: 0.0, y: 0.0, visible: false, text },
                });
            }
        }
        out
    }
}
