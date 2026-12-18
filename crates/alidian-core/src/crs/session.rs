//! The project's coordinate system: saying which one it is in, converting
//! the clouds, the drawing, measurements, clip boxes and control points to
//! another, clouds opened later following the project, and the panel block.

use super::records::{stated, Stated};
use super::{convert, parse_angle, Crs, Horizontal, Vertical};
use crate::analysis::session::Follow;
use crate::analysis::Job;
use crate::clip::Shape as ClipShape;
use crate::draw::{Object, Shape};
use crate::panel::{button, labelled, run, text, unless, with, Widget};
use crate::session::Session;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What the project knows of coordinate systems.
#[derive(Clone, Debug, Default)]
pub struct CrsState {
    /// The project's system; none when it was never said.
    pub system: Option<Crs>,
    /// The system each cloud's file is in, by the cloud's name. An open
    /// cloud missing here, in a project with a system, states another
    /// system in its file: it waits for `crs.file`.
    pub files: BTreeMap<String, Crs>,
    /// What each file's own records say, by the cloud's name.
    pub stated: BTreeMap<String, Stated>,
    /// The panel's picks for Set and Convert.
    pub pick: Option<Crs>,
    /// Clouds being converted, to the system they will be in.
    pub(crate) converting: BTreeMap<u32, Crs>,
    /// The last point converted, as the panel shows it.
    pub point: Option<String>,
}

/// The pick a panel starts from: PTM zone 3 with EGM2008 heights.
const FIRST_PICK: Crs = Crs { horizontal: Horizontal::Ptm(3), vertical: Vertical::Egm2008 };

fn whole(args: &Value, key: &str) -> Option<u32> {
    args.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
}

/// A system from `horizontal` and `vertical` codes; none for horizontal 0.
fn system_of(args: &Value) -> Result<Option<Crs>, String> {
    let h = whole(args, "horizontal").ok_or("This needs the \"horizontal\" system's EPSG code (0 for none).")?;
    if h == 0 {
        return Ok(None);
    }
    Crs::from_epsg(h, whole(args, "vertical").unwrap_or(0)).map(Some)
}

fn in_metres(c: Crs) -> Result<Crs, String> {
    if c.horizontal.geographic() {
        Err(format!("A project's coordinates are in metres: pick UTM 51N or a PTM zone, not {}. Latitude and longitude are for single points (crs.point).", c.horizontal.name()))
    } else {
        Ok(c)
    }
}

/// A horizontal system named as people write it: its EPSG code, its name,
/// "PTM 3", "UTM 51N", "WGS84", "PRS92".
pub fn horizontal_named(text: &str) -> Option<Horizontal> {
    let t = text.trim().to_lowercase();
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    if let Some(h) = digits.parse().ok().and_then(Horizontal::from_epsg) {
        return Some(h);
    }
    if let Some(h) = Horizontal::ALL.into_iter().find(|h| h.name().to_lowercase() == t || h.label().to_lowercase() == t) {
        return Some(h);
    }
    if t.contains("utm") {
        return Some(Horizontal::Utm51N);
    }
    if t.contains("ptm") || t.contains("zone") || t.contains("philippines") {
        return digits.parse::<u8>().ok().filter(|z| (1..=5).contains(z)).map(Horizontal::Ptm);
    }
    let squeezed: String = t.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    match squeezed.as_str() {
        "wgs84" => Some(Horizontal::Wgs84),
        "prs92" => Some(Horizontal::Prs92),
        _ => None,
    }
}

