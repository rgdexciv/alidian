//! Lines made from a result's grid — contours and breaklines — become drawn
//! objects with labels (added to the label list when first needed), in one
//! undoable step, so editing, the project file, GeoJSON and DXF reach them.

use super::contour::contours;
use super::edges::breaklines;
use super::Grid;
use crate::annotate::{AttrKind, AttrSpec, Geometry, LabelClass, LineStyle, MOST_CLASSES};
use crate::draw::{Object, ObjectId, Shape};
use crate::session::Session;
use serde_json::{json, Value};

/// Whether a grid holds heights (a DTM or a DSM): the surfaces the survey
/// tools measure. Slope, aspect, flow, depth and cut-and-fill grids do not.
pub(crate) fn is_height(name: &str) -> bool {
    matches!(name, "DTM" | "DSM")
}

/// The unit a grid's cells are in.
pub(crate) fn unit_of(name: &str) -> &'static str {
    match name {
        "Slope" | "Aspect" => "°",
        "Flow" => "cells",
        _ => "m",
    }
}

/// Lines made from grids (contours, slope breaks, streams) the drawing holds at most, and their points.
const MOST_GRID_LINES: usize = 10_000;
const MOST_GRID_POINTS: usize = 500_000;

/// A label lines are made with: its id, name and colour, and whether it
/// carries an elevation.
struct Kind {
    id: &'static str,
    name: &'static str,
    color: [u8; 3],
    style: LineStyle,
    elevation: bool,
}

const CONTOUR: Kind = Kind { id: "contour", name: "Contour", color: [176, 132, 82], style: LineStyle::Solid, elevation: true };
const MAJOR: Kind = Kind { id: "contour_major", name: "Major contour", color: [122, 82, 44], style: LineStyle::Solid, elevation: true };
const STREAM: Kind = Kind { id: "stream", name: "Stream", color: [72, 140, 214], style: LineStyle::Solid, elevation: false };
/// Lines traced from a DTM where its slope turns: not burned into later DTMs.
const TRACED: Kind = Kind { id: "slope_break", name: "Slope break", color: [232, 152, 74], style: LineStyle::Dashed, elevation: false };
const BREAKLINE: Kind = Kind { id: super::terrain::BREAKLINE, name: "Breakline", color: [214, 92, 97], style: LineStyle::Dashed, elevation: false };

impl Session {
    /// Add a label to the list when it is not there yet.
    fn survey_label(&mut self, k: &Kind) -> Result<(), String> {
        let t = &mut self.labels.taxonomy;
        if t.find(k.id).is_some() {
            return Ok(());
        }
        if t.classes.len() >= MOST_CLASSES {
            return Err(format!("The label list is full ({MOST_CLASSES} labels): make room for {}.", k.name));
        }
        let attrs = if k.elevation {
            vec![AttrSpec { key: "elevation".into(), name: "Elevation".into(), kind: AttrKind::Number { min: None, max: None, unit: "m".into() }, required: false, default: None, per_frame: false }]
        } else {
            Vec::new()
        };
        t.classes.push(LabelClass { id: k.id.into(), name: k.name.into(), color: k.color, style: k.style, geometry: Geometry::Line, attrs, links: Vec::new(), size: None });
        self.touch("labels");
        Ok(())
    }

    /// The held grid a command names: its result and its place in it.
    pub(crate) fn named_grid(&self, args: &Value) -> Result<Grid, String> {
        let id = args.get("result").and_then(Value::as_u64).ok_or("This needs the \"result\" whose grid to use.")?;
        let k = args.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize;
        let r = self.analyses.results.iter().find(|r| u64::from(r.id) == id).ok_or("There is no such result.")?;
        let g = r.grids.get(k).ok_or("That result has no such grid.")?;
        if !is_height(&g.name) {
            return Err(format!("{} is not a surface of heights: choose a DTM or DSM.", g.name));
        }
        g.grid.clone().ok_or_else(|| format!("{} is made again when {} opens; it can be used then.", g.name, r.cloud))
    }

    /// The held DTM a command names as the ground: its grid and its name in words.
    pub(crate) fn named_dtm(&self, args: &Value) -> Result<(Grid, String), String> {
        let id = args.get("result").and_then(Value::as_u64).ok_or("This needs the \"result\" whose DTM is the ground.")?;
        let k = args.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize;
        let r = self.analyses.results.iter().find(|r| u64::from(r.id) == id).ok_or("There is no such result.")?;
        let g = r.grids.get(k).ok_or("That result has no such grid.")?;
        if g.name != "DTM" {
            return Err(format!("{} is not a DTM: the ground is a DTM (make one in the Terrain block).", g.name));
        }
        let grid = g.grid.clone().ok_or_else(|| format!("{} is made again when {} opens; it can be used then.", g.name, r.cloud))?;
        Ok((grid, self.grid_label(args)))
    }

