//! Recordings shown frame by frame: which frames are in view, stepping and
//! playing through them, and laying several over one another when their
//! positions are known. The importer reads and indexes each frame when the
//! session asks for it; the session shows each one as a scene.

use crate::octree::Octree;
use crate::session::Session;
use glam::Vec3;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

/// Most frames laid over one another.
pub const MAX_LAYERS: usize = 50;
/// Frames a second when playing.
pub const FPS_RANGE: (f32, f32) = (1.0, 20.0);

#[derive(Clone, Debug)]
pub struct Recording {
    pub name: String,
    pub kind: String,
    /// Seconds from the first frame, one a frame.
    pub times: Vec<f64>,
    /// Where the sensor was at each frame, in the first frame's coordinates;
    /// empty when not known.
    pub positions: Vec<[f64; 3]>,
    pub current: usize,
    /// Frames shown together: the current one and those before it.
    pub layers: usize,
    pub playing: bool,
    pub fps: f32,
    /// Milliseconds since the last step while playing.
    since: f32,
    /// Whether the view moves on with the sensor.
    pub follow: bool,
    /// Frames shown now, with their scenes.
    pub open: BTreeMap<usize, u32>,
    /// Frames asked for and not here yet.
    pub asked: BTreeSet<usize>,
    /// Frames that could not be read: how often, and when to try again.
    failures: BTreeMap<usize, (u32, f64)>,
    /// The cameras that took photos with the frames.
    pub cameras: Vec<crate::sequence::Camera>,
    /// Each frame's sensor in the first frame's coordinates, when known.
    pub poses: Vec<Option<glam::DMat4>>,
    /// Each frame's photos: camera and path in the folder.
    pub images: Vec<Vec<(usize, String)>>,
    /// nuScenes sample tokens, one a frame, when the source has them.
    pub tokens: Vec<Option<String>>,
    /// Where the first frame's sensor was on the source's map, when known.
    pub global: Option<glam::DMat4>,
    /// Each frame's name in the folder: its sweep's file name without the extension.
    pub names: Vec<String>,
    /// Each camera's photo size in pixels, once one of its photos has been shown.
    pub image_sizes: Vec<Option<[f64; 2]>>,
}

impl Recording {
    pub fn len(&self) -> usize {
        self.times.len()
    }

    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    pub fn has_poses(&self) -> bool {
        !self.positions.is_empty()
    }

    /// The scenes of the frames shown now.
    pub(crate) fn shown_scenes(&self) -> Vec<u32> {
        self.window().filter_map(|i| self.open.get(&i).copied()).collect()
    }

    /// The frames that should be shown: the current one and those laid under it.
    fn window(&self) -> RangeInclusive<usize> {
        self.current + 1 - self.layers.min(self.current + 1)..=self.current
    }

    /// The frame read ahead while playing.
    fn ahead(&self) -> Option<usize> {
        (self.playing && self.len() > 1).then(|| (self.current + 1) % self.len())
    }
}

impl Session {
    /// Start showing a recording of `times.len()` frames. `positions` holds
    /// where the sensor was at each frame, or nothing when not known.
    pub fn recording_open(&mut self, name: &str, kind: &str, times: Vec<f64>, positions: Vec<[f64; 3]>, has_poses: bool) {
        self.recording_close();
        let positions = if has_poses && positions.len() == times.len() { positions } else { Vec::new() };
        let follow = !positions.is_empty();
        self.recording = Some(Recording {
            name: name.to_string(),
            kind: kind.to_string(),
            times,
            positions,
            current: 0,
            layers: 1,
            playing: false,
            fps: 10.0,
            since: 0.0,
            follow,
            open: BTreeMap::new(),
            asked: BTreeSet::new(),
            failures: BTreeMap::new(),
            cameras: Vec::new(),
            poses: Vec::new(),
            images: Vec::new(),
            tokens: Vec::new(),
            global: None,
            names: Vec::new(),
            image_sizes: Vec::new(),
        });
        self.dock.show("frames");
        self.touch_all(&["frames", "layout"]);
    }

    pub fn recording_active(&self) -> bool {
        self.recording.is_some()
    }

    /// Stop showing the recording and close its frames.
    pub fn recording_close(&mut self) {
        self.labels.proposals.clear();
        if let Some(rec) = self.recording.take() {
            for scene in rec.open.into_values() {
                self.scene_close(scene);
            }
            self.touch("frames");
        }
    }

    /// Frames to read now. Each must be answered with `frame_ready` or
    /// `frame_failed`.
    pub fn frames_wanted(&mut self) -> Vec<u32> {
        let now = self.clock_ms;
        let Some(rec) = self.recording.as_mut() else {
            return Vec::new();
        };
        let waiting = |i: &usize| rec.failures.get(i).is_some_and(|f| f.1 > now);
        let wanted: Vec<usize> = rec.window().chain(rec.ahead()).filter(|i| !rec.open.contains_key(i) && !rec.asked.contains(i) && !waiting(i)).collect();
        rec.asked.extend(wanted.iter().copied());
        wanted.into_iter().map(|i| i as u32).collect()
    }

    /// A frame has been read and indexed: show it. Returns its scene.
    pub fn frame_ready(&mut self, index: usize, tree: Octree) -> u32 {
        let Some(rec) = self.recording.as_mut() else {
            return u32::MAX;
        };
        rec.asked.remove(&index);
        rec.failures.remove(&index);
        if index >= rec.len() || rec.open.contains_key(&index) {
            return u32::MAX;
        }
        let name = format!("{} frame {}", rec.name, index + 1);
        // A frame of a recording: the player decides where the view goes.
        self.opening_frame = true;
        let scene = self.scene_open(&name, tree);
        self.opening_frame = false;
        if scene != u32::MAX {
            if let Some(rec) = self.recording.as_mut() {
                rec.open.insert(index, scene);
            }
        }
        self.tidy_frames();
        self.touch("frames");
        scene
    }

