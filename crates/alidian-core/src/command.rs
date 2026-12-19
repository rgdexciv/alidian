//! Everything the user can do is a command with a name. Keys, the command
//! list and buttons all run commands through `Session::run`, so there is one
//! place where an action is defined and checked.

use crate::camera::Preset;
use crate::color::Mode;
use crate::measure::{Kind, MAX_DECIMALS};
use crate::ramp::{self, Ramp, Stop};
use crate::nav::Style;
use crate::session::Session;
use crate::settings::{Settings, BUDGET_RANGE, EDL_RANGE, MAX_RAMPS, POINT_PX_RANGE, THEMES};
use glam::Vec3;
use serde_json::Value;

pub struct Spec {
    /// `area.action`, stable: saved keys refer to it.
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    /// Default chords, in standard form.
    pub keys: &'static [&'static str],
    /// Shown in the command list: true for commands that need no arguments.
    pub listed: bool,
}

const fn spec(id: &'static str, title: &'static str, group: &'static str, keys: &'static [&'static str], listed: bool) -> Spec {
    Spec { id, title, group, keys, listed }
}

static COMMANDS: &[Spec] = &[
    spec("view.fit", "Fit everything in view", "View", &["F"], true),
    spec("view.zoom_in", "Zoom in", "View", &["+", "="], true),
    spec("view.zoom_out", "Zoom out", "View", &["-"], true),
    spec("view.zoom", "Zoom by a factor", "View", &[], false),
    spec("view.frame", "Frame a place in the view", "View", &[], false),
    spec("view.top", "Look from the top", "View", &["Alt+7"], true),
    spec("view.bottom", "Look from the bottom", "View", &["Ctrl+Alt+7"], true),
    spec("view.front", "Look from the front", "View", &["Alt+1"], true),
    spec("view.back", "Look from the back", "View", &["Ctrl+Alt+1"], true),
    spec("view.right", "Look from the right", "View", &["Alt+3"], true),
    spec("view.left", "Look from the left", "View", &["Ctrl+Alt+3"], true),
    spec("view.iso", "Look from a corner", "View", &["Alt+0"], true),
    spec("view.toggle_ortho", "Perspective or flat view", "View", &["Alt+5"], true),
    spec("view.grid", "Show or hide the ground grid", "View", &["G"], true),
    spec("view.split_1", "One view", "View", &[], true),
    spec("view.split_2", "Two views side by side", "View", &[], true),
    spec("view.split_3", "Three views", "View", &[], true),
    spec("view.split_4", "Four views", "View", &[], true),
    spec("view.split", "Split the canvas into views", "View", &[], false),
    spec("view.link", "Link or unlink the side views", "View", &[], true),
    spec("view.motion", "Glide or jump between views", "View", &[], false),
    spec("nav.orbit", "Steer by turning around the target", "Navigate", &[], true),
    spec("nav.fly", "Steer by flying", "Navigate", &[], true),
    spec("nav.topdown", "Steer like a map", "Navigate", &[], true),
    spec("view.budget", "Set the point budget", "View", &[], false),
    spec("import.large_above", "Set the size at which files are indexed in parts", "App", &[], false),
    spec("look.point_bigger", "Make points bigger", "Look", &["]"], true),
    spec("look.point_smaller", "Make points smaller", "Look", &["["], true),
    spec("look.round_points", "Round or square points", "Look", &[], true),
    spec("look.point_size", "Set the point size", "Look", &[], false),
    spec("color.next_mode", "Colour the cloud another way", "Look", &["C"], true),
    spec("color.mode", "Choose how the cloud is coloured", "Look", &[], false),
    spec("color.next_ramp", "Use the next colour ramp", "Look", &["Shift+C"], true),
    spec("color.ramp", "Choose a colour ramp", "Look", &[], false),
    spec("color.range", "Set the colour range", "Look", &[], false),
    spec("color.range_auto", "Fit the colour range to the cloud", "Look", &[], true),
    spec("color.single", "Set the one colour", "Look", &[], false),
    spec("ramp.save", "Save a colour ramp", "Look", &[], false),
    spec("ramp.delete", "Delete a colour ramp", "Look", &[], false),
    spec("ramp.edit", "Edit the colour ramp", "Look", &[], true),
    spec("ramp.draft_stop", "Change a stop of the ramp being edited", "Look", &[], false),
    spec("ramp.draft_add", "Add a stop to the ramp being edited", "Look", &[], false),
    spec("ramp.draft_remove", "Remove a stop from the ramp being edited", "Look", &[], false),
    spec("ramp.draft_name", "Name the ramp being edited", "Look", &[], false),
    spec("ramp.draft_save", "Save the ramp being edited", "Look", &[], false),
    spec("ramp.draft_cancel", "Stop editing the ramp", "Look", &[], false),
    spec("look.edl", "Set the depth shading", "Look", &[], false),
    spec("look.edl_toggle", "Depth shading on or off", "Look", &["E"], true),
    spec("look.adaptive", "Fill the gaps between points or not", "Look", &[], true),
    spec("look.theme", "Choose light or dark", "App", &[], false),
    spec("look.theme_toggle", "Light or dark", "App", &[], true),
    spec("tool.select", "Put the tool down", "Measure", &[], true),
    spec("measure.distance", "Measure a distance", "Measure", &["D"], true),
    spec("measure.path", "Measure along a path", "Measure", &["P"], true),
    spec("measure.area", "Measure an area", "Measure", &["A"], true),
    spec("measure.height", "Measure a height", "Measure", &["H"], true),
    spec("measure.angle", "Measure an angle", "Measure", &[], true),
    spec("measure.slope", "Measure a slope", "Measure", &[], true),
    spec("measure.point", "Read the coordinates of a point, and mark it in the photos", "Measure", &["I"], true),
    spec("measure.add", "Add a measurement from its points", "Measure", &[], false),
    spec("measure.finish", "Finish the measurement", "Measure", &[], false),
    spec("measure.back", "Take back the last point measured", "Measure", &[], false),
    spec("draw.polyline", "Draw a line", "Draw", &["L"], true),
    spec("draw.polygon", "Draw a polygon", "Draw", &["O"], true),
    spec("draw.cuboid", "Draw a box", "Draw", &["B"], true),
    spec("draw.arc", "Draw an arc", "Draw", &["R"], true),
    spec("draw.spline", "Draw a curve", "Draw", &["Shift+R"], true),
    spec("draw.edit", "Select and edit drawn objects", "Draw", &["V"], true),
    spec("draw.cut", "Cut a line or polygon", "Draw", &["X"], true),
    spec("draw.add", "Add a drawing from its coordinates", "Draw", &[], false),
    spec("draw.finish", "Finish the drawing", "Draw", &[], false),
    spec("draw.back", "Take back the last point drawn", "Draw", &[], false),
    spec("seg.brush", "Paint points with a brush", "Paint", &["K"], true),
    spec("seg.lasso", "Paint the points inside a loop", "Paint", &["Shift+K"], true),
    spec("seg.box", "Paint the points inside a rectangle", "Paint", &["Alt+K"], true),
    spec("seg.paint", "Paint every point inside a place", "Paint", &[], false),
    spec("seg.radius", "Set the brush size", "Paint", &[], false),
    spec("seg.ground", "Choose which points painting takes", "Paint", &[], false),
    spec("draw.delete", "Delete the selection", "Draw", &["Delete"], true),
    spec("draw.select", "Select a drawn object", "Draw", &[], false),
    spec("draw.select_none", "Select nothing", "Draw", &[], true),
    spec("draw.list_fold", "Open or close a group in the list of drawn objects", "Draw", &[], false),
    spec("draw.list_more", "List more of a group of drawn objects", "Draw", &[], false),
    spec("draw.select_all", "Select every drawn object", "Draw", &["Ctrl+A"], true),
    spec("draw.clear", "Start a new drawing", "Draw", &[], true),
    spec("draw.rename", "Rename a drawn object", "Draw", &[], false),
    spec("draw.update", "Change a box's size, heading or place", "Draw", &[], false),
    spec("draw.merge", "Join the selected lines or polygons", "Draw", &["M"], true),
    spec("draw.clone", "Copy the selection", "Draw", &["Ctrl+D"], true),
    spec("draw.offset", "Offset the selection", "Draw", &["Shift+O"], true),
    spec("draw.offset_distance", "Set the offset distance", "Draw", &[], false),
    spec("draw.z_set", "Set the height of the selection", "Draw", &[], false),
    spec("draw.z_ground", "Put the selection on the ground", "Draw", &["Shift+G"], true),
    spec("draw.flatten", "Flatten the selection", "Draw", &[], false),
    spec("draw.tolerance", "Set how closely curves are followed", "Draw", &[], false),
    spec("snap.toggle", "Turn snapping on or off", "Draw", &["S"], true),
    spec("snap.set", "Turn one kind of snapping on or off", "Draw", &[], false),
    spec("snap.tolerance", "Set how far snapping reaches", "Draw", &[], false),
    spec("snap.angle", "Set the angle step", "Draw", &[], false),
    spec("label.pick", "Pick the label new drawings get", "Labels", &[], false),
    spec("label.assign", "Label the selection", "Labels", &[], false),
    spec("label.edit", "Show a label's details", "Labels", &[], false),
    spec("label.class_add", "Add a label to the list", "Labels", &[], true),
    spec("label.class_set", "Change a label", "Labels", &[], false),
    spec("label.class_delete", "Delete a label from the list", "Labels", &[], false),
    spec("label.key_0", "Draw without a label", "Labels", &["0"], true),
    spec("label.key_1", "Pick label 1 of the tool in hand", "Labels", &["1"], true),
    spec("label.key_2", "Pick label 2 of the tool in hand", "Labels", &["2"], true),
    spec("label.key_3", "Pick label 3 of the tool in hand", "Labels", &["3"], true),
    spec("label.key_4", "Pick label 4 of the tool in hand", "Labels", &["4"], true),
    spec("label.key_5", "Pick label 5 of the tool in hand", "Labels", &["5"], true),
    spec("label.key_6", "Pick label 6 of the tool in hand", "Labels", &["6"], true),
    spec("label.key_7", "Pick label 7 of the tool in hand", "Labels", &["7"], true),
    spec("label.key_8", "Pick label 8 of the tool in hand", "Labels", &["8"], true),
    spec("label.key_9", "Pick label 9 of the tool in hand", "Labels", &["9"], true),
    spec("layout.show_labels", "Show the Labels panel", "Layout", &[], true),
    spec("layout.show_attributes", "Show the Attributes panel", "Layout", &[], true),
    spec("attr.set", "Fill in a field of the selection", "Labels", &[], false),
    spec("link.start", "Link the selection to the next object clicked", "Labels", &[], false),
    spec("validation.rule", "Turn a validation rule on or off", "Labels", &[], false),
    spec("validation.setting", "Change a validation threshold", "Labels", &[], false),
    spec("validation.more", "List more findings of a validation rule", "Labels", &[], false),
    spec("validation.go", "Go to a finding", "Labels", &[], false),
    spec("photo.camera", "Show another camera's photos", "Labels", &[], false),
    spec("track.key", "Make this frame a key frame of the selected box", "Tracks", &[], true),
    spec("prelabel.run", "Propose labels from the points in view", "Labels", &["Shift+P"], true),
    spec("label.template", "Set what label files write for a label", "Labels", &[], false),
    spec("photo.size", "Give the size of a camera's photos", "Labels", &[], false),
    spec("prelabel.accept", "Accept a proposal", "Labels", &[], false),
    spec("prelabel.accept_all", "Accept every proposal", "Labels", &[], true),
    spec("prelabel.reject", "Reject a proposal", "Labels", &[], false),
    spec("prelabel.reject_all", "Reject every proposal", "Labels", &[], true),
    spec("track.key_delete", "Take this key frame away", "Tracks", &["Shift+Delete"], true),
    spec("track.follow", "Follow the selected box through the next frames", "Tracks", &["T"], true),
    spec("track.stop", "Stop following", "Tracks", &[], true),
    spec("photo.click", "Find a place in the photo in the cloud", "Labels", &[], false),
    spec("photo.unmark", "Take the mark away", "Labels", &[], true),
    spec("layout.show_photo", "Show the Photo panel", "Layout", &[], true),
    spec("layout.show_validation", "Show the Validation panel", "Layout", &[], true),
    spec("layout.show_tasks", "Show the Tasks panel", "Layout", &[], true),
    spec("who.set", "Say who you are: your name and your hat", "Work", &[], false),
    spec("task.split_frames", "Split the recording into tasks of frames", "Work", &[], true),
    spec("task.split_area", "Split the ground into tasks of areas", "Work", &[], true),
    spec("task.from_polygon", "Make a task of the selected polygon's area", "Work", &[], true),
    spec("task.open", "Open a task to work in it", "Work", &[], false),
    spec("task.close", "Close the task", "Work", &[], true),
    spec("task.act", "Move the open task on: start, submit, review, accept, reject, reopen", "Work", &[], false),
    spec("task.assign", "Give a task to someone", "Work", &[], false),
    spec("task.rename", "Rename a task", "Work", &[], false),
    spec("task.delete", "Delete a task nobody has worked in", "Work", &[], false),
    spec("task.merge_pick", "Merge one copy of a task that came back twice", "Work", &[], false),
    spec("layout.show_review", "Show the Review panel", "Layout", &[], true),
    spec("layout.show_metrics", "Show the Metrics panel", "Layout", &[], true),
    spec("layout.show_survey", "Show the Survey panel", "Layout", &[], true),
    spec("layout.show_agents", "Show the Agents panel", "Layout", &[], true),
    spec("layout.show_results", "Show the Results panel", "Layout", &[], true),
    spec("analysis.run", "Run an analysis over a whole cloud", "Survey", &[], false),
    spec("analysis.register", "Register one cloud onto another", "Survey", &[], false),
    spec("analysis.apply", "Apply a result's move to its cloud", "Survey", &[], false),
    spec("analysis.colour", "Colour a cloud from an orthophoto", "Survey", &[], false),
    spec("analysis.dtm", "Make a DTM from the ground points", "Survey", &[], false),
    spec("analysis.contours", "Make contour lines from a result's grid", "Survey", &[], false),
    spec("analysis.profile", "Make a profile along the selected line", "Survey", &[], false),
    spec("analysis.sections", "Make cross-sections across the selected line", "Survey", &[], false),
    spec("analysis.volume", "Measure the volume within the selected polygons", "Survey", &[], false),
    spec("analysis.stockpiles", "Measure the stockpiles within the selected polygons", "Survey", &[], false),
    spec("analysis.cutfill", "One surface against another, cell by cell", "Survey", &[], false),
    spec("analysis.slope", "Slope and aspect of a grid", "Survey", &[], false),
    spec("analysis.drainage", "Where water flows and gathers, with its streams", "Survey", &[], false),
    spec("analysis.flood", "Flood a grid to a water level", "Survey", &[], false),
    spec("analysis.breaklines", "Trace breaklines where a grid's slope turns sharply", "Survey", &[], false),
    spec("survey.breakline", "Draw a breakline by hand", "Survey", &[], false),
    spec("analysis.show", "Show a result's grid as a surface in the view", "Survey", &[], false),
    spec("analysis.hide", "Hide the surface shown in the view", "Survey", &[], false),
    spec("analysis.undo", "Put back what a result changed", "Survey", &[], false),
    spec("analysis.remove", "Remove a result from the list", "Survey", &[], false),
    spec("survey.block", "Show a block's tools in the Survey panel", "Survey", &[], false),
    spec("survey.cloud", "Choose the cloud the Survey tools work on", "Survey", &[], false),
    spec("survey.onto", "Choose the cloud to register onto", "Survey", &[], false),
    spec("survey.earlier", "Choose the earlier scan a change is measured from", "Survey", &[], false),
    spec("survey.set", "Change a Survey tool's setting", "Survey", &[], false),
    spec("survey.grid", "Choose the grid contours and breaklines are made from", "Survey", &[], false),
    spec("survey.second", "Choose the second surface to compare with", "Survey", &[], false),
    spec("analysis.deviation", "Measure each point's deviation from a reference", "Survey", &[], false),
    spec("analysis.deviation_show", "Show a deviation in colour", "Survey", &[], false),
    spec("analysis.change", "Compare two surfaces at the Point marks", "Survey", &[], false),
    spec("analysis.verticality", "Measure the lean of a column in the selected box", "Survey", &[], false),
    spec("analysis.flatness", "Measure the flatness of the floor in the selected polygon", "Survey", &[], false),
    spec("analysis.clearance", "Find the nearest points to the selected line", "Survey", &[], false),
    spec("analysis.encroachment", "Find what stands too high in the selected zone", "Survey", &[], false),
    spec("analysis.overbreak", "Measure a tunnel's overbreak along the selected line", "Survey", &[], false),
    spec("analysis.pavement", "Measure a road's cross-fall, ruts and roughness along the selected line", "Survey", &[], false),
    spec("analysis.inventory", "Find poles, signs and trees in the selected zone", "Survey", &[], false),
    spec("analysis.curbs", "Trace curbs where the ground steps", "Survey", &[], false),
    spec("analysis.wires", "Find wires hanging in the selected zone", "Survey", &[], false),
    spec("analysis.planes", "Find walls, floors and roofs in the selected zone", "Survey", &[], false),
    spec("analysis.progress", "Measure progress against a design surface in the selected zones", "Survey", &[], false),
    spec("analysis.change_detect", "Detect change between an earlier and a later scan", "Survey", &[], false),
    spec("analysis.change_show", "Show a change detection in colour", "Survey", &[], false),
    spec("georef.add_text", "Pair the last Point mark with typed coordinates", "Survey", &[], false),
    spec("georef.add", "Pair the last Point mark with where it should be", "Survey", &[], false),
    spec("georef.paste", "Paste control points' coordinates", "Survey", &[], false),
    spec("georef.pick", "Pair the last Point mark with a pasted control point", "Survey", &[], false),
    spec("georef.toggle", "Use or leave out a control point", "Survey", &[], false),
    spec("georef.remove", "Remove a control point", "Survey", &[], false),
    spec("georef.clear", "Remove every control point", "Survey", &[], false),
    spec("georef.solve", "Solve the move from the control points", "Survey", &[], false),
    spec("crs.set", "Say which coordinate system the project is in", "Survey", &[], false),
    spec("crs.convert", "Convert the project to another coordinate system", "Survey", &[], false),
    spec("crs.point", "Convert one point between coordinate systems", "Survey", &[], false),
    spec("crs.choose", "Pick a coordinate system in the Survey panel", "Survey", &[], false),
    spec("crs.file", "Say which coordinate system one open cloud's file is in", "Survey", &[], false),
    spec("view.hide_noise", "Hide or show points classed as noise", "View", &[], true),
    spec("review.comment", "Pin a review comment to the selection or the marked place", "Work", &[], true),
    spec("review.resolve", "Mark an issue resolved", "Work", &[], false),
    spec("review.reopen", "Open an issue again", "Work", &[], false),
    spec("review.go", "Show where a comment is pinned", "Work", &[], false),
    spec("review.delete", "Delete a comment", "Work", &[], false),
    spec("review.draft", "Write the comment to pin", "Work", &[], false),
    spec("link.stop", "Stop linking", "Labels", &[], true),
    spec("link.add", "Link the selection to an object", "Labels", &[], false),
    spec("link.remove", "Remove a link", "Labels", &[], false),
    spec("attr.spec_add", "Add a field to a label's form", "Labels", &[], false),
    spec("attr.spec_set", "Change a field of a label's form", "Labels", &[], false),
    spec("attr.spec_delete", "Take a field out of a label's form", "Labels", &[], false),
    spec("edit.undo", "Undo", "Edit", &["Ctrl+Z"], true),
    spec("edit.redo", "Redo", "Edit", &["Ctrl+Shift+Z", "Ctrl+Y"], true),
    spec("edit.undo_to", "Go back or forward to a step", "Edit", &[], false),
    spec("measure.undo_point", "Take back the last point", "Measure", &[], false),
    spec("measure.delete", "Delete a measurement", "Measure", &[], false),
    spec("measure.rename", "Rename a measurement", "Measure", &[], false),
    spec("measure.clear", "Delete every measurement", "Measure", &[], false),
    spec("units.set", "Choose units and decimals", "App", &[], false),
    spec("clip.box", "Clip to a box", "Clip", &[], true),
    spec("clip.slab", "Clip to a slice", "Clip", &[], true),
    spec("clip.height", "Clip to a range of heights", "Clip", &[], true),
    spec("clip.polygon", "Clip to an outline", "Clip", &[], false),
    spec("clip.from_area", "Clip to a measured area", "Clip", &[], false),
    spec("clip.update", "Change a clip", "Clip", &[], false),
    spec("clip.toggle", "Switch a clip on or off", "Clip", &[], false),
    spec("clip.invert", "Keep the other side of a clip", "Clip", &[], false),
    spec("clip.delete", "Delete a clip", "Clip", &[], false),
    spec("clip.clear", "Delete every clip", "Clip", &[], true),
    spec("layout.reset", "Put the panels back where they started", "Layout", &[], true),
    spec("layout.show_tools", "Show the View panel", "Layout", &[], true),
    spec("layout.show_files", "Show the Files panel", "Layout", &[], true),
    spec("layout.show_look", "Show the Look panel", "Layout", &[], true),
    spec("layout.show_measure", "Show the Measure panel", "Layout", &[], true),
    spec("layout.show_clip", "Show the Clip panel", "Layout", &[], true),
    spec("layout.show_keys", "Show the Keys panel", "Layout", &[], true),
    spec("layout.show_settings", "Show the Settings panel", "Layout", &[], true),
    spec("layout.show_frames", "Show the Frames panel", "Layout", &[], true),
    spec("layout.show_draw", "Show the Draw panel", "Layout", &[], true),
    spec("layout.show_history", "Show the History panel", "Layout", &[], true),
    spec("layout.move", "Move a panel", "Layout", &[], false),
    spec("layout.resize", "Resize a panel", "Layout", &[], false),
    spec("layout.close", "Close a panel", "Layout", &[], false),
    spec("layout.open", "Open a panel", "Layout", &[], false),
    spec("layout.activate", "Bring a panel to the front", "Layout", &[], false),
    spec("layout.save", "Save the layout", "Layout", &[], false),
    spec("layout.load", "Use a saved layout", "Layout", &[], false),
    spec("layout.delete", "Delete a saved layout", "Layout", &[], false),
    spec("export.format", "Choose the export format", "Export", &[], false),
    spec("export.scene", "Choose the scene to export", "Export", &[], false),
    spec("frame.next", "Next frame", "Frames", &["."], true),
    spec("frame.prev", "Previous frame", "Frames", &[","], true),
    spec("frame.play", "Play or pause the frames", "Frames", &["Space"], true),
    spec("frame.follow", "Follow the sensor or stay put", "Frames", &[], true),
    spec("frame.close", "Close the recording", "Frames", &[], true),
    spec("frame.goto", "Go to a frame", "Frames", &[], false),
    spec("frame.accumulate", "Lay frames over one another", "Frames", &[], false),
    spec("frame.fps", "Set the playing speed", "Frames", &[], false),
    spec("scene.close", "Close a scene", "Scene", &[], false),
    spec("palette.open", "Open the command list", "App", &["Ctrl+K"], true),
    spec("palette.close", "Close the command list", "App", &[], false),
    spec("palette.query", "Search the command list", "App", &[], false),
    spec("palette.move", "Move in the command list", "App", &[], false),
    spec("palette.run", "Run the chosen command", "App", &[], false),
    spec("job.dismiss", "Dismiss a finished file", "App", &[], false),
    spec("job.column", "Choose what a text file's column holds", "App", &[], false),
    spec("job.reread", "Read a text file again with the columns chosen", "App", &[], false),
    spec("keys.bind", "Give a command a key", "Keys", &[], false),
    spec("keys.unbind", "Take a key from a command", "Keys", &[], false),
    spec("keys.reset", "Reset keys to the defaults", "Keys", &[], false),
    spec("keys.profile_save", "Save the keys as a profile", "Keys", &[], false),
    spec("keys.profile_use", "Switch to a key profile", "Keys", &[], false),
    spec("keys.profile_delete", "Delete a key profile", "Keys", &[], false),
    spec("keys.filter", "Find a command's keys", "Keys", &[], false),
    spec("keys.capture", "Give a command the next key pressed", "Keys", &[], false),
    spec("keys.capture_stop", "Stop waiting for a key", "Keys", &[], false),
    spec("settings.reset", "Reset all settings", "App", &[], false),
    spec("recipe.run", "Run a recipe on the cloud being worked on", "Recipes", &[], false),
    spec("recipe.cancel", "Cancel the recipe running", "Recipes", &[], true),
    spec("recipe.record", "Record a recipe from what you do", "Recipes", &[], true),
    spec("recipe.record_stop", "Stop recording and keep the recipe", "Recipes", &[], false),
    spec("recipe.record_cancel", "Stop recording and keep nothing", "Recipes", &[], true),
    spec("recipe.save", "Keep a recipe", "Recipes", &[], false),
    spec("recipe.delete", "Delete a recipe", "Recipes", &[], false),
    spec("query.ask", "Ask the cloud a question, answered with numbers", "Query", &[], false),
    spec("agents.allow", "Allow agents to drive this tab, or not", "Agents", &[], true),
    spec("agents.level", "Choose how much agents may do", "Agents", &[], false),
    spec("agents.stop", "Stop every agent", "Agents", &[], true),
    spec("agents.resume", "Let agents carry on", "Agents", &[], true),
    spec("agents.clear", "Clear the list of agents' steps", "Agents", &[], true),
    spec("agents.watch", "Show agents' work as it happens, or not", "Agents", &[], true),
    spec("agents.follow", "Let the view follow agents' work, or not", "Agents", &[], true),
    spec("agents.locate", "Go to where an agent's step worked", "Agents", &[], false),
    spec("project.new", "Open a new project in a tab", "Projects", &[], true),
    spec("project.close", "Close this project's tab", "Projects", &[], true),
    spec("project.close_cancel", "Keep the project open", "Projects", &[], false),
    spec("project.next", "Go to the next project's tab", "Projects", &[], true),
    spec("project.previous", "Go to the previous project's tab", "Projects", &[], true),
    spec("project.switch", "Go to a project's tab", "Projects", &[], false),
    spec("project.rename", "Name this project", "Projects", &[], false),
    spec("project.move", "Move a project's tab along the strip", "Projects", &[], false),
    spec("labels.copy_from", "Take up the labels of another project", "Labels", &[], false),
    spec("draw.copy_to", "Copy drawn objects to another project of the same place", "Draw", &[], false),
    spec("project.tab_1", "Go to the first project", "Projects", &["Alt+Shift+1"], true),
    spec("project.tab_2", "Go to the second project", "Projects", &["Alt+Shift+2"], true),
    spec("project.tab_3", "Go to the third project", "Projects", &["Alt+Shift+3"], true),
    spec("project.tab_4", "Go to the fourth project", "Projects", &["Alt+Shift+4"], true),
    spec("project.tab_5", "Go to the fifth project", "Projects", &["Alt+Shift+5"], true),
    spec("project.tab_6", "Go to the sixth project", "Projects", &["Alt+Shift+6"], true),
];

pub fn all() -> &'static [Spec] {
    COMMANDS
}

