//! Everything the user can do is a command with a name. Keys, the command
//! list and buttons all run commands through `Session::run`, so there is one
//! place where an action is defined and checked.

use crate::session::Session;
use crate::settings::{Settings, BUDGET_RANGE, POINT_PX_RANGE};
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
    spec("view.budget", "Set the point budget", "View", &[], false),
    spec("look.point_bigger", "Make points bigger", "Look", &["]"], true),
    spec("look.point_smaller", "Make points smaller", "Look", &["["], true),
    spec("look.round_points", "Round or square points", "Look", &[], true),
    spec("look.point_size", "Set the point size", "Look", &[], false),
    spec("scene.close", "Close a scene", "Scene", &[], false),
    spec("palette.open", "Open the command list", "App", &["Ctrl+K"], true),
    spec("palette.close", "Close the command list", "App", &[], false),
    spec("palette.query", "Search the command list", "App", &[], false),
    spec("palette.move", "Move in the command list", "App", &[], false),
    spec("palette.run", "Run the chosen command", "App", &[], false),
    spec("job.dismiss", "Dismiss a finished file", "App", &[], false),
    spec("keys.bind", "Give a command a key", "Keys", &[], false),
    spec("keys.unbind", "Take a key from a command", "Keys", &[], false),
    spec("keys.reset", "Reset keys to the defaults", "Keys", &[], false),
    spec("keys.profile_save", "Save the keys as a profile", "Keys", &[], false),
    spec("keys.profile_use", "Switch to a key profile", "Keys", &[], false),
    spec("keys.profile_delete", "Delete a key profile", "Keys", &[], false),
    spec("settings.reset", "Reset all settings", "App", &[], false),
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
    /// refused command leaves the session as it was.
    pub fn run(&mut self, id: &str, args: &Value) -> Result<Value, String> {
        match id {
            "view.fit" => {
                if let Some((min, max)) = self.scene_bounds() {
                    self.camera.fit(Vec3::from(min), Vec3::from(max));
                }
            }
            "view.zoom_in" => self.camera.zoom(0.8),
            "view.zoom_out" => self.camera.zoom(1.25),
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
            _ => return Err(format!("There is no command \"{id}\".")),
        }
        Ok(Value::Null)
    }

    fn set_point_px(&mut self, px: f32) {
        self.point_px = px.clamp(POINT_PX_RANGE.0, POINT_PX_RANGE.1);
        self.touch_all(&["view", "settings"]);
    }

    fn keys_changed(&mut self) {
        self.touch_all(&["commands", "settings"]);
        if self.palette.open {
            self.touch("palette");
        }
    }
}
