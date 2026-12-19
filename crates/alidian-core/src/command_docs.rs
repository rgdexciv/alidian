//! What every command takes and what it does to the project, for agents:
//! each argument's name, kind and meaning, an example, and whether the
//! command only changes the view, edits the project, or destroys something.
//! `check` holds a call to this table before it runs, so a misspelt name is
//! refused instead of quietly ignored. The page's own calls are not checked.

use crate::command;
use serde_json::{json, Value};
use std::sync::OnceLock;

/// What a command does to the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Changes only what is shown or in hand: the camera, colours, panels,
    /// the selection, the tool picked up.
    View,
    /// Adds to or changes the project or a cloud.
    Edit,
    /// Removes, replaces, closes or resets something, or changes the user's
    /// own setup (keys, name).
    Destroy,
}

impl Effect {
    pub fn id(self) -> &'static str {
        match self {
            Effect::View => "view",
            Effect::Edit => "edit",
            Effect::Destroy => "destroy",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number,
    Whole,
    Text,
    Bool,
    /// x, y.
    Point2,
    /// x, y, z.
    Point3,
    List,
    Any,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::Number => "number",
            Kind::Whole => "whole number",
            Kind::Text => "text",
            Kind::Bool => "true or false",
            Kind::Point2 => "x, y",
            Kind::Point3 => "x, y, z",
            Kind::List => "list",
            Kind::Any => "anything",
        }
    }

    fn fits(self, v: &Value) -> bool {
        let numbers = |n: usize| v.as_array().is_some_and(|a| a.len() == n && a.iter().all(|x| x.as_f64().is_some_and(f64::is_finite)));
        match self {
            Kind::Number => v.as_f64().is_some_and(f64::is_finite),
            Kind::Whole => v.as_u64().is_some() || v.as_i64().is_some(),
            Kind::Text => v.is_string(),
            Kind::Bool => v.is_boolean(),
            Kind::Point2 => numbers(2),
            Kind::Point3 => numbers(3),
            Kind::List => v.is_array(),
            Kind::Any => true,
        }
    }
}

pub struct Arg {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub about: &'static str,
}

pub struct Doc {
    pub id: &'static str,
    pub args: &'static [Arg],
    /// The arguments of a typical call, as JSON; empty when it takes none.
    pub example: &'static str,
}

use Kind::{Any, Bool, List, Number as N, Point3 as P3, Text as T, Whole as W};

const fn r(name: &'static str, kind: Kind, about: &'static str) -> Arg {
    Arg { name, kind, required: true, about }
}

const fn o(name: &'static str, kind: Kind, about: &'static str) -> Arg {
    Arg { name, kind, required: false, about }
}

const fn d(id: &'static str, args: &'static [Arg], example: &'static str) -> Doc {
    Doc { id, args, example }
}

const ON: &str = "On or off; left out, it flips.";
const SCENE: &str = "The cloud's number, from the scene topic; left out, the first cloud open.";
const RESULT: &str = "The number of the result whose grid to use, from the analysis topic.";
const GRID: &str = "Which of the result's grids, counting from 0; left out, the first.";
const LINE: &str = "The id of a drawn line; left out, the selected line.";
const POLYGONS: &str = "The ids of drawn polygons; left out, the selected ones.";
const GROUND: &str = "The ground to measure heights from: {\"result\": n, \"grid\": k} naming a DTM.";

