//! Extraction in the session: its commands, and drawing what the finders
//! find as labelled objects in one undoable step.

use super::inspect::FoundBox;
use super::Job;
use crate::annotate::{AttrKind, AttrSpec, Geometry, LabelClass, LineStyle, MOST_CLASSES};
use crate::draw::{Object, Shape};
use crate::session::Session;
use serde_json::{json, Value};

/// Each kind of thing found: its label's id, name and colour, and whether it has a width.
fn label_of(kind: &str) -> (&'static str, &'static str, [u8; 3], bool) {
    match kind {
        "pole" => ("pole", "Pole", [140, 146, 158], true),
        "sign" => ("sign", "Sign", [236, 184, 46], true),
        "tree" => ("tree", "Tree", [76, 166, 86], true),
        "object" => ("object", "Object", [156, 122, 206], true),
        "added" => ("added", "Added", [64, 186, 96], true),
        "removed" => ("removed", "Removed", [222, 66, 58], true),
        _ => ("encroachment", "Encroachment", [214, 69, 65], false),
    }
}

/// The label of each kind of line or polygon found: id, name, colour, geometry.
fn shape_label(kind: &str) -> Option<(&'static str, &'static str, [u8; 3], Geometry)> {
    Some(match kind {
        "curb" => ("curb", "Curb", [214, 214, 222], Geometry::Line),
        "wire" => ("wire", "Wire", [255, 196, 60], Geometry::Line),
        "wall" => ("wall", "Wall", [190, 150, 116], Geometry::Polygon),
        "floor" => ("floor", "Floor", [116, 170, 204], Geometry::Polygon),
        "roof" => ("roof", "Roof", [204, 96, 84], Geometry::Polygon),
        _ => return None,
    })
}

/// The figures kept with found shapes: key, name and unit.
fn value_name(key: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match key {
        "height" => ("height", "Height", "m"),
        "sag" => ("sag", "Sag", "m"),
        "span" => ("span", "Span", "m"),
        "clearance" => ("clearance", "Lowest above ground", "m"),
        "catenary" => ("catenary", "Catenary parameter", "m"),
        "area" => ("area", "Area", "m²"),
        "tilt" => ("tilt", "Tilt", "°"),
        _ => return None,
    })
}

/// The most of one label the drawing holds, and the most drawn in one run.
const MOST_OF_A_LABEL: usize = 5000;
pub(crate) const MOST_A_RUN: usize = 500;

fn number_attr(key: &str, name: &str) -> AttrSpec {
    AttrSpec { key: key.into(), name: name.into(), kind: AttrKind::Number { min: None, max: None, unit: "m".into() }, required: false, default: None, per_frame: false }
}

