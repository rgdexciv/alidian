//! Every panel, described as data. The page has one renderer that can draw
//! any of these widgets; it knows nothing about measuring or clipping. A
//! widget that does something names the command it runs.

use crate::clip::{Keep, Shape};
use crate::color::Mode;
use crate::measure::Kind;
use crate::ramp::{self, Stop};
use crate::session::Session;
use crate::ui::JobState;
use serde::Serialize;
use serde_json::{json, Value};

/// The command a widget runs. A widget with a value of its own (a slider, a
/// field) puts it into `args` under the name in `arg`.
#[derive(Clone, Debug, Serialize)]
pub struct Run {
    pub id: &'static str,
    pub args: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arg: Option<&'static str>,
}

fn run(id: &'static str, args: Value) -> Run {
    Run { id, args, arg: None }
}

fn with(id: &'static str, args: Value, arg: &'static str) -> Run {
    Run { id, args, arg: Some(arg) }
}

/// One of several choices shown together.
#[derive(Clone, Debug, Serialize)]
pub struct Option_ {
    pub label: String,
    pub title: String,
    pub on: bool,
    pub disabled: bool,
    pub run: Run,
}

fn option(label: &str, title: &str, on: bool, run: Run) -> Option_ {
    Option_ { label: label.to_string(), title: title.to_string(), on, disabled: false, run }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "w", rename_all = "snake_case")]
