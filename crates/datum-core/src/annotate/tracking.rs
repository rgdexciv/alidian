//! Boxes followed through a recording: a box drawn where frames have
//! positions becomes a track, edits on other frames add key frames, and
//! "Follow" walks forward frame by frame, keeping the box on its points.

use super::track::{follow, follow_reach, BoxPose, Track};
use crate::draw::tools::ToolKind;
use crate::draw::{Object, ObjectId, Shape};
use crate::session::{split_key, Session};
use glam::DVec3;
use serde_json::Value;
use std::borrow::Cow;

/// A follow under way.
#[derive(Clone, Debug)]
pub struct Follow {
    pub id: ObjectId,
    /// The last frame with a key from this follow.
    pub at: usize,
    pub until: usize,
    pub pose: BoxPose,
    pub velocity: DVec3,
    /// The object as it was before the follow, for its one step.
    pub before: Object,
}

impl Session {
    /// The scene a frame of the recording is shown in, while it is open.
    pub fn frame_scene(&self, frame: usize) -> Option<u32> {
        self.recording.as_ref()?.open.get(&frame).copied()
    }

    /// Whether a follow is under way.
    pub fn following(&self) -> bool {
        self.labels.follow.is_some()
    }

    /// The frame shown now, in a recording.
    fn current_frame(&self) -> Option<usize> {
        self.recording.as_ref().map(|r| r.current)
    }