pub fn find(id: &str) -> Option<&'static Spec> {
    COMMANDS.iter().find(|spec| spec.id == id)
}

// --- reading arguments -------------------------------------------------------

fn number(args: &Value, name: &str) -> Result<f64, String> {
    args.get(name).and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or_else(|| format!("This needs a number called \"{name}\"."))
}

fn whole(args: &Value, name: &str) -> Result<u64, String> {
    args.get(name).and_then(Value::as_u64).ok_or_else(|| format!("This needs a whole number called \"{name}\"."))
}

fn text<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args.get(name).and_then(Value::as_str).ok_or_else(|| format!("This needs some text called \"{name}\"."))
}

impl Session {
    /// Run a command. Arguments are checked before anything changes, so a
    /// refused command leaves the session as it was. A command that changed
    /// the project is written in the processing log, once however deeply it
    /// runs other commands.
    pub fn run(&mut self, id: &str, args: &Value) -> Result<Value, String> {
        if self.agents.run_depth == 0 {
            self.agents.outer = find(id).map(|spec| spec.id);
        }
        self.agents.run_depth += 1;
        let before = self.message.clone();
        let result = self.run_command(id, args);
        self.agents.run_depth -= 1;
        if self.agents.run_depth == 0 {
            self.agents.outer = None;
            self.list_tidy();
            if result.is_ok() && crate::agent::process::logged(id) {
                let said = if self.message != before { self.message.clone() } else { String::new() };
                self.note_step(id, args, &said);
            }
        }
        result
    }

