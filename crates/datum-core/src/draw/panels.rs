//! The Draw and History panels, described as data like every other panel.

use super::session::{corners, sides};
use super::tools::ToolKind;
use super::{geom, Object, Shape};
use crate::panel::{button, group, row, run, text, toggle, unless, with, Widget};
use crate::session::Session;
use glam::DVec2;
use serde_json::{json, Value};

/// At most this many objects or steps are listed by name.
const LISTED: usize = 200;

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

        let mut snap = vec![toggle("Snapping", set.snap, run("snap.toggle", Value::Null))];
        for (kind, label, on) in [("vertex", "Corners", set.vertex), ("midpoint", "Middles", set.midpoint), ("edge", "Lines", set.edge), ("cloud", "Points", set.cloud), ("ground", "Ground", set.ground), ("grid", "Grid", set.grid), ("angle", "Angles", set.angle)] {
            snap.push(Widget::Check { label: label.into(), on, run: run("snap.set", json!({ "kind": kind, "on": !on })) });
        }
        snap.push(Widget::Slider { label: "Snap reach".into(), value: f64::from(set.tolerance_px), min: 2.0, max: 40.0, step: 1.0, shown: format!("{} px", set.tolerance_px), run: with("snap.tolerance", json!({}), "px") });
        if set.angle {
            snap.push(Widget::Number { label: "Angle step (degrees)".into(), value: set.angle_step, run: with("snap.angle", json!({}), "deg") });
        }
        out.push(group("Snap to", snap));
        if matches!(d.tool, Some(ToolKind::Arc | ToolKind::Spline)) {
            out.push(row("Curve accuracy", vec![Widget::Number { label: "Curve accuracy (m)".into(), value: set.curve_tolerance, run: with("draw.tolerance", json!({}), "m") }]));
        }

        let chosen: Vec<&Object> = d.objects.iter().filter(|o| d.selected.contains(&o.id)).collect();
        if let [one] = chosen[..] {
            let mut items = vec![Widget::Field { label: "Name".into(), value: one.name.clone(), placeholder: String::new(), live: false, run: with("draw.rename", json!({ "id": one.id.0 }), "name") }];
            items.push(Widget::Pairs { rows: self.object_facts(one) });
            if let Shape::Cuboid { size, yaw, .. } = one.shape {
                for (label, field, value) in [("Length (m)", "size_x", size[0]), ("Width (m)", "size_y", size[1]), ("Height (m)", "size_z", size[2]), ("Heading (degrees)", "yaw", yaw.to_degrees())] {
                    items.push(Widget::Number { label: label.into(), value: round3(value), run: with("draw.update", json!({ "id": one.id.0 }), field) });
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
                    Widget::Number { label: "Offset distance (m)".into(), value: d.offset, run: with("draw.offset_distance", json!({}), "m") },
                    button("Offset", &self.titled("Make a parallel copy this far away", "draw.offset"), run("draw.offset", Value::Null)),
                ],
            ));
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

    pub(crate) fn history_panel(&self) -> Vec<Widget> {
        let steps = self.drawing.history.steps();
        if steps.is_empty() {
            return vec![text("Every change to the drawing is listed here, and can be undone.", "dim")];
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
        out
    }
}
