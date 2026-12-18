//! Labels written for other tools: KITTI object and tracking label files,
//! nuScenes annotation tables, and class files (one class a point), each
//! through the project's export template, which renames labels for KITTI
//! and leaves labels out.

use super::export::{kitti_box, kitti_object_line, kitti_tracking_line};
use super::track::BoxPose;
use super::{Geometry, LabelClass};
use crate::draw::{Object, Shape};
use crate::panel::{action, group, row, run, text, unless, with, Widget};
use crate::sequence::{Camera, Kind};
use crate::session::{split_key, Session};
use glam::{DMat3, DMat4, DQuat, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Files of an export: each one's name in the archive and its bytes.
pub type Files = Vec<(String, Vec<u8>)>;

const NO_RECORDING: &str = "KITTI labels are written for a recording's frames: open a KITTI or nuScenes folder.";
const NO_CALIBRATION: &str = "KITTI labels need the camera calibration, and this recording has none.";

/// What label exports write for each label: the type KITTI files give it,
/// and the labels left out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportTemplate {
    /// Label id to the type written in KITTI files, in place of the default.
    pub names: BTreeMap<String, String>,
    /// Labels left out of every label export.
    pub skip: Vec<String>,
}

/// KITTI's own type for the labels that have one; the rest are left out
/// unless the template names them.
pub fn kitti_default(id: &str) -> Option<&'static str> {
    Some(match id {
        "car" => "Car",
        "truck" => "Truck",
        "bus" => "Misc",
        "pedestrian" => "Pedestrian",
        "cyclist" => "Cyclist",
        _ => return None,
    })
}

/// The nuScenes category of a label; labels nuScenes has no category for
/// are written under their own id.
pub fn nuscenes_category(id: &str) -> String {
    match id {
        "car" => "vehicle.car".into(),
        "truck" => "vehicle.truck".into(),
        "bus" => "vehicle.bus.rigid".into(),
        "pedestrian" => "human.pedestrian.adult".into(),
        "cyclist" => "vehicle.bicycle".into(),
        other => format!("alidian.{other}"),
    }
}

/// The LAS classification painted points get: the standard class where one
/// fits, else one of the classes LAS leaves to the user (64 on).
fn las_code(id: &str, code: u8) -> u8 {
    match id {
        "ground" => 2,
        "vegetation" => 5,
        "building" => 6,
        _ => 63u8.saturating_add(code),
    }
}

impl ExportTemplate {
    pub fn writes(&self, id: &str) -> bool {
        !self.skip.iter().any(|s| s == id)
    }

    /// The type a box of `class` is written as in KITTI files; `None` leaves it out.
    pub fn kitti_type(&self, class: &LabelClass, sitting: bool) -> Option<String> {
        if !self.writes(&class.id) {
            return None;
        }
        if let Some(name) = self.names.get(&class.id) {
            return Some(name.clone());
        }
        let kind = kitti_default(&class.id)?;
        Some(if kind == "Pedestrian" && sitting { "Person_sitting" } else { kind }.to_string())
    }
}

/// A 32-digit hex token made from `parts`: the same parts always give the
/// same token, so exporting twice gives the same tables.
fn token(parts: &[&str]) -> String {
    let mut out = String::with_capacity(32);
    for seed in [0xCBF2_9CE4_8422_2325u64, 0x8422_2325_CBF2_9CE4] {
        let mut h = seed;
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                h = (h ^ 0x1F).wrapping_mul(0x0000_0100_0000_01B3);
            }
            for b in part.bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3);
            }
        }
        out.push_str(&format!("{h:016x}"));
    }
    out
}

/// A box moved by a rigid move: its middle moved, its heading turned with
/// the move's turn about the upright.
fn moved(p: &BoxPose, m: DMat4) -> BoxPose {
    let c = m.transform_point3(DVec3::from(p.center));
    let d = m.transform_vector3(DVec3::new(p.yaw.cos(), p.yaw.sin(), 0.0));
    BoxPose { center: c.to_array(), size: p.size, yaw: d.y.atan2(d.x) }
}