    fn run_command(&mut self, id: &str, args: &Value) -> Result<Value, String> {
        self.someone_works();
        match id {
            "view.fit" => {
                if let Some((min, max)) = self.scene_bounds() {
                    let mut to = self.camera.clone();
                    to.fit(Vec3::from(min), Vec3::from(max));
                    self.go(to);
                }
            }
            "view.zoom_in" => {
                self.show_user_view();
                self.camera.zoom(0.8);
            }
            "view.zoom_out" => {
                self.show_user_view();
                self.camera.zoom(1.25);
            }
            "view.zoom" => {
                let factor = number(args, "factor")? as f32;
                if factor <= 0.0 {
                    return Err("The zoom factor must be above zero.".into());
                }
                self.show_user_view();
                self.camera.zoom(factor);
            }
            "view.top" => self.look_from(Preset::Top),
            "view.bottom" => self.look_from(Preset::Bottom),
            "view.front" => self.look_from(Preset::Front),
            "view.back" => self.look_from(Preset::Back),
            "view.right" => self.look_from(Preset::Right),
            "view.left" => self.look_from(Preset::Left),
            "view.iso" => self.look_from(Preset::Iso),
            "view.toggle_ortho" => {
                self.show_user_view();
                self.camera.ortho = !self.camera.ortho;
                self.view_moved();
            }
            "view.grid" => {
                self.grid = args.get("on").and_then(Value::as_bool).unwrap_or(!self.grid);
                self.touch("view");
            }
            "view.split_1" => self.split(1),
            "view.split_2" => self.split(2),
            "view.split_3" => self.split(3),
            "view.split_4" => self.split(4),
            "view.split" => {
                let count = whole(args, "count")?;
                if !(1..=4).contains(&count) {
                    return Err("A canvas can be split into one to four views.".into());
                }
                self.split(count as u8);
            }
            "view.link" => {
                let on = args.get("on").and_then(Value::as_bool).unwrap_or(!self.layout.linked);
                if on {
                    self.layout.linked = true;
                } else {
                    self.layout.unlink(&self.camera);
                }
                self.touch("view");
            }
            "view.motion" => {
                self.motion = args.get("on").and_then(Value::as_bool).unwrap_or(!self.motion);
                self.touch("view");
            }
            "view.hide_noise" => {
                self.hide_noise = args.get("on").and_then(Value::as_bool).unwrap_or(!self.hide_noise);
                // The points go to the GPU again, through the filter or not.
                self.touch("clip");
            }
            "nav.orbit" => self.steer(Style::Orbit),
            "nav.fly" => self.steer(Style::Fly),
            "nav.topdown" => self.steer(Style::TopDown),
            "import.large_above" => {
                self.large_above = whole(args, "points")?.clamp(crate::settings::LARGE_RANGE.0, crate::settings::LARGE_RANGE.1);
                self.touch("settings");
            }
            "view.budget" => {
                self.budget = whole(args, "points")?.clamp(BUDGET_RANGE.0, BUDGET_RANGE.1);
                self.touch_all(&["view", "settings"]);
            }
            "look.point_size" => {
                let px = number(args, "px")? as f32;
                self.set_point_px(px);
            }
            "look.point_bigger" => self.set_point_px(self.point_px + 1.0),
            "look.point_smaller" => self.set_point_px(self.point_px - 1.0),
            "look.round_points" => {
                self.round_points = args.get("on").and_then(Value::as_bool).unwrap_or(!self.round_points);
                self.touch_all(&["view", "settings"]);
            }
            "color.mode" => {
                let id = text(args, "mode")?;
                let mode = Mode::parse(id).ok_or_else(|| format!("There is no colour mode \"{id}\"."))?;
                if !self.mode_available(mode) {
                    return Err(mode.missing().to_string());
                }
                self.set_mode(mode);
            }
            "color.next_mode" => {
                let usable: Vec<Mode> = Mode::ALL.into_iter().filter(|m| self.mode_available(*m)).collect();
                let at = usable.iter().position(|m| *m == self.mode).map_or(0, |at| (at + 1) % usable.len());
                if let Some(&mode) = usable.get(at) {
                    self.set_mode(mode);
                }
            }
            "color.ramp" => {
                let name = text(args, "name")?;
                if ramp::find(name, &self.ramps).is_none() {
                    return Err(format!("There is no colour ramp \"{name}\"."));
                }
                self.ramp = name.to_string();
                self.touch_all(&["look", "settings"]);
            }
            "color.next_ramp" => {
                let names: Vec<String> = ramp::builtin().iter().chain(&self.ramps).map(|r| r.name().to_string()).collect();
                let at = names.iter().position(|n| *n == self.ramp).map_or(0, |at| (at + 1) % names.len());
                if let Some(name) = names.get(at) {
                    self.ramp = name.clone();
                    self.touch_all(&["look", "settings"]);
                }
            }
            "color.range" => {
                let (min, max) = (number(args, "min")?, number(args, "max")?);
                if max <= min {
                    return Err("The top of the range must be above the bottom.".into());
                }
                self.range_manual = Some((self.mode, [min, max]));
                self.touch("look");
            }
            "color.range_auto" => {
                self.range_manual = None;
                self.touch("look");
            }
            "color.single" => {
                let rgb: [u8; 3] = args.get("rgb").cloned().and_then(|v| serde_json::from_value(v).ok()).ok_or("This needs a colour called \"rgb\": three whole numbers from 0 to 255.")?;
                self.single = rgb;
                self.touch_all(&["look", "settings"]);
            }
            "ramp.save" => {
                let name = text(args, "name")?.trim().to_string();
                if name.is_empty() {
                    return Err("A colour ramp needs a name.".into());
                }
                if ramp::is_builtin(&name) {
                    return Err(format!("\"{name}\" is a built-in ramp. Pick another name."));
                }
                let stops: Vec<Stop> = args.get("stops").cloned().and_then(|v| serde_json::from_value(v).ok()).ok_or("This needs \"stops\": a list of positions from 0 to 1, each with a colour of three numbers.")?;
                let made = Ramp::new(&name, stops);
                if made.stops().is_empty() {
                    return Err("A colour ramp needs at least one colour.".into());
                }
                match self.ramps.iter().position(|r| r.name() == name) {
                    Some(at) => self.ramps[at] = made,
                    None if self.ramps.len() < MAX_RAMPS => self.ramps.push(made),
                    None => return Err(format!("There is room for {MAX_RAMPS} ramps. Delete one first.")),
                }
                self.ramp = name;
                self.touch_all(&["look", "settings"]);
            }
            "ramp.delete" => {
                let name = text(args, "name")?;
                if ramp::is_builtin(name) {
                    return Err("Built-in ramps cannot be deleted.".into());
                }
                self.ramps.retain(|r| r.name() != name);
                if self.ramp == name {
                    self.ramp = ramp::DEFAULT.to_string();
                }
                self.touch_all(&["look", "settings"]);
            }
            "look.edl" => {
                let strength = number(args, "strength")? as f32;
                self.set_edl(strength);
            }
            "look.edl_toggle" => {
                if self.edl > 0.0 {
                    self.set_edl(0.0);
                } else {
                    self.set_edl(if self.edl_last > 0.0 { self.edl_last } else { 1.0 });
                }
            }
            "look.adaptive" => {
                self.adaptive = args.get("on").and_then(Value::as_bool).unwrap_or(!self.adaptive);
                self.touch_all(&["look", "settings"]);
            }
            "look.theme" => {
                let name = text(args, "name")?;
                if !THEMES.contains(&name) {
                    return Err(format!("There is no theme \"{name}\"."));
                }
                self.theme = name.to_string();
                self.touch_all(&["look", "settings"]);
            }
            "look.theme_toggle" => {
                self.theme = if self.theme == THEMES[0] { THEMES[1] } else { THEMES[0] }.to_string();
                self.touch_all(&["look", "settings"]);
            }
            "tool.select" => {
                self.take_tool(None);
                self.take_draw_tool(None);
            }
            "measure.point" | "measure.distance" | "measure.path" | "measure.area" | "measure.height" | "measure.angle" | "measure.slope" => {
                self.take_tool(id.strip_prefix("measure.").and_then(Kind::parse));
            }
            "measure.finish" => self.finish_measure()?,
            // Backspace, for a hand with no keyboard.
            "measure.back" => {
                if self.tool.is_none() || self.draft.pop().is_none() {
                    return Err("There is no point to take back.".into());
                }
                self.touch("measure");
            }
            "measure.add" => {
                let kind = text(args, "kind")?;
                let kind = Kind::parse(kind).ok_or("A measurement is a point, distance, path, area, height, angle or slope.")?;
                let points = crate::tool::world_points(args.get("points"), "points", crate::tool::MOST_MEASURE_POINTS)?;
                let id = self.measure_add(kind, points, args.get("name").and_then(Value::as_str))?;
                return Ok(serde_json::json!({ "id": id }));
            }
            "seg.paint" => {
                let n = self.seg_paint(args)?;
                return Ok(serde_json::json!({ "job": n }));
            }
            "query.ask" => {
                let n = self.query_ask(args)?;
                return Ok(serde_json::json!({ "query": n }));
            }
            "draw.add" => {
                let id = self.draw_add(args)?;
                return Ok(serde_json::json!({ "id": id }));
            }
            "view.frame" => {
                let (lo, hi) = match (args.get("min"), args.get("max"), args.get("center")) {
                    (Some(min), Some(max), _) => {
                        let (lo, hi) = (crate::tool::world_point(Some(min), "min")?, crate::tool::world_point(Some(max), "max")?);
                        let (lo, hi) = ([0, 1, 2].map(|k| lo[k].min(hi[k])), [0, 1, 2].map(|k| lo[k].max(hi[k])));
                        if (0..3).all(|k| hi[k] - lo[k] <= 1e-6) {
                            return Err("A place to frame needs some size: give \"min\" and \"max\" corners apart.".into());
                        }
                        (lo, hi)
                    }
                    (None, None, Some(center)) => {
                        let c = crate::tool::world_point(Some(center), "center")?;
                        let radius = number(args, "radius")?;
                        if radius <= 0.0 {
                            return Err("The radius must be above zero.".into());
                        }
                        ([0, 1, 2].map(|k| c[k] - radius), [0, 1, 2].map(|k| c[k] + radius))
                    }
                    _ => return Err("This needs a place: \"min\" and \"max\" corners, or a \"center\" and a \"radius\".".into()),
                };
                let (a, b) = (self.to_local(lo), self.to_local(hi));
                if !(a.is_finite() && b.is_finite()) || (b - a).length() > 1e7 {
                    return Err("That place is too far away to frame.".into());
                }
                let mut to = self.camera.clone();
                to.fit(a, b);
                self.go(to);
            }
            "measure.undo_point" => {
                self.draft.pop();
                self.touch("measure");
            }
            "measure.delete" => {
                let which = whole(args, "id")?;
                self.measures.retain(|m| m.id != which);
                self.touch("measure");
            }
            "measure.rename" => {
                let which = whole(args, "id")?;
                let name = text(args, "name")?.trim().to_string();
                if name.is_empty() {
                    return Err("A measurement needs a name.".into());
                }
                let found = self.measures.iter_mut().find(|m| m.id == which).ok_or_else(|| format!("There is no measurement {which}."))?;
                found.name = name;
                self.touch("measure");
            }
            "measure.clear" => {
                self.measures.clear();
                self.draft.clear();
                self.touch("measure");
            }
            "units.set" => {
                if let Some(feet) = args.get("feet").and_then(Value::as_bool) {
                    self.units.feet = feet;
                }
                if let Some(decimals) = args.get("decimals").and_then(Value::as_u64) {
                    self.units.decimals = decimals.min(u64::from(MAX_DECIMALS)) as u8;
                }
                self.touch_all(&["measure", "settings"]);
            }
            "scene.close" => {
                let scene = whole(args, "id")?;
                self.scene_close(u32::try_from(scene).unwrap_or(u32::MAX));
            }
            "palette.open" => {
                let open = !self.palette.open;
                self.palette_set(open, "");
            }
            "palette.close" => self.palette_set(false, ""),
            "palette.query" => {
                let query = text(args, "text")?.to_string();
                self.palette_set(true, &query);
            }
            "palette.move" => {
                let delta = args.get("delta").and_then(Value::as_i64).ok_or("This needs a whole number called \"delta\".")?;
                self.palette_move(delta);
            }
            "palette.run" => {
                let chosen = self.palette.items.get(self.palette.selected).copied();
                self.palette_set(false, "");
                if let Some(chosen) = chosen {
                    return self.run(chosen, &Value::Null);
                }
            }
            "job.column" => {
                let job = whole(args, "id")?;
                let column = whole(args, "column")?;
                self.job_column(u32::try_from(job).unwrap_or(u32::MAX), usize::try_from(column).unwrap_or(usize::MAX), text(args, "role")?)?;
            }
            "job.reread" => {
                let job = whole(args, "id")?;
                self.job_reread(u32::try_from(job).unwrap_or(u32::MAX))?;
            }
            "job.dismiss" => {
                let job = whole(args, "id")?;
                self.job_dismiss(u32::try_from(job).unwrap_or(u32::MAX));
            }
            "keys.bind" => {
                let (command, chord) = (text(args, "id")?, text(args, "chord")?);
                self.keymap.bind(command, chord)?;
                self.keys_changed();
            }
            "keys.unbind" => {
                let (command, chord) = (text(args, "id")?, text(args, "chord")?);
                self.keymap.unbind(command, chord)?;
                self.keys_changed();
            }
            "keys.reset" => {
                self.keymap.reset(args.get("id").and_then(Value::as_str));
                self.keys_changed();
            }
            "keys.profile_save" => {
                self.keymap.profile_save(text(args, "name")?)?;
                self.keys_changed();
            }
            "keys.profile_use" => {
                self.keymap.profile_use(text(args, "name")?)?;
                self.keys_changed();
            }
            "keys.profile_delete" => {
                self.keymap.profile_delete(text(args, "name")?);
                self.keys_changed();
            }
            "settings.reset" => self.apply_settings(Settings::default()),
            // The tabs are the workspace's: it carries these out once this call is over.
            id if (id.starts_with("project.") || id == "labels.copy_from" || id == "draw.copy_to") && find(id).is_some() => {
                crate::command_docs::check(id, args)?;
                // Only the user's own command or key changes tabs from here: an
                // agent changes tabs by the tabs' own commands, and a recipe's
                // step never does (it would be carried out later, as the user).
                if self.by_agent() || self.agents.acting.is_some() || self.agents.recipe_run.is_some() {
                    return Err("Tabs are changed by their own commands, not from within other work.".into());
                }
                self.tab_requests.push((id.to_string(), args.clone()));
            }
            _ => match self.clip_command(id, args).or_else(|| self.layout_command(id, args)).or_else(|| self.panel_command(id, args)).or_else(|| self.frame_command(id, args)).or_else(|| self.draw_command(id, args)).or_else(|| self.work_command(id, args)).or_else(|| self.review_command(id, args)).or_else(|| self.analysis_command(id, args)).or_else(|| self.georef_command(id, args)).or_else(|| self.crs_command(id, args)).or_else(|| self.survey_command(id, args)).or_else(|| self.lines_command(id, args)).or_else(|| self.engineering_command(id, args)).or_else(|| self.inspection_command(id, args)).or_else(|| self.extraction_command(id, args)).or_else(|| self.tracking_command(id, args)).or_else(|| self.label_files_command(id, args)).or_else(|| self.label_command(id, args)).or_else(|| self.track_command(id, args)).or_else(|| self.prelabel_command(id, args)).or_else(|| self.agents_command(id, args)).or_else(|| self.show_command(id, args)).or_else(|| self.recipe_command(id, args)) {
                Some(result) => result?,
                None => return Err(format!("There is no command \"{id}\".")),
            },
        }
        Ok(Value::Null)
    }