    /// A result's grid in words: "DTM of site.las (result 3)".
    pub(crate) fn grid_label(&self, args: &Value) -> String {
        let id = args.get("result").and_then(Value::as_u64).unwrap_or(0);
        let k = args.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize;
        self.analyses.results.iter().find(|r| u64::from(r.id) == id).and_then(|r| r.grids.get(k).map(|g| format!("{} of {} (result {})", g.name, r.cloud, r.id))).unwrap_or_else(|| "a grid".into())
    }

    /// Make lines as drawn objects, in one step named `step`. Lines made
    /// from grids are bounded across runs, since the drawing is drawn and
    /// kept whole with every change.
    fn survey_lines(&mut self, step: &str, lines: Vec<(&Kind, Vec<[f64; 3]>, Option<f64>)>) -> Result<usize, String> {
        let made_from_grids = |o: &&Object| matches!(o.label.as_deref(), Some("contour" | "contour_major" | "slope_break" | "stream"));
        let (have_lines, have_points) = self.drawing.objects.iter().filter(made_from_grids).fold((0usize, 0usize), |(l, p), o| (l + 1, p + o.shape.points().len()));
        let new_points: usize = lines.iter().map(|(_, p, _)| p.len()).sum();
        if have_lines + lines.len() > MOST_GRID_LINES || have_points + new_points > MOST_GRID_POINTS {
            return Err(format!(
                "The drawing already holds {have_lines} lines made from grids ({have_points} points); these {} more would pass {MOST_GRID_LINES} lines or {MOST_GRID_POINTS} points. Remove some contours or streams first, or use a wider interval.",
                lines.len()
            ));
        }
        let mut kinds: Vec<&Kind> = Vec::new();
        for (k, _, _) in &lines {
            if !kinds.iter().any(|x| x.id == k.id) {
                kinds.push(k);
            }
        }
        for k in kinds {
            self.survey_label(k)?;
        }
        let mut changes: Vec<(ObjectId, Option<Object>)> = Vec::with_capacity(lines.len());
        for (k, points, z) in lines {
            let id = self.drawing.ids.next();
            let name = match z {
                Some(z) => format!("{} {z:.2} m", k.name),
                None => format!("{} {}", k.name, changes.len() + 1),
            };
            let mut o = Object::new(id.clone(), name, Shape::Polyline { points }, None);
            o.label = Some(k.id.into());
            if let Some(z) = z {
                o.attrs.insert("elevation".into(), json!((z * 1000.0).round() / 1000.0));
            }
            changes.push((id, Some(o)));
        }
        let made = changes.len();
        if made > 0 {
            self.step(step, changes)?;
        }
        Ok(made)
    }

    /// Make streams as drawn lines with the Stream label, in one step.
    pub(crate) fn stream_lines(&mut self, lines: Vec<Vec<[f64; 3]>>) -> Result<usize, String> {
        self.survey_lines("Streams", lines.into_iter().map(|l| (&STREAM, l, None)).collect())
    }

    pub(crate) fn lines_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let number = |key: &str, or: f64| args.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(or);
        let result = match id {
            "analysis.contours" => (|| {
                let grid = self.named_grid(args)?;
                let (minor, major) = (number("minor", 1.0), number("major", 5.0));
                let found = contours(&grid, minor, major)?;
                let lines = found.into_iter().map(|c| (if c.major { &MAJOR } else { &CONTOUR }, c.points, Some(c.z))).collect();
                let made = self.survey_lines("Contours", lines)?;
                self.say(&format!("{made} contour lines, every {minor} m (every {major} m major)."));
                Ok(())
            })(),
            "analysis.breaklines" => (|| {
                let grid = self.named_grid(args)?;
                let degrees = number("degrees", 20.0);
                let found = breaklines(&grid, degrees);
                let capped = found.len() >= super::edges::MOST_LINES;
                let lines = found.into_iter().map(|l| (&TRACED, l, None)).collect();
                let made = self.survey_lines("Slope breaks", lines)?;
                self.say(&match (made, capped) {
                    (0, _) => format!("No place turns by more than {degrees}°: no slope breaks."),
                    (n, false) => format!("{n} slope breaks where the ground turns by more than {degrees}°. They are not burned into DTMs; draw a breakline for that."),
                    (n, true) => format!("{n} slope breaks, the most one run makes: the ground turns by more than {degrees}° in many places; try a larger angle."),
                });
                Ok(())
            })(),
            "survey.breakline" => (|| {
                // Draw one by hand: the Breakline label and the line tool.
                self.survey_label(&BREAKLINE)?;
                self.run("label.pick", &json!({ "id": BREAKLINE.id }))?;
                self.run("draw.polyline", &Value::Null)?;
                Ok(())
            })(),
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["analysis", "draw"]);
        }
        Some(result)
    }
}
