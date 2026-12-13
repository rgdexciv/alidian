//! The label list: what can be labelled, how it looks, and its file.

use datum_core::annotate::{Geometry, Taxonomy};
use serde_json::{json, Value};
use std::collections::HashSet;

#[test]
fn the_driving_taxonomy_covers_boxes_lines_polygons_and_points() {
    let t = Taxonomy::driving();
    for g in [Geometry::Box, Geometry::Line, Geometry::Polygon, Geometry::Points] {
        assert!(t.classes.iter().any(|c| c.geometry == g), "{g:?}");
    }
    let ids: HashSet<&str> = t.classes.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), t.classes.len(), "ids are unique");
    let colours: HashSet<[u8; 3]> = t.classes.iter().map(|c| c.color).collect();
    assert_eq!(colours.len(), t.classes.len(), "every class has its own colour");
    let car = t.find("car").expect("a car class");
    assert_eq!((car.name.as_str(), car.geometry), ("Car", Geometry::Box));
    assert!(car.size.is_some() && !car.attrs.is_empty());
    let lane = t.find("lane").expect("a lane class");
    assert!(lane.links.iter().any(|r| r.kind == "boundary" && r.to.contains(&"lane_line".to_string())));
}

#[test]
fn a_taxonomy_round_trips_and_a_damaged_one_is_refused_with_a_reason() {
    let t = Taxonomy::driving();
    assert_eq!(Taxonomy::from_json(&t.to_json()).unwrap(), t);
    let edited = |edit: &dyn Fn(&mut Value)| {
        let mut v: Value = serde_json::from_str(&t.to_json()).unwrap();
        edit(&mut v);
        Taxonomy::from_json(&v.to_string())
    };
    let twice = edited(&|v| v["classes"][1]["id"] = v["classes"][0]["id"].clone()).unwrap_err();
    assert!(twice.contains("twice"), "{twice}");
    let shape = edited(&|v| v["classes"][0]["geometry"] = json!("sphere")).unwrap_err();
    assert!(shape.contains("sphere"), "{shape}");
    let colour = edited(&|v| v["classes"][0]["color"] = json!("#12345")).unwrap_err();
    assert!(colour.contains("colour"), "{colour}");
    let link = edited(&|v| v["classes"][0]["links"] = json!([{ "kind": "boundary", "to": ["nothing"] }])).unwrap_err();
    assert!(link.contains("nothing"), "{link}");
    let size = edited(&|v| v["classes"][0]["size"] = json!([[6.0, 3.0], [1.0, 2.0], [1.0, 2.0]])).unwrap_err();
    assert!(size.contains("size"), "{size}");
    for text in ["", "[1, 2]", "{ \"datum\": \"project\", \"classes\": [] }", "not json"] {
        assert!(Taxonomy::from_json(text).is_err(), "{text}");
    }
    // A field a later version adds does not stop the list being read.
    assert!(edited(&|v| v["classes"][0]["icon"] = json!("car.svg")).is_ok());
}
