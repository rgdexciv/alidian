//! Proposals in the session: what the proposer suggests from the points in
//! view (or the frame shown), listed and drawn dashed until each is accepted
//! (becoming a labelled box, one step for all accepted together) or rejected.

use super::prelabel::{GeometricProposer, Proposer};
use super::fill_defaults;
use crate::draw::{Object, Shape};
use crate::panel::{button, group, row, run, Widget};
use crate::session::{split_key, Session};
use glam::DVec3;
use serde_json::{json, Value};

/// A proposal's edges and the colour they are drawn in.
type Outline = (Vec<(DVec3, DVec3)>, [u8; 4]);

/// At most this many points are handed to the proposer.
pub const MOST_POINTS: usize = 2_000_000;

impl Session {
    pub(crate) fn prelabel_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let index = || args.get("i").and_then(Value::as_u64).map(|i| i as usize).ok_or_else(|| "This needs the number \"i\" of a proposal.".to_string());
        let result = match id {
            "prelabel.run" => self.prelabel_run(),
            "prelabel.accept" => index().and_then(|i| self.accept_proposals(vec![i])),
            "prelabel.accept_all" => self.accept_proposals((0..self.labels.proposals.len()).collect()),
            "prelabel.reject" => index().and_then(|i| {
                if i < self.labels.proposals.len() {
                    self.labels.proposals.remove(i);
                    Ok(())
                } else {
                    Err("There is no such proposal.".into())
                }
            }),
            "prelabel.reject_all" => {
                self.labels.proposals.clear();
                Ok(())
            }
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["labels", "draw"]);
        }
        Some(result)
    }

    /// The points to propose from: the frame shown in a recording, else
    /// what the main view draws, up to `MOST_POINTS`.
    fn prelabel_points(&self) -> Vec<DVec3> {
        let keys: Vec<u32> = match &self.recording {
            Some(rec) => {
                let shown = rec.shown_scenes();
                self.loaded_keys().into_iter().filter(|k| shown.contains(&split_key(*k).0)).collect()
            }
            None => self.viewports().first().map(|p| p.draw.clone()).unwrap_or_default(),
        };
        // Without a recording, only points that show inside the main view count.
        let view = if self.recording.is_none() { self.viewports().first().map(|p| (p.camera.clone(), p.rect)) } else { None };
        let mut out = Vec::new();
        for key in keys {
            let (scene_id, _) = split_key(key);
            let (Some(held), Some(scene)) = (self.node(key), self.scene(scene_id)) else {
                continue;
            };
            let o = scene.tree.origin;
            for p in &held.points.pos {
                if out.len() >= MOST_POINTS {
                    return out;
                }
                let w = [o[0] + f64::from(p[0]), o[1] + f64::from(p[1]), o[2] + f64::from(p[2])];
                let in_view = view.as_ref().is_none_or(|(camera, r)| camera.project(self.to_local(w), r[2] / r[3].max(1.0)).is_some_and(|(u, v)| (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)));
                if in_view && self.clip_shows(w) {
                    out.push(DVec3::from(w));
                }
            }
        }
        out
    }

    fn prelabel_run(&mut self) -> Result<(), String> {
        let points = self.prelabel_points();
        if points.is_empty() {
            self.labels.proposals.clear();
            self.say("There are no points in view to look at: open a cloud, or move the view onto one.");
            return Ok(());
        }
        let proposer = GeometricProposer::default();
        self.labels.proposals = proposer.propose(&points, &self.labels.taxonomy);
        let n = self.labels.proposals.len();
        let from = if points.len() >= MOST_POINTS { format!("the first {MOST_POINTS} points in view") } else { format!("{} points", points.len()) };
        if n == 0 {
            self.say(&format!("No proposals: nothing in {from} stands on the ground as an object would."));
        } else {
            self.say(&format!("{n} proposals from {from} ({}): accept or reject them in the Labels panel.", proposer.name()));
        }
        Ok(())
    }

    /// Accepted proposals become labelled boxes, as one step.
    fn accept_proposals(&mut self, mut which: Vec<usize>) -> Result<(), String> {
        which.sort_unstable();
        which.dedup();
        if which.is_empty() {
            return Err("There are no proposals to accept.".into());
        }
        if which.iter().any(|i| *i >= self.labels.proposals.len()) {
            return Err("There is no such proposal.".into());
        }
        let frame = self.recording.as_ref().filter(|r| !r.has_poses()).map(|r| r.current);
        let mut taken: Vec<(String, usize)> = Vec::new();
        let mut changes = Vec::new();
        let mut made = std::collections::BTreeSet::new();
        let mut accepted: Vec<usize> = Vec::new();
        for &i in &which {
            let Some(p) = self.labels.proposals.get(i).cloned() else {
                continue;
            };
            let class = p.class.as_deref().and_then(|id| self.labels.taxonomy.find(id)).cloned();
            let title = class.as_ref().map_or_else(|| "Box".to_string(), |c| c.name.clone());
            let in_use = self.drawing.objects.iter().filter_map(|o| o.name.strip_prefix(title.as_str())?.strip_prefix(' ')?.parse::<usize>().ok()).max().unwrap_or(0);
            let nth = match taken.iter_mut().find(|(t, _)| *t == title) {
                Some((_, n)) => {
                    *n += 1;
                    *n
                }
                None => {
                    taken.push((title.clone(), in_use + 1));
                    in_use + 1
                }
            };
            let id = self.drawing.ids.next();
            let mut o = Object::new(id.clone(), format!("{title} {nth}"), p.shape.clone(), frame);
            if let Some(c) = &class {
                o.label = Some(c.id.clone());
                fill_defaults(&mut o.attrs, &c.attrs);
            }
            self.start_track(&mut o);
            // With a task open, only what lies in it is taken; the rest stays proposed.
            if self.work.open.is_some() && self.in_scope(&o).is_err() {
                continue;
            }
            accepted.push(i);
            made.insert(id.clone());
            changes.push((id, Some(o)));
        }
        if changes.is_empty() {
            let task = self.open_task().map_or("the open task".to_string(), |t| t.name.clone());
            return Err(format!("None of those proposals lies in {task}."));
        }
        let left = which.len() - accepted.len();
        let step = if changes.len() == 1 { "Accept proposal" } else { "Accept proposals" };
        self.step(step, changes)?;
        for &i in accepted.iter().rev() {
            self.labels.proposals.remove(i);
        }
        if left > 0 {
            self.say(&format!("{left} proposal{} outside the open task stay{} proposed.", if left == 1 { "" } else { "s" }, if left == 1 { "s" } else { "" }));
        }
        let d = &mut self.drawing;
        d.selected = made;
        d.vertices.clear();
        Ok(())
    }

    pub(crate) fn proposals_snapshot(&self) -> Value {
        Value::Array(self.labels.proposals.iter().map(|p| json!({ "class": p.class, "shape": p.shape, "score": p.score })).collect())
    }

    /// The proposals as a group of the Labels panel.
    pub(crate) fn proposals_panel(&self) -> Vec<Widget> {
        let mut out = vec![button("Propose labels", "Find objects standing on the ground in view (or in this frame) and propose boxes for them", run("prelabel.run", Value::Null))];
        let all = &self.labels.proposals;
        if all.is_empty() {
            return out;
        }
        let mut items: Vec<Widget> = all
            .iter()
            .enumerate()
            .take(100)
            .map(|(i, p)| {
                let name = p.class.as_deref().and_then(|id| self.labels.taxonomy.find(id)).map_or("No label fits", |c| c.name.as_str());
                let size = match p.shape {
                    Shape::Cuboid { size, .. } => format!("{:.1} x {:.1} x {:.1} m", size[0], size[1], size[2]),
                    _ => String::new(),
                };
                row(&format!("{name}, {size}"), vec![button("Accept", &format!("Accept proposal {} as {name}", i + 1), run("prelabel.accept", json!({ "i": i }))), button("Reject", &format!("Reject proposal {}", i + 1), run("prelabel.reject", json!({ "i": i })))])
            })
            .collect();
        items.push(button("Accept all", "Accept every proposal, as one step", run("prelabel.accept_all", Value::Null)));
        items.push(button("Reject all", "Reject every proposal", run("prelabel.reject_all", Value::Null)));
        out.push(group(format!("Proposals ({})", all.len()), items));
        out
    }

    /// The proposals drawn dashed, in their label's colour.
    pub(crate) fn proposal_paths(&self) -> Vec<Outline> {
        self.labels
            .proposals
            .iter()
            .map(|p| {
                let rgb = p.class.as_deref().and_then(|id| self.labels.taxonomy.find(id)).map_or([235, 235, 235], |c| c.color);
                (crate::draw::sides(&p.shape), [rgb[0], rgb[1], rgb[2], 220])
            })
            .collect()
    }
}
