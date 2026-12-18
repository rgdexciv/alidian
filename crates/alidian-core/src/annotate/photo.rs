//! Photos taken with a recording's frames: the current frame's photo from
//! the chosen camera, every object of the frame drawn over it, a place in
//! the cloud marked in it, and a click in it finding that place in the cloud.

use super::camera::{clip_to_photo, ray_of_pixel, to_pixel};
use crate::draw::export::BOX_EDGES;
use crate::draw::geom::cuboid_corners;
use crate::draw::Shape;
use crate::panel::{option, run, text, Widget};
use crate::sequence::Camera;
use crate::session::{split_key, Session};
use glam::{DMat4, DVec2, DVec3};
use serde_json::{json, Value};

/// Places further along a photo's ray than this are not looked for, in metres.
const FARTHEST: f64 = 80.0;
/// How far off a photo's ray a cloud point may lie, in degrees.
const WITHIN_DEG: f64 = 0.5;

const NO_RECORDING: &str = "Open a recording with photos (a KITTI or nuScenes folder) to see them here.";
const NO_CALIBRATION: &str = "This recording has no camera calibration, so there are no photos to show.";

/// The twelve edges of an upright box as two-point paths.
fn box_edges(center: [f64; 3], size: [f64; 3], yaw: f64) -> Vec<(Vec<DVec3>, bool)> {
    let c = cuboid_corners(DVec3::from(center), DVec3::from(size), yaw);
    BOX_EDGES.iter().filter_map(|&(a, b)| Some((vec![*c.get(a)?, *c.get(b)?], false))).collect()
}

impl Session {
    /// The cameras of the recording, each frame's position (to the first
    /// frame's sensor, when known) and its photos as (camera, path in the folder).
    pub fn recording_cameras(&mut self, cameras: Vec<Camera>, poses: Vec<Option<DMat4>>, images: Vec<Vec<(usize, String)>>) {
        if let Some(rec) = self.recording.as_mut() {
            rec.cameras = cameras;
            rec.poses = poses;
            rec.images = images;
        }
        self.labels.photo_camera = 0;
        self.touch_all(&["frames", "labels"]);
    }

    /// The chosen camera, the current frame, and what takes the world into
    /// that frame's sensor coordinates.
    fn photo_view(&self) -> Option<(&Camera, usize, DMat4)> {
        let rec = self.recording.as_ref()?;
        let cam = rec.cameras.get(self.labels.photo_camera).or_else(|| rec.cameras.first())?;
        let frame = rec.current;
        let from_world = if rec.has_poses() { rec.poses.get(frame).copied().flatten().map_or(DMat4::IDENTITY, |p| p.inverse()) } else { DMat4::IDENTITY };
        Some((cam, frame, from_world))
    }

    /// Every object of the current frame as pieces of lines in the photo.
    fn photo_outlines(&self, cam: &Camera, frame: usize, from_world: DMat4) -> Vec<Value> {
        let mut out = Vec::new();
        for o in self.drawing.objects.iter().filter(|o| self.shown(o)) {
            let rgb = self.class_of(o).map_or(
                match o.shape {
                    Shape::Polyline { .. } => [242, 190, 70],
                    Shape::Polygon { .. } => [86, 204, 168],
                    Shape::Cuboid { .. } => [118, 168, 255],
                },
                |c| c.color,
            );
            let paths: Vec<(Vec<DVec3>, bool)> = match (&o.shape, &o.track) {
                (_, Some(track)) => track.at(frame).map(|p| box_edges(p.center, p.size, p.yaw)).unwrap_or_default(),
                (Shape::Cuboid { center, size, yaw }, None) => box_edges(*center, *size, *yaw),
                (Shape::Polyline { points }, None) => vec![(points.iter().map(|p| DVec3::from(*p)).collect(), false)],
                (Shape::Polygon { points }, None) => vec![(points.iter().map(|p| DVec3::from(*p)).collect(), true)],
            };
            let selected = self.drawing.selected.contains(&o.id);
            for (path, closed) in paths {
                for piece in clip_to_photo(cam, from_world, &path, closed) {
                    out.push(json!({ "object": o.id.0, "points": piece.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(), "rgb": rgb, "selected": selected }));
                }
            }
        }
        out
    }

