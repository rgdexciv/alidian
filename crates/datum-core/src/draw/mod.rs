//! Drawn objects: lines, polygons and boxes in world coordinates, and the
//! history of every change made to them.
//!
//! Coordinates are absolute (the scene origin added back) in f64, so an
//! object stays where it was drawn when scenes open and close, and exports
//! keep survey precision.

pub mod history;

pub use history::{History, StepInfo};

use serde::{Deserialize, Serialize};

/// An object's name for good: unique across sessions and saved files.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectId(pub String);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Shape {
    Polyline { points: Vec<[f64; 3]> },
    /// A closed outline; the last corner joins the first.
    Polygon { points: Vec<[f64; 3]> },
    /// A box standing upright: its middle, its length (along its heading),
    /// width and height, and its heading in radians from the x axis.
    Cuboid { center: [f64; 3], size: [f64; 3], yaw: f64 },
}

impl Shape {
    pub fn title(&self) -> &'static str {
        match self {
            Shape::Polyline { .. } => "Line",
            Shape::Polygon { .. } => "Polygon",
            Shape::Cuboid { .. } => "Box",
        }
    }

    /// The corners of a line or polygon; none for a box.
    pub fn points(&self) -> &[[f64; 3]] {
        match self {
            Shape::Polyline { points } | Shape::Polygon { points } => points,
            Shape::Cuboid { .. } => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: ObjectId,
    pub name: String,
    pub shape: Shape,
    /// The frame this object belongs to, in a recording whose frames have no
    /// positions; `None` when it shows on every frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<usize>,
}

/// Makes ids: a random prefix given once by the page, then a count.
#[derive(Clone, Debug)]
pub struct Ids {
    prefix: u64,
    next: u64,
}

impl Ids {
    pub fn new(prefix: u64) -> Ids {
        Ids { prefix, next: 1 }
    }

    pub fn next(&mut self) -> ObjectId {
        let id = ObjectId(format!("{:016x}-{}", self.prefix, self.next));
        self.next += 1;
        id
    }
}

/// Every drawn object, in the order they were made.
#[derive(Clone, Debug, Default)]
pub struct Objects {
    list: Vec<Object>,
}

impl Objects {
    pub fn get(&self, id: &ObjectId) -> Option<&Object> {
        self.list.iter().find(|o| &o.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Object> {
        self.list.iter()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Put an object in, in place of one with the same id, or take it out.
    pub(crate) fn set(&mut self, id: &ObjectId, object: Option<Object>) {
        let at = self.list.iter().position(|o| &o.id == id);
        match (at, object) {
            (Some(i), Some(object)) => self.list[i] = object,
            (None, Some(object)) => self.list.push(object),
            (Some(i), None) => {
                self.list.remove(i);
            }
            (None, None) => {}
        }
    }
}

pub mod geom;

pub mod export;

pub mod ops;

pub mod snap;

pub mod tools;

mod panels;

pub mod project;

mod session;

pub use session::{DrawSettings, Drawing, Snap, SnapKind};