/// Commands that take arguments. Every other command takes none.
static TABLE: &[Doc] = &[
    d("view.zoom", &[r("factor", N, "Below 1 zooms in, above 1 zooms out; must be above zero.")], r#"{"factor": 0.5}"#),
    d("view.frame", &[o("min", P3, "One corner of the place: x, y, z."), o("max", P3, "The opposite corner."), o("center", P3, "Or the place's middle."), o("radius", N, "With a middle, how far round it, in metres.")], r#"{"min": [512014, 4649014, 100], "max": [512018, 4649017, 101]}"#),
    d("view.grid", &[o("on", Bool, ON)], r#"{"on": true}"#),
    d("view.split", &[r("count", W, "How many views, 1 to 4.")], r#"{"count": 2}"#),
    d("view.link", &[o("on", Bool, ON)], r#"{"on": true}"#),
    d("view.motion", &[o("on", Bool, "Glide between views (true) or jump (false); left out, it flips.")], r#"{"on": false}"#),
    d("view.hide_noise", &[o("on", Bool, ON)], r#"{"on": true}"#),
    d("view.budget", &[r("points", W, "Points drawn a frame at most, 10,000 to 50,000,000.")], r#"{"points": 2000000}"#),
    d("import.large_above", &[r("points", W, "Files with more points than this are indexed in parts.")], r#"{"points": 20000000}"#),
    d("look.round_points", &[o("on", Bool, ON)], r#"{"on": true}"#),
    d("look.point_size", &[r("px", N, "Point size in pixels, 1 to 64.")], r#"{"px": 3}"#),
    d("color.mode", &[r("mode", T, "How the cloud is coloured: an id from the look topic's modes, such as rgb, height, intensity, class.")], r#"{"mode": "height"}"#),
    d("color.ramp", &[r("name", T, "A colour ramp's name, from the look topic.")], r#"{"name": "Viridis"}"#),
    d("color.range", &[r("min", N, "The value the ramp starts at, in the mode's units."), r("max", N, "The value the ramp ends at.")], r#"{"min": 100, "max": 120}"#),
    d("color.single", &[r("rgb", List, "Three whole numbers from 0 to 255.")], r#"{"rgb": [222, 226, 232]}"#),
    d("ramp.save", &[r("name", T, "The ramp's name."), r("stops", List, "Positions from 0 to 1, each with a colour: [[0, [0, 0, 255]], [1, [255, 0, 0]]].")], r#"{"name": "Mine", "stops": [[0, [0, 0, 255]], [1, [255, 0, 0]]]}"#),
    d("ramp.delete", &[r("name", T, "The name of a ramp the user made.")], r#"{"name": "Mine"}"#),
    d("ramp.draft_stop", &[r("index", W, "Which stop of the ramp being edited, counting from 0."), o("at", N, "Its new position, 0 to 1."), o("rgb", List, "Its new colour, three numbers from 0 to 255.")], r#"{"index": 0, "at": 0.2}"#),
    d("ramp.draft_remove", &[r("index", W, "Which stop to remove, counting from 0.")], r#"{"index": 1}"#),
    d("ramp.draft_name", &[r("name", T, "The name for the ramp being edited.")], r#"{"name": "Mine"}"#),
    d("look.edl", &[r("strength", N, "Depth shading from 0 (off) to 3.")], r#"{"strength": 1}"#),
    d("look.adaptive", &[o("on", Bool, ON)], r#"{"on": true}"#),
    d("look.theme", &[r("name", T, "dark or light.")], r#"{"name": "dark"}"#),
    d(
        "seg.paint",
        &[
            o("label", Any, "A points label's id or name (Ground, Building, ...); null clears what is painted inside. Required."),
            o("min", Kind::Point2, "One corner of a box in plan: [x, y]."),
            o("max", Kind::Point2, "The opposite corner."),
            o("polygon", List, "Or an outline: corners [[x, y], ...]."),
            o("z", Kind::Point2, "Only points from this height to that: [low, high]."),
            o("classes", List, "Only points of these LAS classes, such as [2] for ground."),
            o("scene", W, SCENE),
        ],
        r#"{"min": [512009, 4649009], "max": [512013, 4649013], "label": "Building"}"#,
    ),
    d("seg.radius", &[r("px", N, "The brush's radius in pixels.")], r#"{"px": 20}"#),
    d("seg.ground", &[r("mode", T, "Which points painting takes: any, only (ground only) or skip (not the ground).")], r#"{"mode": "any"}"#),
    d(
        "draw.add",
        &[
            r("shape", Any, "What to draw: {\"kind\": \"polyline\" | \"polygon\" | \"spline\", \"points\": [[x, y, z], ...]}, {\"kind\": \"arc\", \"points\": [start, through, end]}, or {\"kind\": \"cuboid\", \"center\": [x, y, z], \"size\": [length, width, height], \"yaw\": degrees}."),
            o("name", T, "Its name; left out, its label's or the tool's next, such as Car 3."),
            o("label", T, "A label's id or name, from the labels topic, of the shape's kind (a line, polygon or box label)."),
        ],
        r#"{"shape": {"kind": "polygon", "points": [[512003, 4649003, 100], [512009, 4649003, 100], [512009, 4649009, 100]]}, "label": "Crosswalk"}"#,
    ),
    d("draw.select", &[r("id", T, "The id of a drawn object, from the draw topic."), o("add", Bool, "Add to the selection instead of replacing it.")], r#"{"id": "obj-line"}"#),
    d("draw.rename", &[r("id", T, "The id of a drawn object."), o("name", T, "Its new name.")], r#"{"id": "obj-line", "name": "Kerb"}"#),
    d(
        "draw.list_fold",
        &[o("label", T, "The group of the Draw panel's list, by its label's id from the labels topic; left out, the objects with no label."), o("open", Bool, "Open (true) or closed (false); left out, it flips.")],
        r#"{"label": "car", "open": true}"#,
    ),
    d("draw.list_more", &[o("label", T, "The group of the Draw panel's list, by its label's id from the labels topic; left out, the objects with no label.")], r#"{"label": "car"}"#),
    d(
        "draw.update",
        &[
            r("id", T, "The id of a drawn box."),
            o("size_x", N, "Its length in metres."),
            o("size_y", N, "Its width in metres."),
            o("size_z", N, "Its height in metres; the floor stays where it is."),
            o("yaw", N, "Its heading in degrees from the x axis."),
            o("cx", N, "Its centre's x."),
            o("cy", N, "Its centre's y."),
            o("cz", N, "Its centre's z."),
        ],
        r#"{"id": "obj-box", "size_z": 5}"#,
    ),
    d("draw.offset", &[o("distance", N, "Metres to the left of the line's direction (negative to the right); left out, the distance set before.")], r#"{"distance": 1.5}"#),
    d("draw.offset_distance", &[r("m", N, "The distance offsets use, in metres.")], r#"{"m": 1.5}"#),
    d("draw.z_set", &[r("z", N, "The height every corner of the selection gets.")], r#"{"z": 100}"#),
    d("draw.flatten", &[o("plane", Bool, "True to lay the selection on its best-fit plane."), o("z", N, "Or the height to flatten it to.")], r#"{"z": 100}"#),
    d("draw.tolerance", &[r("m", N, "How finely curves are drawn, 0.001 to 1 metres.")], r#"{"m": 0.05}"#),
    d("snap.set", &[r("kind", T, "What to snap to: a kind from the draw topic's snaps, such as point, corner, edge, ground."), r("on", Bool, "On or off.")], r#"{"kind": "corner", "on": true}"#),
    d("snap.tolerance", &[r("px", N, "How near the pointer must be to snap, 2 to 40 pixels.")], r#"{"px": 12}"#),
    d("snap.angle", &[r("deg", N, "The angle step lines are held to, 1 to 90 degrees.")], r#"{"deg": 15}"#),
    d("edit.undo_to", &[r("step", N, "How many steps of the history stay done.")], r#"{"step": 0}"#),
    d("label.pick", &[o("id", T, "A label's id, from the labels topic; left out, no label."), o("geometry", T, "Which kind of drawing it is for: points, polyline, polygon or cuboid; left out, the tool in hand's.")], r#"{"id": "car", "geometry": "cuboid"}"#),
    d("label.assign", &[o("id", T, "The label the selected objects get; left out, none.")], r#"{"id": "car"}"#),
    d("label.edit", &[o("id", T, "The label to edit in the Labels panel; left out, stop editing.")], r#"{"id": "car"}"#),
    d("label.class_add", &[o("geometry", T, "Which kind of drawing the new label is for: points, polyline, polygon or cuboid.")], r#"{"geometry": "polygon"}"#),
    d("label.class_set", &[r("id", T, "The label's id."), r("field", T, "What to change: name, color, style, key or geometry."), o("value", Any, "Its new value.")], r#"{"id": "car", "field": "name", "value": "Car"}"#),
    d("label.class_delete", &[r("id", T, "The label's id.")], r#"{"id": "car"}"#),
    d("label.template", &[r("class", T, "The label's id."), o("kind", T, "The label files it is for: kitti or nuscenes."), o("name", T, "The name the label files write for it."), o("skip", Bool, "True to leave this label out of the label files.")], r#"{"class": "car", "name": "Car"}"#),
    d("photo.size", &[r("w", N, "The photo's width in pixels."), r("h", N, "The photo's height in pixels."), o("camera", W, "Which camera, counting from 0; left out, the one shown.")], r#"{"w": 1242, "h": 375}"#),
    d("attr.set", &[r("key", T, "The attribute's key, from the labels topic."), o("value", Any, "Its value for the selected objects; left out, cleared.")], r#"{"key": "occluded", "value": true}"#),
    d("attr.spec_add", &[o("kind", T, "The kind of the new attribute: text, number, choice or flag.")], r#"{"kind": "flag"}"#),
    d("attr.spec_set", &[r("key", T, "The attribute's key."), r("field", T, "What to change: name, kind, required, options or classes."), o("value", Any, "Its new value.")], r#"{"key": "occluded", "field": "required", "value": true}"#),
    d("attr.spec_delete", &[r("key", T, "The attribute's key.")], r#"{"key": "occluded"}"#),
    d("link.start", &[r("kind", T, "The kind of link the next object clicked gets, from the labels topic.")], r#"{"kind": "follows"}"#),
    d("link.add", &[r("kind", T, "The kind of link."), r("to", T, "The id of the object the selection is linked to.")], r#"{"kind": "follows", "to": "obj-box"}"#),
    d("link.remove", &[r("kind", T, "The kind of link."), r("to", T, "The id of the object at the link's other end.")], r#"{"kind": "follows", "to": "obj-box"}"#),
    d("validation.rule", &[r("rule", Any, "The rule: missing_attribute, link_count, link_target, z_spike, self_crossing, duplicate_vertex, box_size or track_gap."), r("on", Bool, "On or off.")], r#"{"rule": "missing_attribute", "on": true}"#),
    d("validation.setting", &[r("name", T, "The setting: z_spike_m, duplicate_mm or track_gap_frames."), r("value", N, "Its new value.")], r#"{"name": "z_spike_m", "value": 0.5}"#),
    d("validation.more", &[r("rule", Any, "The rule to list more findings of: missing_attribute, link_count, link_target, z_spike, self_crossing, duplicate_vertex, box_size or track_gap.")], r#"{"rule": "box_size"}"#),
    d("validation.go", &[r("object", T, "The id of the object to select and show."), o("frame", W, "The frame it is in, counting from 0.")], r#"{"object": "obj-box"}"#),
    d("photo.camera", &[r("index", W, "Which camera's photo to show, counting from 0.")], r#"{"index": 0}"#),
    d("photo.click", &[r("u", N, "The place clicked in the photo, x in its pixels."), r("v", N, "And y in its pixels.")], r#"{"u": 600, "v": 200}"#),
    d("track.follow", &[o("frames", W, "How many frames ahead the selected box is followed, 1 to 1000; left out, 10.")], r#"{"frames": 10}"#),
    d("prelabel.accept", &[r("i", W, "Which proposal, counting from 0.")], r#"{"i": 0}"#),
    d("prelabel.reject", &[r("i", W, "Which proposal, counting from 0.")], r#"{"i": 0}"#),
    d("who.set", &[o("name", T, "The name written beside every change."), o("role", T, "The hat: annotator, reviewer or lead.")], r#"{"name": "Mia", "role": "lead"}"#),
    d("task.split_frames", &[o("per", W, "Frames a task; left out, 10.")], r#"{"per": 10}"#),
    d("task.split_area", &[o("columns", W, "Tasks across; left out, 2."), o("rows", W, "Tasks down; left out, 2.")], r#"{"columns": 2, "rows": 2}"#),
    d("task.open", &[r("id", T, "The task's id, from the work topic.")], r#"{"id": "t1"}"#),
    d("task.act", &[r("action", T, "start, submit, review, accept, reject or reopen, on the open task.")], r#"{"action": "start"}"#),
    d("task.assign", &[r("id", T, "The task's id."), o("name", T, "Who it is for; empty for no one.")], r#"{"id": "t1", "name": "Mia"}"#),
    d("task.rename", &[r("id", T, "The task's id."), o("name", T, "Its new name.")], r#"{"id": "t1", "name": "North block"}"#),
    d("task.delete", &[r("id", T, "The task's id.")], r#"{"id": "t1"}"#),
    d("task.merge_pick", &[r("task", T, "The task that came back in more than one copy."), r("copy", W, "Which copy to use, counting from 0.")], r#"{"task": "t1", "copy": 0}"#),
    d("review.comment", &[o("kind", T, "The kind of comment, from the work topic; left out, the one drafted."), o("text", T, "What it says; left out, the text drafted.")], r#"{"kind": "wrong_label", "text": "This is a van."}"#),
    d("review.resolve", &[r("id", T, "The comment's id, from the work topic.")], r#"{"id": "c1"}"#),
    d("review.reopen", &[r("id", T, "The comment's id.")], r#"{"id": "c1"}"#),
    d("review.go", &[r("id", T, "The comment's id.")], r#"{"id": "c1"}"#),
    d("review.delete", &[r("id", T, "The comment's id.")], r#"{"id": "c1"}"#),
    d("review.draft", &[o("text", T, "The comment being written."), o("kind", T, "Its kind.")], r#"{"text": "This is a van."}"#),
    d("analysis.run", &[r("job", Any, "The analysis and its settings, such as {\"kind\": \"summary\"}, {\"kind\": \"denoise\"}, {\"kind\": \"classify\"}, {\"kind\": \"dsm\", \"cell\": 1}."), o("scene", W, SCENE)], r#"{"job": {"kind": "summary"}}"#),
    d("analysis.register", &[r("moving", W, "The number of the cloud to move."), r("fixed", W, "The number of the cloud it is brought onto."), o("voxel", N, "The size both are sampled at, in metres; left out, 0.5.")], r#"{"moving": 1, "fixed": 0}"#),
    d("analysis.apply", &[r("result", W, "The number of a registration or georeferencing result whose move to apply to its cloud.")], r#"{"result": 1}"#),
    d("analysis.colour", &[r("files", List, "The orthophoto's files by name, with the world file's text: [{\"name\": \"a.png\"}, {\"name\": \"a.pgw\", \"text\": \"...\"}]."), o("scene", W, "The cloud's number; left out, the one the Survey panel works on.")], r#"{"files": [{"name": "a.png"}, {"name": "a.pgw", "text": "0.5\n0\n0\n-0.5\n512000\n4649020\n"}]}"#),
    d("analysis.dtm", &[o("scene", W, SCENE), o("cell", N, "The cell size in metres; left out, 1."), o("fill", N, "Gaps up to this many metres across are filled; left out, 10.")], r#"{"cell": 1, "fill": 10}"#),
    d("analysis.contours", &[r("result", W, RESULT), o("grid", W, GRID), o("minor", N, "Metres between contours; left out, 1."), o("major", N, "Metres between the heavier ones; left out, 5.")], r#"{"result": 1, "minor": 1, "major": 5}"#),
    d("analysis.breaklines", &[r("result", W, RESULT), o("grid", W, GRID), o("degrees", N, "How sharply the slope must turn; left out, 20.")], r#"{"result": 1, "degrees": 20}"#),
    d("analysis.profile", &[r("result", W, RESULT), o("grid", W, GRID), o("line", T, LINE), o("step", N, "Metres between the profile's points; left out, half a cell."), o("width", N, "How far to each side the cloud's own points are taken, in metres; left out, 1.")], r#"{"result": 1, "line": "obj-line"}"#),
    d("analysis.sections", &[r("result", W, RESULT), o("grid", W, GRID), o("line", T, LINE), o("every", N, "Metres between sections; left out, 20."), o("width", N, "How wide each section is, in metres; left out, 40."), o("step", N, "Metres between a section's points; left out, half a cell.")], r#"{"result": 1, "line": "obj-line", "every": 5, "width": 10}"#),
    d("analysis.volume", &[r("result", W, RESULT), o("grid", W, GRID), o("polygons", List, POLYGONS), o("level", N, "The level to measure against, in metres."), o("against", Any, "Or another surface: {\"result\": n, \"grid\": k}.")], r#"{"result": 1, "polygons": ["obj-poly"], "level": 100}"#),
    d("analysis.stockpiles", &[r("result", W, RESULT), o("grid", W, GRID), o("polygons", List, POLYGONS), o("level", N, "A level to measure against; left out, each pile's own base."), o("against", Any, "Or another surface: {\"result\": n, \"grid\": k}.")], r#"{"result": 1, "polygons": ["obj-poly"]}"#),
    d("analysis.cutfill", &[r("a", Any, "The first surface: {\"result\": n, \"grid\": k}."), r("b", Any, "The second surface.")], r#"{"a": {"result": 1}, "b": {"result": 1}}"#),
    d("analysis.slope", &[r("result", W, RESULT), o("grid", W, GRID)], r#"{"result": 1}"#),
    d("analysis.drainage", &[r("result", W, RESULT), o("grid", W, GRID), o("threshold", N, "Cells of water that make a stream; left out, 500.")], r#"{"result": 1, "threshold": 50}"#),
    d("analysis.flood", &[r("result", W, RESULT), o("grid", W, GRID), r("level", N, "The water level in metres."), o("from", T, "\"mark\" to flood only what connects to the last Point mark.")], r#"{"result": 1, "level": 101}"#),
    d("analysis.show", &[r("result", W, "The number of the result whose grid to show as a surface."), o("grid", W, GRID)], r#"{"result": 1}"#),
    d("analysis.undo", &[r("result", W, "The number of the result whose change to the cloud is put back.")], r#"{"result": 1}"#),
    d("analysis.remove", &[r("result", W, "The number of the result to remove.")], r#"{"result": 1}"#),
    d("survey.block", &[r("block", T, "processing, terrain, engineering, inspection, extraction or tracking.")], r#"{"block": "terrain"}"#),
    d("survey.cloud", &[r("scene", W, "The number of the cloud the Survey panel works on.")], r#"{"scene": 0}"#),
    d("survey.onto", &[r("scene", W, "The number of the cloud registrations and comparisons go onto.")], r#"{"scene": 0}"#),
    d("survey.earlier", &[r("scene", W, "The number of the earlier scan's cloud, for change detection.")], r#"{"scene": 0}"#),
    d("survey.set", &[r("key", T, "The setting, such as dtm.cell, classify.slope, volume.level, deviation.from."), o("value", Any, "Its value: a number, or for switches true or false.")], r#"{"key": "dtm.cell", "value": 0.5}"#),
    d("survey.grid", &[r("result", W, "The number of the result whose grid the Survey tools use."), o("grid", W, GRID)], r#"{"result": 1}"#),
    d("survey.second", &[r("result", W, "The number of the result whose grid is the second surface."), o("grid", W, GRID)], r#"{"result": 1}"#),
    d(
        "analysis.deviation",
        &[
            o("scene", W, SCENE),
            o("tolerance", N, "Deviations within this many metres are in tolerance; left out, 0.02."),
            o("level", N, "Measure from a level, in metres."),
            o("plane", Any, "Or from a plane: {\"at\": [x, y, z], \"normal\": [x, y, z]}."),
            o("polygon", Bool, "Or true, from the plane fitted inside the selected polygon."),
            o("polygons", List, POLYGONS),
            o("result", W, "Or from a kept grid: the result's number."),
            o("grid", W, GRID),
        ],
        r#"{"level": 100, "tolerance": 0.02}"#,
    ),
    d("analysis.deviation_show", &[r("result", W, "The number of the deviation to show in colour.")], r#"{"result": 1}"#),
    d("analysis.change", &[r("a", Any, "The earlier surface: {\"result\": n, \"grid\": k}."), r("b", Any, "The later surface.")], r#"{"a": {"result": 1}, "b": {"result": 1}}"#),
    d("analysis.verticality", &[o("box", T, "The id of a drawn box round the column; left out, the selected box."), o("scene", W, SCENE)], r#"{"box": "obj-box"}"#),
    d("analysis.flatness", &[o("polygons", List, POLYGONS), o("scene", W, SCENE)], r#"{"polygons": ["obj-poly"]}"#),
    d("analysis.clearance", &[o("line", T, LINE), o("reach", N, "How far from the line to look, in metres; left out, 5."), o("ground", Any, GROUND), o("wires", Bool, "True when the line is a wire: points of the wire itself are left out."), o("scene", W, SCENE)], r#"{"line": "obj-line", "reach": 5}"#),
    d("analysis.encroachment", &[o("polygons", List, POLYGONS), o("above", N, "What stands higher than this many metres is found; left out, 3."), o("ground", Any, GROUND), o("scene", W, SCENE)], r#"{"polygons": ["obj-poly"], "above": 3}"#),
    d("analysis.overbreak", &[o("line", T, LINE), o("radius", N, "The tunnel's design radius in metres; left out, 3."), o("every", N, "Metres between sections; left out, 5."), o("slab", N, "How thick each section's slice is, in metres; left out, 0.5."), o("scene", W, SCENE)], r#"{"line": "obj-line", "radius": 3}"#),
    d("analysis.pavement", &[r("result", W, RESULT), o("grid", W, GRID), o("line", T, LINE), o("every", N, "Metres between cross-sections; left out, 10."), o("width", N, "The road's width in metres; left out, 7.")], r#"{"result": 1, "line": "obj-line"}"#),
    d("analysis.inventory", &[o("polygons", List, POLYGONS), o("above", N, "Only what stands this many metres over the ground; left out, 0.5."), o("ground", Any, GROUND), o("scene", W, SCENE)], r#"{"polygons": ["obj-poly"]}"#),
    d("analysis.curbs", &[r("result", W, RESULT), o("grid", W, GRID), o("low", N, "The lowest step that is a curb, in metres; left out, 0.05."), o("high", N, "The highest; left out, 0.35.")], r#"{"result": 1}"#),
    d("analysis.wires", &[o("polygons", List, POLYGONS), o("above", N, "Only what hangs this many metres over the ground; left out, 3."), o("ground", Any, GROUND), o("scene", W, SCENE)], r#"{"polygons": ["obj-poly"]}"#),
    d("analysis.planes", &[o("polygons", List, POLYGONS), o("least", W, "The fewest points that make a surface; left out, 500."), o("scene", W, SCENE)], r#"{"polygons": ["obj-poly"]}"#),
    d("analysis.progress", &[r("result", W, "The number of the result whose grid is the design surface."), o("grid", W, GRID), o("polygons", List, "The ids of the zones' polygons; left out, the selected ones."), o("tolerance", N, "Within this many metres of the design counts as built; left out, 0.05."), o("scene", W, SCENE)], r#"{"result": 1, "polygons": ["obj-poly"]}"#),
    d("analysis.change_detect", &[r("a", W, "The number of the earlier scan's cloud."), r("b", W, "The number of the later scan's cloud."), o("tolerance", N, "Points nearer than this to the other scan have not changed, in metres; left out, 0.1.")], r#"{"a": 0, "b": 1}"#),
    d("analysis.change_show", &[r("result", W, "The number of the change detection to show in colour.")], r#"{"result": 1}"#),
    d("georef.add_text", &[o("text", T, "A control point as typed: name, x, y, z.")], r#"{"text": "P1, 512000, 4649000, 100"}"#),
    d("georef.add", &[r("x", N, "The control point's true x."), r("y", N, "Its true y."), r("z", N, "Its true z."), o("name", T, "Its name.")], r#"{"x": 512000, "y": 4649000, "z": 100, "name": "P1"}"#),
    d("georef.paste", &[r("text", T, "Control points, a line each: name, x, y, z.")], r#"{"text": "P1, 512000, 4649000, 100\nP2, 512010, 4649000, 100"}"#),
    d("georef.pick", &[r("id", W, "The control point's number, from the analysis topic; it is paired with the last Point mark.")], r#"{"id": 1}"#),
    d("georef.toggle", &[r("id", W, "The control point's number.")], r#"{"id": 1}"#),
    d("georef.remove", &[r("id", W, "The control point's number.")], r#"{"id": 1}"#),
    d("georef.solve", &[o("scene", W, SCENE), o("scale", Bool, "True to let the cloud's size change too; false for a turn and shift only. Left out, true.")], r#"{"scale": false}"#),
    d("crs.set", &[r("horizontal", W, "The system the coordinates are in, by EPSG code: 3121 to 3125 (PRS92 / PTM zones 1 to 5) or 32651 (WGS 84 / UTM 51N); 0 for none. Nothing moves."), o("vertical", W, "3855 for EGM2008 heights; 0 or left out, ellipsoidal.")], r#"{"horizontal": 3123, "vertical": 3855}"#),
    d("crs.convert", &[r("horizontal", W, "The system to convert to, by EPSG code: 3121 to 3125 or 32651. The project must have a system (crs.set)."), o("vertical", W, "3855 for EGM2008 heights; 0 or left out, ellipsoidal.")], r#"{"horizontal": 32651, "vertical": 3855}"#),
    d(
        "crs.point",
        &[
            o("text", T, "The point as typed: the system, a colon, then latitude, longitude[, height] for WGS84 or PRS92 (decimal or d m s), or easting, northing[, height]."),
            o("point", P3, "The point as x, y, z: longitude, latitude and height for a geographic system."),
            o("from", W, "The point's system, by EPSG code: 4326, 4683, 32651, 3121 to 3125."),
            o("from_vertical", W, "Its heights: 3855 for EGM2008, 0 for ellipsoidal; left out, ellipsoidal for latitude and longitude, EGM2008 for a grid."),
            o("to", W, "The system to convert to; left out, the project's (or WGS 84)."),
            o("to_vertical", W, "Its heights: 3855 or 0."),
        ],
        r#"{"text": "PRS92: 14 22 28.61221, 121 00 55.86565, 15.386"}"#,
    ),
    d(
        "crs.file",
        &[
            r("name", T, "The open cloud, by its name as the Files panel shows it."),
            r("horizontal", W, "The system its file is in, by EPSG code: 3121 to 3125, 32651, 4326 or 4683. When it is not the project's, the cloud is converted to the project's (the project needs a system: crs.set)."),
            o("vertical", W, "3855 for EGM2008 heights; 0 or left out, ellipsoidal."),
        ],
        r#"{"name": "site.las", "horizontal": 32651, "vertical": 3855}"#,
    ),
    d("crs.choose", &[o("horizontal", Any, "The system picked in the panel: an EPSG code or the option's text."), o("vertical", Any, "The heights picked: 3855 or 0, or the option's text.")], r#"{"horizontal": 3123}"#),
    d("measure.add", &[r("kind", T, "point, distance, path, area, height, angle or slope."), r("points", List, "Its points in world coordinates, each [x, y, z]: 1 for a point; 2 for a distance, height or slope; 3 for an angle (the corner in the middle); 2 or more for a path; 3 or more for an area."), o("name", T, "Its name; left out, the kind's next, such as Distance 3.")], r#"{"kind": "distance", "points": [[512000, 4649000, 100], [512003, 4649004, 100]]}"#),
    d("measure.delete", &[r("id", W, "The measurement's number, from the measure topic.")], r#"{"id": 1}"#),
    d("measure.rename", &[r("id", W, "The measurement's number."), r("name", T, "Its new name.")], r#"{"id": 1, "name": "Slab"}"#),
    d("units.set", &[o("feet", Bool, "True for feet, false for metres."), o("decimals", W, "Decimals shown, 0 to 6.")], r#"{"feet": false, "decimals": 3}"#),
    d("clip.box", &[o("center", P3, "The box's middle; left out, the cloud's."), o("half", P3, "Half its size along x, y and z, in metres."), o("yaw", N, "Its heading in degrees.")], r#"{"center": [512010, 4649010, 100], "half": [5, 5, 3]}"#),
    d("clip.slab", &[o("point", P3, "A place the slice passes through; left out, the cloud's middle."), o("normal", P3, "The direction the slice faces; left out, across the view."), o("thickness", N, "Its thickness in metres.")], r#"{"point": [512010, 4649010, 100], "normal": [1, 0, 0], "thickness": 1}"#),
    d("clip.height", &[o("min", N, "The lowest height kept."), o("max", N, "The highest height kept.")], r#"{"min": 99, "max": 101}"#),
    d("clip.polygon", &[r("ring", List, "The outline's corners as x, y pairs, three at least.")], r#"{"ring": [[512002, 4649002], [512010, 4649002], [512010, 4649010]]}"#),
    d("clip.from_area", &[r("id", W, "The number of an area measurement to make the outline from.")], r#"{"id": 1}"#),
    d(
        "clip.update",
        &[
            r("id", W, "The clip's number, from the clip topic."),
            o("name", T, "Its name."),
            o("keep", T, "inside or outside."),
            o("center", P3, "A box's middle."),
            o("half", P3, "Half a box's size."),
            o("size_x", N, "A box's whole size along x."),
            o("size_y", N, "A box's whole size along y."),
            o("size_z", N, "A box's whole size along z."),
            o("yaw", N, "A box's heading in degrees."),
            o("point", P3, "A place a slice passes through."),
            o("normal", P3, "The direction a slice faces."),
            o("thickness", N, "A slice's thickness."),
            o("min", N, "A height range's lowest."),
            o("max", N, "A height range's highest."),
        ],
        r#"{"id": 1, "keep": "outside"}"#,
    ),
    d("clip.toggle", &[r("id", W, "The clip's number.")], r#"{"id": 1}"#),
    d("clip.invert", &[r("id", W, "The clip's number.")], r#"{"id": 1}"#),
    d("clip.delete", &[o("id", W, "The clip's number.")], r#"{"id": 1}"#),
    d("layout.move", &[r("panel", T, "The panel to move, from the layout topic's panels."), r("target", T, "The panel, or \"view\", it goes beside."), r("side", T, "left, right, top, bottom, or center to become a tab of the target.")], r#"{"panel": "measure", "target": "view", "side": "right"}"#),
    d("layout.resize", &[r("path", List, "Which divider: the way down the layout to it, a list of 0s and 1s."), r("ratio", N, "Where the divider sits, 0 to 1.")], r#"{"path": [], "ratio": 0.7}"#),
    d("layout.close", &[r("panel", T, "The panel's id.")], r#"{"panel": "keys"}"#),
    d("layout.open", &[r("panel", T, "The panel's id.")], r#"{"panel": "keys"}"#),
    d("layout.activate", &[r("panel", T, "The panel's id.")], r#"{"panel": "measure"}"#),
    d("layout.save", &[r("name", T, "The layout's name.")], r#"{"name": "Survey"}"#),
    d("layout.load", &[r("name", T, "A saved layout's name.")], r#"{"name": "Survey"}"#),
    d("layout.delete", &[r("name", T, "A saved layout's name.")], r#"{"name": "Survey"}"#),
    d("export.format", &[r("format", T, "las, ply, pcd or xyz.")], r#"{"format": "las"}"#),
    d("export.scene", &[o("name", T, "The cloud's name."), o("id", W, "Or its number.")], r#"{"id": 0}"#),
    d("frame.goto", &[r("frame", N, "The frame to show, counting from 1.")], r#"{"frame": 1}"#),
    d("frame.accumulate", &[r("count", N, "How many frames are laid over one another.")], r#"{"count": 3}"#),
    d("frame.fps", &[r("fps", N, "Frames a second when playing.")], r#"{"fps": 10}"#),
    d("scene.close", &[r("id", W, "The cloud's number, from the scene topic.")], r#"{"id": 0}"#),
    d("palette.query", &[r("text", T, "What to search the command list for.")], r#"{"text": "dtm"}"#),
    d("palette.move", &[r("delta", W, "Rows to move down (negative, up).")], r#"{"delta": 1}"#),
    d("job.dismiss", &[r("id", W, "The file's job number, from the jobs topic.")], r#"{"id": 1}"#),
    d("job.column", &[r("id", W, "The text file's job number."), r("column", W, "Which column, counting from 0."), r("role", T, "What it holds: x, y, z, intensity, r, g, b, class or skip.")], r#"{"id": 1, "column": 3, "role": "intensity"}"#),
    d("job.reread", &[r("id", W, "The text file's job number.")], r#"{"id": 1}"#),
    d("keys.bind", &[r("id", T, "The command's id."), r("chord", T, "The key, such as Ctrl+Shift+D.")], r#"{"id": "view.fit", "chord": "Shift+F"}"#),
    d("keys.unbind", &[r("id", T, "The command's id."), r("chord", T, "The key to take from it.")], r#"{"id": "view.fit", "chord": "F"}"#),
    d("keys.reset", &[o("id", T, "One command's id; left out, every key.")], r#"{"id": "view.fit"}"#),
    d("keys.profile_save", &[r("name", T, "The profile's name.")], r#"{"name": "Mine"}"#),
    d("keys.profile_use", &[r("name", T, "A saved profile's name.")], r#"{"name": "Mine"}"#),
    d("keys.profile_delete", &[r("name", T, "A saved profile's name.")], r#"{"name": "Mine"}"#),
    d("keys.filter", &[o("text", T, "What the Keys panel is narrowed to.")], r#"{"text": "zoom"}"#),
    d(
        "query.ask",
        &[
            r("ask", Any, "The question: {\"query\": \"height\", \"at\": [x, y], \"radius\"?}, {\"query\": \"region\", \"min\": [x, y], \"max\": [x, y] | \"polygon\": [[x, y], ...], \"z\"?: [low, high]}, {\"query\": \"section\", \"line\": [[x, y], ...], \"width\"?, \"step\"?}, {\"query\": \"nearest\", \"to\": [x, y, z]}, {\"query\": \"classes\"}, or {\"query\": \"sample\", (a place), \"count\"?}."),
            o("scene", W, SCENE),
        ],
        r#"{"ask": {"query": "classes"}}"#,
    ),
    d("recipe.run", &[r("name", T, "The recipe's name, from the agents topic's recipes."), o("values", Any, "Values the recipe needs, such as {\"level\": 100}."), o("scene", W, "The cloud it works on; left out, the first cloud open.")], r#"{"name": "Topo survey"}"#),
    d("recipe.record_stop", &[r("name", T, "The name to keep the recipe under."), o("about", T, "What it does, in a sentence.")], r#"{"name": "My terrain"}"#),
    d("recipe.save", &[r("recipe", Any, "{\"name\", \"about\"?, \"steps\": [{\"run\": command id, \"args\"?: {...}}]}; \"$last:Title\" names a result made earlier in the run, \"$value:name\" a value given to recipe.run.")], r#"{"recipe": {"name": "Mine", "steps": [{"run": "analysis.dtm", "args": {"cell": 1}}]}}"#),
    d("recipe.delete", &[r("name", T, "The name of a recipe kept by the user.")], r#"{"name": "Mine"}"#),
    d("agents.allow", &[o("on", Bool, "Allow agents (true) or not (false); left out, it flips."), o("port", W, "The local port the server listens on for this tab, 1024 to 65535; left out, as it is.")], r#"{"on": true}"#),
    d("agents.level", &[r("level", T, "look (read and look only), work (everything but what removes or replaces) or full (everything).")], r#"{"level": "work"}"#),
    d("agents.watch", &[o("on", Bool, "Show agents' work as it happens (true) or not (false); left out, it flips.")], r#"{"on": true}"#),
    d("agents.follow", &[o("on", Bool, "Let the view follow agents' work (true) or not (false); left out, it flips. Either ends a pause.")], r#"{"on": true}"#),
    d("agents.locate", &[r("step", W, "The step's number, as the agents topic lists it.")], r#"{"step": 12}"#),
    d("draw.copy_to", &[r("id", W, "The other project's tab, by its id from alidian_status (projects): its clouds must be in the same place."), o("which", T, "selected (the default) or all.")], r#"{"id": 2, "which": "all"}"#),
    d("labels.copy_from", &[r("id", W, "The other project's tab, by its id from alidian_status (projects)."), o("mode", T, "add (the labels this list lacks; the default) or replace (use its list instead).")], r#"{"id": 2, "mode": "add"}"#),
    d("project.switch", &[r("id", W, "The project's tab, by its id from alidian_status (projects) or the tabs.")], r#"{"id": 2}"#),
    d("project.close", &[o("id", W, "The tab to close; left out, the one you are in."), o("force", Bool, "Close even with changes not saved to a file.")], r#"{"id": 2}"#),
    d("project.rename", &[r("name", T, "The project's name on its tab; empty, it is named after its first cloud."), o("id", W, "The tab; left out, the one you are in.")], r#"{"name": "Bridge survey"}"#),
    d("project.move", &[r("id", W, "The tab to move."), r("to", W, "Its new place along the strip, from 0.")], r#"{"id": 2, "to": 0}"#),
    d("keys.capture", &[r("id", T, "The command that gets the next key pressed.")], r#"{"id": "view.fit"}"#),
];

/// Every command's documentation, those that take no arguments included.
fn all() -> &'static [Doc] {
    static ALL: OnceLock<Vec<Doc>> = OnceLock::new();
    ALL.get_or_init(|| {
        command::all()
            .iter()
            .map(|spec| match TABLE.iter().find(|doc| doc.id == spec.id) {
                Some(doc) => Doc { id: doc.id, args: doc.args, example: doc.example },
                None => Doc { id: spec.id, args: &[], example: "" },
            })
            .collect()
    })
}

pub fn doc(id: &str) -> Option<&'static Doc> {
    all().iter().find(|doc| doc.id == id)
}

/// The ids the table names, to find entries left behind by a removed command.
pub fn documented() -> impl Iterator<Item = &'static str> {
    TABLE.iter().map(|doc| doc.id)
}

/// Whether a command takes an argument of this name.
pub fn known(id: &str, name: &str) -> bool {
    doc(id).is_some_and(|doc| doc.args.iter().any(|arg| arg.name == name))
}

/// What a command does to the project.
pub fn effect(id: &str) -> Effect {
    const DESTROYS: &[&str] = &["scene.close", "job.dismiss", "frame.close", "who.set", "keys.bind", "keys.unbind", "keys.capture", "keys.profile_save", "keys.profile_use"];
    const VIEWS: &[&str] = &[
        "tool.select",
        "measure.back",
        "draw.back",
        "measure.distance",
        "measure.path",
        "measure.area",
        "measure.height",
        "measure.angle",
        "measure.slope",
        "measure.point",
        "draw.polyline",
        "draw.polygon",
        "draw.cuboid",
        "draw.arc",
        "draw.spline",
        "draw.edit",
        "draw.cut",
        "seg.brush",
        "seg.lasso",
        "seg.box",
        "seg.radius",
        "seg.ground",
        "draw.select",
        "draw.select_all",
        "draw.select_none",
        "draw.list_fold",
        "draw.list_more",
        "validation.more",
        "draw.offset_distance",
        "draw.tolerance",
        "label.pick",
        "label.edit",
        "validation.go",
        "review.go",
        "review.draft",
        "photo.camera",
        "link.start",
        "link.stop",
        "track.stop",
        "analysis.show",
        "analysis.hide",
        "analysis.deviation_show",
        "analysis.change_show",
        "ramp.edit",
        "keys.filter",
        "keys.capture_stop",
        "survey.breakline",
        "crs.choose",
        "crs.point",
    ];
    // Settings the user keeps (units, how files are read, the point budget,
    // a saved layout) and starting a recording change more than the view.
    const SETUP: &[&str] = &["units.set", "import.large_above", "view.budget", "layout.save", "recipe.record"];
    let ends = |tails: &[&str]| tails.iter().any(|tail| id.ends_with(tail));
    let starts = |heads: &[&str]| heads.iter().any(|head| id.starts_with(head));
    if ends(&[".delete", ".clear", ".remove", ".reset", "_delete", ".reject_all"]) || DESTROYS.contains(&id) || id == "agents.level" || id == "agents.allow" || id == "project.close" {
        Effect::Destroy
    } else if SETUP.contains(&id) {
        Effect::Edit
    } else if VIEWS.contains(&id) || starts(&["query.", "view.", "nav.", "look.", "color.", "layout.", "palette.", "snap.", "ramp.draft_", "label.key_", "export.", "frame.", "survey."]) || matches!(id, "agents.stop" | "agents.resume" | "agents.watch" | "agents.follow" | "agents.locate" | "project.switch" | "project.next" | "project.previous" | "project.close_cancel") || id.starts_with("project.tab_") {
        Effect::View
    } else {
        Effect::Edit
    }
}

/// Whether a command does anything only with a cloud open.
pub fn needs_cloud(id: &str) -> bool {
    ["analysis.", "survey.", "measure.", "seg.", "clip.", "frame.", "export.", "georef.", "prelabel.", "photo.", "track.", "query.", "scene."].iter().any(|head| id.starts_with(head)) || matches!(id, "draw.polyline" | "draw.polygon" | "draw.cuboid" | "draw.arc" | "draw.spline" | "draw.z_ground" | "view.fit" | "view.frame")
}

/// Hold a call to the command's documentation: its arguments are an object,
/// every name is one the command takes, each value is of its kind, and none
/// that is required is missing. The refusal lists what the command takes.
pub fn check(id: &str, args: &Value) -> Result<(), String> {
    let doc = doc(id).ok_or_else(|| format!("There is no command \"{id}\"."))?;
    let takes = || -> String {
        if doc.args.is_empty() {
            return format!("\"{id}\" takes no arguments.");
        }
        let list: Vec<String> = doc.args.iter().map(|a| format!("\"{}\" ({}{})", a.name, a.kind.title(), if a.required { ", required" } else { "" })).collect();
        format!("\"{id}\" takes {}.", list.join(", "))
    };
    let given = match args {
        Value::Null => return match doc.args.iter().find(|a| a.required) {
            Some(missing) => Err(format!("This needs \"{}\": {} {}", missing.name, missing.about, takes())),
            None => Ok(()),
        },
        Value::Object(map) => map,
        _ => return Err(format!("A command's arguments are an object of names and values. {}", takes())),
    };
    for (name, value) in given {
        let Some(arg) = doc.args.iter().find(|a| a.name == name) else {
            return Err(format!("There is no argument \"{name}\". {}", takes()));
        };
        if value.is_null() && !arg.required {
            continue;
        }
        if !arg.kind.fits(value) {
            return Err(format!("\"{name}\" must be {}: {} {}", article(arg.kind), arg.about, takes()));
        }
    }
    if let Some(missing) = doc.args.iter().find(|a| a.required && given.get(a.name).is_none_or(Value::is_null)) {
        return Err(format!("This needs \"{}\": {} {}", missing.name, missing.about, takes()));
    }
    Ok(())
}

fn article(kind: Kind) -> String {
    match kind {
        Kind::Any => "given".to_string(),
        Kind::Bool => "true or false".to_string(),
        Kind::Point2 => "two numbers, x and y".to_string(),
        Kind::Point3 => "three numbers, x, y and z".to_string(),
        other => format!("a {}", other.title()),
    }
}

/// One command as an agent reads it.
pub fn command_json(spec: &command::Spec) -> Value {
    let (args, example) = match doc(spec.id) {
        Some(doc) => (
            doc.args.iter().map(|a| json!({ "name": a.name, "kind": a.kind.title(), "required": a.required, "about": a.about })).collect::<Vec<_>>(),
            serde_json::from_str::<Value>(doc.example).unwrap_or_else(|_| json!({})),
        ),
        None => (Vec::new(), json!({})),
    };
    json!({
        "id": spec.id,
        "title": spec.title,
        "group": spec.group,
        "keys": spec.keys,
        "effect": effect(spec.id).id(),
        "needs_cloud": needs_cloud(spec.id),
        "args": args,
        "example": example,
    })
}

/// The commands that match every word of `search` (in the id, title, group
/// or an argument's name) and, when given, the group; at most `most`, with
/// how many there were and every group's name.
pub fn commands_json(search: &str, group: &str, most: usize) -> Value {
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).take(16).collect();
    let group = group.trim().to_lowercase();
    let matches = |spec: &&command::Spec| -> bool {
        if !group.is_empty() && spec.group.to_lowercase() != group {
            return false;
        }
        let names = doc(spec.id).map(|d| d.args.iter().map(|a| a.name).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let hay = format!("{} {} {} {}", spec.id, spec.title, spec.group, names).to_lowercase();
        words.iter().all(|word| hay.contains(word.as_str()))
    };
    let found: Vec<&command::Spec> = command::all().iter().filter(matches).collect();
    let mut groups: Vec<&str> = command::all().iter().map(|spec| spec.group).collect();
    groups.sort_unstable();
    groups.dedup();
    json!({
        "total": found.len(),
        "commands": found.iter().take(most).map(|spec| command_json(spec)).collect::<Vec<_>>(),
        "groups": groups,
    })
}
