//! Labels: what can be labelled, how each kind of label looks, the form of
//! its attributes, and the links it may make. The list travels in the
//! project file and can be saved and opened on its own.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::collections::HashSet;

/// What a label is drawn as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Geometry {
    Line,
    Polygon,
    Box,
    /// Painted onto the cloud's points.
    Points,
}

impl Geometry {
    pub fn title(self) -> &'static str {
        match self {
            Geometry::Line => "Lines",
            Geometry::Polygon => "Polygons",
            Geometry::Box => "Boxes",
            Geometry::Points => "Points",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
}

/// What a field holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AttrKind {
    Choice {
        options: Vec<String>,
    },
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
        #[serde(default)]
        unit: String,
    },
    Text,
    Flag,
}

/// One field of a label's form.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttrSpec {
    pub key: String,
    pub name: String,
    #[serde(flatten)]
    pub kind: AttrKind,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// The value can differ from frame to frame.
    #[serde(default)]
    pub per_frame: bool,
}

/// The longest text a field holds.
pub const LONGEST_TEXT: usize = 500;

impl AttrSpec {
    /// A value for this field, tidied, or why it does not fit. Nothing
    /// (null) clears the field, whatever its kind.
    pub fn check(&self, value: &Value) -> Result<Value, String> {
        if value.is_null() {
            return Ok(Value::Null);
        }
        let name = &self.name;
        match &self.kind {
            AttrKind::Choice { options } => match value.as_str() {
                Some(v) if options.iter().any(|o| o == v) => Ok(Value::String(v.to_string())),
                Some(v) => Err(format!("{name} cannot be “{v}”; it is one of {}.", options.join(", "))),
                None => Err(format!("{name} is one of {}.", options.join(", "))),
            },
            AttrKind::Number { min, max, unit } => {
                let v = value.as_f64().filter(|v| v.is_finite()).ok_or_else(|| format!("{name} is a number."))?;
                let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
                if let Some(lo) = min.filter(|lo| v < *lo) {
                    return Err(format!("{name} is at least {lo}{unit}."));
                }
                if let Some(hi) = max.filter(|hi| v > *hi) {
                    return Err(format!("{name} is at most {hi}{unit}."));
                }
                Ok(serde_json::json!(v))
            }
            AttrKind::Text => {
                let v = value.as_str().ok_or_else(|| format!("{name} is text."))?.trim();
                if v.chars().count() > LONGEST_TEXT {
                    return Err(format!("{name} holds at most {LONGEST_TEXT} characters."));
                }
                Ok(Value::String(v.to_string()))
            }
            AttrKind::Flag => value.as_bool().map(Value::Bool).ok_or_else(|| format!("{name} is yes or no.")),
        }
    }
}

/// A kind of link a label makes: to which labels, how many.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkRule {
    pub kind: String,
    pub to: Vec<String>,
    #[serde(default)]
    pub min: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabelClass {
    pub id: String,
    pub name: String,
    #[serde(serialize_with = "write_colour", deserialize_with = "read_colour")]
    pub color: [u8; 3],
    #[serde(default)]
    pub style: LineStyle,
    pub geometry: Geometry,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attrs: Vec<AttrSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<LinkRule>,
    /// The sizes a box of this label comes in: length, width and height,
    /// each from..to, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[[f64; 2]; 3]>,
}

fn write_colour<S: Serializer>(rgb: &[u8; 3], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]))
}

fn read_colour<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 3], D::Error> {
    let text = String::deserialize(d)?;
    parse_colour(&text).ok_or_else(|| serde::de::Error::custom(format!("\"{text}\" is not a colour like #4f9dde")))
}

/// A colour written as `#rrggbb`.
pub fn parse_colour(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// Every label a project can use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taxonomy {
    pub classes: Vec<LabelClass>,
}

/// At most this many labels in one list.
pub const MOST_CLASSES: usize = 500;

fn choice(key: &str, name: &str, options: &[&str], required: bool, default: Option<&str>) -> AttrSpec {
    AttrSpec { key: key.into(), name: name.into(), kind: AttrKind::Choice { options: options.iter().map(|o| o.to_string()).collect() }, required, default: default.map(|d| Value::String(d.into())), per_frame: false }
}

