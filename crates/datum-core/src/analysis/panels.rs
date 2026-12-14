//! The Survey panel — the civil blocks' tools with their settings, each
//! saying what it needs when that is missing — and the Results panel, which
//! lists what the analyses gave with their tables and actions.

use super::Job;
use crate::panel::{action, button, group, heading, labelled, option, run, text, unless, with, Widget};
use crate::session::Session;
use serde_json::{json, Value};

/// The blocks of spec section 10 that are built, in their order.
const BLOCKS: [(&str, &str); 1] = [("processing", "Processing")];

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
}

impl Default for Survey {
    fn default() -> Survey {
        Survey { block: "processing", cloud: None, denoise: [8.0, 2.5, 1.0], classify: [1.0, 0.3, 33.0, 0.3], onto: None, voxel: 0.5, scale: true }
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
            "survey.cloud" | "survey.onto" => (|| {
                let scene = args.get("scene").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or("This needs the \"scene\".")?;
                if !self.survey_clouds().iter().any(|(id, _)| *id == scene) {
                    return Err("There is no such cloud.".to_string());
                }
                if id == "survey.cloud" {
                    self.survey.cloud = Some(scene);
                } else {
                    self.survey.onto = Some(scene);
                }
                Ok(())
            })(),
            "survey.set" => (|| {
                let key = args.get("key").and_then(Value::as_str).ok_or("This needs the setting's \"key\".")?;
                if key == "georef.scale" {
                    self.survey.scale = args.get("value").and_then(Value::as_bool).unwrap_or(!self.survey.scale);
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
                    _ => s.voxel = value,
                }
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
        let mut out = vec![Widget::Choice {
            label: "Block".into(),
            columns: 0,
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
        out.push(tool("Georeference", "Control points marked in the cloud and paired with where they should be, solved as a turn, shift and scale.", controls));
        out.push(tool(
            "Colour from an orthophoto",
            "Each point takes the colour of the image under it; points outside keep theirs. A PNG or JPEG with its world file (.pgw or .jgw), 64 megapixels at most.",
            vec![unless(action("Choose orthophoto", "ortho", Value::Null, true), busy.is_some())],
        ));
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
                        let st = grid.stats();
                        let span = if st.cells > 0 { format!(", {:.2} to {:.2} m", st.min, st.max) } else { ", no cell known".to_string() };
                        let shown = self.analyses.shown() == Some((r.id, k));
                        let toggle = if shown { button("Hide", &format!("Hide {} in the view", g.name), run("analysis.hide", Value::Null)) } else { button("Show", &format!("Show {} in the view", g.name), run("analysis.show", json!({ "result": r.id, "grid": k }))) };
                        items.push(crate::panel::row(&g.name, vec![text(format!("{size}{span}"), "dim"), toggle, action("Save grid", "grid-ascii", json!({ "result": r.id, "grid": k }), false)]));
                        if shown {
                            // The legend: the ramp from the lowest to the highest.
                            let stops = crate::ramp::find(&self.ramp, &self.ramps).map(|r| r.stops().to_vec()).unwrap_or_default();
                            items.push(Widget::Gradient { stops });
                            items.push(text(format!("Coloured by height: {:.2} m to {:.2} m. The ramp is chosen in the Look panel.", st.min, st.max), "dim"));
                        }
                    }
                    None => items.push(crate::panel::row(&g.name, vec![text(format!("{size}: too large to keep in the project file; made again when {} opens.", r.cloud), "warn")])),
                }
            }
            let mut buttons = Vec::new();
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
            if !r.tables.is_empty() {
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
        Some(out)
    }
}