fn vertical_named(v: &Value) -> Option<Vertical> {
    match v {
        Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()).and_then(Vertical::from_epsg),
        Value::String(s) => {
            let s = s.to_lowercase();
            if s.contains("egm") || s.contains("3855") {
                Some(Vertical::Egm2008)
            } else if s.contains("ellipsoid") || s.trim() == "0" {
                Some(Vertical::Ellipsoidal)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// A box's middle converted; its heading turned by the change of grid north
/// there, and its length and width by the change of scale there.
fn convert_box(center: [f64; 3], size: [f64; 3], yaw: f64, from: Crs, to: Crs) -> Result<([f64; 3], [f64; 3], f64), String> {
    let c = convert(center, from, to)?;
    let (s, co) = yaw.sin_cos();
    let along = convert([center[0] + co, center[1] + s, center[2]], from, to)?;
    let across = convert([center[0] - s, center[1] + co, center[2]], from, to)?;
    let a = [along[0] - c[0], along[1] - c[1]];
    let b = [across[0] - c[0], across[1] - c[1]];
    Ok((c, [size[0] * a[0].hypot(a[1]), size[1] * b[0].hypot(b[1]), size[2]], a[1].atan2(a[0])))
}

fn convert_points(points: &[[f64; 3]], from: Crs, to: Crs) -> Result<Vec<[f64; 3]>, String> {
    points.iter().map(|p| convert(*p, from, to)).collect()
}

fn convert_object(o: &Object, from: Crs, to: Crs) -> Result<Object, String> {
    let shape = match &o.shape {
        Shape::Polyline { points } => Shape::Polyline { points: convert_points(points, from, to)? },
        Shape::Polygon { points } => Shape::Polygon { points: convert_points(points, from, to)? },
        Shape::Cuboid { center, size, yaw } => {
            let (center, size, yaw) = convert_box(*center, *size, *yaw, from, to)?;
            Shape::Cuboid { center, size, yaw }
        }
    };
    Ok(Object { shape, ..o.clone() })
}

/// A clip's shape converted; heights alone are converted at `at`.
fn convert_clip(shape: &ClipShape, at: [f64; 3], from: Crs, to: Crs) -> Result<ClipShape, String> {
    Ok(match shape {
        ClipShape::Box { center, half, yaw } => {
            let (center, half, yaw) = convert_box(*center, *half, *yaw, from, to)?;
            ClipShape::Box { center, half, yaw }
        }
        ClipShape::Slab { point, normal, thickness } => {
            let p = convert(*point, from, to)?;
            let q = convert([point[0] + normal[0], point[1] + normal[1], point[2] + normal[2]], from, to)?;
            let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
            let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            ClipShape::Slab { point: p, normal: d.map(|v| v / length), thickness: *thickness }
        }
        ClipShape::Polygon { ring, z } => {
            let h = z.map_or(at[2], |(lo, hi)| 0.5 * (lo + hi));
            let corners: Vec<[f64; 3]> = ring.iter().map(|p| convert([p[0], p[1], h], from, to)).collect::<Result<_, _>>()?;
            let n = ring.len().max(1) as f64;
            let middle = [ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n];
            let z = match z {
                Some((lo, hi)) => Some((convert([middle[0], middle[1], *lo], from, to)?[2], convert([middle[0], middle[1], *hi], from, to)?[2])),
                None => None,
            };
            ClipShape::Polygon { ring: corners.iter().map(|p| [p[0], p[1]]).collect(), z }
        }
        ClipShape::Height { min, max } => ClipShape::Height { min: convert([at[0], at[1], *min], from, to)?[2], max: convert([at[0], at[1], *max], from, to)?[2] },
    })
}

fn degrees(v: f64, positive: char, negative: char) -> String {
    let a = v.abs();
    let d = a.floor();
    let m = ((a - d) * 60.0).floor();
    let s = (a - d - m / 60.0) * 3600.0;
    format!("{v:.9}° ({}°{:02}′{:08.5}″ {})", d as i64, m as i64, s, if v < 0.0 { negative } else { positive })
}

/// A converted point as people read it: latitude first for a geographic system.
fn said(p: [f64; 3], c: Crs) -> String {
    let height = match c.vertical {
        Vertical::Ellipsoidal => "ellipsoidal",
        Vertical::Egm2008 => "EGM2008",
    };
    if c.horizontal.geographic() {
        format!("{}, {}, {:.3} m ({height}) in {}", degrees(p[1], 'N', 'S'), degrees(p[0], 'E', 'W'), p[2], c.horizontal.name())
    } else {
        format!("{:.3} E, {:.3} N, {:.3} m ({height}) in {}", p[0], p[1], p[2], c.horizontal.name())
    }
}

impl Session {
    /// The project's coordinate system, when it has one.
    pub fn crs(&self) -> Option<Crs> {
        self.crs.system
    }

    /// The project's system as JSON for the page to hand a cloud's worker
    /// with an export; empty without one.
    pub fn crs_export(&self) -> String {
        self.crs.system.and_then(|c| serde_json::to_string(&c).ok()).unwrap_or_default()
    }

    pub(crate) fn crs_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "crs.set" => self.crs_set(args),
            "crs.convert" => self.crs_convert(args),
            "crs.point" => self.crs_point(args),
            "crs.choose" => self.crs_choose(args),
            "crs.file" => self.crs_file(args),
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["analysis", "status"]);
        }
        Some(result)
    }

    /// Each open cloud: its number and name.
    fn crs_open_clouds(&self) -> Vec<(u32, String)> {
        self.scenes().map(|(id, s)| (id, s.name.clone())).collect()
    }

    fn crs_busy(&self) -> Result<(), String> {
        if let Some(scene) = self.crs.converting.keys().next() {
            let name = self.scene(*scene).map(|s| s.name.clone()).unwrap_or_default();
            return Err(format!("{name} is being converted: wait for it to finish."));
        }
        Ok(())
    }

    fn crs_set(&mut self, args: &Value) -> Result<(), String> {
        let target = system_of(args)?.map(in_metres).transpose()?;
        self.crs_busy()?;
        if let Some(system) = self.crs.system {
            for (_, name) in self.crs_open_clouds() {
                if let Some(file) = self.crs.files.get(&name).filter(|f| **f != system) {
                    return Err(format!("{name} is shown converted from {}: convert the project (crs.convert) instead of saying it is in another system.", file.name()));
                }
            }
        }
        self.crs.system = target;
        match target {
            None => {
                self.crs.files.clear();
                self.say("The project has no coordinate system now: nothing was moved.");
            }
            Some(t) => {
                self.crs.pick = Some(t);
                // Each open cloud meets the system as if opened now: a file
                // stating another one is left for `crs.file`.
                let mut notes = vec![format!("The project is in {}: nothing was moved.", t.name())];
                for (_, name) in self.crs_open_clouds() {
                    self.crs.files.remove(&name);
                    let (recorded, note) = self.crs_meet(&name, t);
                    if !recorded {
                        notes.push(note);
                    }
                }
                self.say(&notes.join(" "));
            }
        }
        Ok(())
    }

    /// What a cloud's file says, as read when it opened.
    fn crs_stated(&self, name: &str) -> Stated {
        self.crs.stated.get(name).cloned().unwrap_or(Stated::Nothing)
    }

    /// The records a cloud's file holds, given before it opens: what they
    /// say is offered or compared with the project's system when it does.
    pub fn crs_file_records(&mut self, name: &str, records: &[crate::io::Vlr]) {
        self.crs.stated.insert(name.to_string(), stated(records));
    }

    /// A cloud with no recorded system meets the project's: recorded when its
    /// file states the same system, none, or one Alidian does not know; left
    /// for `crs.file` when it states another. True when recorded, and the note.
    fn crs_meet(&mut self, name: &str, system: Crs) -> (bool, String) {
        let stated = self.crs_stated(name);
        let note = match &stated {
            Stated::Known(h, heights) if *h == system.horizontal && heights.vertical().is_none_or(|v| v == system.vertical) => format!("{name} says it is in {}, as the project.", stated.describe()),
            Stated::Known(..) => {
                return (false, format!("{name} says it is in {}, but the project is in {}. Nothing was moved: in the Survey panel, convert it if the file is right, or say it is in the project's system.", stated.describe(), system.name()));
            }
            Stated::Unknown(what) => format!("{name} says it is in {what}, which Alidian does not know: it is taken to be in the project's {}.", system.name()),
            Stated::Nothing => format!("{name} names no coordinate system: it is taken to be in the project's {}.", system.name()),
        };
        self.crs.files.insert(name.to_string(), system);
        (true, note)
    }

    /// A cloud opened in a project with no system: what its file says, with
    /// the panel's pick set to it when a project could be in it.
    fn crs_offer(&mut self, name: &str) -> Option<String> {
        let stated = self.crs_stated(name);
        match &stated {
            Stated::Known(h, heights) if !h.geographic() => {
                let pick = self.crs.pick.unwrap_or(FIRST_PICK);
                self.crs.pick = Some(Crs::new(*h, heights.vertical().unwrap_or(pick.vertical)));
                Some(format!("{name} says it is in {}. Press Set in the Survey panel to use it.", stated.describe()))
            }
            Stated::Known(..) => Some(format!("{name} says it is in {}: latitude and longitude, and a project is in metres. Pick the project's system in the Survey panel.", stated.describe())),
            Stated::Unknown(what) => Some(format!("{name} says it is in {what}, which Alidian does not know.")),
            Stated::Nothing => None,
        }
    }

    /// Say which system one open cloud's file is in: recorded, and the cloud
    /// converted to the project's system when it is another.
    fn crs_file(&mut self, args: &Value) -> Result<(), String> {
        let name = args.get("name").and_then(Value::as_str).ok_or("This needs the cloud's \"name\", as the Files panel shows it.")?.to_string();
        let file = system_of(args)?.ok_or("Say which system the file is in, by its EPSG code.")?;
        let system = self.crs.system.ok_or("Say which system the project is in first (crs.set): the cloud is then converted to it.")?;
        let scene = self.crs_open_clouds().into_iter().find(|(_, n)| *n == name).map(|(id, _)| id).ok_or_else(|| format!("No open cloud is called {name}."))?;
        if self.crs.converting.contains_key(&scene) {
            return Err(format!("{name} is being converted: wait for it to finish."));
        }
        if let Some(was) = self.crs.files.get(&name).filter(|f| **f != system) {
            return Err(format!("{name} was converted from {} already: close it and open it again to say another system.", was.name()));
        }
        if let Some(busy) = self.analyses.running_on(scene) {
            return Err(format!("{name} is busy with {busy}: wait for it to finish."));
        }
        if file != system {
            self.crs_convert_cloud(scene, file, system)?;
        } else {
            self.say(&format!("{name} is taken to be in the project's {}: nothing was moved.", system.name()));
        }
        self.crs.files.insert(name, file);
        Ok(())
    }

    /// Queue a cloud's conversion from its file's system to the project's,
    /// once every corner of it can be converted.
    fn crs_convert_cloud(&mut self, scene: u32, file: Crs, system: Crs) -> Result<(), String> {
        let (name, origin, tree_corners) = self.scene(scene).map(|s| (s.name.clone(), s.tree.origin, corners(&s.tree))).ok_or("That cloud is not open.")?;
        if let Some(why) = tree_corners.iter().find_map(|c| convert(*c, file, system).err()) {
            return Err(format!("{name} is in {} and cannot be converted to the project's {}: {why} It is shown as its file holds it.", file.name(), system.name()));
        }
        let alone = self.scenes().count() == 1;
        let number = self.analysis_queue(scene, Job::Convert { from: file, to: system }).map_err(|why| format!("{name} could not be converted to the project's system: {why}"))?;
        self.analyses.follow.insert(number, Follow::Convert);
        self.crs.converting.insert(scene, system);
        // The first cloud set the view's origin in its file's system.
        if alone {
            if let Ok(o) = convert(origin, file, system) {
                self.origin_set(o.map(f64::floor));
            }
        }
        self.say(&format!("Converting {name} from {} to the project's {}.", file.name(), system.name()));
        Ok(())
    }

    fn crs_convert(&mut self, args: &Value) -> Result<(), String> {
        let to = in_metres(system_of(args)?.ok_or("Pick the system to convert to.")?)?;
        let from = self.crs.system.ok_or("Say which system the project is in first (crs.set): a conversion needs to know where it starts.")?;
        if to == from {
            return Err(format!("The project is in {} already.", to.name()));
        }
        self.crs_busy()?;
        if self.recording.is_some() || self.drawing.objects.iter().any(|o| o.frame.is_some()) {
            return Err("A recording's frames have no place on the map: close the recording before converting.".into());
        }
        let clouds = self.crs_open_clouds();
        if let Some((_, name)) = clouds.iter().find(|(_, name)| !self.crs.files.contains_key(name)) {
            return Err(format!("{name} says it is in {}: say which system it is in first (the Survey panel, or crs.file).", self.crs_stated(name).describe()));
        }
        for (scene, name) in &clouds {
            if let Some(busy) = self.analyses.running_on(*scene) {
                return Err(format!("{name} is busy with {busy}: wait for it to finish."));
            }
        }
        // Everything is converted first: nothing changes unless all of it can be.
        let objects: Vec<Object> = self.drawing.objects.iter().map(|o| convert_object(o, from, to).map_err(|why| format!("{} cannot be converted: {why}", o.name))).collect::<Result<_, _>>()?;
        let measures: Vec<Vec<[f64; 3]>> = self.measures.iter().map(|m| convert_points(&m.points, from, to).map_err(|why| format!("{} cannot be converted: {why}", m.name))).collect::<Result<_, _>>()?;
        let at = self.origin();
        let clips: Vec<ClipShape> = self.clips.iter().map(|c| convert_clip(&c.shape, at, from, to).map_err(|why| format!("{} cannot be converted: {why}", c.name))).collect::<Result<_, _>>()?;
        let mut controls = self.georef.list.clone();
        for c in controls.iter_mut() {
            c.target = convert(c.target, from, to).map_err(|why| format!("Control point {} cannot be converted: {why}", c.name))?;
            c.source = c.source.map(|s| convert(s, from, to)).transpose().map_err(|why| format!("Control point {} cannot be converted: {why}", c.name))?;
            c.residual = None;
        }
        for (scene, name) in &clouds {
            if let Some(s) = self.scene(*scene) {
                for corner in corners(&s.tree) {
                    convert(corner, from, to).map_err(|why| format!("{name} reaches where it cannot be converted: {why}"))?;
                }
            }
        }
        let origin = self.origin_set_already().map(|o| convert(o, from, to).map(|p| p.map(f64::floor))).transpose()?;

        // Now everything changes. The drawing's undo steps were in the old
        // system: replaying them would put things back there.
        for o in objects {
            let id = o.id.clone();
            self.drawing.objects.set(&id, Some(o));
        }
        self.drawing.history = crate::draw::History::default();
        for (m, points) in self.measures.iter_mut().zip(measures) {
            m.points = points;
        }
        for (c, shape) in self.clips.iter_mut().zip(clips) {
            c.shape = shape;
        }
        self.georef.list = controls;
        if let Some(o) = origin {
            self.origin_set(o);
        }
        // Results were found in the old system.
        self.surface_show(None);
        for r in self.analyses.results.iter_mut() {
            r.stale = true;
            r.undo = None;
        }
        self.crs.system = Some(to);
        self.crs.pick = Some(to);
        let mut queued = Vec::new();
        for (scene, name) in &clouds {
            match self.analysis_queue(*scene, Job::Convert { from, to }) {
                Ok(number) => {
                    self.analyses.follow.insert(number, Follow::Convert);
                    self.crs.converting.insert(*scene, to);
                    queued.push(name.clone());
                }
                Err(why) => self.say(&why),
            }
        }
        let clouds_note = if queued.is_empty() { String::new() } else { format!(" Converting {} in {}.", queued.join(", "), if queued.len() == 1 { "its worker" } else { "their workers" }) };
        self.say(&format!(
            "Converted the drawing, {} measurements, {} clip boxes and {} control points from {} to {}.{clouds_note} The drawing's undo history was cleared (its steps were in the old system): convert back to undo. Results found before are stale.",
            self.measures.len(),
            self.clips.len(),
            self.georef.list.len(),
            from.name(),
            to.name()
        ));
        self.touch_all(&["draw", "measure", "clip", "analysis", "scene", "look"]);
        Ok(())
    }

    /// A cloud opened. With no project system, what its file says is offered.
    /// With one, a system recorded under its name is its file's, and it is
    /// converted at once when that is not the project's; with none recorded,
    /// it meets the project's system (`crs_meet`).
    pub(crate) fn crs_cloud_opened(&mut self, scene: u32) {
        if self.opening_frame {
            return;
        }
        let Some(name) = self.scene(scene).map(|s| s.name.clone()) else {
            return;
        };
        let Some(system) = self.crs.system else {
            if let Some(note) = self.crs_offer(&name) {
                self.say(&note);
            }
            return;
        };
        match self.crs.files.get(&name).copied() {
            Some(file) if file == system => {}
            Some(file) => {
                if let Err(why) = self.crs_convert_cloud(scene, file, system) {
                    self.say(&why);
                }
            }
            None => {
                let (_, note) = self.crs_meet(&name, system);
                self.say(&note);
            }
        }
    }

    /// A cloud's conversion came back: done, or why not.
    pub(crate) fn crs_converted(&mut self, scene: u32, failure: Option<&str>) {
        let to = self.crs.converting.remove(&scene);
        let name = self.scene(scene).map(|s| s.name.clone()).unwrap_or_else(|| "A closed cloud".into());
        match (failure, to) {
            (None, Some(to)) => self.say(&format!("{name} is converted to {}.", to.name())),
            (None, None) => {}
            (Some(why), _) => self.say(&format!("{name} could not be converted: {why} It is not in the project's system: close it and open it again.")),
        }
        self.touch_all(&["analysis", "status"]);
    }

    /// A cloud closed: it is no longer being converted.
    pub(crate) fn crs_cloud_closed(&mut self, scene: u32) {
        self.crs.converting.remove(&scene);
    }

    fn crs_point(&mut self, args: &Value) -> Result<(), String> {
        let (p, from) = if let Some(t) = args.get("text").and_then(Value::as_str) {
            parse_point(t)?
        } else {
            let p = args.get("point").and_then(Value::as_array).filter(|a| a.len() == 3).and_then(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>()).ok_or("This needs the \"point\" as [x, y, z] (longitude, latitude, height for a geographic system).")?;
            let h = Horizontal::from_epsg(whole(args, "from").ok_or("This needs the \"from\" system's EPSG code.")?).ok_or("That \"from\" system is not one Alidian knows.")?;
            let v = whole(args, "from_vertical").map_or(Ok(default_heights(h)), |c| Vertical::from_epsg(c).ok_or("Heights are 0 (ellipsoidal) or 3855 (EGM2008)."))?;
            ([p[0], p[1], p[2]], Crs::new(h, v))
        };
        let to = match whole(args, "to") {
            Some(code) => Crs::from_epsg(code, whole(args, "to_vertical").unwrap_or(0))?,
            None => self.crs.system.unwrap_or(Crs::new(Horizontal::Wgs84, Vertical::Ellipsoidal)),
        };
        let q = convert(p, from, to)?;
        let line = format!("{} is {}.", said(p, from), said(q, to));
        self.crs.point = Some(line.clone());
        self.say(&line);
        Ok(())
    }

    fn crs_choose(&mut self, args: &Value) -> Result<(), String> {
        let mut pick = self.crs.pick.or(self.crs.system).unwrap_or(FIRST_PICK);
        if let Some(h) = args.get("horizontal") {
            let found = match h {
                Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()).and_then(Horizontal::from_epsg),
                Value::String(s) => horizontal_named(s),
                _ => None,
            };
            pick.horizontal = in_metres(Crs::new(found.ok_or("That is not a system Alidian knows.")?, pick.vertical))?.horizontal;
        }
        if let Some(v) = args.get("vertical") {
            pick.vertical = vertical_named(v).ok_or("Heights are ellipsoidal (0) or EGM2008 (3855).")?;
        }
        self.crs.pick = Some(pick);
        Ok(())
    }

    /// The Coordinate system block of the Survey panel.
    pub(crate) fn crs_tool_items(&self) -> Vec<Widget> {
        let pick = self.crs.pick.or(self.crs.system).unwrap_or(FIRST_PICK);
        let mut items = vec![match self.crs.system {
            Some(s) => text(format!("The project is in {}.", s.name()), "plain"),
            None => text("No system set: say which one the coordinates are in (Set), then convert to another if needed.", "warn"),
        }];
        for (scene, to) in &self.crs.converting {
            let name = self.scene(*scene).map(|s| s.name.clone()).unwrap_or_default();
            items.push(text(format!("Converting {name} to {}.", to.horizontal.name()), "dim"));
        }
        if let Some(system) = self.crs.system {
            for (scene, name) in self.crs_open_clouds() {
                if self.crs.converting.contains_key(&scene) {
                    continue;
                }
                match self.crs.files.get(&name) {
                    Some(file) if *file == system => items.push(text(format!("{name}: in the project's system."), "dim")),
                    Some(file) => items.push(text(format!("{name}: its file is in {}, shown converted.", file.horizontal.name()), "dim")),
                    None => items.extend(self.crs_unresolved_items(&name, system)),
                }
            }
        }
        items.push(labelled(Widget::Select { label: "System".into(), value: pick.horizontal.label(), options: Horizontal::PROJECTED.iter().map(|h| h.label()).collect(), run: with("crs.choose", json!({}), "horizontal") }));
        items.push(labelled(Widget::Select { label: "Heights".into(), value: pick.vertical.label().into(), options: vec![Vertical::Egm2008.label().into(), Vertical::Ellipsoidal.label().into()], run: with("crs.choose", json!({}), "vertical") }));
        let codes = json!({ "horizontal": pick.horizontal.epsg(), "vertical": pick.vertical.epsg().unwrap_or(0) });
        let busy = !self.crs.converting.is_empty();
        items.push(unless(button("Set", &format!("Say the coordinates are in {}, moving nothing", pick.name()), run("crs.set", codes.clone())), busy || self.crs.system == Some(pick)));
        items.push(unless(
            Widget::Button { label: "Convert".into(), title: format!("Convert the clouds, the drawing, measurements, clip boxes and control points to {}", pick.name()), pressed: None, disabled: false, primary: true, run: run("crs.convert", codes) },
            busy || self.crs.system.is_none() || self.crs.system == Some(pick),
        ));
        items.push(labelled(Widget::Field {
            label: "Convert a point".into(),
            value: String::new(),
            placeholder: "PRS92: 14 22 28.61221, 121 00 55.86565, 15.386".into(),
            live: false,
            run: with("crs.point", Value::Null, "text"),
        }));
        if let Some(line) = &self.crs.point {
            items.push(text(line.clone(), "plain"));
        }
        items.push(text("PRS92 to WGS 84 is EPSG:15708, good to about 5 cm. EGM2008 heights are close to mean sea level but not every survey's MSL: check them against a local benchmark.", "dim"));
        items
    }

    /// A cloud whose file states another system than the project's: the
    /// warning, and the two ways to settle it.
    fn crs_unresolved_items(&self, name: &str, system: Crs) -> Vec<Widget> {
        let stated = self.crs_stated(name);
        let mut items = vec![text(format!("{name} says it is in {}. The project is in {}: nothing was moved.", stated.describe(), system.name()), "warn")];
        let codes = |c: Crs| json!({ "name": name, "horizontal": c.horizontal.epsg(), "vertical": c.vertical.epsg().unwrap_or(0) });
        if let Stated::Known(h, heights) = &stated {
            let from = Crs::new(*h, heights.vertical().unwrap_or(system.vertical));
            let assumed = if heights.vertical().is_none() { format!(" (heights taken as {}: the file does not say)", from.vertical.label().to_lowercase()) } else { String::new() };
            items.push(button(&format!("Convert from {}", h.name()), &format!("The file is right: convert {name} from {}{assumed} to the project's {}", from.name(), system.name()), run("crs.file", codes(from))));
        }
        items.push(button(&format!("It is in {}", system.horizontal.name()), &format!("The file's record is wrong: {name} is in the project's {}, moving nothing", system.name()), run("crs.file", codes(system))));
        items
    }

    /// The `crs` member of the project file; none without a system.
    pub(crate) fn crs_json(&self) -> Option<Value> {
        let system = self.crs.system?;
        Some(json!({ "system": system, "files": self.crs.files }))
    }

    /// Take the `crs` member of a project file (checked by `crs_parse`).
    pub(crate) fn crs_replace(&mut self, parsed: Option<(Crs, BTreeMap<String, Crs>)>) {
        self.crs.converting.clear();
        self.crs.point = None;
        match parsed {
            Some((system, files)) => {
                self.crs.system = Some(system);
                self.crs.files = files;
                self.crs.pick = Some(system);
            }
            None => {
                self.crs.system = None;
                self.crs.files.clear();
                self.crs.pick = None;
            }
        }
        let open: Vec<u32> = self.scenes().map(|(id, _)| id).collect();
        for id in open {
            self.crs_cloud_opened(id);
        }
    }
}

