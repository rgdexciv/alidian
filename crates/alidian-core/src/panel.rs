//! Every panel, described as data. The page has one renderer that can draw
//! any of these widgets; it knows nothing about measuring or clipping. A
//! widget that does something names the command it runs.

use crate::clip::{Keep, Shape};
use crate::color::Mode;
use crate::frames::MAX_LAYERS;
use crate::command;
use crate::measure::{Kind, MAX_DECIMALS};
use crate::ramp::{self, Ramp, Stop, MAX_STOPS};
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

pub(crate) fn run(id: &'static str, args: Value) -> Run {
    Run { id, args, arg: None }
}

pub(crate) fn with(id: &'static str, args: Value, arg: &'static str) -> Run {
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

pub(crate) fn option(label: &str, title: &str, on: bool, run: Run) -> Option_ {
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
    /// Widgets side by side, wrapping when there is no room.
    Group { label: String, items: Vec<Widget> },
    /// `primary` marks the one main action of a panel.
    Button { label: String, title: String, pressed: Option<bool>, disabled: bool, primary: bool, run: Run },
    Toggle { label: String, on: bool, run: Run },
    Check { label: String, on: bool, run: Run },
    Slider { label: String, value: f64, min: f64, max: f64, step: f64, shown: String, run: Run },
    Number { label: String, value: f64, run: Run },
    /// Text, sent when the field is left or Enter is pressed, or with every
    /// key when `live`. A field whose value is empty takes new entries and is
    /// emptied once sent.
    Field { label: String, value: String, placeholder: String, live: bool, run: Run },
    Select { label: String, value: String, options: Vec<String>, run: Run },
    Color { label: String, rgb: [u8; 3], run: Run },
    Gradient { stops: Vec<Stop> },
    Progress { label: String, value: f64 },
    /// A boxed group with a title, such as one measurement.
    Card { title: String, testid: &'static str, state: String, items: Vec<Widget> },
    /// A titled list that opens and closes: `run` flips it. `count` is how
    /// many things it holds, listed or not; `note` says more beside the
    /// title; `rgb` is a dot of colour before it. A closed fold has no items.
    Fold {
        label: String,
        count: usize,
        note: String,
        open: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        rgb: Option<[u8; 3]>,
        run: Run,
        items: Vec<Widget>,
    },
    /// Something only the page can do: "open" a file, save a "picture" or
    /// "picture2" (double size), save the "csv" of measurements, or "export"
    /// a scene (`args` then holds scene, name and format).
    Action { label: String, title: String, what: &'static str, args: Value, disabled: bool, primary: bool },
    /// A line chart of `series` (x, y pairs in order of x), with the points
    /// at `marks` drawn as dots.
    /// `dots` are drawn as dots of their own; the line breaks before each index in `breaks`.
    Plot {
        label: String,
        series: Vec<[f64; 2]>,
        marks: Vec<usize>,
        x_label: String,
        y_label: String,
        x_unit: &'static str,
        y_unit: &'static str,
        decimals: u8,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        dots: Vec<[f64; 2]>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        breaks: Vec<usize>,
    },
    /// A line of text that does something when pressed: `title` says what.
    Link { text: String, tone: &'static str, title: String, run: Run },
    /// A photo from the folder by its path, with lines over it in its pixels
    /// (`outlines`: points, rgb, selected) and a place marked.
    Photo { path: Option<String>, camera: String, outlines: Vec<Value>, mark: Option<[f64; 2]> },
}

pub(crate) fn heading(text: &str) -> Widget {
    Widget::Heading { text: text.to_string() }
}

pub(crate) fn text(text: impl Into<String>, tone: &'static str) -> Widget {
    Widget::Text { text: text.into(), tone, testid: "" }
}

pub(crate) fn button(label: &str, title: &str, r: Run) -> Widget {
    Widget::Button { label: label.to_string(), title: title.to_string(), pressed: None, disabled: false, primary: false, run: r }
}

fn pressed(label: &str, title: &str, on: bool, r: Run) -> Widget {
    Widget::Button { label: label.to_string(), title: title.to_string(), pressed: Some(on), disabled: false, primary: false, run: r }
}

/// The same widget, greyed out when `off`.
pub(crate) fn unless(widget: Widget, off: bool) -> Widget {
    match widget {
        Widget::Button { label, title, pressed, primary, run, .. } => Widget::Button { label, title, pressed, disabled: off, primary, run },
        Widget::Action { label, title, what, args, primary, .. } => Widget::Action { label, title, what, args, disabled: off, primary },
        other => other,
    }
}

pub(crate) fn toggle(label: &str, on: bool, r: Run) -> Widget {
    Widget::Toggle { label: label.to_string(), on, run: r }
}

pub(crate) fn action(label: &str, what: &'static str, args: Value, primary: bool) -> Widget {
    Widget::Action { label: label.to_string(), title: String::new(), what, args, disabled: false, primary }
}

/// A widget that holds a value, with its label shown beside it in a row.
pub(crate) fn labelled(widget: Widget) -> Widget {
    let label = match &widget {
        Widget::Number { label, .. } | Widget::Select { label, .. } | Widget::Field { label, .. } | Widget::Color { label, .. } => label.clone(),
        _ => return widget,
    };
    Widget::Row { label, items: vec![widget] }
}

pub(crate) fn row(label: &str, items: Vec<Widget>) -> Widget {
    Widget::Row { label: label.to_string(), items }
}

pub(crate) fn group(label: impl Into<String>, items: Vec<Widget>) -> Widget {
    Widget::Group { label: label.into(), items }
}

/// A field that takes a new name and sends it with Enter.
fn entry(label: &str, placeholder: &str, r: Run) -> Widget {
    Widget::Field { label: label.to_string(), value: String::new(), placeholder: placeholder.to_string(), live: false, run: r }
}

#[derive(Clone, Debug, Serialize)]
pub struct Panel {
    pub id: &'static str,
    pub title: String,
    pub widgets: Vec<Widget>,
}

/// Halfway between two colours.
fn mix(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    [0, 1, 2].map(|i| ((u16::from(a[i]) + u16::from(b[i])) / 2) as u8)
}

impl Session {
    fn tools_panel(&self) -> Vec<Widget> {
        let preset = self.camera.preset().map(|p| p.name());
        let looks = [("top", "Top", "Look from the top", "view.top"), ("front", "Front", "Look from the front", "view.front"), ("right", "Right", "Look from the right", "view.right"), ("iso", "Corner", "Look from a corner", "view.iso")];
        let mut look_from: Vec<Widget> = looks.iter().map(|(id, label, title, command)| pressed(label, title, preset == Some(*id), run(command, Value::Null))).collect();
        look_from.push(button("Fit", "Fit everything in view", run("view.fit", Value::Null)));
        let styles = [("orbit", "Orbit", "Steer by turning around the target", "nav.orbit"), ("fly", "Fly", "Steer by flying", "nav.fly"), ("topdown", "Map", "Steer like a map", "nav.topdown")];
        let split: Vec<Widget> = (1..=4u8).map(|n| pressed(&n.to_string(), ["One view", "Two views", "Three views", "Four views"][usize::from(n - 1)], self.layout.count == n, run("view.split", json!({ "count": n })))).collect();
        let scene = self.scenes().next().is_some();
        vec![
            heading("Camera"),
            group("Look from", look_from),
            row("Steering", vec![group("Steering", styles.iter().map(|(id, label, title, command)| pressed(label, title, self.style.name() == *id, run(command, Value::Null))).collect())]),
            row("Flat projection", vec![toggle("Flat projection", self.camera.ortho, run("view.toggle_ortho", Value::Null))]),
            row("Ground grid", vec![toggle("Ground grid", self.grid, run("view.grid", Value::Null))]),
            heading("Views"),
            row("Split", vec![group("Split", split)]),
            row("Link the side views", vec![toggle("Link the side views", self.layout.linked, run("view.link", Value::Null))]),
            heading("Picture"),
            group("Save the view", vec![unless(action("Picture", "picture", Value::Null, false), !scene), unless(action("Picture, double size", "picture2", Value::Null, false), !scene)]),
        ]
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
            // Enter and Backspace as buttons: a tablet may have no keyboard.
            if !self.draft.is_empty() {
                let mut being_made = Vec::new();
                if kind.takes().is_none() {
                    being_made.push(unless(button("Finish", &format!("Finish the {} (Enter)", kind.id()), run("measure.finish", Value::Null)), self.draft.len() < kind.needs()));
                }
                being_made.push(button("Back a point", "Take back the last point (Backspace)", run("measure.back", Value::Null)));
                out.push(group("The measurement being made", being_made));
            }
        }
        for m in &self.measures {
            let mut items = vec![Widget::Pairs { rows: self.units.describe(m).into_iter().map(|(label, value)| [label.to_string(), value]).collect() }];
            let mut actions = Vec::new();
            if m.kind == Kind::Area {
                actions.push(button("Clip", &format!("Clip to {}", m.name), run("clip.from_area", json!({ "id": m.id }))));
            }
            actions.push(button("Delete", &format!("Delete {}", m.name), run("measure.delete", json!({ "id": m.id }))));
            items.push(group(format!("Actions for {}", m.name), actions));
            out.push(Widget::Card { title: m.name.clone(), testid: "measurement", state: String::new(), items });
        }
        let decimals = self.units.decimals;
        out.push(row("Units", vec![Widget::Choice { label: "Units".into(), columns: 0, options: vec![option("m", "Metres", !self.units.feet, run("units.set", json!({ "feet": false }))), option("ft", "Feet", self.units.feet, run("units.set", json!({ "feet": true })))] }]));
        out.push(row(
            "Decimals",
            vec![
                unless(button("\u{2212}", "Fewer decimals", run("units.set", json!({ "decimals": decimals.saturating_sub(1) }))), decimals == 0),
                Widget::Text { text: format!("{:.*}", usize::from(decimals), 0.0), tone: "plain", testid: "decimals" },
                unless(button("+", "More decimals", run("units.set", json!({ "decimals": decimals + 1 }))), decimals >= MAX_DECIMALS),
            ],
        ));
        let none = self.measures.is_empty();
        out.push(group("Measurements", vec![unless(action("Measurements as CSV", "csv", Value::Null, false), none), unless(button("Clear all", "", run("measure.clear", Value::Null)), none)]));
        out
    }

    fn ramp_editor(&self, draft: &Ramp) -> Widget {
        let stops = draft.stops();
        let mut items = vec![
            Widget::Gradient { stops: stops.to_vec() },
            Widget::Field { label: "Ramp name".into(), value: draft.name().to_string(), placeholder: "Name".into(), live: false, run: with("ramp.draft_name", json!({}), "name") },
        ];
        for (i, (at, rgb)) in stops.iter().enumerate() {
            let n = i + 1;
            let index = json!({ "index": i });
            items.push(row(
                &format!("Stop {n}"),
                vec![
                    Widget::Number { label: format!("Position of stop {n}"), value: (f64::from(*at) * 1000.0).round() / 1000.0, run: with("ramp.draft_stop", index.clone(), "at") },
                    Widget::Color { label: format!("Colour of stop {n}"), rgb: *rgb, run: with("ramp.draft_stop", index.clone(), "rgb") },
                    unless(button("\u{00d7}", &format!("Remove stop {n}"), run("ramp.draft_remove", index)), stops.len() <= 2),
                ],
            ));
        }
        items.push(unless(button("Add a stop", "", run("ramp.draft_add", Value::Null)), stops.len() >= MAX_STOPS));
        items.push(group(
            "Finish editing",
            vec![Widget::Button { label: "Save ramp".into(), title: String::new(), pressed: None, disabled: false, primary: true, run: run("ramp.draft_save", Value::Null) }, button("Cancel", "Stop editing the ramp", run("ramp.draft_cancel", Value::Null))],
        ));
        Widget::Card { title: "Edit the ramp".into(), testid: "ramp-editor", state: String::new(), items }
    }

    fn look_panel(&self) -> Vec<Widget> {
        let modes = Mode::ALL.map(|mode| Option_ { label: mode.title().to_string(), title: if self.mode_available(mode) { String::new() } else { mode.missing().to_string() }, on: self.mode == mode, disabled: !self.mode_available(mode), run: run("color.mode", json!({ "mode": mode.id() })) });
        let mut out = vec![heading("Colour by"), Widget::Choice { label: "Colour by".into(), columns: 2, options: modes.to_vec() }];
        if self.mode.uses_ramp() {
            match &self.ramp_draft {
                Some(draft) => out.push(self.ramp_editor(draft)),
                None => {
                    let names: Vec<String> = ramp::builtin().iter().chain(&self.ramps).map(|r| r.name().to_string()).collect();
                    let stops = ramp::find(&self.ramp, &self.ramps).map(|r| r.stops().to_vec()).unwrap_or_default();
                    out.push(Widget::Gradient { stops });
                    out.push(row("Ramp", vec![Widget::Select { label: "Colour ramp".into(), value: self.ramp.clone(), options: names, run: with("color.ramp", json!({}), "name") }]));
                    let mut edits = vec![button("Edit", "Edit the colour ramp", run("ramp.edit", Value::Null))];
                    if !ramp::is_builtin(&self.ramp) {
                        edits.push(button("Delete", &format!("Delete the {} ramp", self.ramp), run("ramp.delete", json!({ "name": self.ramp }))));
                    }
                    out.push(group("Ramp", edits));
                }
            }
            if self.mode != Mode::Distance {
                let (range, auto) = self.color_range();
                let unit = self.mode.unit();
                // Survey heights run long: the fields get a line of their own under the label.
                out.push(text(if unit.is_empty() { "Range".to_string() } else { format!("Range, {unit}") }, "dim"));
                out.push(group(
                    "Range",
                    vec![
                        row("From", vec![Widget::Number { label: "Range from".into(), value: range[0], run: with("color.range", json!({ "max": range[1] }), "min") }]),
                        row("To", vec![Widget::Number { label: "Range to".into(), value: range[1], run: with("color.range", json!({ "min": range[0] }), "max") }]),
                        unless(button("Auto", "", run("color.range_auto", Value::Null)), auto),
                    ],
                ));
            }
        }
        if self.mode == Mode::Single {
            out.push(row("Colour", vec![Widget::Color { label: "The one colour".into(), rgb: self.single, run: with("color.single", json!({}), "rgb") }]));
        }
        out.push(heading("Points"));
        out.push(row("Size", vec![Widget::Slider { label: "Point size".into(), value: f64::from(self.point_px.min(12.0)), min: 1.0, max: 12.0, step: 1.0, shown: format!("{}", self.point_px), run: with("look.point_size", json!({}), "px") }]));
        out.push(row("Round", vec![toggle("Round points", self.round_points, run("look.round_points", Value::Null))]));
        out.push(row("Fill gaps", vec![toggle("Fill the gaps between points", self.adaptive, run("look.adaptive", Value::Null))]));
        out.push(row("Depth shading", vec![Widget::Slider { label: "Depth shading".into(), value: f64::from(self.edl), min: 0.0, max: 3.0, step: 0.1, shown: format!("{:.1}", self.edl), run: with("look.edl", json!({}), "strength") }]));
        out.push(row("Theme", vec![Widget::Choice { label: "Theme".into(), columns: 0, options: vec![option("Dark", "", self.theme == "dark", run("look.theme", json!({ "name": "dark" }))), option("Light", "", self.theme == "light", run("look.theme", json!({ "name": "light" })))] }]));
        out
    }

    fn clip_panel(&self) -> Vec<Widget> {
        let mut out = vec![group("Add a clip", vec![button("Box", "", run("clip.box", Value::Null)), button("Slice", "", run("clip.slab", Value::Null)), button("Height", "", run("clip.height", Value::Null))])];
        if self.clips.is_empty() {
            out.push(text("Nothing is clipped. Add a box, a slice or a height range, or clip to a measured area.", "dim"));
        }
        for clip in &self.clips {
            let id = json!({ "id": clip.id });
            let name = &clip.name;
            let update = |arg: &'static str| with("clip.update", id.clone(), arg);
            let inside = clip.keep == Keep::Inside;
            let mut items = vec![
                Widget::Check { label: format!("{name} on"), on: clip.on, run: run("clip.toggle", id.clone()) },
                group(
                    format!("Actions for {name}"),
                    vec![
                        button(if inside { "Inside" } else { "Outside" }, &format!("{name} keeps what is {}", if inside { "inside" } else { "outside" }), run("clip.invert", id.clone())),
                        button("Delete", &format!("Delete {name}"), run("clip.delete", id.clone())),
                    ],
                ),
            ];
            match &clip.shape {
                Shape::Box { half, yaw, .. } => {
                    let size = |i: usize| (half[i] * 2.0 * 1e6).round() / 1e6;
                    items.push(text("Width, depth and height", "dim"));
                    items.push(group(
                        format!("Size of {name}"),
                        vec![
                            Widget::Number { label: format!("Width of {name}"), value: size(0), run: update("size_x") },
                            Widget::Number { label: format!("Depth of {name}"), value: size(1), run: update("size_y") },
                            Widget::Number { label: format!("Height of {name}"), value: size(2), run: update("size_z") },
                        ],
                    ));
                    items.push(row("Turn, \u{b0}", vec![Widget::Number { label: format!("Turn of {name}"), value: (yaw.to_degrees() * 1e9).round() / 1e9, run: update("yaw") }]));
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
                    let mut said = if job.points > 0 { format!("{} points, {}", group_thousands(job.points), job.format) } else { job.format.clone() };
                    if !job.note.is_empty() {
                        said = format!("{said}, {}", job.note);
                    }
                    items.push(text(said, "dim"));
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
            if let (JobState::Ready, Some(layout)) = (job.state, &job.layout) {
                items.push(text("What each column holds:", "dim"));
                for (i, name) in layout.names.iter().enumerate() {
                    let sample = layout.sample.get(i).map(String::as_str).unwrap_or("");
                    items.push(row(
                        &format!("{name} ({sample})"),
                        vec![Widget::Select {
                            label: format!("{name} ({sample})"),
                            value: job.columns.get(i).cloned().unwrap_or_else(|| "skip".into()),
                            options: crate::io::COLUMN_ROLES.iter().map(|r| r.to_string()).collect(),
                            run: with("job.column", json!({ "id": job.id, "column": i }), "role"),
                        }],
                    ));
                }
                if job.columns != layout.roles {
                    items.push(Widget::Button { label: "Read again".into(), title: format!("Read {} again with these columns", job.name), pressed: None, disabled: false, primary: true, run: run("job.reread", json!({ "id": job.id })) });
                }
            }
            if job.state != JobState::Reading {
                let mut actions = Vec::new();
                if let Some(scene) = job.scene.filter(|s| self.scene(*s).is_some()) {
                    actions.push(button("Close", &format!("Close {}", job.name), run("scene.close", json!({ "id": scene }))));
                }
                actions.push(button("Dismiss", &format!("Dismiss {}", job.name), run("job.dismiss", json!({ "id": job.id }))));
                items.push(group(format!("Actions for {}", job.name), actions));
            }
            out.push(Widget::Card { title: job.name.clone(), testid: "job", state: state.to_string(), items });
        }
        // Every open cloud can be closed here, also one whose card was
        // dismissed or that an agent opened; a recording's frames come and go with it.
        let frames: Vec<u32> = self.recording.as_ref().map(|r| r.open.values().copied().collect()).unwrap_or_default();
        for (id, scene) in self.scenes().filter(|(id, _)| !frames.contains(id) && !self.jobs.iter().any(|job| job.scene == Some(*id))) {
            let items = vec![text(format!("{} points", group_thousands(scene.tree.total)), "dim"), group(format!("Actions for {}", scene.name), vec![button("Close", &format!("Close {}", scene.name), run("scene.close", json!({ "id": id })))])];
            out.push(Widget::Card { title: scene.name.clone(), testid: "cloud", state: "ready".to_string(), items });
        }
        let scenes: Vec<(u32, String)> = self.scenes().map(|(id, s)| (id, s.name.clone())).collect();
        out.push(action(if self.jobs.is_empty() && scenes.is_empty() { "Choose a file" } else { "Open another file" }, "open", Value::Null, scenes.is_empty()));
        out.push(text("LAS, LAZ, PLY, PCD, E57, or text (XYZ, TXT, CSV, PTS). A file can also be dropped anywhere on the window.", "dim"));
        if let Some((scene, name)) = scenes.iter().find(|(id, _)| *id == self.export_scene).or(scenes.first()).cloned() {
            out.push(heading("Export"));
            if scenes.len() > 1 {
                out.push(labelled(Widget::Select { label: "Scene to export".into(), value: name.clone(), options: scenes.iter().map(|(_, n)| n.clone()).collect(), run: with("export.scene", json!({}), "name") }));
            }
            let formats = [("las", "LAS"), ("ply", "PLY"), ("pcd", "PCD"), ("xyz", "Text")];
            out.push(Widget::Choice { label: "File format".into(), columns: 4, options: formats.iter().map(|(id, label)| option(label, "", self.export_format == *id, run("export.format", json!({ "format": id })))).collect() });
            let on = self.clips.iter().filter(|c| c.on).count();
            out.push(text(if on > 0 { "Only what the clips that are on show is written." } else { "Every point is written, not just those on screen." }, "dim"));
            out.push(action("Export points", "export", json!({ "scene": scene, "name": name, "format": self.export_format }), true));
        }
        let drawn = self.drawing.objects.is_empty();
        out.push(group(
            "Drawing",
            vec![
                unless(action("Save as GeoJSON", "save-geojson", Value::Null, false), drawn),
                unless(action("Save as DXF", "save-dxf", Value::Null, false), drawn),
                action("Save project", "save-project", Value::Null, false),
                action("Open project", "open-project", Value::Null, false),
                unless(button("New drawing", "Start again with nothing drawn; Undo brings it back", run("draw.clear", Value::Null)), drawn),
            ],
        ));
        if !drawn {
            out.push(text("Drawn objects keep the cloud's own coordinates. The project is also kept in this browser as you work.", "dim"));
        }
        out.extend(self.label_files_panel());
        out
    }

    fn keys_panel(&self) -> Vec<Widget> {
        let mut out = vec![Widget::Field { label: "Find a command".into(), value: self.keys_filter.clone(), placeholder: "Find a command or a key".into(), live: true, run: with("keys.filter", json!({}), "text") }];
        if let Some(id) = self.capturing {
            let title = command::find(id).map_or(id, |s| s.title);
            out.push(Widget::Text { text: format!("Press the new key for \u{201c}{title}\u{201d}. Escape stops."), tone: "plain", testid: "keys-hint" });
        }
        let filter = self.keys_filter.trim().to_lowercase();
        let mut group_now = "";
        let mut shown = 0;
        for spec in command::all().iter().filter(|s| s.listed) {
            let keys = self.keymap.keys_of(spec.id);
            let matches = filter.is_empty() || spec.title.to_lowercase().contains(&filter) || spec.group.to_lowercase().contains(&filter) || keys.iter().any(|k| k.to_lowercase().contains(&filter));
            if !matches {
                continue;
            }
            if spec.group != group_now {
                group_now = spec.group;
                out.push(heading(group_now));
            }
            let mut items: Vec<Widget> = keys.iter().map(|k| button(k, &format!("Take {k} from \u{201c}{}\u{201d}", spec.title), run("keys.unbind", json!({ "id": spec.id, "chord": k })))).collect();
            let waiting = self.capturing == Some(spec.id);
            items.push(Widget::Button {
                label: if waiting { "Press a key".into() } else { "+".into() },
                title: format!("Give \u{201c}{}\u{201d} a key", spec.title),
                pressed: Some(waiting),
                disabled: false,
                primary: false,
                run: run(if waiting { "keys.capture_stop" } else { "keys.capture" }, json!({ "id": spec.id })),
            });
            out.push(row(spec.title, items));
            shown += 1;
        }
        if shown == 0 {
            out.push(text("No command matches.", "dim"));
        }
        out.push(heading("Key profiles"));
        for name in self.keymap.profiles() {
            out.push(row(&name, vec![button("Use", &format!("Use the {name} keys"), run("keys.profile_use", json!({ "name": name }))), button("Delete", &format!("Delete the {name} keys"), run("keys.profile_delete", json!({ "name": name })))]));
        }
        out.push(entry("Save the keys as", "A name, then Enter", with("keys.profile_save", json!({}), "name")));
        out.push(button("Reset every key", "Put every key back to how it started", run("keys.reset", Value::Null)));
        out
    }

    fn settings_panel(&self) -> Vec<Widget> {
        let millions = self.budget as f64 / 1e6;
        let mut out = vec![
            heading("Drawing"),
            row("Point budget", vec![Widget::Slider { label: "Point budget".into(), value: (self.budget as f64).clamp(500_000.0, 8_000_000.0), min: 500_000.0, max: 8_000_000.0, step: 250_000.0, shown: format!("{millions:.2} M"), run: with("view.budget", json!({}), "points") }]),
            row("Glide between views", vec![toggle("Glide between views", self.motion, run("view.motion", json!({ "on": !self.motion })))]),
            heading("Files"),
            row(
                "Index in parts above",
                vec![Widget::Slider {
                    label: "Index in parts above".into(),
                    value: (self.large_above as f64).clamp(1_000_000.0, 50_000_000.0),
                    min: 1_000_000.0,
                    max: 50_000_000.0,
                    step: 1_000_000.0,
                    shown: format!("{:.0} M", self.large_above as f64 / 1e6),
                    run: with("import.large_above", json!({}), "points"),
                }],
            ),
            text("Larger files are sorted in parts kept in this browser's storage, and open at once the next time.", "dim"),
            action("Clear kept indexes", "clear-cache", Value::Null, false),
            heading("Layouts"),
        ];
        for name in self.docks.keys() {
            out.push(row(name, vec![button("Use", &format!("Use the {name} layout"), run("layout.load", json!({ "name": name }))), button("Delete", &format!("Delete the {name} layout"), run("layout.delete", json!({ "name": name })))]));
        }
        out.push(entry("Save the layout as", "A name, then Enter", with("layout.save", json!({}), "name")));
        out.push(button("Put the panels back", "Put the panels back where they started", run("layout.reset", Value::Null)));
        out.push(heading("Everything"));
        out.push(button("Reset all settings", "Put every setting back to how it started", run("settings.reset", Value::Null)));
        out.push(text("Settings stay in this browser. Nothing is sent anywhere.", "dim"));
        out.push(action("Third-party notices", "notices", Value::Null, false));
        out
    }

    fn frames_panel(&self) -> Vec<Widget> {
        let Some(rec) = &self.recording else {
            return vec![
                text("No recording is open. Drop a folder holding a KITTI drive, tracking or object set, or a nuScenes scene, or choose one.", "dim"),
                action("Choose a folder", "folder", Value::Null, true),
            ];
        };
        let n = rec.len();
        let last = rec.current + 1 >= n;
        let mut out = vec![
            Widget::Text { text: rec.name.clone(), tone: "plain", testid: "recording" },
            text(format!("{}, {n} frames", rec.kind), "dim"),
            row("Frame", vec![Widget::Slider { label: "Frame".into(), value: (rec.current + 1) as f64, min: 1.0, max: n.max(1) as f64, step: 1.0, shown: format!("{} of {n}", rec.current + 1), run: with("frame.goto", json!({}), "frame") }]),
            group(
                "Step through the frames",
                vec![
                    unless(button("Back", "Previous frame", run("frame.prev", Value::Null)), rec.current == 0),
                    Widget::Button { label: if rec.playing { "Pause" } else { "Play" }.into(), title: "Play or pause the frames".into(), pressed: Some(rec.playing), disabled: n < 2, primary: false, run: run("frame.play", Value::Null) },
                    unless(button("Next", "Next frame", run("frame.next", Value::Null)), last),
                ],
            ),
            text(format!("{:.2} s from the start", rec.times.get(rec.current).copied().unwrap_or(0.0)), "dim"),
            row("Speed", vec![Widget::Slider { label: "Frames a second".into(), value: f64::from(rec.fps), min: 1.0, max: 20.0, step: 1.0, shown: format!("{}/s", rec.fps), run: with("frame.fps", json!({}), "fps") }]),
        ];
        if rec.has_poses() {
            let most = MAX_LAYERS.min(n).max(1);
            out.push(row("Lay over", vec![Widget::Slider { label: "Frames laid over one another".into(), value: rec.layers as f64, min: 1.0, max: most as f64, step: 1.0, shown: rec.layers.to_string(), run: with("frame.accumulate", json!({}), "count") }]));
            out.push(row("Follow the sensor", vec![toggle("Follow the sensor", rec.follow, run("frame.follow", Value::Null))]));
        } else {
            out.push(text("These frames have no positions, so they are shown one at a time.", "dim"));
        }
        // The key frames of the selected box, when it is followed through frames.
        let mut chosen = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id));
        if let (Some(o), None) = (chosen.next(), chosen.next()) {
            if let Some(track) = &o.track {
                let mut items: Vec<Widget> = track.keys.keys().take(200).map(|f| Widget::Button { label: format!("Frame {}", f + 1), title: format!("Go to frame {}", f + 1), pressed: Some(*f == rec.current), disabled: false, primary: false, run: run("frame.goto", json!({ "frame": f + 1 })) }).collect();
                let here = track.keys.contains_key(&rec.current);
                items.push(button("Key here", "Make this frame a key frame, the box where it is now", run("track.key", Value::Null)));
                items.push(unless(button("Delete this key", "Take this key frame away", run("track.key_delete", Value::Null)), !here || track.keys.len() < 2));
                items.push(button("Follow", "Follow the box through the next ten frames, keeping it on its points", run("track.follow", json!({ "frames": 10 }))));
                out.push(group(format!("Key frames of {}", o.name), items));
            }
        }
        if self.following() {
            out.push(button("Stop following", "Stop following and keep the key frames so far", run("track.stop", Value::Null)));
        }
        out.push(group("Recording", vec![action("Choose another folder", "folder", Value::Null, false), button("Close", "Close the recording", run("frame.close", Value::Null))]));
        out
    }

    /// Every panel, whether it is open or not, in the order of
    /// `layout::PANELS`.
    pub fn panels(&self) -> Vec<Panel> {
        vec![
            Panel { id: "tools", title: "View".into(), widgets: self.tools_panel() },
            Panel { id: "measure", title: "Measure".into(), widgets: self.measure_panel() },
            Panel { id: "look", title: "Look".into(), widgets: self.look_panel() },
            Panel { id: "clip", title: "Clip".into(), widgets: self.clip_panel() },
            Panel { id: "files", title: "Files".into(), widgets: self.files_panel() },
            Panel { id: "keys", title: "Keys".into(), widgets: self.keys_panel() },
            Panel { id: "settings", title: "Settings".into(), widgets: self.settings_panel() },
            Panel { id: "frames", title: "Frames".into(), widgets: self.frames_panel() },
            Panel { id: "draw", title: "Draw".into(), widgets: self.draw_panel() },
            Panel { id: "history", title: "History".into(), widgets: self.history_panel() },
            Panel { id: "labels", title: "Labels".into(), widgets: self.labels_panel() },
            Panel { id: "attributes", title: "Attributes".into(), widgets: self.attributes_panel() },
            Panel { id: "validation", title: self.validation_title(), widgets: self.validation_panel() },
            Panel { id: "photo", title: "Photo".into(), widgets: self.photo_panel() },
            Panel { id: "tasks", title: "Tasks".into(), widgets: self.tasks_panel() },
            Panel { id: "review", title: self.review_title(), widgets: self.review_panel() },
            Panel { id: "metrics", title: "Metrics".into(), widgets: self.metrics_panel() },
            Panel { id: "survey", title: "Survey".into(), widgets: self.survey_panel() },
            Panel { id: "results", title: "Results".into(), widgets: self.results_panel() },
            Panel { id: "agents", title: "Agents".into(), widgets: self.agents_panel() },
        ]
    }

    pub(crate) fn panels_snapshot(&self) -> Value {
        serde_json::to_value(self.panels()).unwrap_or(Value::Null)
    }

    fn draft_mut(&mut self) -> Result<&mut Ramp, String> {
        self.ramp_draft.as_mut().ok_or_else(|| "No colour ramp is being edited.".to_string())
    }

    /// Change the ramp being edited; the cloud shows it straight away.
    fn draft_edit(&mut self, change: impl FnOnce(&mut Vec<Stop>) -> Result<(), String>) -> Result<(), String> {
        let draft = self.draft_mut()?;
        let mut stops = draft.stops().to_vec();
        change(&mut stops)?;
        *draft = Ramp::new(draft.name(), stops);
        self.touch("look");
        Ok(())
    }

    /// Run a command that belongs to the panels themselves. `None` when `id`
    /// is not one.
    pub(crate) fn panel_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let index = || args.get("index").and_then(Value::as_u64).map(|i| i as usize).ok_or_else(|| "This needs a stop \"index\".".to_string());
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
            "ramp.edit" => {
                let current = ramp::find(&self.ramp, &self.ramps).or_else(|| ramp::find(ramp::DEFAULT, &[])).cloned();
                match current {
                    Some(current) => {
                        // A built-in ramp is edited as a copy with a name of its own.
                        let name = if ramp::is_builtin(current.name()) {
                            let base = format!("{} copy", current.name());
                            (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") }).find(|n| ramp::find(n, &self.ramps).is_none()).unwrap_or(base)
                        } else {
                            current.name().to_string()
                        };
                        self.ramp_draft = Some(Ramp::new(&name, current.stops().to_vec()));
                        self.touch("look");
                        Ok(())
                    }
                    None => Err("There is no ramp to edit.".into()),
                }
            }
            "ramp.draft_stop" => (|| {
                let i = index()?;
                let at = match args.get("at") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(v.as_f64().filter(|a| a.is_finite()).ok_or("\"at\" must be a number from 0 to 1.")? as f32),
                };
                let rgb: Option<[u8; 3]> = match args.get("rgb") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(serde_json::from_value(v.clone()).map_err(|_| "\"rgb\" must be three numbers from 0 to 255.")?),
                };
                self.draft_edit(|stops| {
                    let stop = stops.get_mut(i).ok_or("There is no such stop.")?;
                    stop.0 = at.unwrap_or(stop.0);
                    stop.1 = rgb.unwrap_or(stop.1);
                    Ok(())
                })
            })(),
            "ramp.draft_add" => self.draft_edit(|stops| {
                if stops.len() >= MAX_STOPS {
                    return Err(format!("A ramp has {MAX_STOPS} stops at most."));
                }
                // Into the middle of the widest gap, in the colour between.
                let widest = (0..stops.len().saturating_sub(1)).max_by(|&a, &b| (stops[a + 1].0 - stops[a].0).total_cmp(&(stops[b + 1].0 - stops[b].0)));
                let stop = match widest {
                    Some(i) => ((stops[i].0 + stops[i + 1].0) / 2.0, mix(stops[i].1, stops[i + 1].1)),
                    None => (1.0, stops.first().map_or([255, 255, 255], |s| s.1)),
                };
                stops.push(stop);
                Ok(())
            }),
            "ramp.draft_remove" => index().and_then(|i| {
                self.draft_edit(|stops| {
                    if stops.len() <= 2 {
                        return Err("A ramp needs two stops at least.".into());
                    }
                    if i >= stops.len() {
                        return Err("There is no such stop.".into());
                    }
                    stops.remove(i);
                    Ok(())
                })
            }),
            "ramp.draft_name" => match args.get("name").and_then(Value::as_str).map(str::trim) {
                Some(name) if !name.is_empty() => self.draft_mut().map(|draft| *draft = Ramp::new(name, draft.stops().to_vec())).map(|()| self.touch("look")),
                _ => Err("A colour ramp needs a name.".into()),
            },
            "ramp.draft_save" => match self.ramp_draft.clone() {
                Some(draft) => self.run("ramp.save", &json!({ "name": draft.name(), "stops": draft.stops() })).map(|_| {
                    self.ramp_draft = None;
                    self.touch("look");
                }),
                None => Err("No colour ramp is being edited.".into()),
            },
            "ramp.draft_cancel" => {
                self.ramp_draft = None;
                self.touch("look");
                Ok(())
            }
            "keys.filter" => {
                self.keys_filter = args.get("text").and_then(Value::as_str).unwrap_or("").chars().take(80).collect();
                self.panels_rev = self.panels_rev.wrapping_add(1);
                Ok(())
            }
            // What the lists show is the person's view, not the project:
            // only the panels change.
            "draw.list_fold" | "draw.list_more" | "validation.more" => {
                let done = match id {
                    "draw.list_fold" => self.list_fold(args),
                    "draw.list_more" => self.list_more(args),
                    _ => self.findings_more(args),
                };
                if done.is_ok() {
                    self.panels_rev = self.panels_rev.wrapping_add(1);
                }
                done
            }
            "keys.capture" => match args.get("id").and_then(Value::as_str).and_then(command::find) {
                Some(spec) => {
                    self.capturing = Some(spec.id);
                    self.panels_rev = self.panels_rev.wrapping_add(1);
                    Ok(())
                }
                None => Err("There is no such command.".into()),
            },
            "keys.capture_stop" => {
                self.capturing = None;
                self.panels_rev = self.panels_rev.wrapping_add(1);
                Ok(())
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
    use super::{group_thousands, mix};

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1000), "1,000");
        assert_eq!(group_thousands(1234567), "1,234,567");
    }

    #[test]
    fn colours_mix_halfway() {
        assert_eq!(mix([0, 100, 255], [255, 100, 0]), [127, 100, 127]);
    }
}
