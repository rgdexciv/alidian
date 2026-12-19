//! The Draw and History panels, described as data like every other panel.

use super::session::{corners, sides};
use super::tools::ToolKind;
use super::{geom, Object, ObjectId, Shape};
use crate::panel::{button, group, heading, labelled, row, run, text, toggle, unless, with, Widget};
use crate::session::Session;
use glam::{DVec2, DVec3};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// At most this many steps are listed by name.
const LISTED: usize = 200;
/// An open group of the Draw list shows this many objects at first, and
/// "Show more" adds as many.
const ROWS: usize = 50;
/// A drawing of at most this many objects starts with every group open.
const OPEN_UP_TO: usize = 20;

/// What the Draw panel's list of drawn objects shows. It is the person's
/// view of the list, never part of the project. A group goes by its label's
/// id, and by "" when its objects have no label.
#[derive(Debug, Default)]
pub struct Listing {
    /// The groups the person opened or closed.
    folds: BTreeMap<String, bool>,
    /// How many objects an open group lists, once more were asked for.
    rows: BTreeMap<String, usize>,
    /// The one selected object its group was closed over: that group stays
    /// closed until something else is selected.
    closed_over: Option<ObjectId>,
}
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

    /// The group a drawn object is listed in: its label's id, or "" when it
    /// has no label or its label is no longer in the list.
    fn list_key<'a>(&'a self, o: &'a Object) -> &'a str {
        o.label.as_deref().filter(|id| self.labels.taxonomy.find(id).is_some()).unwrap_or("")
    }

    /// The selected object, when exactly one is.
    fn one_selected(&self) -> Option<&Object> {
        let mut ids = self.drawing.selected.iter();
        match (ids.next(), ids.next()) {
            (Some(id), None) => self.drawing.objects.get(id),
            _ => None,
        }
    }

    /// Whether a group of the list is shown open. The one selected object
    /// opens its group, unless the group was closed over it; else it is as
    /// the person left it; untouched, a small drawing is open and a large
    /// one closed.
    fn list_open(&self, key: &str) -> bool {
        let d = &self.drawing;
        let revealed = self.one_selected().is_some_and(|o| self.list_key(o) == key && d.listing.closed_over.as_ref() != Some(&o.id));
        revealed || d.listing.folds.get(key).copied().unwrap_or(d.objects.len() <= OPEN_UP_TO)
    }

    /// The group a list command names: a label's id, or "" with none named.
    fn list_group(&self, args: &Value) -> Result<String, String> {
        match args.get("label").and_then(Value::as_str).map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) if self.labels.taxonomy.find(id).is_some() => Ok(id.to_string()),
            Some(_) => Err("There is no such label.".into()),
            None => Ok(String::new()),
        }
    }

    /// Open or close a group of the list; with neither said, flip what is shown.
    pub(crate) fn list_fold(&mut self, args: &Value) -> Result<(), String> {
        let key = self.list_group(args)?;
        let open = args.get("open").and_then(Value::as_bool).unwrap_or(!self.list_open(&key));
        // The one selected object, when this is its group.
        let held = self.one_selected().filter(|o| self.list_key(o) == key).map(|o| o.id.clone());
        let listing = &mut self.drawing.listing;
        if open {
            if held.is_some() {
                listing.closed_over = None;
            }
        } else {
            // Closed, a group goes back to its first rows; closed over the
            // selection, it stays closed while that object is the one selected.
            listing.rows.remove(&key);
            if held.is_some() {
                listing.closed_over = held;
            }
        }
        listing.folds.insert(key, open);
        Ok(())
    }

    /// List the next rows of a group, never more than it holds.
    pub(crate) fn list_more(&mut self, args: &Value) -> Result<(), String> {
        let key = self.list_group(args)?;
        let count = self.drawing.objects.iter().filter(|o| self.list_key(o) == key).count();
        let rows = self.drawing.listing.rows.get(&key).copied().unwrap_or(ROWS);
        self.drawing.listing.rows.insert(key, (rows + ROWS).min(count.max(ROWS)));
        Ok(())
    }

    /// Forget the object a group was closed over once it is no longer the
    /// one selected, so selecting it afresh opens its group again.
    pub(crate) fn list_tidy(&mut self) {
        let d = &mut self.drawing;
        if d.listing.closed_over.as_ref().is_some_and(|id| d.selected.len() != 1 || !d.selected.contains(id)) {
            d.listing.closed_over = None;
        }
    }

    /// The drawn objects: a fold for each label that has objects, in the
    /// label list's order, then one for the objects with no label. Only an
    /// open fold sends its rows, so the panel stays light however much is drawn.
    fn drawn_list(&self) -> Vec<Widget> {
        let d = &self.drawing;
        if d.objects.is_empty() {
            return Vec::new();
        }
        let mut groups: BTreeMap<&str, Vec<&Object>> = BTreeMap::new();
        for o in d.objects.iter() {
            groups.entry(self.list_key(o)).or_default().push(o);
        }
        let one = self.one_selected().map(|o| &o.id);
        let row = |o: &Object| Widget::Button { label: o.name.clone(), title: format!("Select {}", o.name), pressed: Some(d.selected.contains(&o.id)), disabled: false, primary: false, run: run("draw.select", json!({ "id": o.id.0 })) };
        let mut out = vec![heading(&format!("Drawn ({})", d.objects.len()))];
        let labels = self.labels.taxonomy.classes.iter().map(|c| (c.id.as_str(), c.name.as_str(), Some(c.color)));
        for (key, title, rgb) in labels.chain([("", "No label", None)]) {
            let Some(mine) = groups.get(key) else {
                continue;
            };
            let selected = mine.iter().filter(|o| d.selected.contains(&o.id)).count();
            let open = self.list_open(key);
            let mut items = Vec::new();
            if open {
                let shown = d.listing.rows.get(key).copied().unwrap_or(ROWS).min(mine.len());
                items.extend(mine[..shown].iter().map(|o| row(o)));
                // The one selected object is in sight even beyond the rows shown.
                if let Some(o) = mine[shown..].iter().find(|o| Some(&o.id) == one) {
                    items.push(row(o));
                }
                let left = mine.len() - shown;
                if left > 0 {
                    let next = left.min(ROWS);
                    items.push(button(&format!("Show {next} more"), &format!("List the next {next} of {title}: {shown} of {} are listed", mine.len()), run("draw.list_more", json!({ "label": key }))));
                }
            }
            let note = if selected > 0 { format!("{selected} selected") } else { String::new() };
            out.push(Widget::Fold { label: title.to_string(), count: mine.len(), note, open, rgb, run: run("draw.list_fold", json!({ "label": key })), items });
        }
        out
    }

    pub(crate) fn draw_panel(&self) -> Vec<Widget> {
        let d = &self.drawing;
        let set = d.settings;
        let mut out = Vec::new();
        match d.tool {
            Some(kind) => {
                out.push(Widget::Text { text: kind.hint(d.draft.len()).to_string(), tone: "plain", testid: "draw-hint" });
                // Enter and Backspace as buttons: a tablet may have no keyboard, and
                // fingers seldom land twice close enough for a double click.
                if !d.draft.is_empty() {
                    let mut being_made = Vec::new();
                    if matches!(kind, ToolKind::Polyline | ToolKind::Polygon | ToolKind::Spline) {
                        let needs = if kind == ToolKind::Polygon { 3 } else { 2 };
                        being_made.push(unless(button("Finish", "Finish the drawing (Enter)", run("draw.finish", Value::Null)), d.draft.len() < needs));
                    }
                    being_made.push(button("Back a point", "Take back the last point (Backspace)", run("draw.back", Value::Null)));
                    out.push(group("The drawing being made", being_made));
                }
            }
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

        out.extend(self.drawn_list());
        // Onto another project of the same place: last month's work onto this month's scan.
        if !self.other_tabs.is_empty() && !d.objects.is_empty() {
            out.push(heading("Copy to another project"));
            let picked = d.selected.len();
            for (id, name) in &self.other_tabs {
                out.push(row(
                    name,
                    vec![
                        unless(button(&format!("Selected ({picked})"), &format!("Copy the selected objects to {name}"), run("draw.copy_to", json!({ "id": id }))), picked == 0),
                        button("All", &format!("Copy every drawn object to {name}"), run("draw.copy_to", json!({ "id": id, "which": "all" }))),
                    ],
                ));
            }
            out.push(text("Only onto a project whose clouds are in the same place: objects keep their coordinates.", "dim"));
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