/// The `crs` member of a project file, checked.
pub(crate) fn crs_parse(v: Option<Value>) -> Result<Option<(Crs, BTreeMap<String, Crs>)>, String> {
    let Some(v) = v else {
        return Ok(None);
    };
    let bad = |e: serde_json::Error| format!("The project's coordinate system could not be read: {e}");
    let system: Crs = serde_json::from_value(v.get("system").cloned().unwrap_or(Value::Null)).map_err(bad)?;
    let files: BTreeMap<String, Crs> = match v.get("files") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(f) => serde_json::from_value(f.clone()).map_err(bad)?,
    };
    Ok(Some((system, files)))
}

/// Heights a typed point has when its kind is not said: ellipsoidal with
/// latitude and longitude (as certificates give them), EGM2008 with grid
/// coordinates (an elevation).
fn default_heights(h: Horizontal) -> Vertical {
    if h.geographic() {
        Vertical::Ellipsoidal
    } else {
        Vertical::Egm2008
    }
}

/// "System: a, b, h" as typed: latitude and longitude first for a
/// geographic system, easting and northing for a projected one; the height
/// is 0 when left out.
fn parse_point(t: &str) -> Result<([f64; 3], Crs), String> {
    let (system, values) = t.split_once(':').ok_or("Type the system first, then the point: \"PRS92: 14 22 28.6, 121 00 55.9, 15.4\" or \"PTM 3: 501673.684, 1589616.030, 63.0\".")?;
    let h = horizontal_named(system).ok_or_else(|| format!("\"{}\" is not a system Alidian knows: WGS84, PRS92, UTM 51N, PTM 1 to 5, or an EPSG code.", system.trim()))?;
    let parts: Vec<&str> = values.split(',').map(str::trim).collect();
    if !(2..=3).contains(&parts.len()) {
        return Err("Type two or three values, separated by commas.".into());
    }
    let z = parts.get(2).map_or(Ok(0.0), |s| s.parse::<f64>().map_err(|_| format!("\"{s}\" is not a height.")))?;
    let p = if h.geographic() {
        let lat = parse_angle(parts[0]).ok_or_else(|| format!("\"{}\" is not a latitude.", parts[0]))?;
        let lon = parse_angle(parts[1]).ok_or_else(|| format!("\"{}\" is not a longitude.", parts[1]))?;
        [lon, lat, z]
    } else {
        let e = parts[0].parse::<f64>().map_err(|_| format!("\"{}\" is not an easting.", parts[0]))?;
        let n = parts[1].parse::<f64>().map_err(|_| format!("\"{}\" is not a northing.", parts[1]))?;
        [e, n, z]
    };
    Ok((p, Crs::new(h, default_heights(h))))
}

/// The eight corners of a cloud's bounds, in world coordinates.
fn corners(tree: &crate::octree::Octree) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(8);
    for i in 0..8 {
        out.push([0, 1, 2].map(|k| tree.origin[k] + f64::from(if i & (1 << k) == 0 { tree.min[k] } else { tree.max[k] })));
    }
    out
}