fn flag(key: &str, name: &str) -> AttrSpec {
    AttrSpec { key: key.into(), name: name.into(), kind: AttrKind::Flag, required: false, default: Some(Value::Bool(false)), per_frame: false }
}

fn class(id: &str, name: &str, color: [u8; 3], geometry: Geometry) -> LabelClass {
    LabelClass { id: id.into(), name: name.into(), color, style: LineStyle::Solid, geometry, attrs: Vec::new(), links: Vec::new(), size: None }
}

impl Taxonomy {
    /// A label list for driving scenes, to start from.
    pub fn driving() -> Taxonomy {
        let occluded = || {
            let mut o = choice("occluded", "Occluded", &["None", "Partly", "Mostly", "Fully"], true, Some("None"));
            o.per_frame = true;
            o
        };
        let vehicle = |id: &str, name: &str, color: [u8; 3], size: [[f64; 2]; 3]| LabelClass { attrs: vec![occluded(), flag("parked", "Parked")], size: Some(size), ..class(id, name, color, Geometry::Box) };
        let person = |id: &str, name: &str, color: [u8; 3], size: [[f64; 2]; 3]| LabelClass { attrs: vec![occluded(), choice("pose", "Pose", &["Standing", "Walking", "Sitting", "Lying"], false, Some("Walking"))], size: Some(size), ..class(id, name, color, Geometry::Box) };
        let mut lane_line = class("lane_line", "Lane line", [236, 236, 236], Geometry::Line);
        lane_line.attrs = vec![choice("type", "Type", &["Solid", "Dashed", "Double", "Botts' dots"], true, Some("Solid")), choice("colour", "Colour", &["White", "Yellow"], false, Some("White"))];
        let mut road_edge = class("road_edge", "Road edge", [201, 162, 107], Geometry::Line);
        road_edge.attrs = vec![choice("type", "Type", &["Kerb", "Grass", "Barrier", "Wall"], false, Some("Kerb"))];
        let mut stop_line = class("stop_line", "Stop line", [255, 138, 101], Geometry::Line);
        stop_line.style = LineStyle::Dashed;
        let mut lane = class("lane", "Lane", [94, 196, 230], Geometry::Polygon);
        lane.links = vec![LinkRule { kind: "boundary".into(), to: vec!["lane_line".into(), "road_edge".into()], min: 2, max: Some(2) }];
        lane.attrs = vec![choice("direction", "Direction", &["Ahead", "Oncoming", "Both"], true, Some("Ahead"))];
        Taxonomy {
            classes: vec![
                vehicle("car", "Car", [79, 157, 222], [[3.0, 6.0], [1.4, 2.3], [1.2, 2.3]]),
                vehicle("truck", "Truck", [160, 132, 240], [[5.0, 20.0], [2.0, 2.8], [2.2, 4.5]]),
                vehicle("bus", "Bus", [43, 179, 163], [[8.0, 18.5], [2.3, 2.8], [2.6, 4.2]]),
                person("pedestrian", "Pedestrian", [240, 107, 93], [[0.3, 1.2], [0.3, 1.2], [1.0, 2.2]]),
                person("cyclist", "Cyclist", [242, 165, 65], [[1.2, 2.3], [0.4, 1.2], [1.0, 2.2]]),
                LabelClass { size: Some([[0.05, 1.5], [0.05, 1.5], [0.3, 4.5]]), ..class("traffic_sign", "Traffic sign", [230, 211, 90], Geometry::Box) },
                LabelClass { size: Some([[0.05, 1.0], [0.05, 1.0], [2.0, 15.0]]), ..class("pole", "Pole", [176, 184, 196], Geometry::Box) },
                lane_line,
                road_edge,
                stop_line,
                lane,
                class("crosswalk", "Crosswalk", [154, 214, 107], Geometry::Polygon),
                class("parking", "Parking", [120, 144, 230], Geometry::Polygon),
                class("ground", "Ground", [141, 123, 90], Geometry::Points),
                class("vegetation", "Vegetation", [76, 175, 80], Geometry::Points),
                class("building", "Building", [176, 124, 198], Geometry::Points),
            ],
        }
    }

