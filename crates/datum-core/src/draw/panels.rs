//! The Draw and History panels, described as data like every other panel.

use super::session::{corners, sides};
use super::tools::ToolKind;
use super::{geom, Object, Shape};
use crate::panel::{button, group, labelled, row, run, text, toggle, unless, with, Widget};
use crate::session::Session;
use glam::{DVec2, DVec3};
use serde_json::{json, Value};

/// At most this many objects or steps are listed by name.
const LISTED: usize = 200;
/// A Z strip draws at most this many points, and marks every corner up to `MARKED`.
const PLOTTED: usize = 1000;
const MARKED: usize = 50;

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

impl Session {
    /// A title with the first key that runs `id`, if it has one.
    fn titled(&self, title: &str, id: &str) -> String {
        match self.keymap.keys_of(id).first() {
            Some(key) => format!("{title} ({key})"),
            None => title.to_string(),
        }
    }

    /// Length, area and corners of an object, as rows.
    fn object_facts(&self, o: &Object) -> Vec<[String; 2]> {
        let length: f64 = sides(&o.shape).iter().map(|(a, b)| (*b - *a).length()).sum();
        let mut rows = vec![["Kind".to_string(), o.shape.title().to_string()], ["Corners".to_string(), corners(&o.shape).len().to_string()]];
        match &o.shape {
            Shape::Polyline { .. } => rows.push(["Length".into(), self.units.length(length)]),
            Shape::Polygon { points } => {
                let area = geom::area(&points.iter().map(|p| DVec2::new(p[0], p[1])).collect::<Vec<_>>()).abs();
                rows.push(["Perimeter".into(), self.units.length(length)]);
                rows.push(["Area".into(), self.units.area(area)]);
            }
            Shape::Cuboid { size, .. } => rows.push(["Footprint".into(), self.units.area(size[0] * size[1])]),
        }
        rows
    }

    pub(crate) fn draw_panel(&self) -> Vec<Widget> {
        let d = &self.drawing;
        let set = d.settings;
        let mut out = Vec::new();
        match d.tool {
            Some(kind) => out.push(Widget::Text { text: kind.hint(d.draft.len()).to_string(), tone: "plain", testid: "draw-hint" }),
            None => out.push(text("Pick a drawing tool in the bar over the view: L draws a line, O a polygon, B a box, V selects.", "dim")),
        }

        let mut snap = vec![row("Snapping", vec![toggle("Snapping", set.snap, run("snap.toggle", Value::Null))])];
        for (kind, label, on) in [("vertex", "Corners", set.vertex), ("midpoint", "Middles", set.midpoint), ("edge", "Lines", set.edge), ("cloud", "Points", set.cloud), ("ground", "Ground", set.ground), ("grid", "Grid", set.grid), ("angle", "Angles", set.angle)] {
            snap.push(Widget::Check { label: label.into(), on, run: run("snap.set", json!({ "kind": kind, "on": !on })) });
        }
        snap.push(row("Reach", vec![Widget::Slider { label: "Snap reach".into(), value: f64::from(set.tolerance_px), min: 2.0, max: 40.0, step: 1.0, shown: format!("{} px", set.tolerance_px), run: with("snap.tolerance", json!({}), "px") }]));
        if set.angle {
            snap.push(Widget::Number { label: "Angle step (degrees)".into(), value: set.angle_step, run: with("snap.angle", json!({}), "deg") });
        }
        out.push(group("Snap to", snap));
        if matches!(d.tool, Some(ToolKind::Arc | ToolKind::Spline)) {
            out.push(row("Curve accuracy", vec![Widget::Number { label: "Curve accuracy (m)".into(), value: set.curve_tolerance, run: with("draw.tolerance", json!({}), "m") }]));
        }

        let chosen: Vec<&Object> = d.objects.iter().filter(|o| d.selected.contains(&o.id)).collect();
        if let [one] = chosen[..] {
            // A followed box as it is on the frame shown.
            let now = Object { shape: self.shape_now(one).into_owned(), ..one.clone() };
            let mut items = vec![labelled(Widget::Field { label: "Name".into(), value: one.name.clone(), placeholder: String::new(), live: false, run: with("draw.rename", json!({ "id": one.id.0 }), "name") })];
            items.push(Widget::Pairs { rows: self.object_facts(&now) });
            if let Shape::Cuboid { center, size, yaw } = now.shape {
                let fields = [("Middle X (m)", "cx", center[0]), ("Middle Y (m)", "cy", center[1]), ("Middle Z (m)", "cz", center[2]), ("Length (m)", "size_x", size[0]), ("Width (m)", "size_y", size[1]), ("Height (m)", "size_z", size[2]), ("Heading (degrees)", "yaw", yaw.to_degrees())];
                for (label, field, value) in fields {
                    items.push(labelled(Widget::Number { label: label.into(), value: round3(value), run: with("draw.update", json!({ "id": one.id.0 }), field) }));
                }
            }
            out.push(group("Selected", items));
        } else if chosen.len() > 1 {
            out.push(text(format!("{} objects selected.", chosen.len()), "dim"));
        }
        if !chosen.is_empty() || !d.vertices.is_empty() {
            out.push(group(
                "Change",
                vec![
                    button("Copy", &self.titled("Copy the selection", "draw.clone"), run("draw.clone", Value::Null)),
                    unless(button("Join", &self.titled("Join two lines end to end, or polygons into one", "draw.merge"), run("draw.merge", Value::Null)), chosen.len() < 2),
                    button("Delete", &self.titled("Delete the selection", "draw.delete"), run("draw.delete", Value::Null)),
                ],
            ));
            out.push(group(
                "Offset",
                vec![
                    row("Distance (m)", vec![Widget::Number { label: "Offset distance (m)".into(), value: d.offset, run: with("draw.offset_distance", json!({}), "m") }]),
                    button("Offset", &self.titled("Make a parallel copy this far away: positive grows a polygon, and goes to the left of the way a line runs", "draw.offset"), run("draw.offset", Value::Null)),
                ],
            ));
        }

        let shaped: Vec<&Object> = d.objects.iter().filter(|o| (d.selected.contains(&o.id) || d.vertices.iter().any(|(id, _)| *id == o.id)) && !matches!(o.shape, Shape::Cuboid { .. })).collect();
        if let Some(first) = shaped.first() {
            // The height shown is the first chosen corner's.
            let shown = d.vertices.iter().next().and_then(|(id, i)| d.objects.get(id)?.shape.points().get(*i).map(|p| p[2])).or_else(|| first.shape.points().first().map(|p| p[2])).unwrap_or(0.0);
            let mut items = vec![
                Widget::Number { label: "Height (m)".into(), value: round3(shown), run: with("draw.z_set", json!({}), "z") },
                button("To the ground", &self.titled("Put the chosen corners on the ground under them", "draw.z_ground"), run("draw.z_ground", Value::Null)),
                button("Flatten to a plane", "Put the chosen corners on the plane that fits them best", run("draw.flatten", json!({ "plane": true }))),
            ];
            if let [one] = shaped[..] {
                items.extend(self.z_strip(one));
            }
            out.push(group("Heights", items));
        }

        if !d.objects.is_empty() {
            let mut items: Vec<Widget> = d
                .objects
                .iter()
                .take(LISTED)
                .map(|o| Widget::Button { label: o.name.clone(), title: format!("Select {}", o.name), pressed: Some(d.selected.contains(&o.id)), disabled: false, primary: false, run: run("draw.select", json!({ "id": o.id.0 })) })
                .collect();
            if d.objects.len() > LISTED {
                items.push(text(format!("and {} more", d.objects.len() - LISTED), "dim"));
            }
            out.push(group(format!("Drawn ({})", d.objects.len()), items));
        }
        out
    }

