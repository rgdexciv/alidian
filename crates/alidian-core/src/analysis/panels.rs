//! The Survey panel — the civil blocks' tools with their settings, each
//! saying what it needs when that is missing — and the Results panel, which
//! lists what the analyses gave with their tables and actions.

use super::Job;
use crate::panel::{action, button, group, heading, labelled, option, run, text, unless, with, Widget};
use crate::session::Session;
use serde_json::{json, Value};

/// The blocks of spec section 10 that are built, in their order.
const BLOCKS: [(&str, &str); 6] = [("processing", "Processing"), ("terrain", "Terrain"), ("engineering", "Engineering"), ("inspection", "Inspection"), ("extraction", "Extraction"), ("tracking", "Tracking")];

/// The Survey panel's choices: the block shown, the cloud its tools work on,
/// and each tool's settings.
#[derive(Clone, Debug)]
pub struct Survey {
    pub block: &'static str,
    pub cloud: Option<u32>,
    pub denoise: [f64; 3],
    pub classify: [f64; 4],
    pub onto: Option<u32>,
    pub voxel: f64,
    pub scale: bool,
    /// DTM cell and fill, DSM cell, in metres.
    pub dtm: [f64; 2],
    pub dsm: f64,
    /// Contour intervals (minor, major) and the breaklines' angle.
    pub contours: [f64; 2],
    pub degrees: f64,
    /// The grid contours and breaklines are made from: a result and its place in it.
    pub grid: Option<(u32, usize)>,
    /// Engineering: the second surface, a profile's width, sections (every, width),
    /// the volume's level, the streams' threshold, the flood's level and whether
    /// it spreads from the last Point mark.
    pub second: Option<(u32, usize)>,
    pub profile_width: f64,
    pub sections: [f64; 2],
    pub level: f64,
    pub threshold: f64,
    pub flood: f64,
    pub flood_from_mark: bool,
    /// The volume is measured against the second surface, not a level.
    pub volume_surface: bool,
    /// Inspection: what a deviation is measured from ("level", "polygon" or
    /// "grid"), its level and tolerance; a clearance's reach; the height an
    /// encroachment stands above; pavement stations (every, width); a
    /// tunnel's design radius, sections and their thickness.
    pub deviation_from: &'static str,
    pub deviation: [f64; 2],
    pub reach: f64,
    pub above: f64,
    pub pavement: [f64; 2],
    pub tunnel: [f64; 3],
    /// Clearance counts wires and towers in.
    pub clearance_wires: bool,
    /// Extraction: the height things stand above the ground (inventory,
    /// wires), a curb's least and most step, and the fewest points of a plane.
    pub inventory_above: f64,
    pub curbs: [f64; 2],
    pub wires_above: f64,
    pub planes_least: f64,
    /// Tracking: how near a scan must come to the design surface to reach
    /// it, how far a point may move and still be unchanged, and the earlier
    /// scan the cloud worked on is compared with.
    pub progress_tolerance: f64,
    pub change_tolerance: f64,
    pub earlier: Option<u32>,
}

impl Default for Survey {
    fn default() -> Survey {
        Survey { block: "processing", cloud: None, denoise: [8.0, 2.5, 1.0], classify: [1.0, 0.3, 33.0, 0.3], onto: None, voxel: 0.5, scale: true, dtm: [1.0, 10.0], dsm: 1.0, contours: [1.0, 5.0], degrees: 20.0, grid: None, second: None, profile_width: 1.0, sections: [20.0, 40.0], level: 0.0, threshold: 500.0, flood: 0.0, flood_from_mark: false, volume_surface: false, deviation_from: "level", deviation: [0.0, 0.02], reach: 5.0, above: 3.0, pavement: [10.0, 7.0], tunnel: [3.0, 5.0, 0.5], clearance_wires: false, inventory_above: 0.5, curbs: [0.05, 0.35], wires_above: 3.0, planes_least: 500.0, progress_tolerance: 0.05, change_tolerance: 0.1, earlier: None }
    }
}

/// A setting's place, its range, and the step it is rounded to.
fn setting(key: &str) -> Option<(f64, f64)> {
    Some(match key {
        "denoise.k" => (2.0, 64.0),
        "denoise.sigma" => (0.5, 10.0),
        "denoise.radius" => (0.05, 20.0),
        "classify.cell" => (0.1, 20.0),
        "classify.slope" => (0.01, 5.0),
        "classify.window" => (3.0, 500.0),
        "classify.tolerance" => (0.01, 5.0),
        "register.voxel" => (0.01, 100.0),
        "dtm.cell" | "dsm.cell" => (0.05, 100.0),
        "dtm.fill" => (0.0, 1000.0),
        "contours.minor" | "contours.major" => (0.01, 1000.0),
        "breaklines.degrees" => (1.0, 89.0),
        "profile.width" => (0.05, 1000.0),
        "sections.every" | "sections.width" => (0.1, 10_000.0),
        "volume.level" | "flood.level" => (-20_000.0, 20_000.0),
        "drainage.threshold" => (2.0, 1e9),
        "deviation.level" => (-20_000.0, 20_000.0),
        "deviation.tolerance" => (0.0001, 100.0),
        "clearance.reach" => (0.05, 100.0),
        "encroachment.above" => (0.0, 1000.0),
        "pavement.every" => (0.1, 1000.0),
        "pavement.width" => (0.5, 100.0),
        "tunnel.radius" => (0.3, 50.0),
        "tunnel.every" => (0.1, 1000.0),
        "tunnel.slab" => (0.02, 10.0),
        "inventory.above" => (0.0, 100.0),
        "curbs.low" | "curbs.high" => (0.01, 2.0),
        "wires.above" => (0.0, 200.0),
        "planes.least" => (10.0, 1e7),
        "progress.tolerance" => (0.005, 5.0),
        "change.tolerance" => (0.01, 10.0),
        _ => return None,
    })
}

fn number(label: &str, value: f64, key: &'static str) -> Widget {
    labelled(Widget::Number { label: label.to_string(), value, run: with("survey.set", json!({ "key": key }), "value") })
}

/// A tool: its name, what it does, then its settings and buttons.
fn tool(title: &str, about: &str, mut items: Vec<Widget>) -> Widget {
    items.insert(0, text(about, "dim"));
    Widget::Card { title: title.to_string(), testid: "tool", state: String::new(), items }
}

/// A table's rows as label and value pairs (the other columns joined).
fn pairs(columns: &[String], rows: &[Vec<String>]) -> Widget {
    let mut out: Vec<[String; 2]> = Vec::new();
    if columns.len() > 2 {
        out.push([columns.first().cloned().unwrap_or_default(), columns.iter().skip(1).cloned().collect::<Vec<_>>().join("   ")]);
    }
    for r in rows.iter().take(200) {
        out.push([r.first().cloned().unwrap_or_default(), r.iter().skip(1).cloned().collect::<Vec<_>>().join("   ")]);
    }
    Widget::Pairs { rows: out }
}