    pub fn find(&self, id: &str) -> Option<&LabelClass> {
        self.classes.iter().find(|c| c.id == id)
    }

    pub fn to_json(&self) -> String {
        serde_json::json!({ "alidian": "labels", "version": 1, "classes": self.classes }).to_string()
    }

    /// A label list from its file, checked whole: a damaged list is refused
    /// with the reason, never half read.
    pub fn from_json(text: &str) -> Result<Taxonomy, String> {
        let Ok(Value::Object(mut file)) = serde_json::from_str::<Value>(text) else {
            return Err("This file could not be read as a label list.".into());
        };
        // Under "datum" in a file saved when the program was called that.
        if let Some(kind) = file.get("alidian").or_else(|| file.get("datum")).and_then(Value::as_str) {
            if kind != "labels" {
                return Err(format!("This is an Alidian {kind} file, not a label list."));
            }
        }
        let Some(Value::Array(listed)) = file.remove("classes") else {
            return Err("This file has no list of labels.".into());
        };
        if listed.len() > MOST_CLASSES {
            return Err(format!("A label list holds at most {MOST_CLASSES} labels; this one has {}.", listed.len()));
        }
        let mut classes = Vec::with_capacity(listed.len());
        for (n, value) in listed.into_iter().enumerate() {
            let named = value.get("name").and_then(Value::as_str).map_or_else(|| format!("Label {}", n + 1), str::to_string);
            let c: LabelClass = serde_json::from_value(value).map_err(|e| format!("{named} could not be read: {e}."))?;
            classes.push(c);
        }
        let taxonomy = Taxonomy { classes };
        taxonomy.check()?;
        Ok(taxonomy)
    }

    /// Whether the list holds together: ids unique, names given, forms and
    /// links that make sense, sizes that run from small to large.
    pub fn check(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for c in &self.classes {
            let id = c.id.trim();
            if id.is_empty() || id.len() > 64 {
                return Err(format!("{} needs an id of 1 to 64 characters.", c.name));
            }
            if !ids.insert(id) {
                return Err(format!("The label id \"{id}\" is used twice."));
            }
            if c.name.trim().is_empty() || c.name.chars().count() > 80 {
                return Err(format!("The label \"{id}\" needs a name of 1 to 80 characters."));
            }
            let mut keys = HashSet::new();
            for a in &c.attrs {
                if a.key.trim().is_empty() || !keys.insert(a.key.as_str()) {
                    return Err(format!("{}: every field needs a key of its own.", c.name));
                }
                match &a.kind {
                    AttrKind::Choice { options } if options.is_empty() => return Err(format!("{}: the field {} has nothing to choose from.", c.name, a.name)),
                    AttrKind::Number { min: Some(lo), max: Some(hi), .. } if lo > hi => return Err(format!("{}: the field {} runs from {lo} down to {hi}.", c.name, a.name)),
                    _ => {}
                }
            }
            if let Some(size) = &c.size {
                if size.iter().any(|[lo, hi]| !(lo.is_finite() && hi.is_finite() && *lo >= 0.0 && lo <= hi)) {
                    return Err(format!("{}: each size must run from a smaller to a larger number of metres.", c.name));
                }
            }
            for rule in &c.links {
                if let Some(max) = rule.max {
                    if rule.min > max {
                        return Err(format!("{}: the {} link asks for at least {} but at most {max}.", c.name, rule.kind, rule.min));
                    }
                }
            }
        }
        for c in &self.classes {
            for rule in &c.links {
                if let Some(missing) = rule.to.iter().find(|to| !ids.contains(to.as_str())) {
                    return Err(format!("{}: its {} link points to a label \"{missing}\" that is not in the list.", c.name, rule.kind));
                }
            }
        }
        Ok(())
    }
}

pub mod camera;

pub mod track;

pub mod classes;

pub mod prelabel;

pub mod export;

pub(crate) mod session;

pub use session::{fill_defaults, geometry_of_shape, geometry_of_tool, Labels};

pub mod validate;

pub mod paint;

pub use paint::GroundMode;

mod photo;

mod tracking;

pub use tracking::Follow;

mod proposals;
mod label_files;

pub use label_files::{kitti_default, nuscenes_category, ExportTemplate};