    fn look_from(&mut self, preset: Preset) {
        let mut to = self.camera.clone();
        to.set_preset(preset);
        self.go(to);
    }

    fn split(&mut self, count: u8) {
        self.layout.count = count.clamp(1, 4);
        self.touch("view");
    }

    fn steer(&mut self, style: Style) {
        self.style = style;
        let mut to = self.camera.clone();
        match style {
            // A map is seen from straight above, without perspective.
            Style::TopDown => {
                to.set_preset(Preset::Top);
                to.ortho = true;
            }
            Style::Fly => to.ortho = false,
            Style::Orbit => {}
        }
        self.go(to);
        self.touch("view");
    }

    fn set_edl(&mut self, strength: f32) {
        if self.edl > 0.0 {
            self.edl_last = self.edl;
        }
        self.edl = strength.clamp(EDL_RANGE.0, EDL_RANGE.1);
        self.touch_all(&["look", "settings"]);
    }

    fn set_point_px(&mut self, px: f32) {
        self.point_px = px.clamp(POINT_PX_RANGE.0, POINT_PX_RANGE.1);
        self.touch_all(&["view", "settings"]);
    }

    pub(crate) fn keys_changed(&mut self) {
        self.touch_all(&["commands", "settings"]);
        if self.palette.open {
            self.touch("palette");
        }
    }
}