pub enum Widget {
    Heading { text: String },
    /// `tone` is "dim", "plain", "warn" or "bad".
    Text { text: String, tone: &'static str, testid: &'static str },
    /// A label with widgets beside it.
    Row { label: String, items: Vec<Widget> },
    /// Label and value pairs, as a small table.
    Pairs { rows: Vec<[String; 2]> },
    /// Exactly one is on. `columns` of 0 lays them out in a line.
    Choice { label: String, columns: u8, options: Vec<Option_> },
    /// Buttons joined into one control; any number may be pressed.
    Group { label: String, items: Vec<Widget> },
    Button { label: String, title: String, pressed: Option<bool>, disabled: bool, run: Run },
    Toggle { label: String, on: bool, run: Run },
    Check { label: String, on: bool, run: Run },
    Slider { label: String, value: f64, min: f64, max: f64, step: f64, shown: String, run: Run },
    Number { label: String, value: f64, run: Run },
    Field { label: String, value: String, placeholder: String, run: Run },
    Select { label: String, value: String, options: Vec<String>, run: Run },
    Color { label: String, rgb: [u8; 3], run: Run },
    Gradient { stops: Vec<Stop> },
    Progress { label: String, value: f64 },
    /// A boxed group with a title, such as one measurement.
    Card { title: String, testid: &'static str, state: String, items: Vec<Widget> },
    /// Something only the page can do: "open" a file, save a "picture" or
    /// "picture2" (double size), save the "csv" of measurements, or "export"
    /// a scene (`args` then holds scene, name and format).
    Action { label: String, title: String, what: &'static str, args: Value, disabled: bool },
}

fn heading(text: &str) -> Widget {
    Widget::Heading { text: text.to_string() }
}

fn text(text: impl Into<String>, tone: &'static str) -> Widget {
    Widget::Text { text: text.into(), tone, testid: "" }
}

fn button(label: &str, title: &str, r: Run) -> Widget {
    Widget::Button { label: label.to_string(), title: title.to_string(), pressed: None, disabled: false, run: r }
}

fn pressed(label: &str, title: &str, on: bool, r: Run) -> Widget {
    Widget::Button { label: label.to_string(), title: title.to_string(), pressed: Some(on), disabled: false, run: r }
}

fn row(label: &str, items: Vec<Widget>) -> Widget {
    Widget::Row { label: label.to_string(), items }
}

#[derive(Clone, Debug, Serialize)]
pub struct Panel {
    pub id: &'static str,
    pub title: &'static str,
    pub widgets: Vec<Widget>,
}

impl Session {
    fn tools_panel(&self) -> Vec<Widget> {
        let preset = self.camera.preset().map(|p| p.name());
        let looks = [("top", "Top", "Look from the top", "view.top"), ("front", "Front", "Look from the front", "view.front"), ("right", "Right", "Look from the right", "view.right"), ("iso", "Corner", "Look from a corner", "view.iso")];
        let mut look_from: Vec<Widget> = looks.iter().map(|(id, label, title, command)| pressed(label, title, preset == Some(*id), run(command, Value::Null))).collect();
        look_from.push(button("Fit", "Fit everything in view", run("view.fit", Value::Null)));
        let styles = [("orbit", "Orbit", "Steer by turning around the target", "nav.orbit"), ("fly", "Fly", "Steer by flying", "nav.fly"), ("topdown", "Map", "Steer like a map", "nav.topdown")];
        let split: Vec<Option_> = (1..=4u8).map(|n| option(&n.to_string(), if n == 1 { "One view" } else { ["", "", "2 views", "3 views", "4 views"][usize::from(n)] }, self.layout.count == n, run("view.split", json!({ "count": n })))).collect();

        let mut out = vec![
            Widget::Group { label: "Look from".into(), items: look_from },
            Widget::Group {
                label: "Projection and grid".into(),
                items: vec![pressed("Flat", "Perspective or flat view", self.camera.ortho, run("view.toggle_ortho", Value::Null)), pressed("Grid", "Show or hide the ground grid", self.grid, run("view.grid", Value::Null))],
            },
            Widget::Choice { label: "Steering".into(), columns: 0, options: styles.iter().map(|(id, label, title, command)| option(label, title, self.style.name() == *id, run(command, Value::Null))).collect() },
            Widget::Choice { label: "Split".into(), columns: 0, options: split },
            row("Side views", vec![Widget::Toggle { label: "Link the side views".into(), on: self.layout.linked, run: run("view.link", Value::Null) }]),
        ];

        let scenes: Vec<(u32, String)> = self.scenes().map(|(id, s)| (id, s.name.clone())).collect();
        if let Some((scene, name)) = scenes.iter().find(|(id, _)| *id == self.export_scene).or(scenes.first()).cloned() {
            out.push(heading("Export"));
            if scenes.len() > 1 {
                out.push(Widget::Select { label: "Scene to export".into(), value: name.clone(), options: scenes.iter().map(|(_, n)| n.clone()).collect(), run: with("export.scene", json!({}), "name") });
            }
            let formats = [("las", "LAS"), ("ply", "PLY"), ("pcd", "PCD"), ("xyz", "Text")];
            out.push(Widget::Choice { label: "File format".into(), columns: 4, options: formats.iter().map(|(id, label)| option(label, "", self.export_format == *id, run("export.format", json!({ "format": id })))).collect() });
            let on = self.clips.iter().filter(|c| c.on).count();
            out.push(text(if on > 0 { "Only what the clips that are on show is written." } else { "Every point is written, not just those on screen." }, "dim"));
            out.push(Widget::Action { label: "Export points".into(), title: "Write the points to a file".into(), what: "export", args: json!({ "scene": scene, "name": name, "format": self.export_format }), disabled: false });
            out.push(Widget::Group {
                label: "Picture and measurements".into(),
                items: vec![
                    Widget::Action { label: "Picture".into(), title: "Save the view as a picture".into(), what: "picture", args: Value::Null, disabled: false },
                    Widget::Action { label: "Double size".into(), title: "Save the view as a picture, double size".into(), what: "picture2", args: Value::Null, disabled: false },
                    Widget::Action { label: "CSV".into(), title: "Save the measurements as a table".into(), what: "csv", args: Value::Null, disabled: self.measures.is_empty() },
                ],
            });
        }
        out
    }

    fn measure_panel(&self) -> Vec<Widget> {
        let kinds = Kind::ALL.map(|kind| {
            let in_hand = self.tool == Some(kind);
            let command: &'static str = if in_hand {
                "tool.select"
            } else {
                match kind {
                    Kind::Point => "measure.point",
                    Kind::Distance => "measure.distance",
                    Kind::Path => "measure.path",
                    Kind::Area => "measure.area",
                    Kind::Height => "measure.height",
                    Kind::Angle => "measure.angle",
                    Kind::Slope => "measure.slope",
                }
            };
            option(kind.title(), "", in_hand, run(command, Value::Null))
        });
        let mut out = vec![Widget::Choice { label: "Measuring tool".into(), columns: 4, options: kinds.to_vec() }];
        if let Some(kind) = self.tool {
            out.push(Widget::Text { text: kind.hint(self.draft.len()).to_string(), tone: "plain", testid: "measure-hint" });
        }
        for m in &self.measures {
            let mut items = vec![Widget::Pairs { rows: self.units.describe(m).into_iter().map(|(label, value)| [label.to_string(), value]).collect() }];
            let mut actions = Vec::new();
            if m.kind == Kind::Area {
                actions.push(button("Clip", &format!("Clip to {}", m.name), run("clip.from_area", json!({ "id": m.id }))));
            }
            actions.push(button("Delete", &format!("Delete {}", m.name), run("measure.delete", json!({ "id": m.id }))));
            items.push(Widget::Group { label: format!("Actions for {}", m.name), items: actions });
            out.push(Widget::Card { title: m.name.clone(), testid: "measurement", state: String::new(), items });
        }
        out.push(row(
            "Units",
            vec![
                Widget::Choice { label: "Units".into(), columns: 0, options: vec![option("m", "Metres", !self.units.feet, run("units.set", json!({ "feet": false }))), option("ft", "Feet", self.units.feet, run("units.set", json!({ "feet": true })))] },
                Widget::Button { label: ".0".into(), title: "Fewer decimals".into(), pressed: None, disabled: self.units.decimals == 0, run: run("units.set", json!({ "decimals": self.units.decimals.saturating_sub(1) })) },
                Widget::Button { label: ".000".into(), title: "More decimals".into(), pressed: None, disabled: self.units.decimals >= crate::measure::MAX_DECIMALS, run: run("units.set", json!({ "decimals": self.units.decimals + 1 })) },
            ],
        ));
        out.push(Widget::Button { label: "Clear all".into(), title: "Delete every measurement".into(), pressed: None, disabled: self.measures.is_empty(), run: run("measure.clear", Value::Null) });
        out
    }

    fn look_panel(&self) -> Vec<Widget> {
        let modes = Mode::ALL.map(|mode| Option_ { label: mode.title().to_string(), title: if self.mode_available(mode) { String::new() } else { mode.missing().to_string() }, on: self.mode == mode, disabled: !self.mode_available(mode), run: run("color.mode", json!({ "mode": mode.id() })) });
        let mut out = vec![heading("Colour by"), Widget::Choice { label: "Colour by".into(), columns: 2, options: modes.to_vec() }];
        if self.mode.uses_ramp() {
            let names: Vec<String> = ramp::builtin().iter().chain(&self.ramps).map(|r| r.name().to_string()).collect();
            let stops = ramp::find(&self.ramp, &self.ramps).map(|r| r.stops().to_vec()).unwrap_or_default();
            out.push(Widget::Gradient { stops });
            out.push(row("Ramp", vec![Widget::Select { label: "Colour ramp".into(), value: self.ramp.clone(), options: names, run: with("color.ramp", json!({}), "name") }]));
            if self.mode != Mode::Distance {
                let (range, auto) = self.color_range();
                let unit = self.mode.unit();
                out.push(row(
                    &if unit.is_empty() { "Range".to_string() } else { format!("Range, {unit}") },
                    vec![
                        Widget::Number { label: "Range from".into(), value: range[0], run: with("color.range", json!({ "max": range[1] }), "min") },
                        Widget::Number { label: "Range to".into(), value: range[1], run: with("color.range", json!({ "min": range[0] }), "max") },
                        Widget::Button { label: "Auto".into(), title: "Fit the colour range to the cloud".into(), pressed: None, disabled: auto, run: run("color.range_auto", Value::Null) },
                    ],
                ));
            }
        }
        if self.mode == Mode::Single {
            out.push(row("Colour", vec![Widget::Color { label: "The one colour".into(), rgb: self.single, run: with("color.single", json!({}), "rgb") }]));
        }
        out.push(heading("Points"));
        out.push(row("Size", vec![Widget::Slider { label: "Point size".into(), value: f64::from(self.point_px.min(12.0)), min: 1.0, max: 12.0, step: 1.0, shown: format!("{}", self.point_px), run: with("look.point_size", json!({}), "px") }]));
        out.push(row("Round", vec![Widget::Toggle { label: "Round points".into(), on: self.round_points, run: run("look.round_points", Value::Null) }]));
        out.push(row("Fill gaps", vec![Widget::Toggle { label: "Fill the gaps between points".into(), on: self.adaptive, run: run("look.adaptive", Value::Null) }]));
        out.push(row("Depth shading", vec![Widget::Slider { label: "Depth shading".into(), value: f64::from(self.edl), min: 0.0, max: 3.0, step: 0.1, shown: format!("{:.1}", self.edl), run: with("look.edl", json!({}), "strength") }]));
        out.push(row("Theme", vec![Widget::Choice { label: "Theme".into(), columns: 0, options: vec![option("dark", "", self.theme == "dark", run("look.theme", json!({ "name": "dark" }))), option("light", "", self.theme == "light", run("look.theme", json!({ "name": "light" })))] }]));
        out
    }

    fn clip_panel(&self) -> Vec<Widget> {
        let mut out = vec![Widget::Group {
            label: "Add a clip".into(),
            items: vec![button("Box", "Clip to a box", run("clip.box", Value::Null)), button("Slice", "Clip to a slice", run("clip.slab", Value::Null)), button("Height", "Clip to a range of heights", run("clip.height", Value::Null))],
        }];
        if self.clips.is_empty() {
            out.push(text("Nothing is clipped. Add a box, a slice or a height range, or clip to a measured area.", "dim"));
        }
        for clip in &self.clips {
            let id = json!({ "id": clip.id });
            let name = &clip.name;
            let update = |arg: &'static str| with("clip.update", id.clone(), arg);
            let mut items = vec![
                Widget::Check { label: format!("{name} on"), on: clip.on, run: run("clip.toggle", id.clone()) },
                Widget::Group {
                    label: format!("Actions for {name}"),
                    items: vec![
                        button(if clip.keep == Keep::Inside { "Inside" } else { "Outside" }, &format!("{name} keeps what is {}", if clip.keep == Keep::Inside { "inside" } else { "outside" }), run("clip.invert", id.clone())),
                        button("Delete", &format!("Delete {name}"), run("clip.delete", id.clone())),
                    ],
                },
            ];
            match &clip.shape {
                Shape::Box { yaw, .. } => {
                    items.push(row("Turn", vec![Widget::Number { label: format!("Turn of {name}"), value: (yaw.to_degrees() * 1e9).round() / 1e9, run: update("yaw") }]));
                }
                Shape::Slab { thickness, .. } => items.push(row("Thickness", vec![Widget::Number { label: format!("Thickness of {name}"), value: *thickness, run: update("thickness") }])),
                Shape::Height { min, max } => items.push(row("From, to", vec![Widget::Number { label: format!("Lowest height of {name}"), value: *min, run: update("min") }, Widget::Number { label: format!("Highest height of {name}"), value: *max, run: update("max") }])),
                Shape::Polygon { ring, .. } => items.push(text(format!("{} corners", ring.len()), "dim")),
            }
            out.push(Widget::Card { title: name.clone(), testid: "clip", state: String::new(), items });
        }
        out
    }

    fn files_panel(&self) -> Vec<Widget> {
        let mut out = Vec::new();
        for job in &self.jobs {
            let mut items = Vec::new();
            let state = match job.state {
                JobState::Reading => {
                    items.push(Widget::Progress { label: format!("Reading {}", job.name), value: f64::from(job.progress) });
                    "reading"
                }
                JobState::Ready => {
                    items.push(text(if job.points > 0 { format!("{} points, {}", group_thousands(job.points), job.format) } else { job.format.clone() }, "dim"));
                    "ready"
                }
                JobState::Failed => {
                    items.push(Widget::Text { text: job.message.clone(), tone: "bad", testid: "" });
                    "failed"
                }
            };
            for warning in &job.warnings {
                items.push(Widget::Text { text: warning.clone(), tone: "warn", testid: "warning" });
            }
            if job.state != JobState::Reading {
                items.push(button("Dismiss", &format!("Dismiss {}", job.name), run("job.dismiss", json!({ "id": job.id }))));
            }
            out.push(Widget::Card { title: job.name.clone(), testid: "job", state: state.to_string(), items });
        }
        out.push(Widget::Action { label: if self.jobs.is_empty() && self.scenes().next().is_none() { "Choose a file" } else { "Open another file" }.into(), title: "Open a point cloud".into(), what: "open", args: Value::Null, disabled: false });
        out.push(text("LAS, LAZ, PLY, PCD, E57, or text (XYZ, TXT, CSV, PTS). A file can also be dropped anywhere on the window.", "dim"));
        out
    }

    /// Every panel, whether it is open or not.
    pub fn panels(&self) -> Vec<Panel> {
        vec![
            Panel { id: "tools", title: "View", widgets: self.tools_panel() },
            Panel { id: "measure", title: "Measure", widgets: self.measure_panel() },
            Panel { id: "look", title: "Look", widgets: self.look_panel() },
            Panel { id: "clip", title: "Clip", widgets: self.clip_panel() },
            Panel { id: "files", title: "Files", widgets: self.files_panel() },
        ]
    }

    pub(crate) fn panels_snapshot(&self) -> Value {
        serde_json::to_value(self.panels()).unwrap_or(Value::Null)
    }

    /// Run a command that belongs to the panels themselves. `None` when `id`
    /// is not one.
    pub(crate) fn panel_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        Some(match id {
            "export.format" => match args.get("format").and_then(Value::as_str).filter(|f| ["las", "ply", "pcd", "xyz"].contains(f)) {
                Some(format) => {
                    self.export_format = format.to_string();
                    self.panels_rev = self.panels_rev.wrapping_add(1);
                    Ok(())
                }
                None => Err("Points can be written as LAS, PLY, PCD or text.".into()),
            },
            "export.scene" => {
                let wanted = args.get("name").and_then(Value::as_str).map(str::to_string);
                let found = self.scenes().find(|(id, s)| Some(&s.name) == wanted.as_ref() || args.get("id").and_then(Value::as_u64) == Some(u64::from(*id))).map(|(id, _)| id);
                match found {
                    Some(scene) => {
                        self.export_scene = scene;
                        self.panels_rev = self.panels_rev.wrapping_add(1);
                        Ok(())
                    }
                    None => Err("That scene is not open.".into()),
                }
            }
            _ => return None,
        })
    }
}

/// 1234567 as "1,234,567".
fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::group_thousands;

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1000), "1,000");
        assert_eq!(group_thousands(1234567), "1,234,567");
    }
}
