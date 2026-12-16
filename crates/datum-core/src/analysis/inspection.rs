//! Inspection in the session: measuring a cloud's deviation from a
//! reference, and the Deviation colour mode that shows it. Points are
//! coloured from their positions as their parts go to the GPU, so nothing
//! is written into the cloud.

use super::inspect::{deviation_colour, Reference, LEAST_TOLERANCE, MOST_TOLERANCE};
use super::{Grid, Job};
use crate::color::Mode;
use crate::session::{split_key, Session};
use serde_json::Value;

/// Three finite numbers.
fn triple(v: Option<&Value>) -> Option<[f64; 3]> {
    let a: [f64; 3] = serde_json::from_value(v?.clone()).ok()?;
    a.iter().all(|x| x.is_finite()).then_some(a)
}

impl Session {
    pub(crate) fn inspection_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        match id {
            "analysis.deviation" => Some(self.deviation_command(args)),
            "analysis.change" => Some(self.change_command(args)),
            "analysis.flatness" => Some((|| {
                let (name, ring) = self.chosen_polygons(args)?.into_iter().next().ok_or("Select the floor's polygon.")?;
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Flatness { name, polygon: ring.iter().map(|p| [p[0], p[1]]).collect() })?;
                self.touch("analysis");
                Ok(())
            })()),
            "analysis.clearance" => Some((|| {
                let (name, line) = self.chosen_line(args)?;
                let reach = args.get("reach").and_then(Value::as_f64).unwrap_or(5.0);
                let ground = args.get("ground").map(|g| self.named_grid(g)).transpose()?;
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Clearance { name, line, reach, ground })?;
                self.touch("analysis");
                Ok(())
            })()),
            "analysis.encroachment" => Some((|| {
                let (name, ring) = self.chosen_polygons(args)?.into_iter().next().ok_or("Select the zone's polygon.")?;
                let above = args.get("above").and_then(Value::as_f64).unwrap_or(3.0);
                let ground = args.get("ground").map(|g| self.named_grid(g)).transpose()?;
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Encroachment { name, polygon: ring.iter().map(|p| [p[0], p[1]]).collect(), above, ground })?;
                self.touch("analysis");
                Ok(())
            })()),
            "analysis.overbreak" => Some((|| {
                let (name, line) = self.chosen_line(args)?;
                let number = |key: &str, or: f64| args.get(key).and_then(Value::as_f64).unwrap_or(or);
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Overbreak { name, line, radius: number("radius", 3.0), every: number("every", 5.0), slab: number("slab", 0.5) })?;
                self.touch("analysis");
                Ok(())
            })()),
            "analysis.pavement" => Some((|| {
                let grid = self.named_grid(args)?;
                let (name, line) = self.chosen_line(args)?;
                let number = |key: &str, or: f64| args.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(or);
                let (every, width) = (number("every", 10.0), number("width", 7.0));
                let p = super::pavement::pavement(&grid, &line, every, width)?;
                let cell = |v: Option<f64>, scale: f64, places: usize| v.map_or_else(String::new, |v| format!("{:.*}", places, v * scale));
                let rows: Vec<Vec<String>> = p.stations.iter().map(|s| vec![format!("{:.2}", s.at), cell(s.fall_left, 1.0, 2), cell(s.fall_right, 1.0, 2), cell(s.rut_left, 1000.0, 1), cell(s.rut_right, 1000.0, 1)]).collect();
                let mean = |pick: fn(&super::pavement::Station) -> Option<f64>| {
                    let all: Vec<f64> = p.stations.iter().filter_map(pick).collect();
                    (!all.is_empty()).then(|| all.iter().sum::<f64>() / all.len() as f64)
                };
                let falls = match (mean(|s| s.fall_left), mean(|s| s.fall_right)) {
                    (Some(l), Some(r)) => format!("; it falls {l:.1}% to the left and {r:.1}% to the right on average"),
                    _ => String::new(),
                };
                let rut = p.deepest.map_or_else(String::new, |(at, d)| format!("; the deepest rut is {:.0} mm, at {at:.1} m", d * 1000.0));
                let rough = p.roughness.map_or_else(String::new, |r| format!("; it rides with a {r:.2} mm/m change of slope (RMS, every 0.25 m)"));
                let message = format!("Pavement along {name}: {} stations every {every} m across {width} m{falls}{rut}{rough}. From {}.", p.stations.len(), self.grid_label(args));
                let ruts: Vec<[f64; 2]> = p.stations.iter().filter_map(|s| [s.rut_left, s.rut_right].into_iter().flatten().reduce(f64::max).map(|d| [s.at, d])).collect();
                let charts = vec![p.profile, super::chart::Chart { title: format!("{name}: deepest rut at each station"), x: "Along".into(), y: "Rut".into(), line: ruts, breaks: Vec::new(), dots: Vec::new() }];
                let table = super::Table { title: "Pavement".into(), columns: ["Station (m)", "Falls left (%)", "Falls right (%)", "Rut left (mm)", "Rut right (mm)"].map(String::from).to_vec(), rows };
                let (scene, cloud) = self.grid_source(args);
                self.engine_result(scene, cloud, Job::Pavement { line, every, width }, message, vec![table], Vec::new(), charts);
                Ok(())
            })()),
            "analysis.verticality" => Some((|| {
                let (name, center, size, yaw) = self.chosen_box(args)?;
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Verticality { name, center, size, yaw })?;
                self.touch("analysis");
                Ok(())
            })()),
            "analysis.deviation_show" => Some((|| {
                let id = args.get("result").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or("This needs the \"result\" to show.")?;
                let r = self.analyses.results.iter().find(|r| r.id == id).ok_or("There is no such result.")?;
                if r.reference.is_none() || !matches!(r.job, Job::Deviation { .. }) {
                    return Err("That result is not a deviation.".into());
                }
                self.deviation_show(id);
                Ok(())
            })()),
            _ => None,
        }
    }

    /// Queue a deviation: from a level, a plane, a plane fitted inside the
    /// selected polygon, or a kept grid, within a tolerance.
    fn deviation_command(&mut self, args: &Value) -> Result<(), String> {
        let tolerance = args.get("tolerance").and_then(Value::as_f64).unwrap_or(0.02);
        if !(LEAST_TOLERANCE..=MOST_TOLERANCE).contains(&tolerance) {
            return Err(format!("A tolerance is between {LEAST_TOLERANCE} m and {MOST_TOLERANCE} m."));
        }
        let (against, surface): (Reference, Option<Grid>) = if let Some(level) = args.get("level") {
            let z = level.as_f64().filter(|z| z.is_finite()).ok_or("A level is a height in metres.")?;
            (Reference::Level { z }, None)
        } else if let Some(plane) = args.get("plane") {
            let at = triple(plane.get("at")).ok_or("A plane needs a point it passes through, \"at\".")?;
            let normal = triple(plane.get("normal")).filter(|n| n.iter().any(|v| v.abs() > 1e-12)).ok_or("A plane needs the direction it faces, \"normal\".")?;
            (Reference::Plane { at, normal }, None)
        } else if args.get("polygon").and_then(Value::as_bool) == Some(true) {
            let (_, ring) = self.chosen_polygons(args)?.into_iter().next().ok_or("Select a polygon to fit the plane in.")?;
            (Reference::Fit { polygon: ring.iter().map(|p| [p[0], p[1]]).collect() }, None)
        } else if let Some(result) = args.get("result").and_then(Value::as_u64) {
            let k = args.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize;
            let r = self.analyses.results.iter().find(|r| u64::from(r.id) == result).ok_or("There is no such result.")?;
            let g = r.grids.get(k).ok_or("That result has no such grid.")?;
            if !super::lines::is_height(&g.name) {
                return Err(format!("{} is not a surface of heights: choose a DTM or DSM.", g.name));
            }
            let grid = g.grid.clone().ok_or_else(|| format!("{} is not held now: open its cloud to make it again.", g.name))?;
            (Reference::Grid { result: r.id, grid: k }, Some(grid))
        } else {
            return Err("Say what to measure from: a level, a plane, the selected polygon or a grid.".into());
        };
        let scene = self.analysis_scene(args)?;
        self.analysis_queue(scene, Job::Deviation { against, tolerance, surface })?;
        self.touch("analysis");
        Ok(())
    }

    /// Settlement and heave: an earlier surface `a` and a later `b` read at
    /// every Point mark. A mark off either surface is said, not taken as zero.
    fn change_command(&mut self, args: &Value) -> Result<(), String> {
        let then_args = args.get("a").ok_or("This needs the earlier surface, \"a\".")?;
        let now_args = args.get("b").ok_or("This needs the later surface, \"b\".")?;
        let (then, now) = (self.named_grid(then_args)?, self.named_grid(now_args)?);
        let marks: Vec<(String, [f64; 3])> = self.measures.iter().filter(|m| m.kind == crate::measure::Kind::Point).filter_map(|m| m.points.first().map(|p| (m.name.clone(), *p))).collect();
        if marks.is_empty() {
            return Err("Mark the places to compare with the Point tool first.".into());
        }
        let name = |args: &Value| args.get("result").and_then(Value::as_u64).map_or_else(String::new, |id| format!("result {id}"));
        let mut rows = Vec::with_capacity(marks.len());
        let (mut off, mut settled, mut heaved): (usize, Option<(f64, &str)>, Option<(f64, &str)>) = (0, None, None);
        for (mark, p) in &marks {
            let (a, b) = (then.sample(p[0], p[1]).map(f64::from), now.sample(p[0], p[1]).map(f64::from));
            let height = |v: Option<f64>| v.map_or_else(String::new, |v| format!("{v:.3}"));
            let change = match (a, b) {
                (Some(a), Some(b)) => {
                    let d = b - a;
                    if d < 0.0 && settled.is_none_or(|(most, _)| d < most) {
                        settled = Some((d, mark));
                    }
                    if d > 0.0 && heaved.is_none_or(|(most, _)| d > most) {
                        heaved = Some((d, mark));
                    }
                    format!("{d:+.3}")
                }
                _ => {
                    off += 1;
                    "off a surface".into()
                }
            };
            rows.push(vec![mark.clone(), format!("{:.3}", p[0]), format!("{:.3}", p[1]), height(a), height(b), change]);
        }
        let settlement = settled.map_or_else(|| "no settlement".to_string(), |(d, m)| format!("largest settlement {:.3} m at {m}", -d));
        let heave = heaved.map_or_else(|| "no heave".to_string(), |(d, m)| format!("largest heave {d:.3} m at {m}"));
        let mut message = format!("Change at {} marks from {} to {}: {settlement}, {heave}", marks.len(), name(then_args), name(now_args));
        if off > 0 {
            message.push_str(&format!("; {off} mark{} off a surface", if off == 1 { "" } else { "s" }));
        }
        message.push('.');
        let table = super::Table { title: "Change at marks".into(), columns: ["Mark", "X", "Y", "Then (m)", "Now (m)", "Change (m)"].map(String::from).to_vec(), rows };
        let (scene, cloud) = self.grid_source(now_args);
        self.engine_result(scene, cloud, Job::Change, message, vec![table], Vec::new(), Vec::new());
        self.touch("analysis");
        Ok(())
    }

    /// The box named by `box`, else the selected one: its name, middle, size and heading.
    pub(crate) fn chosen_box(&self, args: &Value) -> Result<(String, [f64; 3], [f64; 3], f64), String> {
        let named = args.get("box").and_then(Value::as_str);
        self.drawing
            .objects
            .iter()
            .filter(|o| match named {
                Some(id) => o.id.0 == id,
                None => self.drawing.selected.contains(&o.id),
            })
            .find_map(|o| match o.shape {
                crate::draw::Shape::Cuboid { center, size, yaw } => Some((o.name.clone(), center, size, yaw)),
                _ => None,
            })
            .ok_or_else(|| "Select a box drawn round what to measure (the box tool).".to_string())
    }

    /// Draw found boxes as objects with the Encroachment label and their
    /// heights, in one step; the drawing holds at most 5,000 of them.
    pub(crate) fn encroachment_boxes(&mut self, boxes: &[super::inspect::FoundBox]) -> Result<usize, String> {
        use crate::annotate::{AttrKind, AttrSpec, Geometry, LabelClass, LineStyle, MOST_CLASSES};
        use crate::draw::{Object, Shape};
        let usable: Vec<&super::inspect::FoundBox> = boxes
            .iter()
            .filter(|b| b.center.iter().chain(&b.size).all(|v| v.is_finite()) && b.height.is_finite() && b.size.iter().all(|v| *v > 0.0 && *v <= 10_000.0))
            .take(500)
            .collect();
        let have = self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some("encroachment")).count();
        if have + usable.len() > 5000 {
            return Err(format!("The drawing already holds {have} encroachment boxes; {} more would pass 5,000. Remove some first.", usable.len()));
        }
        if usable.is_empty() {
            return Ok(0);
        }
        let t = &mut self.labels.taxonomy;
        if t.find("encroachment").is_none() {
            if t.classes.len() >= MOST_CLASSES {
                return Err(format!("The label list is full ({MOST_CLASSES} labels): make room for Encroachment."));
            }
            let height = AttrSpec { key: "height".into(), name: "Height above ground".into(), kind: AttrKind::Number { min: None, max: None, unit: "m".into() }, required: false, default: None, per_frame: false };
            t.classes.push(LabelClass { id: "encroachment".into(), name: "Encroachment".into(), color: [214, 69, 65], style: LineStyle::Solid, geometry: Geometry::Box, attrs: vec![height], links: Vec::new(), size: None });
            self.touch("labels");
        }
        let mut changes = Vec::with_capacity(usable.len());
        for b in usable {
            let id = self.drawing.ids.next();
            let mut o = Object::new(id.clone(), format!("Encroachment {} ({:.1} m)", have + changes.len() + 1, b.height), Shape::Cuboid { center: b.center, size: b.size, yaw: 0.0 }, None);
            o.label = Some("encroachment".into());
            o.attrs.insert("height".into(), serde_json::json!((b.height * 1000.0).round() / 1000.0));
            changes.push((id, Some(o)));
        }
        let made = changes.len();
        self.step("Encroachments", changes)?;
        Ok(made)
    }

    /// Show a deviation in the Deviation colour mode.
    pub(crate) fn deviation_show(&mut self, result: u32) {
        self.analyses.deviation = Some(result);
        self.analyses.deviation_rev = self.analyses.deviation_rev.wrapping_add(1);
        self.set_mode(Mode::Deviation);
        self.touch_all(&["analysis", "settings"]);
    }

    /// After results go: a deviation no longer there is not shown, and its mode gives way.
    pub(crate) fn deviation_check(&mut self) {
        if self.analyses.deviation.is_some_and(|id| !self.analyses.results.iter().any(|r| r.id == id)) {
            self.analyses.deviation = None;
        }
        self.analyses.deviation_rev = self.analyses.deviation_rev.wrapping_add(1);
        if self.color_mode() == Mode::Deviation && !self.mode_available(Mode::Deviation) {
            self.pick_mode();
            self.touch("look");
        }
    }

    /// The deviation shown: the chosen one, else the newest. Its result, the
    /// reference, the tolerance, and the grid a grid reference reads.
    pub(crate) fn deviation_shown(&self) -> Option<(u32, &Reference, f64, Option<&Grid>)> {
        let usable = |r: &&super::session::AnalysisResult| !r.failed && r.reference.is_some() && matches!(r.job, Job::Deviation { .. });
        let results = &self.analyses.results;
        let r = self.analyses.deviation.and_then(|id| results.iter().find(|r| r.id == id)).filter(usable).or_else(|| results.iter().rev().find(usable))?;
        let reference = r.reference.as_ref()?;
        let Job::Deviation { tolerance, .. } = r.job else {
            return None;
        };
        let surface = match reference {
            Reference::Grid { result, grid } => results.iter().find(|g| g.id == *result).and_then(|g| g.grids.get(*grid)).and_then(|g| g.grid.as_ref()),
            _ => None,
        };
        Some((r.id, reference, tolerance, surface))
    }

    /// Changes when the colours points are drawn in, in place of their own,
    /// change: painted labels or deviations. Zero in other modes.
    pub fn painted_rev(&self) -> u64 {
        match self.color_mode() {
            Mode::Label => self.label_paint_rev(),
            Mode::Deviation => {
                let (id, held) = self.deviation_shown().map_or((0, false), |(id, _, _, grid)| (id, grid.is_some()));
                (u64::from(self.analyses.deviation_rev) << 40) | (u64::from(id) << 8) | (u64::from(held) << 4) | 2
            }
            _ => 0,
        }
    }

    /// The colours a part's points are drawn in, in place of `own`: their
    /// painted labels, or their deviations. `None` in other modes.
    pub fn painted_rgba(&self, key: u32, own: &[[u8; 4]]) -> Option<Vec<[u8; 4]>> {
        match self.color_mode() {
            Mode::Label => self.label_rgba(key, own),
            Mode::Deviation => self.deviation_rgba(key),
            _ => None,
        }
    }

    fn deviation_rgba(&self, key: u32) -> Option<Vec<[u8; 4]>> {
        let (_, reference, tolerance, surface) = self.deviation_shown()?;
        let ruler = reference.ruler(surface);
        let (scene, _) = split_key(key);
        let origin = self.scene(scene)?.tree.origin;
        let held = self.node(key)?;
        Some(held.points.pos.iter().map(|p| deviation_colour(ruler.distance([0, 1, 2].map(|k| origin[k] + f64::from(p[k]))), tolerance)).collect())
    }
}