/// An object's field on a frame: the frame's own value, else the object's.
fn attr_at<'a>(o: &'a Object, key: &str, frame: usize) -> Option<&'a Value> {
    o.frame_attrs.get(&frame).and_then(|m| m.get(key)).or_else(|| o.attrs.get(key))
}

/// KITTI's occlusion level from the `occluded` field: 0 seen, 1 partly, 2 largely hidden.
fn occlusion(o: &Object, frame: usize) -> u8 {
    match attr_at(o, "occluded", frame).and_then(Value::as_str) {
        Some("Partly") => 1,
        Some("Mostly" | "Fully") => 2,
        _ => 0,
    }
}

/// nuScenes' visibility token from the `occluded` field: "4" is 80 to 100% seen.
fn visibility(o: &Object, frame: usize) -> &'static str {
    match attr_at(o, "occluded", frame).and_then(Value::as_str) {
        Some("None") => "4",
        Some("Partly") => "3",
        Some("Mostly") => "2",
        Some("Fully") => "1",
        _ => "",
    }
}

/// The last run of digits in a recording's name, as KITTI names its tracking files.
fn sequence_number(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric()).rfind(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())).map_or_else(|| "0000".to_string(), |t| format!("{t:0>4}"))
}

impl Session {
    /// The recording's nuScenes sample tokens (one a frame) and where its
    /// first frame's sensor was on the nuScenes map, when the source says.
    pub fn recording_source(&mut self, tokens: Vec<Option<String>>, global: Option<DMat4>) {
        if let Some(rec) = self.recording.as_mut() {
            rec.tokens = tokens;
            rec.global = global.filter(|m| m.is_finite());
        }
        self.touch("labels");
    }

    /// Each frame's name in the folder: its sweep's file name without the extension.
    pub fn recording_names(&mut self, names: Vec<String>) {
        if let Some(rec) = self.recording.as_mut() {
            rec.names = names;
        }
    }