/// A cell of a CSV file: quoted when it needs to be, and never read as a
/// spreadsheet formula.
fn cell(v: &str) -> String {
    let v = if v.starts_with(['=', '+', '-', '@']) && v.parse::<f64>().is_err() { format!("'{v}") } else { v.to_string() };
    if v.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

impl Session {
    /// The clouds the tools can work on: open, and not a recording's frames.
    fn survey_clouds(&self) -> Vec<(u32, String)> {
        let frames: Vec<u32> = self.recording.as_ref().map(|r| r.open.values().copied().collect()).unwrap_or_default();
        self.scenes().filter(|(id, _)| !frames.contains(id)).map(|(id, s)| (id, s.name.clone())).collect()
    }

    /// The cloud the tools work on: the one chosen while it is open, else the first.
    pub(crate) fn survey_cloud(&self) -> Option<(u32, String)> {
        let clouds = self.survey_clouds();
        self.survey.cloud.and_then(|c| clouds.iter().find(|(id, _)| *id == c).cloned()).or_else(|| clouds.first().cloned())
    }

    pub(crate) fn survey_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "survey.block" => match args.get("block").and_then(Value::as_str).and_then(|b| BLOCKS.iter().find(|(id, _)| *id == b)) {
                Some((block, _)) => {
                    self.survey.block = block;
                    Ok(())
                }
                None => Err("There is no such block.".into()),
            },
            "survey.cloud" | "survey.onto" | "survey.earlier" => (|| {
                let scene = args.get("scene").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or("This needs the \"scene\".")?;
                if !self.survey_clouds().iter().any(|(id, _)| *id == scene) {
                    return Err("There is no such cloud.".to_string());
                }
                match id {
                    "survey.cloud" => self.survey.cloud = Some(scene),
                    "survey.onto" => self.survey.onto = Some(scene),
                    _ => self.survey.earlier = Some(scene),
                }
                Ok(())
            })(),
            "survey.set" => (|| {
                let key = args.get("key").and_then(Value::as_str).ok_or("This needs the setting's \"key\".")?;
                if key == "georef.scale" {
                    self.survey.scale = args.get("value").and_then(Value::as_bool).unwrap_or(!self.survey.scale);
                    return Ok(());
                }
                if key == "flood.from_mark" {
                    self.survey.flood_from_mark = args.get("value").and_then(Value::as_bool).unwrap_or(!self.survey.flood_from_mark);
                    return Ok(());
                }
                if key == "volume.surface" {
                    self.survey.volume_surface = args.get("value").and_then(Value::as_bool).unwrap_or(!self.survey.volume_surface);
                    return Ok(());
                }
                if key == "clearance.wires" {
                    self.survey.clearance_wires = args.get("value").and_then(Value::as_bool).unwrap_or(!self.survey.clearance_wires);
                    return Ok(());
                }
                if key == "deviation.from" {
                    self.survey.deviation_from = match args.get("value").and_then(Value::as_str) {
                        Some("level") => "level",
                        Some("polygon") => "polygon",
                        Some("grid") => "grid",
                        _ => return Err("A deviation is measured from a level, a polygon's plane or a grid.".into()),
                    };
                    return Ok(());
                }
                let (lo, hi) = setting(key).ok_or("There is no such setting.")?;
                let value = args.get("value").and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).filter(|v: &f64| v.is_finite()).ok_or("Type a number.")?;
                let value = value.clamp(lo, hi);
                let s = &mut self.survey;
                match key {
                    "denoise.k" => s.denoise[0] = value.round(),
                    "denoise.sigma" => s.denoise[1] = value,
                    "denoise.radius" => s.denoise[2] = value,
                    "classify.cell" => s.classify[0] = value,
                    "classify.slope" => s.classify[1] = value,
                    "classify.window" => s.classify[2] = value,
                    "classify.tolerance" => s.classify[3] = value,
                    "dtm.cell" => s.dtm[0] = value,
                    "dtm.fill" => s.dtm[1] = value,
                    "dsm.cell" => s.dsm = value,
                    "contours.minor" => s.contours[0] = value,
                    "contours.major" => s.contours[1] = value,
                    "breaklines.degrees" => s.degrees = value,
                    "profile.width" => s.profile_width = value,
                    "sections.every" => s.sections[0] = value,
                    "sections.width" => s.sections[1] = value,
                    "volume.level" => s.level = value,
                    "flood.level" => s.flood = value,
                    "drainage.threshold" => s.threshold = value.round(),
                    "deviation.level" => s.deviation[0] = value,
                    "deviation.tolerance" => s.deviation[1] = value,
                    "clearance.reach" => s.reach = value,
                    "encroachment.above" => s.above = value,
                    "pavement.every" => s.pavement[0] = value,
                    "pavement.width" => s.pavement[1] = value,
                    "tunnel.radius" => s.tunnel[0] = value,
                    "tunnel.every" => s.tunnel[1] = value,
                    "tunnel.slab" => s.tunnel[2] = value,
                    "inventory.above" => s.inventory_above = value,
                    "curbs.low" => s.curbs[0] = value,
                    "curbs.high" => s.curbs[1] = value,
                    "wires.above" => s.wires_above = value,
                    "planes.least" => s.planes_least = value.round(),
                    "progress.tolerance" => s.progress_tolerance = value,
                    "change.tolerance" => s.change_tolerance = value,
                    _ => s.voxel = value,
                }
                Ok(())
            })(),
            "survey.second" => (|| {
                let id = args.get("result").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or("This needs the \"result\".")?;
                let k = args.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize;
                if !self.survey_grids().iter().any(|(r, g, _)| *r == id && *g == k) {
                    return Err("There is no such grid.".to_string());
                }
                self.survey.second = Some((id, k));
                Ok(())
            })(),
            "survey.grid" => (|| {
                let id = args.get("result").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or("This needs the \"result\".")?;
                let k = args.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize;
                if !self.survey_grids().iter().any(|(r, g, _)| *r == id && *g == k) {
                    return Err("There is no such grid.".to_string());
                }
                self.survey.grid = Some((id, k));
                Ok(())
            })(),
            "georef.add_text" => (|| {
                let line = args.get("text").and_then(Value::as_str).unwrap_or("");
                let (name, v) = super::georef::line_of(line, super::georef::Columns::default()).unwrap_or((None, Vec::new()));
                let [x, y, z] = v[..] else {
                    return Err("Type where the mark should be: x, y, z (a name first if you like).".to_string());
                };
                let mut add = json!({ "x": x, "y": y, "z": z });
                if let Some(n) = name {
                    add["name"] = json!(n);
                }
                self.georef_command("georef.add", &add).unwrap_or(Ok(()))
            })(),
            _ => return None,
        };
        if result.is_ok() {
            self.touch("analysis");
        }
        Some(result)
    }

    /// The Survey panel.
    pub(crate) fn survey_panel(&self) -> Vec<Widget> {
        // Six blocks wrap in rows of three: one row would run off a narrow panel.
        let mut out = vec![Widget::Choice {
            label: "Block".into(),
            columns: 3,
            options: BLOCKS.iter().map(|(id, title)| option(title, &format!("Show the {title} tools"), self.survey.block == *id, run("survey.block", json!({ "block": id })))).collect(),
        }];
        let clouds = self.survey_clouds();
        let Some((scene, name)) = self.survey_cloud() else {
            out.push(text("Open a cloud to survey: a file, not a recording's frames.", "warn"));
            return out;
        };
        if clouds.len() > 1 {
            out.push(Widget::Choice { label: "Cloud".into(), columns: 1, options: clouds.iter().map(|(id, n)| option(n, &format!("Work on {n}"), *id == scene, run("survey.cloud", json!({ "scene": id })))).collect() });
        } else {
            out.push(text(format!("Working on {name}."), "dim"));
        }
        let busy = self.analyses_running_on(scene);
        if let Some(title) = &busy {
            out.push(text(format!("{name} is busy with {title}: its tools wait for it."), "warn"));
        }
        if self.survey.block == "terrain" {
            out.extend(self.terrain_tools(scene, &name, busy.is_some()));
            return out;
        }
        if self.survey.block == "engineering" {
            out.extend(self.engineering_tools());
            return out;
        }
        if self.survey.block == "inspection" {
            out.extend(self.inspection_tools(scene, busy.is_some()));
            return out;
        }
        if self.survey.block == "extraction" {
            out.extend(self.extraction_tools(scene, busy.is_some()));
            return out;
        }
        if self.survey.block == "tracking" {
            out.extend(self.tracking_tools(scene, &name, busy.is_some()));
            return out;
        }
        let go = |label: &str, title: &str, job: Job| unless(Widget::Button { label: label.to_string(), title: title.to_string(), pressed: None, disabled: false, primary: true, run: run("analysis.run", json!({ "scene": scene, "job": job })) }, busy.is_some());
        let [k, sigma, radius] = self.survey.denoise;
        let [cell, slope, window, tolerance] = self.survey.classify;
        out.push(tool("Points by class", "Count the cloud's points in each class.", vec![go("Count", "Count the points in each class", Job::Summary)]));
        out.push(tool(
            "Denoise",
            "Points far from their neighbours become low noise (class 7).",
            vec![
                number("Neighbours", k, "denoise.k"),
                number("Spread (σ)", sigma, "denoise.sigma"),
                number("Lone within (m)", radius, "denoise.radius"),
                go("Denoise", "Mark the cloud's noise", Job::Denoise { k: k as usize, sigma, radius }),
                crate::panel::toggle("Hide noise", self.hide_noise, run("view.hide_noise", json!({ "on": !self.hide_noise }))),
            ],
        ));
        out.push(tool(
            "Classify",
            "Ground by a morphological filter, then low, medium and high vegetation by height, and buildings by their flat shapes.",
            vec![
                number("Cell (m)", cell, "classify.cell"),
                number("Slope", slope, "classify.slope"),
                number("Widest window (m)", window, "classify.window"),
                number("Ground within (m)", tolerance, "classify.tolerance"),
                go("Classify", "Classify the cloud's points", Job::Classify { cell, slope, window, tolerance }),
            ],
        ));
        let others: Vec<&(u32, String)> = clouds.iter().filter(|(id, _)| *id != scene).collect();
        let onto = self.survey.onto.filter(|o| others.iter().any(|(id, _)| id == o)).or_else(|| others.first().map(|(id, _)| *id));
        let mut register = Vec::new();
        match onto {
            None => register.push(text("Needs a second cloud of the same place to register onto: open one.", "warn")),
            Some(onto) => {
                register.push(Widget::Choice { label: "Onto".into(), columns: 1, options: others.iter().map(|(id, n)| option(n, &format!("Register onto {n}"), *id == onto, run("survey.onto", json!({ "scene": id })))).collect() });
                register.push(number("Voxel (m)", self.survey.voxel, "register.voxel"));
                let busy_onto = self.analyses_running_on(onto).is_some();
                register.push(unless(
                    Widget::Button { label: "Register".into(), title: format!("Find the move that brings {name} onto the other cloud"), pressed: None, disabled: false, primary: true, run: run("analysis.register", json!({ "moving": scene, "fixed": onto, "voxel": self.survey.voxel })) },
                    busy.is_some() || busy_onto,
                ));
            }
        }
        out.push(tool("Register", &format!("Move {name} onto another cloud of the same place (iterative closest points). Apply the result to move it."), register));
        let mut controls = vec![
            labelled(Widget::Field { label: "Last mark is at".into(), value: String::new(), placeholder: "P1, 512000.000, 4649000.000, 100.000".into(), live: false, run: with("georef.add_text", Value::Null, "text") }),
            action("Open control points (CSV)", "controls", Value::Null, false),
        ];
        if self.measures.iter().all(|m| m.kind != crate::measure::Kind::Point) {
            controls.insert(0, text("Mark each control point in the cloud with the Point tool (I), then type where it should be.", "dim"));
        }
        for c in self.georef.list.iter().take(200) {
            let miss = c.residual.map_or_else(|| if c.source.is_some() { "marked".to_string() } else { "not marked yet".to_string() }, |r| format!("misses {:.1} mm", r[3] * 1000.0));
            let mut items = vec![text(format!("{:.3}, {:.3}, {:.3} — {miss}", c.target[0], c.target[1], c.target[2]), if c.source.is_some() { "plain" } else { "warn" })];
            if c.source.is_none() {
                items.push(button("Pair with last mark", &format!("Pair {} with the last Point mark", c.name), run("georef.pick", json!({ "id": c.id }))));
            }
            items.push(Widget::Check { label: "Use".into(), on: c.on, run: run("georef.toggle", json!({ "id": c.id })) });
            items.push(button("Remove", &format!("Remove {}", c.name), run("georef.remove", json!({ "id": c.id }))));
            controls.push(crate::panel::row(&c.name, items));
        }
        let ready = self.georef.list.iter().filter(|c| c.on && c.source.is_some()).count();
        controls.push(Widget::Check { label: "Scale".into(), on: self.survey.scale, run: run("survey.set", json!({ "key": "georef.scale", "value": !self.survey.scale })) });
        controls.push(unless(
            Widget::Button { label: "Solve".into(), title: format!("Solve the move of {name} from its control points"), pressed: None, disabled: false, primary: true, run: run("georef.solve", json!({ "scene": scene, "scale": self.survey.scale })) },
            ready < 3,
        ));
        if ready < 3 {
            controls.push(text(format!("Needs three marked control points or more ({ready} so far)."), "dim"));
        }
        if !self.georef.list.is_empty() {
            controls.push(button("Remove all", "Remove every control point", run("georef.clear", Value::Null)));
        }
        out.push(tool(
            "Coordinate system",
            "The system the project is in: PRS92 / PTM zones 1 to 5 or WGS 84 / UTM 51N, with EGM2008 or ellipsoidal heights. Set says it; Convert moves the clouds and the drawing into another.",
            self.crs_tool_items(),
        ));
        out.push(tool("Georeference", "Control points marked in the cloud and paired with where they should be, solved as a turn, shift and scale.", controls));
        out.push(tool(
            "Colour from an orthophoto",
            "Each point takes the colour of the image under it; points outside keep theirs. A PNG or JPEG with its world file (.pgw or .jgw), 64 megapixels at most.",
            vec![unless(action("Choose orthophoto", "ortho", Value::Null, true), busy.is_some())],
        ));
        out
    }

    /// Surfaces of heights (DTMs, DSMs) the survey tools work from: result, place, and a name to show.
    fn survey_grids(&self) -> Vec<(u32, usize, String)> {
        self.analyses
            .results
            .iter()
            .rev()
            .flat_map(|r| r.grids.iter().enumerate().filter(|(_, g)| g.grid.is_some() && super::lines::is_height(&g.name)).map(move |(k, g)| (r.id, k, format!("{} of {} (result {})", g.name, r.cloud, r.id))))
            .take(20)
            .collect()
    }

    /// The Terrain block's tools.
    fn terrain_tools(&self, scene: u32, name: &str, busy: bool) -> Vec<Widget> {
        let primary = |label: &str, title: String, r: crate::panel::Run, off: bool| unless(Widget::Button { label: label.to_string(), title, pressed: None, disabled: false, primary: true, run: r }, off);
        let mut out = Vec::new();
        let [cell, fill] = self.survey.dtm;
        let classed = self.scene(scene).is_some_and(|s| s.tree.attrs.contains(crate::cloud::Attrs::CLASS));
        let drawn = self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some(super::terrain::BREAKLINE)).count();
        let mut dtm = vec![number("Cell (m)", cell, "dtm.cell"), number("Fill gaps up to (m)", fill, "dtm.fill")];
        if !classed {
            dtm.push(text(format!("Needs ground points: classify {name} first (Processing)."), "warn"));
        }
        dtm.push(text(
            match drawn {
                0 => "No breaklines drawn: draw one to hold the ground's edges.".to_string(),
                1 => "1 drawn breakline will be burned in.".to_string(),
                n => format!("{n} drawn breaklines will be burned in."),
            },
            "dim",
        ));
        dtm.push(primary("Make DTM", format!("Make a DTM of {name} from its ground points"), run("analysis.dtm", json!({ "scene": scene, "cell": cell, "fill": fill })), busy || !classed));
        dtm.push(button("Draw a breakline", "Draw a line with the Breakline label", run("survey.breakline", Value::Null)));
        out.push(tool("DTM", "The bare ground: each cell the mean height of its ground points at its middle, drawn breaklines burned in, gaps filled so far.", dtm));
        out.push(tool(
            "DSM",
            "The tops: the highest point in each cell, noise left out.",
            vec![number("Cell (m)", self.survey.dsm, "dsm.cell"), primary("Make DSM", format!("Make a DSM of {name}"), run("analysis.run", json!({ "scene": scene, "job": { "kind": "dsm", "cell": self.survey.dsm } })), busy)],
        ));
        let grids = self.survey_grids();
        let chosen = self.survey.grid.filter(|(r, k)| grids.iter().any(|(gr, gk, _)| gr == r && gk == k)).or_else(|| grids.first().map(|(r, k, _)| (*r, *k)));
        let pick = |grids: &[(u32, usize, String)]| Widget::Choice {
            label: "From".into(),
            columns: 1,
            options: grids.iter().map(|(r, k, label)| option(label, &format!("Use {label}"), chosen == Some((*r, *k)), run("survey.grid", json!({ "result": r, "grid": k })))).collect(),
        };
        let [minor, major] = self.survey.contours;
        let mut contours = Vec::new();
        let mut edges = Vec::new();
        match chosen {
            None => {
                contours.push(text("Needs a DTM: make one above.", "warn"));
                edges.push(text("Needs a DTM: make one above.", "warn"));
            }
            Some((r, k)) => {
                contours.push(pick(&grids));
                contours.push(number("Every (m)", minor, "contours.minor"));
                contours.push(number("Major every (m)", major, "contours.major"));
                contours.push(primary("Make contours", "Make contour lines from the chosen grid".into(), run("analysis.contours", json!({ "result": r, "grid": k, "minor": minor, "major": major })), false));
                edges.push(pick(&grids));
                edges.push(number("Turn of slope (°)", self.survey.degrees, "breaklines.degrees"));
                edges.push(primary("Trace breaklines", "Trace breaklines where the chosen grid's slope turns sharply".into(), run("analysis.breaklines", json!({ "result": r, "grid": k, "degrees": self.survey.degrees })), false));
            }
        }
        out.push(tool("Contours", "Lines of equal height, labelled with their elevation; every so many a major one.", contours));
        out.push(tool("Breaklines", "Lines where the ground's slope turns sharply: ridges, kerbs, the tops and toes of banks.", edges));
        out
    }

    /// The Engineering block's tools: each works from the chosen grid and
    /// says what else it needs (a line, polygons, a second surface).
    fn engineering_tools(&self) -> Vec<Widget> {
        let primary = |label: &str, title: &str, r: crate::panel::Run| Widget::Button { label: label.to_string(), title: title.to_string(), pressed: None, disabled: false, primary: true, run: r };
        let mut out = Vec::new();
        let grids = self.survey_grids();
        let chosen = self.survey.grid.filter(|(r, k)| grids.iter().any(|(gr, gk, _)| gr == r && gk == k)).or_else(|| grids.first().map(|(r, k, _)| (*r, *k)));
        let Some((r, k)) = chosen else {
            out.push(text("Needs a DTM: make one in the Terrain block.", "warn"));
            return out;
        };
        out.push(Widget::Choice { label: "From".into(), columns: 1, options: grids.iter().map(|(gr, gk, label)| option(label, &format!("Use {label}"), chosen == Some((*gr, *gk)), run("survey.grid", json!({ "result": gr, "grid": gk })))).collect() });
        let line = self.chosen_line(&Value::Null).ok();
        let polygons = self.chosen_polygons(&Value::Null).ok();
        let need_line = || text("Select a line (draw one with the line tool).", "warn");
        let need_polygon = || text("Select a polygon, or several (draw them with the polygon tool).", "warn");
        let mut profile = vec![number("Points within (m)", self.survey.profile_width, "profile.width")];
        match &line {
            Some((name, _)) => profile.push(primary("Make profile", &format!("Make a profile along {name}"), run("analysis.profile", json!({ "result": r, "grid": k, "width": self.survey.profile_width })))),
            None => profile.push(need_line()),
        }
        out.push(tool("Profile", "Height along the selected line, with the cloud's points near it.", profile));
        let [every, width] = self.survey.sections;
        let mut sections = vec![number("Every (m)", every, "sections.every"), number("Width (m)", width, "sections.width")];
        match &line {
            Some((name, _)) => sections.push(primary("Make sections", &format!("Make cross-sections across {name}"), run("analysis.sections", json!({ "result": r, "grid": k, "every": every, "width": width })))),
            None => sections.push(need_line()),
        }
        out.push(tool("Sections", "Cross-sections across the selected line, every so far.", sections));
        let others: Vec<&(u32, usize, String)> = grids.iter().filter(|(gr, gk, _)| (*gr, *gk) != (r, k)).collect();
        let second = self.survey.second.filter(|s| others.iter().any(|(gr, gk, _)| (*gr, *gk) == *s)).or_else(|| others.first().map(|(gr, gk, _)| (*gr, *gk)));
        let against_surface = self.survey.volume_surface;
        let mut volume = vec![Widget::Choice {
            label: "Against".into(),
            columns: 2,
            options: vec![
                option("A level", "Measure against a level", !against_surface, run("survey.set", json!({ "key": "volume.surface", "value": false }))),
                option("Another surface", "Measure against the second surface (chosen under Cut/fill)", against_surface, run("survey.set", json!({ "key": "volume.surface", "value": true }))),
            ],
        }];
        if !against_surface {
            volume.push(number("Level (m)", self.survey.level, "volume.level"));
        }
        let mut piles = Vec::new();
        match &polygons {
            Some(list) if against_surface => {
                match second {
                    Some((r2, k2)) => {
                        let label = others.iter().find(|(gr, gk, _)| (*gr, *gk) == (r2, k2)).map_or(String::new(), |(_, _, l)| l.clone());
                        volume.push(primary("Measure volume", &format!("Measure the volume within {} polygon(s) against {label}", list.len()), run("analysis.volume", json!({ "result": r, "grid": k, "against": { "result": r2, "grid": k2 } }))));
                    }
                    None => volume.push(text("Needs a second surface: make another DTM or DSM.", "warn")),
                }
                piles.push(primary("Measure stockpiles", &format!("Measure {} stockpile(s) above their edges", list.len()), run("analysis.stockpiles", json!({ "result": r, "grid": k }))));
            }
            Some(list) => {
                volume.push(primary("Measure volume", &format!("Measure the volume within {} polygon(s) against the level", list.len()), run("analysis.volume", json!({ "result": r, "grid": k, "level": self.survey.level }))));
                piles.push(primary("Measure stockpiles", &format!("Measure {} stockpile(s) above their edges", list.len()), run("analysis.stockpiles", json!({ "result": r, "grid": k }))));
            }
            None => {
                volume.push(need_polygon());
                piles.push(need_polygon());
            }
        }
        out.push(tool("Volume", "Cut and fill within the selected polygons against a level.", volume));
        out.push(tool("Stockpiles", "Each selected polygon's pile, above a base fitted to its edge.", piles));
        let mut cut = Vec::new();
        match second {
            None => cut.push(text("Needs a second surface: make another DTM or DSM.", "warn")),
            Some((r2, k2)) => {
                cut.push(Widget::Choice { label: "Against".into(), columns: 1, options: others.iter().map(|(gr, gk, label)| option(label, &format!("Against {label}"), (*gr, *gk) == (r2, k2), run("survey.second", json!({ "result": gr, "grid": gk })))).collect() });
                cut.push(primary("Compare surfaces", "The chosen surface against the second, cell by cell", run("analysis.cutfill", json!({ "a": { "result": r, "grid": k }, "b": { "result": r2, "grid": k2 } }))));
            }
        }
        out.push(tool("Cut/fill", "One surface against another, cell by cell, with the volumes between them.", cut));
        out.push(tool("Slope", "Slope (degrees) and aspect (the way the ground faces) as grids.", vec![primary("Make slope and aspect", "Make slope and aspect grids", run("analysis.slope", json!({ "result": r, "grid": k })))]));
        out.push(tool(
            "Drainage",
            "Sinks filled, water followed downhill; streams where enough gathers.",
            vec![number("Stream from (cells)", self.survey.threshold, "drainage.threshold"), primary("Trace streams", "Trace where water flows and gathers", run("analysis.drainage", json!({ "result": r, "grid": k, "threshold": self.survey.threshold })))],
        ));
        let mut flood = vec![number("Water level (m)", self.survey.flood, "flood.level"), Widget::Check { label: "From the last Point mark".into(), on: self.survey.flood_from_mark, run: run("survey.set", json!({ "key": "flood.from_mark", "value": !self.survey.flood_from_mark })) }];
        let mut args = json!({ "result": r, "grid": k, "level": self.survey.flood });
        if self.survey.flood_from_mark {
            args["from"] = json!("mark");
        }
        flood.push(primary("Flood", "Flood the ground to the water level", run("analysis.flood", args)));
        out.push(tool("Flood", "The ground under a water level: its area and volume.", flood));
        out
    }

    /// The Extraction block's tools: each finds things in a zone or on a
    /// DTM and draws them, and says what it needs.
    fn extraction_tools(&self, scene: u32, busy: bool) -> Vec<Widget> {
        let primary = |label: &str, title: &str, r: crate::panel::Run| unless(Widget::Button { label: label.to_string(), title: title.to_string(), pressed: None, disabled: false, primary: true, run: r }, busy);
        let mut out = Vec::new();
        let dtm = self.survey_dtm(scene);
        let zone = self.chosen_polygons(&Value::Null).ok().and_then(|p| p.into_iter().next()).map(|(name, _)| name);
        let need_zone = || text("Select a polygon round where to look (draw one with the polygon tool).", "warn");
        let with_ground = |mut args: Value| {
            if let Some((r, k)) = dtm {
                args["ground"] = json!({ "result": r, "grid": k });
            }
            args
        };
        let mut things = vec![number("Above the ground (m)", self.survey.inventory_above, "inventory.above")];
        match &zone {
            Some(name) => things.push(primary("Find poles, signs and trees", &format!("Find poles, signs and trees in {name}"), run("analysis.inventory", with_ground(json!({ "scene": scene, "above": self.survey.inventory_above }))))),
            None => things.push(need_zone()),
        }
        out.push(tool("Inventory", "What stands in a zone, told apart by its shape: poles, signs, trees (else objects), drawn as boxes with height and width.", things));
        let [low, high] = self.survey.curbs;
        let mut curbs = vec![number("Least step (m)", low, "curbs.low"), number("Most step (m)", high, "curbs.high")];
        match dtm {
            Some((r, k)) => curbs.push(primary("Trace curbs", "Trace curbs where the DTM steps", run("analysis.curbs", json!({ "result": r, "grid": k, "low": low, "high": high })))),
            None => curbs.push(text("Needs a DTM of 10 cm cells or finer: make one in the Terrain block.", "warn")),
        }
        out.push(tool("Curbs", "Where the ground steps by a kerb's height with level ground either side, traced as Curb lines (a DTM of 10 cm cells finds them).", curbs));
        let mut wires = vec![number("Above the ground (m)", self.survey.wires_above, "wires.above")];
        match &zone {
            Some(name) => wires.push(primary("Find wires", &format!("Find wires hanging in {name}"), run("analysis.wires", with_ground(json!({ "scene": scene, "above": self.survey.wires_above }))))),
            None => wires.push(need_zone()),
        }
        out.push(tool("Powerlines", "Long thin clusters high above the ground, fitted as catenaries between their poles: span, sag and lowest height.", wires));
        let mut planes = vec![number("Fewest points a plane", self.survey.planes_least, "planes.least")];
        match &zone {
            Some(name) => planes.push(primary("Find walls, floors and roofs", &format!("Find the planes of the building in {name}"), run("analysis.planes", json!({ "scene": scene, "least": self.survey.planes_least as u64 })))),
            None => planes.push(need_zone()),
        }
        planes.push(action("Save OBJ", "save-obj", Value::Null, false));
        out.push(tool("Planes", "Walls, floors and roofs of a building, outlined on their planes as polygons; the drawing's polygons save as OBJ (and DXF).", planes));
        out
    }

    /// The Tracking block's tools: progress against a design surface, change
    /// against an earlier scan, and the project's report; each says what it needs.
    fn tracking_tools(&self, scene: u32, name: &str, busy: bool) -> Vec<Widget> {
        let primary = |label: &str, title: &str, r: crate::panel::Run, off: bool| unless(Widget::Button { label: label.to_string(), title: title.to_string(), pressed: None, disabled: false, primary: true, run: r }, off);
        let mut out = Vec::new();
        // Progress: the share of a design surface the scan reaches, zone by zone.
        let grids = self.survey_grids();
        let chosen = self.survey.grid.filter(|(r, k)| grids.iter().any(|(gr, gk, _)| gr == r && gk == k)).or_else(|| grids.first().map(|(r, k, _)| (*r, *k)));
        let zones = self.chosen_polygons(&Value::Null).map(|p| p.len()).unwrap_or(0);
        let tolerance = self.survey.progress_tolerance;
        let mut progress = Vec::new();
        if !grids.is_empty() {
            progress.push(Widget::Choice { label: "Design surface".into(), columns: 1, options: grids.iter().map(|(gr, gk, label)| option(label, &format!("Measure against {label}"), chosen == Some((*gr, *gk)), run("survey.grid", json!({ "result": gr, "grid": gk })))).collect() });
        }
        progress.push(number("Within (m)", tolerance, "progress.tolerance"));
        if chosen.is_none() {
            progress.push(text("Needs a design surface: a DTM or DSM (make one in the Terrain block, or of an earlier scan).", "warn"));
        }
        if zones == 0 {
            progress.push(text("Select the zones to measure: polygons drawn round them (up to 100).", "warn"));
        }
        if let (Some((r, k)), true) = (chosen, zones > 0) {
            progress.push(primary("Measure progress", &format!("Measure how much of the surface {name} reaches in the {zones} selected zone(s)"), run("analysis.progress", json!({ "scene": scene, "result": r, "grid": k, "tolerance": tolerance })), busy));
        }
        out.push(tool("Progress", "Zone by zone, the share of the design surface's cells the scan reaches within the tolerance, and its mean height over the design there.", progress));
        // Change: an earlier scan against this one.
        let others: Vec<(u32, String)> = self.survey_clouds().into_iter().filter(|(id, _)| *id != scene).collect();
        let mut change = Vec::new();
        match self.survey.earlier.filter(|e| others.iter().any(|(id, _)| id == e)).or_else(|| others.first().map(|(id, _)| *id)) {
            None => {
                change.push(number("Within (m)", self.survey.change_tolerance, "change.tolerance"));
                change.push(text(format!("Open an earlier scan of the same place: {name} is compared with it."), "warn"));
            }
            Some(earlier) => {
                change.push(Widget::Choice { label: "Earlier scan".into(), columns: 1, options: others.iter().map(|(id, n)| option(n, &format!("Compare {name} with {n}"), *id == earlier, run("survey.earlier", json!({ "scene": id })))).collect() });
                change.push(number("Within (m)", self.survey.change_tolerance, "change.tolerance"));
                let off = busy || self.analyses_running_on(earlier).is_some();
                change.push(primary("Detect change", &format!("What {name} added and removed since the earlier scan"), run("analysis.change_detect", json!({ "a": earlier, "b": scene, "tolerance": self.survey.change_tolerance })), off));
            }
        }
        out.push(tool("Change detection", "Each point unchanged, added or removed where the other scan covered the place, clusters of change drawn as Added and Removed boxes, and the points coloured by change.", change));
        out.push(tool("Report", "The project on one printable page: its clouds, every result with its tables and charts, and the view as it is now; print it or save it as PDF.", vec![action("Make the report", "report", Value::Null, false)]));
        out
    }

    /// The DTM a ground is taken from: the chosen surface when it is a DTM,
    /// else the newest DTM of the cloud worked on, else the newest DTM.
    fn survey_dtm(&self, scene: u32) -> Option<(u32, usize)> {
        let is_dtm = |r: u32, k: usize| self.analyses.results.iter().find(|x| x.id == r).and_then(|x| x.grids.get(k)).is_some_and(|g| g.name == "DTM" && g.grid.is_some());
        if let Some((r, k)) = self.survey.grid.filter(|(r, k)| is_dtm(*r, *k)) {
            return Some((r, k));
        }
        let newest = |own: bool| self.analyses.results.iter().rev().filter(|r| !own || r.scene == scene).find_map(|r| r.grids.iter().position(|g| g.name == "DTM" && g.grid.is_some()).map(|k| (r.id, k)));
        newest(true).or_else(|| newest(false))
    }

    /// The Inspection block's tools: each measures the cloud, a drawn object
    /// or a surface, and says what it needs.
    fn inspection_tools(&self, scene: u32, busy: bool) -> Vec<Widget> {
        let primary = |label: &str, title: &str, r: crate::panel::Run| unless(Widget::Button { label: label.to_string(), title: title.to_string(), pressed: None, disabled: false, primary: true, run: r }, busy);
        let mut out = Vec::new();
        let grids = self.survey_grids();
        let chosen = self.survey.grid.filter(|(r, k)| grids.iter().any(|(gr, gk, _)| gr == r && gk == k)).or_else(|| grids.first().map(|(r, k, _)| (*r, *k)));
        if !grids.is_empty() {
            out.push(Widget::Choice { label: "Surface".into(), columns: 1, options: grids.iter().map(|(gr, gk, label)| option(label, &format!("Use {label}"), chosen == Some((*gr, *gk)), run("survey.grid", json!({ "result": gr, "grid": gk })))).collect() });
        }
        // The ground is a DTM: the one chosen, else the newest of this cloud, else the newest.
        let dtm = self.survey_dtm(scene);
        let ground = dtm.map(|(r, k)| json!({ "result": r, "grid": k }));
        let line = self.chosen_line(&Value::Null).ok();
        let polygon = self.chosen_polygons(&Value::Null).ok().and_then(|p| p.into_iter().next());
        let boxed = self.chosen_box(&Value::Null).ok();
        let need_line = || text("Select a line (draw one with the line tool).", "warn");
        let need_polygon = || text("Select a polygon (draw one with the polygon tool).", "warn");
        let need_grid = || text("Needs a DTM: make one in the Terrain block.", "warn");
        // Deviation.
        let from = self.survey.deviation_from;
        let [level, tolerance] = self.survey.deviation;
        let mut deviation = vec![Widget::Choice {
            label: "From".into(),
            columns: 1,
            options: [("level", "A level"), ("polygon", "A plane fitted in the selected polygon"), ("grid", "The surface chosen above")].iter().map(|(id, label)| option(label, &format!("Measure from {}", label.to_lowercase()), from == *id, run("survey.set", json!({ "key": "deviation.from", "value": id })))).collect(),
        }];
        if from == "level" {
            deviation.push(number("Level (m)", level, "deviation.level"));
        }
        deviation.push(number("Tolerance (m)", tolerance, "deviation.tolerance"));
        let args = match from {
            "polygon" => polygon.as_ref().map(|_| json!({ "scene": scene, "polygon": true, "tolerance": tolerance })),
            "grid" => chosen.map(|(r, k)| json!({ "scene": scene, "result": r, "grid": k, "tolerance": tolerance })),
            _ => Some(json!({ "scene": scene, "level": level, "tolerance": tolerance })),
        };
        match (args, from) {
            (Some(a), _) => deviation.push(primary("Measure deviation", "Measure each point's deviation, shown in colour with its histogram", run("analysis.deviation", a))),
            (None, "polygon") => deviation.push(need_polygon()),
            (None, _) => deviation.push(need_grid()),
        }
        out.push(tool("Deviation", "Each point's distance from what was meant, within a tolerance: shown in colour, with figures and a histogram.", deviation));
        // Change between surfaces.
        let others: Vec<&(u32, usize, String)> = grids.iter().filter(|(gr, gk, _)| Some((*gr, *gk)) != chosen).collect();
        let earlier = self.survey.second.filter(|s| others.iter().any(|(gr, gk, _)| (*gr, *gk) == *s)).or_else(|| others.first().map(|(gr, gk, _)| (*gr, *gk)));
        let mut change = Vec::new();
        match (chosen, earlier) {
            (None, _) => change.push(need_grid()),
            (Some(_), None) => change.push(text("Needs two surfaces of the same place, then and now: make another DTM.", "warn")),
            (Some((r, k)), Some((r2, k2))) => {
                change.push(Widget::Choice { label: "Then".into(), columns: 1, options: others.iter().map(|(gr, gk, label)| option(label, &format!("Compare with {label}"), (*gr, *gk) == (r2, k2), run("survey.second", json!({ "result": gr, "grid": gk })))).collect() });
                let (then, now) = (json!({ "result": r2, "grid": k2 }), json!({ "result": r, "grid": k }));
                if self.measures.iter().any(|m| m.kind == crate::measure::Kind::Point) {
                    change.push(primary("Compare at marks", "Read both surfaces at every Point mark", run("analysis.change", json!({ "a": then, "b": now }))));
                } else {
                    change.push(text("Mark places with the Point tool to compare them there.", "warn"));
                }
                change.push(primary("Change per cell", "The surface now minus then, cell by cell", run("analysis.cutfill", json!({ "a": now, "b": then }))));
            }
        }
        if chosen.is_none() {
            change.push(text("Mark places with the Point tool to compare them there.", "dim"));
        }
        out.push(tool("Change", "Settlement and heave: the surface now against then, at marked places and cell by cell.", change));
        // Verticality and flatness.
        let vertical = match &boxed {
            Some((name, ..)) => vec![primary("Measure verticality", &format!("Measure the lean of the column in {name}"), run("analysis.verticality", json!({ "scene": scene })))],
            None => vec![text("Select a box drawn round the column (the box tool).", "warn")],
        };
        out.push(tool("Verticality", "A column's lean in a box: its tilt, which way, and its top's offset.", vertical));
        let flat = match &polygon {
            Some((name, _)) => vec![primary("Measure flatness", &format!("Measure the floor in {name}"), run("analysis.flatness", json!({ "scene": scene })))],
            None => vec![need_polygon()],
        };
        out.push(tool("Flatness", "A floor's plane, its deviations and its F-numbers (FF, FL).", flat));
        // Clearance and encroachment.
        let mut clear = vec![number("Reach (m)", self.survey.reach, "clearance.reach"), Widget::Check { label: "Count wires and towers".into(), on: self.survey.clearance_wires, run: run("survey.set", json!({ "key": "clearance.wires", "value": !self.survey.clearance_wires })) }];
        match &line {
            Some((name, _)) => {
                let mut a = json!({ "scene": scene, "reach": self.survey.reach });
                if let Some(g) = &ground {
                    a["ground"] = g.clone();
                }
                if self.survey.clearance_wires {
                    a["wires"] = json!(true);
                }
                clear.push(primary("Measure clearance", &format!("Find the nearest points to {name}"), run("analysis.clearance", a)));
            }
            None => clear.push(need_line()),
        }
        out.push(tool("Clearance", "The nearest points to a drawn line, and its height above the surface chosen above.", clear));
        let mut zone = vec![number("Above the ground (m)", self.survey.above, "encroachment.above")];
        match &polygon {
            Some((name, _)) => {
                let mut a = json!({ "scene": scene, "above": self.survey.above });
                if let Some(g) = &ground {
                    a["ground"] = g.clone();
                }
                zone.push(primary("Find encroachments", &format!("Find what stands too high in {name}"), run("analysis.encroachment", a)));
            }
            None => zone.push(need_polygon()),
        }
        out.push(tool("Encroachment", "What stands too high inside a zone, drawn as labelled boxes.", zone));
        // Pavement and overbreak.
        let [every, width] = self.survey.pavement;
        let mut road = vec![number("Every (m)", every, "pavement.every"), number("Width (m)", width, "pavement.width")];
        match (&line, dtm) {
            (Some((name, _)), Some((r, k))) => road.push(primary("Measure pavement", &format!("Measure the road along {name}"), run("analysis.pavement", json!({ "result": r, "grid": k, "every": every, "width": width })))),
            (None, _) => road.push(need_line()),
            (_, None) => road.push(need_grid()),
        }
        out.push(tool("Pavement", "A road's fall either side, ruts under a 1.8 m straightedge, and how its slope changes along it.", road));
        let [radius, along, slab] = self.survey.tunnel;
        let mut tunnel = vec![number("Design radius (m)", radius, "tunnel.radius"), number("Every (m)", along, "tunnel.every"), number("Thickness (m)", slab, "tunnel.slab")];
        match &line {
            Some((name, _)) => tunnel.push(primary("Measure overbreak", &format!("Measure the tunnel along {name}"), run("analysis.overbreak", json!({ "scene": scene, "radius": radius, "every": along, "slab": slab })))),
            None => tunnel.push(need_line()),
        }
        out.push(tool("Overbreak", "A tunnel's scan against its design radius along its axis, section by section.", tunnel));
        out
    }

    /// The title of the analysis running on a cloud, if one is.
    fn analyses_running_on(&self, scene: u32) -> Option<String> {
        self.analyses.running_on(scene).map(str::to_string)
    }

    /// The Results panel: analyses running, then results, newest first.
    pub(crate) fn results_panel(&self) -> Vec<Widget> {
        let mut out = Vec::new();
        for (scene, title, value) in self.analyses.running_list() {
            let cloud = self.scene(scene).map_or_else(|| "a closed cloud".to_string(), |s| s.name.clone());
            out.push(text(format!("{title} on {cloud}: {:.0}%", value * 100.0), "dim"));
            out.push(Widget::Progress { label: format!("{title} on {cloud}"), value: f64::from(value) });
        }
        if self.analyses.results.is_empty() && out.is_empty() {
            out.push(text("Results of the Survey tools show here.", "dim"));
            return out;
        }
        for r in self.analyses.results.iter().rev().take(50) {
            let mut items = vec![text(r.message.clone(), if r.failed { "bad" } else { "plain" })];
            for t in &r.tables {
                items.push(heading(&t.title));
                items.push(pairs(&t.columns, &t.rows));
            }
            for (k, g) in r.grids.iter().enumerate() {
                let size = format!("{} × {} cells of {} m", g.cols, g.rows, g.cell);
                match &g.grid {
                    Some(grid) => {
                        let st = g.stats;
                        let _ = grid;
                        let unit = super::lines::unit_of(&g.name);
                        let span = if st.cells > 0 { format!(", {:.2} to {:.2} {unit}", st.min, st.max) } else { ", no cell known".to_string() };
                        let shown = self.analyses.shown() == Some((r.id, k));
                        let toggle = if shown { button("Hide", &format!("Hide {} in the view", g.name), run("analysis.hide", Value::Null)) } else { button("Show", &format!("Show {} in the view", g.name), run("analysis.show", json!({ "result": r.id, "grid": k }))) };
                        items.push(text(format!("{}: {size}{span}", g.name), "dim"));
                        items.push(group("", vec![toggle, action("Save grid", "grid-ascii", json!({ "result": r.id, "grid": k }), false)]));
                        if shown {
                            // The legend: the ramp from the lowest to the highest.
                            let stops = crate::ramp::find(&self.ramp, &self.ramps).map(|r| r.stops().to_vec()).unwrap_or_default();
                            items.push(Widget::Gradient { stops });
                            let words = if super::lines::is_height(&g.name) {
                                format!("Coloured by height: {:.2} m to {:.2} m. The ramp is chosen in the Look panel.", st.min, st.max)
                            } else {
                                let under = r.source.map(|(sr, sk)| self.grid_label(&json!({ "result": sr, "grid": sk }))).unwrap_or_else(|| "its DTM".into());
                                format!("Coloured by {}: {:.2} to {:.2} {unit}, drawn on {under}. The ramp is chosen in the Look panel.", g.name, st.min, st.max)
                            };
                            items.push(text(words, "dim"));
                        }
                    }
                    None if self.refilling(r.id) => items.push(text(format!("{}: {size}: being made again.", g.name), "dim")),
                    None if matches!(r.job, Job::Dtm { .. } | Job::Dsm { .. }) => items.push(text(format!("{}: {size}: too large to keep in the project file; made again when {} opens.", g.name, r.cloud), "warn")),
                    None => items.push(text(format!("{}: {size}: too large to keep in the project file; make it again from its DTM.", g.name), "warn")),
                }
            }
            for c in r.charts.iter().take(3) {
                if c.line.len() >= 2 {
                    // Rows for its table: about sixty points along it, and its last.
                    let n = c.line.len();
                    let mut marks: Vec<usize> = (0..n).step_by(n.div_ceil(60).max(1)).collect();
                    if marks.last() != Some(&(n - 1)) {
                        marks.push(n - 1);
                    }
                    let unit = |label: &str| if label == "Points" { "points" } else { "m" };
                    items.push(Widget::Plot { label: c.title.clone(), series: c.line.clone(), marks, x_label: c.x.clone(), y_label: c.y.clone(), x_unit: unit(&c.x), y_unit: unit(&c.y), decimals: 2, dots: c.dots.clone(), breaks: c.breaks.clone() });
                }
            }
            if r.charts.len() > 3 {
                items.push(text(format!("{} more charts are in the result's CSV.", r.charts.len() - 3), "dim"));
            }
            let mut buttons = Vec::new();
            if let (Some(_), Job::Deviation { tolerance, .. }, false) = (&r.reference, &r.job, r.failed) {
                let shown = self.color_mode() == crate::color::Mode::Deviation && self.deviation_shown().is_some_and(|(id, ..)| id == r.id);
                if shown {
                    items.push(text(format!("Shown in colour: blue below -{tolerance:.3} m, grey within, red above +{tolerance:.3} m; darker grey where unknown."), "dim"));
                } else {
                    buttons.push(button("Show in colour", "Colour the points by this deviation", run("analysis.deviation_show", json!({ "result": r.id }))));
                }
            }
            if r.held.is_none() && !r.failed && !r.stale && matches!(r.job, Job::ChangeDetect { .. }) {
                items.push(text("Its colours were let go (the two newest changes keep theirs, and none survive closing the project): detect it again to see them.", "dim"));
            }
            if r.held.is_some() && !r.failed {
                if self.color_mode() == crate::color::Mode::Change && self.change_shown().is_some_and(|(id, _)| id == r.id) {
                    items.push(text("Shown in colour: green added, red removed, grey unchanged; dark grey where the other scan did not reach.", "dim"));
                } else {
                    buttons.push(button("Show in colour", "Colour the points by this change", run("analysis.change_show", json!({ "result": r.id }))));
                }
            }
            if r.stale && r.transform.is_none() {
                items.push(text(format!("Measured before {} moved: its figures no longer hold; measure again.", r.measured_on()), "warn"));
            }
            if r.transform.is_some() && !r.failed {
                buttons.push(unless(button(if r.applied { "Applied" } else { "Apply" }, &format!("Move {} by this result", r.cloud), run("analysis.apply", json!({ "result": r.id }))), r.applied || r.stale || self.scene(r.scene).is_none()));
                if r.stale {
                    items.push(text(format!("Found before {} last moved: no longer fits.", r.cloud), "warn"));
                }
            }
            let newest = self.analyses.results.iter().filter(|o| o.scene == r.scene && o.undo.is_some()).map(|o| o.id).max();
            if r.undo.is_some() && newest == Some(r.id) {
                buttons.push(button("Undo", &format!("Put back what {} changed", r.title), run("analysis.undo", json!({ "result": r.id }))));
            }
            if !r.tables.is_empty() || !r.charts.is_empty() {
                buttons.push(action("Save CSV", "result-csv", json!({ "result": r.id }), false));
            }
            buttons.push(button("Remove", "Remove this result from the list", run("analysis.remove", json!({ "result": r.id }))));
            items.push(group("", buttons));
            out.push(Widget::Card { title: format!("{} — {}", r.title, r.cloud), testid: "result", state: if r.failed { "bad".into() } else { String::new() }, items });
        }
        out
    }

    /// A result's tables as CSV text, one after another.
    pub fn result_csv(&self, id: u32) -> Option<String> {
        let r = self.analyses.results.iter().find(|r| r.id == id)?;
        let mut out = String::new();
        for t in &r.tables {
            out.push_str(&cell(&t.title));
            out.push('\n');
            out.push_str(&t.columns.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
            out.push('\n');
            for row in &t.rows {
                out.push_str(&row.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
                out.push('\n');
            }
            out.push('\n');
        }
        for c in &r.charts {
            out.push_str(&cell(&c.title));
            out.push('\n');
            out.push_str(&format!("{},{}\n", cell(&format!("{} (m)", c.x)), cell(&format!("{} (m)", c.y))));
            for p in &c.line {
                out.push_str(&format!("{},{}\n", p[0], p[1]));
            }
            if !c.dots.is_empty() {
                out.push_str(&cell(&format!("{}: points of the cloud", c.title)));
                out.push('\n');
                for p in &c.dots {
                    out.push_str(&format!("{},{}\n", p[0], p[1]));
                }
            }
            out.push('\n');
        }
        Some(out)
    }
}