impl Session {
    pub(crate) fn extraction_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "analysis.inventory" => (|| {
                let (name, ring) = self.chosen_polygons(args)?.into_iter().next().ok_or("Select the zone's polygon.")?;
                let above = args.get("above").and_then(Value::as_f64).unwrap_or(0.5);
                let (ground, ground_label) = args.get("ground").map(|g| self.named_dtm(g)).transpose()?.map_or((None, String::new()), |(g, l)| (Some(g), l));
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Inventory { name, polygon: ring.iter().map(|p| [p[0], p[1]]).collect(), above, ground, ground_label })?;
                self.touch("analysis");
                Ok(())
            })(),
            "analysis.planes" => (|| {
                let (name, ring) = self.chosen_polygons(args)?.into_iter().next().ok_or("Select the polygon round the building.")?;
                let least = args.get("least").and_then(Value::as_u64).unwrap_or(500) as usize;
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Planes { name, polygon: ring.iter().map(|p| [p[0], p[1]]).collect(), least })?;
                self.touch("analysis");
                Ok(())
            })(),
            "analysis.wires" => (|| {
                let (name, ring) = self.chosen_polygons(args)?.into_iter().next().ok_or("Select the zone's polygon.")?;
                let above = args.get("above").and_then(Value::as_f64).unwrap_or(3.0);
                let (ground, ground_label) = args.get("ground").map(|g| self.named_dtm(g)).transpose()?.map_or((None, String::new()), |(g, l)| (Some(g), l));
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Wires { name, polygon: ring.iter().map(|p| [p[0], p[1]]).collect(), above, ground, ground_label })?;
                self.touch("analysis");
                Ok(())
            })(),
            "analysis.curbs" => (|| {
                let grid = self.named_grid(args)?;
                let number = |key: &str, or: f64| args.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(or);
                let (low, high) = (number("low", 0.05), number("high", 0.35));
                // The longest first: those past what one run draws are said, not drawn.
                let mut found = super::extract::curbs(&grid, low, high)?;
                let all = found.len();
                found.truncate(MOST_A_RUN);
                let total: f64 = found.iter().map(|(l, _)| l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f64>()).sum();
                let mean = if found.is_empty() { 0.0 } else { found.iter().map(|(_, s)| s).sum::<f64>() / found.len() as f64 };
                let rows = found.iter().enumerate().map(|(k, (l, s))| vec![format!("{}", k + 1), format!("{:.2}", l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f64>()), format!("{:.1}", s * 100.0)]).collect();
                let shapes: Vec<super::extract::FoundShape> = found.iter().map(|(l, h)| super::extract::FoundShape { kind: "curb".into(), points: l.clone(), closed: false, values: vec![("height".into(), *h)] }).collect();
                let made = self.found_shapes("Curbs", &shapes)?;
                let message = if made == 0 {
                    format!("No curb: the ground steps by {:.0} to {:.0} cm nowhere. From {}.", low * 100.0, high * 100.0, self.grid_label(args))
                } else {
                    format!("{made} curb{} traced, {total:.0} m in all, stepping {:.0} cm on average.{} From {}.", if made == 1 { "" } else { "s" }, mean * 100.0, if all > MOST_A_RUN { format!(" {all} found: the {MOST_A_RUN} longest are drawn.") } else { String::new() }, self.grid_label(args))
                };
                let table = super::Table { title: "Curbs".into(), columns: ["Curb", "Length (m)", "Step (cm)"].map(String::from).to_vec(), rows };
                let (scene, cloud) = self.grid_source(args);
                self.engine_result(scene, cloud, Job::Curbs { low, high }, message, vec![table], Vec::new(), Vec::new());
                Ok(())
            })(),
            _ => return None,
        };
        Some(result)
    }

    /// Draw found lines and polygons labelled by their kind, with their
    /// figures, in one step named `step`.
    pub(crate) fn found_shapes(&mut self, step: &str, shapes: &[super::extract::FoundShape]) -> Result<usize, String> {
        let usable: Vec<&super::extract::FoundShape> = shapes
            .iter()
            .filter(|s| shape_label(&s.kind).is_some() && s.points.len() >= if s.closed { 3 } else { 2 } && s.points.len() <= 10_000 && s.points.iter().flatten().all(|v| v.is_finite()) && s.values.iter().all(|(_, v)| v.is_finite()))
            .take(MOST_A_RUN)
            .collect();
        if usable.is_empty() {
            return Ok(0);
        }
        for s in &usable {
            let Some((id, name, color, geometry)) = shape_label(&s.kind) else {
                continue;
            };
            let have = self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some(id)).count();
            let adding = usable.iter().filter(|o| o.kind == s.kind).count();
            if have + adding > MOST_OF_A_LABEL {
                return Err(format!("The drawing already holds {have} objects labelled {name}; {adding} more would pass {MOST_OF_A_LABEL}. Remove some first."));
            }
            let t = &mut self.labels.taxonomy;
            if t.find(id).is_none() {
                if t.classes.len() >= MOST_CLASSES {
                    return Err(format!("The label list is full ({MOST_CLASSES} labels): make room for {name}."));
                }
                let mut attrs = Vec::new();
                for (key, _) in usable.iter().filter(|o| o.kind == s.kind).flat_map(|o| o.values.iter()) {
                    if let Some((key, title, unit)) = value_name(key) {
                        if !attrs.iter().any(|a: &AttrSpec| a.key == key) {
                            attrs.push(AttrSpec { key: key.into(), name: title.into(), kind: AttrKind::Number { min: None, max: None, unit: unit.into() }, required: false, default: None, per_frame: false });
                        }
                    }
                }
                t.classes.push(LabelClass { id: id.into(), name: name.into(), color, style: LineStyle::Solid, geometry, attrs, links: Vec::new(), size: None });
                self.touch("labels");
            }
        }
        let mut changes: Vec<(crate::draw::ObjectId, Option<Object>)> = Vec::with_capacity(usable.len());
        for s in usable {
            let Some((id, name, _, _)) = shape_label(&s.kind) else {
                continue;
            };
            let n = self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some(id)).count() + changes.iter().filter(|(_, o)| o.as_ref().and_then(|o| o.label.as_deref()) == Some(id)).count() + 1;
            let object_id = self.drawing.ids.next();
            let shape = if s.closed { Shape::Polygon { points: s.points.clone() } } else { Shape::Polyline { points: s.points.clone() } };
            let lead = s.values.first().and_then(|(k, v)| value_name(k).map(|(_, title, unit)| format!(" ({} {v:.2} {unit})", title.to_lowercase())));
            let mut o = Object::new(object_id.clone(), format!("{name} {n}{}", lead.unwrap_or_default()), shape, None);
            o.label = Some(id.into());
            for (key, value) in &s.values {
                if let Some((key, _, _)) = value_name(key) {
                    o.attrs.insert(key.into(), json!((value * 1000.0).round() / 1000.0));
                }
            }
            changes.push((object_id, Some(o)));
        }
        let made = changes.len();
        if made > 0 {
            self.step(step, changes)?;
        }
        Ok(made)
    }

    /// Draw found boxes as upright boxes labelled by their kind (Encroachment
    /// when they have none), with their height (and width), in one step.
    pub(crate) fn found_boxes(&mut self, boxes: &[FoundBox]) -> Result<usize, String> {
        let usable: Vec<&FoundBox> = boxes
            .iter()
            .filter(|b| b.center.iter().chain(&b.size).all(|v| v.is_finite()) && b.height.is_finite() && b.width.is_finite() && b.size.iter().all(|v| *v > 0.0 && *v <= 10_000.0))
            .take(MOST_A_RUN)
            .collect();
        if usable.is_empty() {
            return Ok(0);
        }
        // Room for each label, and the label itself.
        for b in &usable {
            let (id, name, color, wide) = label_of(&b.kind);
            let have = self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some(id)).count();
            let adding = usable.iter().filter(|o| label_of(&o.kind).0 == id).count();
            if have + adding > MOST_OF_A_LABEL {
                return Err(format!("The drawing already holds {have} objects labelled {name}; {adding} more would pass {MOST_OF_A_LABEL}. Remove some first."));
            }
            let t = &mut self.labels.taxonomy;
            if t.find(id).is_none() {
                if t.classes.len() >= MOST_CLASSES {
                    return Err(format!("The label list is full ({MOST_CLASSES} labels): make room for {name}."));
                }
                let mut attrs = vec![number_attr("height", "Height above ground")];
                if wide {
                    attrs.push(number_attr("width", "Width"));
                }
                t.classes.push(LabelClass { id: id.into(), name: name.into(), color, style: LineStyle::Solid, geometry: Geometry::Box, attrs, links: Vec::new(), size: None });
                self.touch("labels");
            }
        }
        let mut changes = Vec::with_capacity(usable.len());
        for b in usable {
            let (id, name, _, wide) = label_of(&b.kind);
            let n = self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some(id)).count() + changes.iter().filter(|(_, o): &&(crate::draw::ObjectId, Option<Object>)| o.as_ref().and_then(|o| o.label.as_deref()) == Some(id)).count() + 1;
            let object_id = self.drawing.ids.next();
            let mut o = Object::new(object_id.clone(), format!("{name} {n} ({:.1} m)", b.height), Shape::Cuboid { center: b.center, size: b.size, yaw: 0.0 }, None);
            o.label = Some(id.into());
            o.attrs.insert("height".into(), json!((b.height * 1000.0).round() / 1000.0));
            if wide {
                o.attrs.insert("width".into(), json!((b.width * 1000.0).round() / 1000.0));
            }
            changes.push((object_id, Some(o)));
        }
        let made = changes.len();
        let step = if boxes.iter().all(|b| b.kind.is_empty()) { "Encroachments" } else { "Inventory" };
        self.step(step, changes)?;
        Ok(made)
    }
}
