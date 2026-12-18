//! Drawn objects as GeoJSON and as DXF, in the cloud's own coordinates.

use super::geom::cuboid_corners;
use super::{Object, Shape};
use glam::DVec3;
use serde_json::{json, Value};
use std::fmt::Write;

/// A number kept to a tenth of a millimetre.
fn tidy(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn xyz(p: [f64; 3]) -> Value {
    json!([tidy(p[0]), tidy(p[1]), tidy(p[2])])
}

/// The objects as a GeoJSON FeatureCollection. Lines are LineStrings,
/// polygons Polygons, and boxes the Polygon of their footprint at their
/// bottom with their height and heading as properties.
pub fn geojson(objects: &[Object]) -> String {
    geojson_in(objects, None)
}

/// The GeoJSON, its note naming the coordinate system when the project has
/// one (there is no `crs` member: GeoJSON dropped it, as ruled).
pub fn geojson_in(objects: &[Object], crs: Option<crate::crs::Crs>) -> String {
    let features: Vec<Value> = objects
        .iter()
        .map(|o| {
            let mut properties = json!({ "name": o.name, "kind": o.shape.title().to_lowercase() });
            let geometry = match &o.shape {
                Shape::Polyline { points } => json!({ "type": "LineString", "coordinates": points.iter().map(|p| xyz(*p)).collect::<Vec<_>>() }),
                Shape::Polygon { points } => {
                    let mut ring: Vec<Value> = points.iter().map(|p| xyz(*p)).collect();
                    if let Some(first) = ring.first().cloned() {
                        ring.push(first);
                    }
                    json!({ "type": "Polygon", "coordinates": [ring] })
                }
                Shape::Cuboid { center, size, yaw } => {
                    let corners = cuboid_corners(DVec3::from(*center), DVec3::from(*size), *yaw);
                    let mut ring: Vec<Value> = corners[..4].iter().map(|p| xyz(p.to_array())).collect();
                    ring.push(xyz(corners[0].to_array()));
                    properties["height"] = json!(tidy(size[2]));
                    properties["heading_degrees"] = json!(tidy(yaw.to_degrees()));
                    json!({ "type": "Polygon", "coordinates": [ring] })
                }
            };
            if let Some(frame) = o.frame {
                properties["frame"] = json!(frame);
            }
            json!({ "type": "Feature", "id": o.id.0, "properties": properties, "geometry": geometry })
        })
        .collect();
    let note = match crs {
        None => json!({ "coordinates": "In the point cloud's own coordinate system, with height as the third number." }),
        Some(c) => json!({ "coordinates": format!("In {}, with height as the third number.", c.name()), "system": c }),
    };
    json!({
        "type": "FeatureCollection",
        "alidian": note,
        "features": features,
    })
    .to_string()
}

/// One DXF group: its code, then its value, each on a line.
fn group(out: &mut String, code: u16, value: &str) {
    let _ = writeln!(out, "{code}\n{value}");
}

fn place(out: &mut String, codes: [u16; 3], p: DVec3) {
    for (code, v) in codes.into_iter().zip([p.x, p.y, p.z]) {
        group(out, code, &format!("{v:.4}"));
    }
}

/// The objects as an ASCII DXF (R12): lines and polygons as 3D polylines
/// (polygons closed) on layers LINES and POLYGONS, boxes as their twelve
/// edges on layer CUBOIDS.
pub fn dxf(objects: &[Object]) -> String {
    dxf_in(objects, None)
}

/// The DXF, its coordinate system said in comment lines (group 999) before
/// its one section: DXF has no other place for it, and readers skip comments.
pub fn dxf_in(objects: &[Object], crs: Option<crate::crs::Crs>) -> String {
    let mut out = String::new();
    if let Some(c) = crs {
        group(&mut out, 999, "Alidian drawing");
        for line in c.lines() {
            group(&mut out, 999, &line);
        }
    }
    group(&mut out, 0, "SECTION");
    group(&mut out, 2, "ENTITIES");
    for o in objects {
        match &o.shape {
            Shape::Polyline { points } | Shape::Polygon { points } => {
                let (layer, flags) = if matches!(o.shape, Shape::Polygon { .. }) { ("POLYGONS", "9") } else { ("LINES", "8") };
                group(&mut out, 0, "POLYLINE");
                group(&mut out, 8, layer);
                group(&mut out, 66, "1");
                place(&mut out, [10, 20, 30], DVec3::ZERO);
                group(&mut out, 70, flags);
                for p in points {
                    group(&mut out, 0, "VERTEX");
                    group(&mut out, 8, layer);
                    place(&mut out, [10, 20, 30], DVec3::from(*p));
                    group(&mut out, 70, "32");
                }
                group(&mut out, 0, "SEQEND");
                group(&mut out, 8, layer);
            }
            Shape::Cuboid { center, size, yaw } => {
                let c = cuboid_corners(DVec3::from(*center), DVec3::from(*size), *yaw);
                for (a, b) in BOX_EDGES {
                    group(&mut out, 0, "LINE");
                    group(&mut out, 8, "CUBOIDS");
                    place(&mut out, [10, 20, 30], c[a]);
                    place(&mut out, [11, 21, 31], c[b]);
                }
            }
        }
    }
    group(&mut out, 0, "ENDSEC");
    group(&mut out, 0, "EOF");
    out.trim_end().to_string()
}

/// The twelve edges of a box, as pairs of corners from `cuboid_corners`.
pub const BOX_EDGES: [(usize, usize); 12] = [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)];

/// The drawing's polygons as an OBJ file: one face each, named by its
/// object, its corners in the drawing's coordinates (metres).
pub fn obj(objects: &[Object]) -> String {
    let mut out = String::from("# Alidian: drawn polygons as faces, in the drawing's coordinates (metres)\n");
    let mut next = 1usize;
    for o in objects {
        let Shape::Polygon { points } = &o.shape else {
            continue;
        };
        if points.len() < 3 || !points.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        out.push_str(&format!("o {}\n", o.name.replace(['\n', '\r'], " ")));
        for p in points {
            out.push_str(&format!("v {:.3} {:.3} {:.3}\n", p[0], p[1], p[2]));
        }
        let corners: Vec<String> = (next..next + points.len()).map(|i| i.to_string()).collect();
        out.push_str(&format!("f {}\n", corners.join(" ")));
        next += points.len();
    }
    out
}
