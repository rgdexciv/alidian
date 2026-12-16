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
        _ => ("encroachment", "Encroachment", [214, 69, 65], false),
    }
}

/// The most of one label the drawing holds, and the most drawn in one run.
const MOST_OF_A_LABEL: usize = 5000;
const MOST_A_RUN: usize = 500;

fn number_attr(key: &str, name: &str) -> AttrSpec {
    AttrSpec { key: key.into(), name: name.into(), kind: AttrKind::Number { min: None, max: None, unit: "m".into() }, required: false, default: None, per_frame: false }
}

impl Session {
    pub(crate) fn extraction_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "analysis.inventory" => (|| {
                let (name, ring) = self.chosen_polygons(args)?.into_iter().next().ok_or("Select the zone's polygon.")?;
                let above = args.get("above").and_then(Value::as_f64).unwrap_or(0.5);
                let ground = args.get("ground").map(|g| self.named_grid(g)).transpose()?;
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Inventory { name, polygon: ring.iter().map(|p| [p[0], p[1]]).collect(), above, ground })?;
                self.touch("analysis");
                Ok(())
            })(),
            "analysis.curbs" => (|| {
                let grid = self.named_grid(args)?;
                let number = |key: &str, or: f64| args.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(or);
                let (low, high) = (number("low", 0.05), number("high", 0.35));
                let found = super::extract::curbs(&grid, low, high)?;
                let total: f64 = found.iter().map(|(l, _)| l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f64>()).sum();
                let mean = if found.is_empty() { 0.0 } else { found.iter().map(|(_, s)| s).sum::<f64>() / found.len() as f64 };
                let rows = found.iter().enumerate().map(|(k, (l, s))| vec![format!("{}", k + 1), format!("{:.2}", l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f64>()), format!("{:.1}", s * 100.0)]).collect();
                let made = self.found_lines("Curbs", ("curb", "Curb", [214, 214, 222]), &found)?;
                let message = if made == 0 {
                    format!("No curb: the ground steps by {:.0} to {:.0} cm nowhere. From {}.", low * 100.0, high * 100.0, self.grid_label(args))
                } else {
                    format!("{made} curb{} traced, {total:.0} m in all, stepping {:.0} cm on average. From {}.", if made == 1 { "" } else { "s" }, mean * 100.0, self.grid_label(args))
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

    /// Draw found lines with a label and each one's height, in one step.
    pub(crate) fn found_lines(&mut self, step: &str, label: (&'static str, &'static str, [u8; 3]), lines: &[(Vec<[f64; 3]>, f64)]) -> Result<usize, String> {
        let (id, name, color) = label;
        let usable: Vec<&(Vec<[f64; 3]>, f64)> = lines.iter().filter(|(l, h)| l.len() >= 2 && h.is_finite() && l.iter().flatten().all(|v| v.is_finite())).take(MOST_A_RUN).collect();
        if usable.is_empty() {
            return Ok(0);
        }
        let have = self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some(id)).count();
        if have + usable.len() > MOST_OF_A_LABEL {
            return Err(format!("The drawing already holds {have} objects labelled {name}; {} more would pass {MOST_OF_A_LABEL}. Remove some first.", usable.len()));
        }
        let t = &mut self.labels.taxonomy;
        if t.find(id).is_none() {
            if t.classes.len() >= MOST_CLASSES {
                return Err(format!("The label list is full ({MOST_CLASSES} labels): make room for {name}."));
            }
            t.classes.push(LabelClass { id: id.into(), name: name.into(), color, style: LineStyle::Solid, geometry: Geometry::Line, attrs: vec![number_attr("height", "Height")], links: Vec::new(), size: None });
            self.touch("labels");
        }
        let mut changes = Vec::with_capacity(usable.len());
        for (k, (line, height)) in usable.into_iter().enumerate() {
            let object_id = self.drawing.ids.next();
            let mut o = Object::new(object_id.clone(), format!("{name} {} ({:.2} m)", have + k + 1, height), Shape::Polyline { points: line.clone() }, None);
            o.label = Some(id.into());
            o.attrs.insert("height".into(), json!((height * 1000.0).round() / 1000.0));
            changes.push((object_id, Some(o)));
        }
        let made = changes.len();
        self.step(step, changes)?;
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