    pub(crate) fn photo_snapshot(&self) -> Value {
        let Some(rec) = &self.recording else {
            return json!({ "open": false, "note": NO_RECORDING });
        };
        let names: Vec<&str> = rec.cameras.iter().map(|c| c.name.as_str()).collect();
        let Some((cam, frame, from_world)) = self.photo_view() else {
            return json!({ "open": true, "cameras": names, "note": NO_CALIBRATION });
        };
        let chosen = self.labels.photo_camera.min(rec.cameras.len().saturating_sub(1));
        let path = rec.images.get(frame).and_then(|shots| shots.iter().find(|(c, _)| *c == chosen)).map(|(_, p)| p.clone());
        let mark = self.labels.marked.and_then(|m| to_pixel(cam, from_world, m)).map(|p| [p.x, p.y]);
        json!({
            "open": true,
            "camera": chosen,
            "cameras": names,
            "frame": frame,
            "path": path,
            "outlines": self.photo_outlines(cam, frame, from_world),
            "mark": mark,
            "marked": self.labels.marked.map(|m| m.to_array()),
        })
    }

    /// A click in the photo at a pixel: the cloud point its ray meets first
    /// (within `WITHIN_DEG` of it and `FARTHEST` along) is marked.
    pub(crate) fn photo_click(&mut self, u: f64, v: f64) -> Result<(), String> {
        let (cam, _, from_world) = self.photo_view().ok_or(NO_CALIBRATION)?;
        let (o, d) = ray_of_pixel(cam, from_world, DVec2::new(u, v));
        if !(o.is_finite() && d.is_finite() && d.length() > 0.5) {
            return Err("That is not a place in the photo.".into());
        }
        let slack = WITHIN_DEG.to_radians().tan();
        let shown = self.recording.as_ref().map(|r| r.shown_scenes());
        let mut best: Option<(f64, DVec3)> = None;
        for key in self.loaded_keys() {
            let (scene_id, _) = split_key(key);
            if shown.as_ref().is_some_and(|s| !s.contains(&scene_id)) {
                continue;
            }
            let (Some(held), Some(scene)) = (self.node(key), self.scene(scene_id)) else {
                continue;
            };
            let origin = scene.tree.origin;
            for p in &held.points.pos {
                let w = DVec3::new(origin[0] + f64::from(p[0]), origin[1] + f64::from(p[1]), origin[2] + f64::from(p[2]));
                let along = (w - o).dot(d);
                if !(0.5..=FARTHEST).contains(&along) || best.is_some_and(|(t, _)| along >= t) {
                    continue;
                }
                if (w - o - d * along).length() <= along * slack && self.clip_shows(w.to_array()) {
                    best = Some((along, w));
                }
            }
        }
        let (_, found) = best.ok_or("Nothing in the cloud lies along that place in the photo.")?;
        self.labels.marked = Some(found);
        self.say(&format!("Marked {:.3}, {:.3}, {:.3}.", found.x, found.y, found.z));
        Ok(())
    }

    pub(crate) fn photo_panel(&self) -> Vec<Widget> {
        let Some(rec) = &self.recording else {
            return vec![text(NO_RECORDING, "dim")];
        };
        if rec.cameras.is_empty() {
            return vec![text(NO_CALIBRATION, "dim")];
        }
        let mut out = Vec::new();
        if rec.cameras.len() > 1 {
            let chosen = self.labels.photo_camera;
            let options = rec.cameras.iter().enumerate().map(|(i, c)| option(&c.name, &format!("Show {}'s photos", c.name), i == chosen, run("photo.camera", json!({ "index": i })))).collect();
            out.push(Widget::Choice { label: "Camera".into(), columns: 3, options });
        }
        let snap = self.photo_snapshot();
        out.push(Widget::Photo {
            path: snap["path"].as_str().map(str::to_string),
            camera: snap["cameras"].get(snap["camera"].as_u64().unwrap_or(0) as usize).and_then(Value::as_str).unwrap_or("").to_string(),
            outlines: snap["outlines"].as_array().cloned().unwrap_or_default(),
            mark: snap["mark"].as_array().and_then(|m| Some([m.first()?.as_f64()?, m.get(1)?.as_f64()?])),
        });
        if snap["path"].is_null() {
            out.push(text("This frame has no photo from this camera.", "dim"));
        }
        out.push(text("Click the photo to find that place in the cloud. I reads a point in the cloud and marks it here.", "dim"));
        out
    }
}