    /// The height along a line or round a polygon against the distance
    /// along it in plan, every corner marked.
    fn z_strip(&self, o: &Object) -> Option<Widget> {
        let mut points: Vec<DVec3> = o.shape.points().iter().map(|p| DVec3::from(*p)).collect();
        if matches!(o.shape, Shape::Polygon { .. }) {
            points.extend(points.first().copied());
        }
        if points.len() < 2 {
            return None;
        }
        let (scale, unit) = if self.units.feet { (1.0 / 0.3048, "ft") } else { (1.0, "m") };
        let mut series: Vec<[f64; 2]> = geom::chainage(&points).iter().zip(&points).map(|(along, p)| [along * scale, p.z * scale]).collect();
        let corners = series.len();
        // A long sampled curve is thinned for the chart; its ends stay.
        let thinned = series.len() > PLOTTED;
        if let (true, Some(last)) = (thinned, series.last().copied()) {
            let step = series.len().div_ceil(PLOTTED);
            series = series.into_iter().step_by(step).collect();
            if series.last() != Some(&last) {
                series.push(last);
            }
        }
        let marks = if thinned || corners > MARKED { vec![0, series.len() - 1] } else { (0..series.len()).collect() };
        Some(Widget::Plot { label: format!("Height along {}", o.name), series, marks, x_label: "Along".into(), y_label: "Height".into(), x_unit: unit, y_unit: unit, decimals: self.units.decimals, dots: Vec::new(), breaks: Vec::new() })
    }

    pub(crate) fn history_panel(&self) -> Vec<Widget> {
        let steps = self.drawing.history.steps();
        if steps.is_empty() {
            let mut out = vec![text("Every change to the drawing is listed here, and can be undone.", "dim")];
            out.extend(self.log_widgets());
            return out;
        }
        let done = steps.iter().filter(|s| !s.undone).count();
        let name = |i: usize| steps.get(i).map_or("", |s| s.name.as_str());
        let mut out = vec![row(
            "Undo and redo",
            vec![
                unless(button("Undo", &self.titled(&format!("Undo \u{201c}{}\u{201d}", name(done.wrapping_sub(1))), "edit.undo"), run("edit.undo", Value::Null)), done == 0),
                unless(button("Redo", &self.titled(&format!("Do \u{201c}{}\u{201d} again", name(done)), "edit.redo"), run("edit.redo", Value::Null)), done == steps.len()),
            ],
        )];
        let to = |i: usize, title: &str| button(name(i), &format!("{title} \u{201c}{}\u{201d}", name(i)), run("edit.undo_to", json!({ "step": i + 1 })));
        if done > 0 {
            out.push(group("Done", (0..done).rev().take(LISTED).map(|i| to(i, "Go back to just after")).collect()));
        }
        if done < steps.len() {
            out.push(group("Undone", (done..steps.len()).take(LISTED).map(|i| to(i, "Do again up to")).collect()));
        }
        // The permanent log: who changed what and when, also what undo cannot reach.
        out.extend(self.log_widgets());
        out
    }
}