    /// An object's shape on the frame shown now: a tracked box where its
    /// track puts it, anything else as it is.
    pub(crate) fn shape_now<'a>(&self, o: &'a Object) -> Cow<'a, Shape> {
        match (&o.track, self.current_frame()) {
            (Some(track), Some(frame)) => match track.at(frame) {
                Some(p) => Cow::Owned(Shape::Cuboid { center: p.center, size: p.size, yaw: p.yaw }),
                None => Cow::Borrowed(&o.shape),
            },
            _ => Cow::Borrowed(&o.shape),
        }
    }

    /// Whether a tracked object has a box on the frame shown now.
    pub(crate) fn track_shows(&self, o: &Object) -> bool {
        match (&o.track, self.current_frame()) {
            (Some(track), Some(frame)) => track.at(frame).is_some(),
            _ => true,
        }
    }

    /// Make a box as the box tool would, from its middle, size and heading.
    pub fn place_box(&mut self, center: [f64; 3], size: [f64; 3], yaw: f64) -> Result<(), String> {
        let shape = crate::draw::tools::clean(&Shape::Cuboid { center, size, yaw })?;
        self.add_drawn(ToolKind::Cuboid, shape)
    }

    /// A box drawn where frames have positions starts a track keyed on the frame shown.
    pub(crate) fn start_track(&self, object: &mut Object) {
        let (Some(rec), Shape::Cuboid { center, size, yaw }) = (&self.recording, &object.shape) else {
            return;
        };
        if rec.has_poses() {
            let mut track = Track::default();
            track.keys.insert(rec.current, BoxPose { center: *center, size: *size, yaw: *yaw });
            object.track = Some(track);
        }
    }

    /// The one selected object with a track.
    fn tracked_selection(&self) -> Result<Object, String> {
        let mut chosen = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id));
        match (chosen.next(), chosen.next()) {
            (Some(o), None) if o.track.is_some() => Ok(o.clone()),
            (Some(o), None) => Err(format!("{} is not followed through frames.", o.name)),
            _ => Err("Select one box that is followed through frames.".into()),
        }
    }

    pub(crate) fn track_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "track.key" => self.track_key(),
            "track.key_delete" => self.track_key_delete(),
            "track.follow" => {
                let frames = args.get("frames").and_then(Value::as_u64).unwrap_or(10).clamp(1, 1000) as usize;
                self.follow_start(frames)
            }
            "track.stop" => {
                self.follow_finish(None);
                Ok(())
            }
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["draw", "frames"]);
        }
        Some(result)
    }

    /// Make the frame shown a key frame of the selected track, where the box is now.
    fn track_key(&mut self) -> Result<(), String> {
        let mut o = self.tracked_selection()?;
        let frame = self.current_frame().ok_or("No recording is open.")?;
        let track = o.track.as_mut().ok_or("That box is not followed.")?;
        let pose = track.at(frame).or_else(|| {
            let nearest = track.keys.iter().min_by_key(|(f, _)| f.abs_diff(frame))?;
            Some(*nearest.1)
        });
        let pose = pose.ok_or("That track has no key frames.")?;
        track.keys.insert(frame, pose);
        o.shape = Shape::Cuboid { center: pose.center, size: pose.size, yaw: pose.yaw };
        let at = self.now();
        let d = &mut self.drawing;
        d.history.apply(&mut d.objects, "Key frame", at, vec![(o.id.clone(), Some(o))]);
        Ok(())
    }

    fn track_key_delete(&mut self) -> Result<(), String> {
        let mut o = self.tracked_selection()?;
        let frame = self.current_frame().ok_or("No recording is open.")?;
        let name = o.name.clone();
        let track = o.track.as_mut().ok_or("That box is not followed.")?;
        if !track.keys.contains_key(&frame) {
            return Err(format!("Frame {} is not a key frame of {name}.", frame + 1));
        }
        if track.keys.len() == 1 {
            return Err("A followed box keeps at least one key frame; delete the box instead.".into());
        }
        track.keys.remove(&frame);
        if let Some(p) = track.at(frame).or_else(|| track.keys.values().next().copied()) {
            o.shape = Shape::Cuboid { center: p.center, size: p.size, yaw: p.yaw };
        }
        let at = self.now();
        let d = &mut self.drawing;
        d.history.apply(&mut d.objects, "Delete key frame", at, vec![(o.id.clone(), Some(o))]);
        Ok(())
    }

    /// Start following the selected box forward for up to `frames` frames.
    fn follow_start(&mut self, frames: usize) -> Result<(), String> {
        let rec = self.recording.as_ref().ok_or("Following needs a recording with positions; none is open.")?;
        if !rec.has_poses() {
            return Err("Following needs a recording with positions; this one has none, so each frame is its own world.".into());
        }
        let (current, last) = (rec.current, rec.len().saturating_sub(1));
        let o = self.tracked_selection()?;
        let track = o.track.as_ref().ok_or("That box is not followed.")?;
        let pose = track.at(current).ok_or("Go to a frame where the box is, then follow it.")?;
        let velocity = current.checked_sub(1).and_then(|p| track.at(p)).map_or(DVec3::ZERO, |prev| DVec3::from(pose.center) - DVec3::from(prev.center));
        let until = (current + frames).min(last);
        if until == current {
            return Err("This is the last frame: there is nothing after it to follow into.".into());
        }
        self.labels.follow = Some(Follow { id: o.id.clone(), at: current, until, pose, velocity, before: o });
        self.frame_go(current + 1);
        Ok(())
    }

    /// One frame of a follow, when the next frame's points are here. Called
    /// as time passes.
    pub(crate) fn follow_step(&mut self) {
        let Some(job) = self.labels.follow.clone() else {
            return;
        };
        let next = job.at + 1;
        let Some(scene) = self.frame_scene(next) else {
            return;
        };
        if self.current_frame() != Some(next) || !self.scene_settled(scene) {
            return;
        }
        // The frame's points within the box's reach, and the ground under them from one grid.
        let (mid, reach, heights) = follow_reach(&job.pose, job.velocity);
        let mut points = Vec::new();
        for key in self.loaded_keys() {
            let (s, _) = split_key(key);
            if s != scene {
                continue;
            }
            let (Some(held), Some(sc)) = (self.node(key), self.scene(s)) else {
                continue;
            };
            let o = sc.tree.origin;
            points.extend(
                held.points
                    .pos
                    .iter()
                    .map(|p| DVec3::new(o[0] + f64::from(p[0]), o[1] + f64::from(p[1]), o[2] + f64::from(p[2])))
                    .filter(|p| (p.truncate() - mid).length() <= reach && (heights[0]..=heights[1]).contains(&p.z)),
            );
        }
        let grid = self.ground_grid(mid - glam::DVec2::splat(reach), mid + glam::DVec2::splat(reach));
        let ground = |xy: glam::DVec2| grid.at(xy);
        match follow(job.pose, job.velocity, &points, &ground) {
            Some((pose, velocity)) => {
                if let Some(mut o) = self.drawing.objects.get(&job.id).cloned() {
                    if let Some(track) = o.track.as_mut() {
                        track.keys.insert(next, pose);
                    }
                    let id = o.id.clone();
                    self.drawing.objects.set(&id, Some(o));
                }
                let done = next >= job.until;
                self.labels.follow = Some(Follow { at: next, pose, velocity, ..job });
                if done {
                    self.follow_finish(None);
                } else {
                    self.frame_go(next + 1);
                }
            }
            None => {
                let name = job.before.name.clone();
                self.follow_finish(Some(format!("{name} is lost at frame {}: too few points there. Following stopped.", next + 1)));
            }
        }
        self.touch_all(&["draw", "frames"]);
    }

    /// End a follow: the keys it added become one step.
    fn follow_finish(&mut self, say: Option<String>) {
        let Some(job) = self.labels.follow.take() else {
            return;
        };
        let after = self.drawing.objects.get(&job.id).cloned();
        self.drawing.objects.set(&job.id, Some(job.before.clone()));
        if let Some(mut after) = after {
            // The box as it ends, where the follow left it.
            if let Some(p) = after.track.as_ref().and_then(|t| t.keys.values().next_back().copied()) {
                after.shape = Shape::Cuboid { center: p.center, size: p.size, yaw: p.yaw };
            }
            let at = self.now();
            let d = &mut self.drawing;
            d.history.apply(&mut d.objects, "Follow", at, vec![(job.id.clone(), Some(after))]);
        }
        if let Some(message) = say {
            self.say(&message);
        }
        self.touch_all(&["draw", "frames"]);
    }
}