    /// A frame could not be read.
    pub fn frame_failed(&mut self, index: usize) {
        let now = self.clock_ms;
        if let Some(rec) = self.recording.as_mut() {
            rec.asked.remove(&index);
            let entry = rec.failures.entry(index).or_insert((0, 0.0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 = now + (1000.0 * 2f64.powi(entry.0.min(16) as i32 - 1)).min(60_000.0);
            rec.playing = false;
            self.say(&format!("Frame {} could not be read.", index + 1));
            self.touch("frames");
        }
    }

    /// Close frames no longer wanted, once the current one is shown: until
    /// then the old picture stays.
    fn tidy_frames(&mut self) {
        let Some(rec) = self.recording.as_mut() else {
            return;
        };
        if !rec.open.contains_key(&rec.current) {
            return;
        }
        let (window, ahead) = (rec.window(), rec.ahead());
        let gone: Vec<usize> = rec.open.keys().copied().filter(|i| !window.contains(i) && Some(*i) != ahead).collect();
        let scenes: Vec<u32> = gone.iter().filter_map(|i| rec.open.remove(i)).collect();
        for scene in scenes {
            self.scene_close(scene);
        }
    }

    /// Show frame `to`, moving the view on with the sensor when following.
    pub(crate) fn frame_go(&mut self, to: usize) {
        let Some(rec) = self.recording.as_mut() else {
            return;
        };
        let to = to.min(rec.len().saturating_sub(1));
        if rec.follow && rec.has_poses() {
            let (a, b) = (rec.positions[rec.current], rec.positions[to]);
            self.camera.target += Vec3::new((b[0] - a[0]) as f32, (b[1] - a[1]) as f32, (b[2] - a[2]) as f32);
            self.view_moved();
        }
        if let Some(rec) = self.recording.as_mut() {
            rec.current = to;
            rec.since = 0.0;
        }
        self.drawing_frame_changed();
        self.tidy_frames();
        self.touch("frames");
    }

    /// Step on while playing, as soon as the next frame is here.
    pub(crate) fn frames_advance(&mut self, dt_ms: f32) {
        let Some(rec) = self.recording.as_mut() else {
            return;
        };
        if !rec.playing || !dt_ms.is_finite() || dt_ms <= 0.0 {
            return;
        }
        rec.since += dt_ms;
        let Some(next) = rec.ahead() else {
            return;
        };
        if rec.since >= 1000.0 / rec.fps && rec.open.contains_key(&next) {
            self.frame_go(next);
        }
    }

    /// Run a frame command. `None` when `id` is not one.
    pub(crate) fn frame_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        if !id.starts_with("frame.") {
            return None;
        }
        let Some(rec) = self.recording.as_mut() else {
            return Some(Err("No recording is open. Drop a folder holding a KITTI drive or a nuScenes scene.".into()));
        };
        let number = |name: &str| args.get(name).and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or_else(|| format!("This needs a number called \"{name}\"."));
        let (current, len) = (rec.current, rec.len());
        Some(match id {
            "frame.next" if current + 1 >= len => Err("This is the last frame.".into()),
            "frame.next" => {
                self.frame_go(current + 1);
                Ok(())
            }
            "frame.prev" if current == 0 => Err("This is the first frame.".into()),
            "frame.prev" => {
                self.frame_go(current - 1);
                Ok(())
            }
            "frame.goto" => number("frame").map(|n| self.frame_go((n.round().max(1.0) as usize) - 1)),
            "frame.accumulate" => match number("count") {
                Err(e) => Err(e),
                Ok(n) => {
                    let count = (n.round().max(1.0) as usize).min(MAX_LAYERS).min(len.max(1));
                    if count > 1 && !rec.has_poses() {
                        Err("These frames have no positions, so they cannot be laid over one another.".into())
                    } else {
                        rec.layers = count;
                        self.tidy_frames();
                        self.touch("frames");
                        Ok(())
                    }
                }
            },
            "frame.play" => {
                rec.playing = !rec.playing && len > 1;
                rec.since = 0.0;
                self.touch("frames");
                Ok(())
            }
            "frame.fps" => match number("fps") {
                Err(e) => Err(e),
                Ok(fps) => {
                    rec.fps = (fps as f32).clamp(FPS_RANGE.0, FPS_RANGE.1);
                    self.touch("frames");
                    Ok(())
                }
            },
            "frame.follow" => {
                rec.follow = !rec.follow && rec.has_poses();
                self.touch("frames");
                Ok(())
            }
            "frame.close" => {
                self.recording_close();
                Ok(())
            }
            _ => Err(format!("There is no command \"{id}\".")),
        })
    }

    pub(crate) fn frames_snapshot(&self) -> Value {
        match &self.recording {
            None => json!({ "open": false, "count": 0, "shown": [] }),
            Some(rec) => json!({
                "open": true,
                "name": rec.name,
                "kind": rec.kind,
                "count": rec.len(),
                "current": rec.current,
                "time": rec.times.get(rec.current).copied().unwrap_or(0.0),
                "layers": rec.layers,
                "playing": rec.playing,
                "fps": rec.fps,
                "follow": rec.follow,
                "has_poses": rec.has_poses(),
                "shown": rec.open.keys().collect::<Vec<_>>(),
            }),
        }
    }
}