    fn frame_name(&self, frame: usize) -> String {
        self.recording.as_ref().and_then(|r| r.names.get(frame)).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("{frame:06}"))
    }

    /// The frame's number as KITTI tracking files give it: its name, when that is a number.
    fn frame_number(&self, frame: usize) -> usize {
        self.frame_name(frame).parse().unwrap_or(frame)
    }

    /// What takes the world into a frame's sensor coordinates.
    fn world_to_frame(&self, frame: usize) -> DMat4 {
        match &self.recording {
            Some(rec) if rec.has_poses() => rec.poses.get(frame).copied().flatten().map_or(DMat4::IDENTITY, |p| p.inverse()),
            _ => DMat4::IDENTITY,
        }
    }

    /// An object's box on a frame, in the world: where its track puts it, or
    /// the box itself when it stands on that frame (or on every frame).
    fn box_on(&self, o: &Object, frame: usize) -> Option<BoxPose> {
        if let Some(track) = &o.track {
            return track.at(frame);
        }
        if o.frame.is_some_and(|f| f != frame) {
            return None;
        }
        match o.shape {
            Shape::Cuboid { center, size, yaw } => Some(BoxPose { center, size, yaw }),
            _ => None,
        }
    }

    /// The labelled boxes label exports may write, with their labels.
    fn labelled_boxes(&self) -> Vec<(&Object, &LabelClass)> {
        self.drawing
            .objects
            .iter()
            .filter(|o| o.track.is_some() || matches!(o.shape, Shape::Cuboid { .. }))
            .filter_map(|o| Some((o, self.class_of(o)?)))
            .filter(|(_, c)| self.labels.template.writes(&c.id))
            .collect()
    }

    /// KITTI's camera (camera 2 when there is one, else the camera shown) and
    /// its photos' size; true when the size is guessed from the calibration
    /// because no photo has been seen.
    fn kitti_camera(&self) -> Result<(&Camera, [f64; 2], bool), String> {
        let rec = self.recording.as_ref().ok_or(NO_RECORDING)?;
        let k = rec.cameras.iter().position(|c| c.name == "Camera 2").unwrap_or_else(|| self.labels.photo_camera.min(rec.cameras.len().saturating_sub(1)));
        let cam = rec.cameras.get(k).ok_or(NO_CALIBRATION)?;
        Ok(match rec.image_sizes.get(k).copied().flatten() {
            Some(size) => (cam, size, false),
            None => (cam, [(cam.intrinsic[0][2] * 2.0).round().max(1.0), (cam.intrinsic[1][2] * 2.0).round().max(1.0)], true),
        })
    }

    /// The KITTI lines of a frame; with track numbers, as tracking lines.
    fn kitti_lines(&self, frame: usize, cam: &Camera, image: [f64; 2], tracks: Option<&BTreeMap<String, usize>>) -> Vec<String> {
        let to_frame = self.world_to_frame(frame);
        let number = self.frame_number(frame);
        let mut lines = Vec::new();
        for (o, class) in self.labelled_boxes() {
            let Some(world) = self.box_on(o, frame) else {
                continue;
            };
            let sitting = attr_at(o, "pose", frame).and_then(Value::as_str) == Some("Sitting");
            let Some(kind) = self.labels.template.kitti_type(class, sitting) else {
                continue;
            };
            let Some(b) = kitti_box(&kind, &moved(&world, to_frame), cam, image, occlusion(o, frame)) else {
                continue;
            };
            lines.push(match tracks {
                Some(ids) => kitti_tracking_line(number, ids.get(&o.id.0).copied().unwrap_or(0), &b),
                None => kitti_object_line(&b),
            });
        }
        lines
    }

    /// Track numbers, from 0, in the order the objects were made.
    fn track_numbers(&self) -> BTreeMap<String, usize> {
        self.labelled_boxes().iter().enumerate().map(|(i, (o, _))| (o.id.0.clone(), i)).collect()
    }

    /// KITTI label text: the object labels of the frame shown, or (tracking)
    /// the tracking labels of the whole recording.
    pub fn kitti_labels(&self, tracking: bool) -> Result<String, String> {
        let (cam, image, _) = self.kitti_camera()?;
        let rec = self.recording.as_ref().ok_or(NO_RECORDING)?;
        let frames: Vec<usize> = if tracking { (0..rec.len()).collect() } else { vec![rec.current] };
        let ids = self.track_numbers();
        let mut out = String::new();
        for frame in frames {
            for line in self.kitti_lines(frame, cam, image, tracking.then_some(&ids)) {
                out.push_str(&line);
                out.push('\n');
            }
        }
        Ok(out)
    }

    /// How fast a tracked box moves at a frame, in metres a second.
    fn speed(&self, o: &Object, frame: usize) -> Option<f64> {
        let (track, rec) = (o.track.as_ref()?, self.recording.as_ref()?);
        let here = track.at(frame)?;
        let (there, other) = match track.at(frame + 1) {
            Some(p) => (p, frame + 1),
            None => (track.at(frame.checked_sub(1)?)?, frame - 1),
        };
        let dt = (rec.times.get(other)? - rec.times.get(frame)?).abs();
        (dt > 1e-6).then(|| (DVec3::from(there.center) - DVec3::from(here.center)).length() / dt)
    }

    /// nuScenes attributes of a box at a frame, from its fields and its motion.
    fn nuscenes_attributes(&self, o: &Object, class: &LabelClass, frame: usize) -> Vec<&'static str> {
        match class.id.as_str() {
            "car" | "truck" | "bus" => {
                let parked = attr_at(o, "parked", frame).and_then(Value::as_bool) == Some(true);
                let moving = self.speed(o, frame).is_some_and(|v| v > 0.5);
                vec![if parked {
                    "vehicle.parked"
                } else if moving {
                    "vehicle.moving"
                } else {
                    "vehicle.stopped"
                }]
            }
            "cyclist" => vec!["cycle.with_rider"],
            "pedestrian" => match attr_at(o, "pose", frame).and_then(Value::as_str) {
                Some("Standing") => vec!["pedestrian.standing"],
                Some("Walking") => vec!["pedestrian.moving"],
                Some("Sitting" | "Lying") => vec!["pedestrian.sitting_lying_down"],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The points of an open frame inside a box; `None` when the frame is not open.
    fn points_in(&self, frame: usize, pose: &BoxPose) -> Option<usize> {
        let scene = self.frame_scene(frame)?;
        let (c, half) = (DVec3::from(pose.center), DVec3::from(pose.size) / 2.0);
        let (sin, cos) = (-pose.yaw).sin_cos();
        let mut n = 0;
        for key in self.loaded_keys() {
            if split_key(key).0 != scene {
                continue;
            }
            let (Some(held), Some(sc)) = (self.node(key), self.scene(scene)) else {
                continue;
            };
            let o = sc.tree.origin;
            for p in &held.points.pos {
                let d = DVec3::new(o[0] + f64::from(p[0]), o[1] + f64::from(p[1]), o[2] + f64::from(p[2])) - c;
                let (x, y) = (d.x * cos - d.y * sin, d.x * sin + d.y * cos);
                if x.abs() <= half.x && y.abs() <= half.y && d.z.abs() <= half.z {
                    n += 1;
                }
            }
        }
        Some(n)
    }

    /// The nuScenes annotation tables for the boxes: sample annotations on
    /// every sample a box is on, its instance, and the categories and
    /// attributes they use. Only for nuScenes scenes with positions, as the
    /// annotations point at the scene's own samples and lie on its map.
    pub fn nuscenes_tables(&self) -> Result<Vec<(String, String)>, String> {
        let rec = self.recording.as_ref().filter(|r| r.kind == Kind::NuScenes.title()).ok_or("nuScenes tables are written only for nuScenes scenes: they point at the scene's own samples.")?;
        let global = rec.global.filter(|_| rec.has_poses()).ok_or("This nuScenes scene has no positions, so its boxes cannot be placed on the nuScenes map.")?;
        let turn = DQuat::from_mat3(&DMat3::from_mat4(global));
        let codes = self.class_table();
        let (mut annotations, mut instances) = (Vec::new(), Vec::new());
        let mut categories: BTreeMap<String, (String, usize)> = BTreeMap::new();
        let mut attributes: BTreeSet<&'static str> = BTreeSet::new();
        for (o, class) in self.labelled_boxes() {
            let frames: Vec<(usize, &str, BoxPose)> = (0..rec.len()).filter_map(|f| Some((f, rec.tokens.get(f)?.as_deref()?, self.box_on(o, f)?))).collect();
            if frames.is_empty() {
                continue;
            }
            let category = nuscenes_category(&class.id);
            let index = codes.iter().position(|c| *c == class.id).map_or(0, |p| p + 1);
            categories.entry(category.clone()).or_insert_with(|| (class.name.clone(), index));
            let instance = token(&[&rec.name, "instance", &o.id.0]);
            let tokens: Vec<String> = frames.iter().map(|(f, _, _)| token(&[&rec.name, "annotation", &o.id.0, &f.to_string()])).collect();
            for (k, (frame, sample, pose)) in frames.iter().enumerate() {
                let c = global.transform_point3(DVec3::from(pose.center));
                let q = (turn * DQuat::from_rotation_z(pose.yaw)).normalize();
                let attrs = self.nuscenes_attributes(o, class, *frame);
                attributes.extend(attrs.iter().copied());
                annotations.push(json!({
                    "token": tokens[k],
                    "sample_token": sample,
                    "instance_token": instance,
                    "attribute_tokens": attrs.iter().map(|a| token(&["attribute", a])).collect::<Vec<_>>(),
                    "visibility_token": visibility(o, *frame),
                    "translation": [c.x, c.y, c.z],
                    "size": [pose.size[1], pose.size[0], pose.size[2]],
                    "rotation": [q.w, q.x, q.y, q.z],
                    "num_lidar_pts": self.points_in(*frame, pose).map_or(-1, |n| n as i64),
                    "num_radar_pts": 0,
                    "prev": if k > 0 { tokens[k - 1].clone() } else { String::new() },
                    "next": tokens.get(k + 1).cloned().unwrap_or_default(),
                }));
            }
            instances.push(json!({
                "token": instance,
                "category_token": token(&["category", &category]),
                "nbr_annotations": frames.len(),
                "first_annotation_token": tokens.first(),
                "last_annotation_token": tokens.last(),
            }));
        }
        let categories: Vec<Value> = categories.iter().map(|(name, (label, index))| json!({ "token": token(&["category", name]), "name": name, "description": format!("Alidian label {label}"), "index": index })).collect();
        let attributes: Vec<Value> = attributes.iter().map(|a| json!({ "token": token(&["attribute", a]), "name": a, "description": "" })).collect();
        let pretty = |v: &Vec<Value>| serde_json::to_string_pretty(v).unwrap_or_else(|_| "[]".into());
        Ok(vec![
            ("sample_annotation.json".into(), pretty(&annotations)),
            ("instance.json".into(), pretty(&instances)),
            ("category.json".into(), pretty(&categories)),
            ("attribute.json".into(), pretty(&attributes)),
        ])
    }

    /// The labels in the order class files number them (from 1): the label
    /// list, then any painted label no longer in it.
    fn class_table(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.labels.taxonomy.classes.iter().map(|c| c.id.clone()).collect();
        for id in &self.drawing.objects.painted().codes {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        ids
    }

    /// What each painted code is written as: its number in class files, or
    /// its LAS class; 0 for labels left out.
    fn written_codes(&self, las: bool) -> Vec<u8> {
        let table = self.class_table();
        self.drawing
            .objects
            .painted()
            .codes
            .iter()
            .map(|id| {
                let code = table.iter().position(|t| t == id).and_then(|p| u8::try_from(p + 1).ok()).unwrap_or(0);
                match (code, self.labels.template.writes(id)) {
                    (0, _) | (_, false) => 0,
                    (code, true) if las => las_code(id, code),
                    (code, true) => code,
                }
            })
            .collect()
    }

    /// The class of every point of a scan as written, `None` when nothing is painted in it.
    fn scan_codes(&self, scan: &str, total: usize, las: bool) -> Option<Vec<u8>> {
        let list = self.drawing.objects.painted().scans.get(scan)?;
        let map = self.written_codes(las);
        Some((0..total).map(|i| list.get(i).copied().map_or(0, |c| if c == 0 { 0 } else { map.get(usize::from(c) - 1).copied().unwrap_or(0) })).collect())
    }

    /// The painted classes of a scene's points, by each point's place in its
    /// source, as a point export writes them (LAS classes, or class numbers);
    /// `None` when nothing is painted there.
    pub fn painted_codes(&self, scene: u32, las: bool) -> Option<Vec<u8>> {
        let (scan, total) = self.scan_key(scene)?;
        self.scan_codes(&scan, total, las)
    }

    /// The class file of the frame shown (or of the first cloud open): one
    /// byte a point in the scan's own order, 0 where nothing is painted.
    pub fn class_file(&self) -> Result<Vec<u8>, String> {
        let scene = match &self.recording {
            Some(rec) => self.frame_scene(rec.current).ok_or("The frame shown has not arrived yet.")?,
            None => self.scenes().next().map(|(id, _)| id).ok_or("Open a cloud first.")?,
        };
        let (scan, total) = self.scan_key(scene).ok_or("That cloud is no longer open.")?;
        Ok(self.scan_codes(&scan, total, false).unwrap_or_else(|| vec![0; total]))
    }

    /// A scan's file name in a class export: the frame's name in its folder, or the cloud's.
    fn scan_file(&self, scan: &str) -> String {
        if let (Some((name, frame)), Some(rec)) = (scan.rsplit_once('#'), &self.recording) {
            if name == rec.name {
                if let Ok(f) = frame.parse::<usize>() {
                    return self.frame_name(f);
                }
            }
        }
        let stem = scan.rsplit_once('|').map_or(scan, |(n, _)| n);
        let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s);
        stem.replace(['/', '\\', '#', '|', ':'], "_")
    }

    /// The files of a label export and what to say about it: "kitti" (a
    /// label file a frame), "kitti_tracking" (one file for the recording),
    /// "nuscenes" (the annotation tables) or "classes" (a class file a painted scan).
    pub fn label_files(&self, kind: &str) -> Result<(Files, String), String> {
        match kind {
            "kitti" | "kitti_tracking" => {
                let (cam, image, guessed) = self.kitti_camera()?;
                let rec = self.recording.as_ref().ok_or(NO_RECORDING)?;
                let tracking = kind == "kitti_tracking";
                let ids = self.track_numbers();
                let (mut files, mut boxes, mut framed) = (Vec::new(), 0usize, 0usize);
                let mut all = String::new();
                for frame in 0..rec.len() {
                    let lines = self.kitti_lines(frame, cam, image, tracking.then_some(&ids));
                    boxes += lines.len();
                    framed += usize::from(!lines.is_empty());
                    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
                    if tracking {
                        all.push_str(&text);
                    } else {
                        files.push((format!("label_2/{}.txt", self.frame_name(frame)), text.into_bytes()));
                    }
                }
                if boxes == 0 {
                    return Err(format!("No labelled box is in {}'s view on any frame with a KITTI type. Name the label's KITTI type in the Files panel to write it.", cam.name));
                }
                if tracking {
                    files.push((format!("label_02/{}.txt", sequence_number(&rec.name)), all.into_bytes()));
                }
                let guess = if guessed { " The photo size is taken from the calibration, as no photo has been shown yet." } else { "" };
                let boxes = if boxes == 1 { "1 box".to_string() } else { format!("{boxes} boxes") };
                Ok((files, format!("KITTI {}labels: {boxes} on {framed} of {} frames, in {}'s photos.{guess}", if tracking { "tracking " } else { "" }, rec.len(), cam.name)))
            }
            "nuscenes" => {
                let tables = self.nuscenes_tables()?;
                let count = tables.first().and_then(|(_, t)| serde_json::from_str::<Vec<Value>>(t).ok()).map_or(0, |v| v.len());
                if count == 0 {
                    return Err("No labelled box is on a sample of this scene.".into());
                }
                let files = tables.into_iter().map(|(name, t)| (name, t.into_bytes())).collect();
                Ok((files, format!("nuScenes tables: {count} sample annotations. Not checked with the nuScenes devkit; num_lidar_pts is -1 where the frame was not open.")))
            }
            "classes" => {
                let painted = self.drawing.objects.painted();
                let mut files: Vec<(String, Vec<u8>)> = Vec::new();
                let mut names = BTreeSet::new();
                for (scan, list) in &painted.scans {
                    let Some(codes) = self.scan_codes(scan, list.len(), false) else {
                        continue;
                    };
                    let stem = self.scan_file(scan);
                    let mut name = format!("classes/{stem}.bin");
                    let mut n = 2;
                    while !names.insert(name.clone()) {
                        name = format!("classes/{stem}-{n}.bin");
                        n += 1;
                    }
                    files.push((name, codes));
                }
                if files.is_empty() {
                    return Err("No points are painted yet.".into());
                }
                let scans = files.len();
                let table: Vec<Value> = self
                    .class_table()
                    .iter()
                    .enumerate()
                    .take(255)
                    .filter(|(_, id)| self.labels.template.writes(id))
                    .map(|(i, id)| json!({ "code": i + 1, "id": id, "name": self.labels.taxonomy.find(id).map_or(id.as_str(), |c| c.name.as_str()) }))
                    .collect();
                files.push(("classes.json".into(), serde_json::to_string_pretty(&table).unwrap_or_else(|_| "[]".into()).into_bytes()));
                Ok((files, format!("Class files for {scans} painted scans: one byte a point in the scan's own order, 0 where nothing is painted; classes.json says what each number means.")))
            }
            _ => Err(format!("There is no label format \"{kind}\".")),
        }
    }

    pub(crate) fn label_files_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        match id {
            "label.template" => {
                let result = self.template_set(args);
                if result.is_ok() {
                    self.touch("labels");
                }
                Some(result)
            }
            "photo.size" => Some(self.photo_size(args)),
            _ => None,
        }
    }

    fn template_set(&mut self, args: &Value) -> Result<(), String> {
        let id = args.get("class").and_then(Value::as_str).ok_or("This needs the label \"class\".")?;
        if self.labels.taxonomy.find(id).is_none() {
            return Err(format!("There is no label \"{id}\"."));
        }
        let t = &mut self.labels.template;
        if let Some(name) = args.get("name").and_then(Value::as_str) {
            // KITTI files are split at spaces.
            let name: String = name.split_whitespace().collect::<Vec<_>>().join("_").chars().take(40).collect();
            if name.is_empty() {
                t.names.remove(id);
            } else {
                t.names.insert(id.to_string(), name);
            }
        }
        if let Some(skip) = args.get("skip").and_then(Value::as_bool) {
            t.skip.retain(|s| s != id);
            if skip {
                t.skip.push(id.to_string());
                t.skip.sort();
            }
        }
        Ok(())
    }

    /// The size of a camera's photos, once one has been shown.
    fn photo_size(&mut self, args: &Value) -> Result<(), String> {
        let num = |k: &str| args.get(k).and_then(Value::as_f64).filter(|v| v.is_finite() && (1.0..=100_000.0).contains(v));
        let (Some(w), Some(h)) = (num("w"), num("h")) else {
            return Err("A photo size needs its width \"w\" and height \"h\" in pixels.".into());
        };
        let camera = args.get("camera").and_then(Value::as_u64).map_or(self.labels.photo_camera, |c| c as usize);
        let rec = self.recording.as_mut().ok_or("No recording is open.")?;
        if camera >= rec.cameras.len() {
            return Err("There is no such camera.".into());
        }
        if rec.image_sizes.len() < rec.cameras.len() {
            rec.image_sizes.resize(rec.cameras.len(), None);
        }
        if let Some(slot) = rec.image_sizes.get_mut(camera) {
            *slot = Some([w, h]);
        }
        Ok(())
    }

    /// Label exports and what each label is written as, for the Files panel.
    pub(crate) fn label_files_panel(&self) -> Vec<Widget> {
        let painted = self.drawing.objects.painted();
        let mut in_use: BTreeSet<&str> = self.drawing.objects.iter().filter_map(|o| o.label.as_deref()).collect();
        in_use.extend(painted.codes.iter().map(String::as_str));
        if in_use.is_empty() {
            return Vec::new();
        }
        let rec = self.recording.as_ref();
        let boxes = !self.labelled_boxes().is_empty();
        let calibrated = rec.is_some_and(|r| !r.cameras.is_empty());
        let mut items = vec![
            unless(action("KITTI labels", "label-files", json!({ "kind": "kitti" }), false), !(boxes && calibrated)),
            unless(action("KITTI tracking labels", "label-files", json!({ "kind": "kitti_tracking" }), false), !(boxes && calibrated)),
        ];
        if rec.is_some_and(|r| r.kind == Kind::NuScenes.title()) {
            items.push(unless(action("nuScenes tables", "label-files", json!({ "kind": "nuscenes" }), false), !boxes));
        }
        items.push(unless(action("Class files", "label-files", json!({ "kind": "classes" }), false), painted.scans.is_empty()));
        let mut out = vec![group("Label files", items)];
        if boxes && !calibrated {
            out.push(text("KITTI labels need a recording with camera calibration.", "dim"));
        }
        let t = &self.labels.template;
        let rows: Vec<Widget> = self
            .labels
            .taxonomy
            .classes
            .iter()
            .filter(|c| in_use.contains(c.id.as_str()))
            .map(|c| {
                let skip = !t.writes(&c.id);
                let mut items = Vec::new();
                if c.geometry == Geometry::Box {
                    items.push(Widget::Field { label: format!("{} in KITTI files", c.name), value: t.names.get(&c.id).cloned().unwrap_or_default(), placeholder: kitti_default(&c.id).unwrap_or("left out").into(), live: false, run: with("label.template", json!({ "class": c.id }), "name") });
                }
                items.push(Widget::Check { label: "Leave out".into(), on: skip, run: run("label.template", json!({ "class": c.id, "skip": !skip })) });
                row(&c.name, items)
            })
            .collect();
        out.push(group("What label files write", rows));
        out
    }
}
