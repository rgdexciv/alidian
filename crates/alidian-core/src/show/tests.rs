//! Watch mode, from the session's side: what an agent changes is shown, the
//! user's own work is not, the view follows and lets the user take it, and an
//! agent's clicks land where they would with Watch off.

use super::*;
use crate::io::MemSource;
use crate::nav::{Button, PointerEvent, PointerKind};
use crate::octree::{self, BuildOpts};
use serde_json::{json, Value};

const W: f32 = 1200.0;
const H: f32 = 800.0;
const CORNER: [f64; 3] = [512_000.0, 4_649_000.0, 100.0];

fn at(dx: f64, dy: f64, dz: f64) -> [f64; 3] {
    [CORNER[0] + dx, CORNER[1] + dy, CORNER[2] + dz]
}

/// A yard of points 20 by 20 m, every part loaded, agents allowed at Work,
/// seen from above; motion as asked.
fn yard(motion: bool) -> Session {
    let mut points = Vec::new();
    for y in 0..21 {
        for x in 0..21 {
            points.push(at(f64::from(x), f64::from(y), 0.0));
        }
    }
    let mut src = MemSource::new(points);
    let built = octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": motion })).unwrap();
    s.seed(1, 2);
    let scene = s.scene_open("yard", built.tree.clone());
    s.min_px = 0.0;
    s.resize(W, H);
    for _ in 0..100 {
        s.update(W / H, H);
        let wanted = s.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (_, node) in wanted {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    s.run("view.top", &Value::Null).unwrap();
    s.advance(1000.0);
    s.update(W / H, H);
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    s.agent_connected(vec!["Claude".into()]);
    s
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    let reply = s.agent(&json!({ "tool": tool, "args": args, "agent": "Claude" }));
    assert_eq!(reply["ok"], true, "{tool}: {reply}");
    reply["value"].clone()
}

fn add_box(s: &mut Session, dx: f64, dy: f64) -> String {
    let made = call(s, "run", json!({ "id": "draw.add", "args": { "shape": { "kind": "cuboid", "center": at(dx, dy, 1.0), "size": [4.0, 2.0, 1.5], "yaw": 30.0 } } }));
    made["value"]["id"].as_str().unwrap().to_string()
}

fn drawn(s: &Session) -> usize {
    s.draw_overlay(0).tris.len()
}

fn shown_over(s: &Session) -> usize {
    s.show_view_overlay(0).tris.len()
}

/// Let `ms` pass in frames, as the page does.
fn wait(s: &mut Session, ms: f32) {
    let mut left = ms;
    while left > 0.0 {
        let dt = left.min(16.0);
        s.advance(dt);
        s.update(W / H, H);
        left -= dt;
    }
}

fn local_of(s: &Session, p: [f64; 3]) -> Vec3 {
    s.to_local(p)
}

#[test]
fn an_agents_box_is_in_the_project_at_once_and_draws_itself_in() {
    let mut s = yard(true);
    let id = add_box(&mut s, 10.0, 10.0);
    assert!(s.drawing.objects.get(&ObjectId(id.clone())).is_some(), "the project has it at once");
    assert_eq!(drawn(&s), 0, "kept out of sight while it traces");
    wait(&mut s, 400.0);
    assert!(shown_over(&s) > 0, "the trace is drawn over the view");
    assert_eq!(drawn(&s), 0);
    wait(&mut s, 700.0);
    assert!(drawn(&s) > 0, "in sight once traced");
    assert!(shown_over(&s) > 0, "and pulsing");
    wait(&mut s, 600.0);
    assert_eq!(shown_over(&s), 0, "the effect is over");
    assert!(s.show.effects.is_empty());
}

#[test]
fn the_users_own_work_is_not_shown() {
    let mut s = yard(true);
    s.run("draw.add", &json!({ "shape": { "kind": "cuboid", "center": at(10.0, 10.0, 1.0), "size": [4.0, 2.0, 1.5] } })).unwrap();
    s.update(W / H, H);
    assert!(drawn(&s) > 0, "the user's box shows at once");
    assert_eq!(shown_over(&s), 0);
    assert!(s.show.effects.is_empty());
    // What the user did is not shown as the agent's, even with no frame between.
    s.run("draw.add", &json!({ "shape": { "kind": "cuboid", "center": at(3.0, 3.0, 1.0), "size": [4.0, 2.0, 1.5] } })).unwrap();
    add_box(&mut s, 5.0, 5.0);
    assert_eq!(s.show.effects.len(), 1, "only the agent's box");
}

#[test]
fn nothing_is_shown_with_watch_off_or_the_tab_hidden() {
    let mut s = yard(true);
    s.run("agents.watch", &json!({ "on": false })).unwrap();
    add_box(&mut s, 10.0, 10.0);
    assert!(drawn(&s) > 0 && s.show.effects.is_empty());
    assert_eq!(s.show_hud()[0], 0.0, "no pointer");
    let rev = s.show_rev();
    s.run("agents.watch", &json!({ "on": true })).unwrap();
    assert_ne!(s.show_rev(), rev, "the page is told Watch is back");
    s.agent_page(true);
    add_box(&mut s, 12.0, 10.0);
    assert!(s.show.effects.is_empty(), "a hidden tab shows nothing");
    s.agent_page(false);
    add_box(&mut s, 14.0, 10.0);
    assert_eq!(s.show.effects.len(), 1);
    // Hiding the tab drops what was playing.
    s.agent_page(true);
    assert!(s.show.effects.is_empty() && s.show.cursors.is_empty());
}

#[test]
fn the_view_follows_the_work_and_waits_when_the_user_takes_it() {
    let mut s = yard(true);
    let dist = s.camera.dist;
    add_box(&mut s, 300.0, 200.0);
    wait(&mut s, FOLLOW_MS + 50.0);
    let goal = local_of(&s, at(300.0, 200.0, 1.0));
    assert!((s.camera.target - goal).length() < 0.5, "the view went there: {} vs {goal}", s.camera.target);
    assert!((s.camera.dist - dist).abs() < 1e-3, "a slide, at the same distance");
    // Work already in view does not move it.
    let here = s.camera.clone();
    add_box(&mut s, 302.0, 201.0);
    wait(&mut s, 100.0);
    assert_eq!(s.camera, here);
    // The user takes the view: following waits, and the page is told.
    s.pointer(PointerEvent { kind: PointerKind::Down, x: 600.0, y: 400.0, button: Button::Left, mods: 0 });
    s.pointer(PointerEvent { kind: PointerKind::Up, x: 600.0, y: 400.0, button: Button::Left, mods: 0 });
    assert!(s.show.paused);
    assert_eq!(s.show_hud()[HUD_LEN - 1], 1.0, "the Follow chip shows");
    let held = s.camera.clone();
    add_box(&mut s, 10.0, 10.0);
    wait(&mut s, FOLLOW_MS + 50.0);
    assert_eq!(s.camera, held, "the view stays where the user put it");
    // Follow brings it back.
    s.run("agents.follow", &json!({ "on": true })).unwrap();
    assert!(!s.show.paused);
    add_box(&mut s, -150.0, -150.0);
    wait(&mut s, FOLLOW_MS + 50.0);
    assert!((s.camera.target - local_of(&s, at(-150.0, -150.0, 1.0))).length() < 0.5);
}

#[test]
fn an_agent_that_moves_the_view_itself_is_not_fought() {
    let mut s = yard(true);
    call(&mut s, "run", json!({ "id": "view.frame", "args": { "center": at(10.0, 10.0, 0.0), "radius": 3.0 } }));
    wait(&mut s, 400.0);
    let framed = s.camera.clone();
    add_box(&mut s, 300.0, 200.0);
    wait(&mut s, FOLLOW_MS + 50.0);
    assert_eq!(s.camera, framed, "following waits after the agent's own move");
    wait(&mut s, QUIET_MS as f32);
    add_box(&mut s, 300.0, 200.0);
    wait(&mut s, FOLLOW_MS + 50.0);
    assert_ne!(s.camera, framed, "and follows again after");
}

#[test]
fn effects_are_never_far_behind_the_work() {
    let mut s = yard(true);
    let now = s.clock_ms;
    for k in 0..30 {
        add_box(&mut s, 2.0 + f64::from(k % 6) * 3.0, 2.0 + f64::from(k / 6) * 3.0);
    }
    let starts: Vec<f64> = s.show.effects.iter().map(|e| e.start).collect();
    assert_eq!(starts.len(), 30);
    assert!(starts.windows(2).all(|w| w[1] >= w[0]), "in order");
    assert!(starts.iter().all(|t| *t <= now + MOST_BEHIND_MS), "{starts:?}");
    assert!((starts[1] - starts[0] - STAGGER_MS).abs() < 1e-9, "staggered while there is time");
}

#[test]
fn many_objects_in_one_step_grow_together() {
    let mut s = yard(true);
    s.agents.current = Some("Claude".into());
    let begin = s.show_begin();
    for k in 0..40 {
        s.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [at(0.0, f64::from(k) * 0.5, 0.0), at(20.0, f64::from(k) * 0.5, 0.0)] } })).unwrap();
    }
    s.show_end("Claude", "run", Some(begin), None);
    s.agents.current = None;
    assert_eq!(s.show.effects.len(), 40);
    let first = s.show.effects[0].start;
    assert!(s.show.effects.iter().all(|e| e.start == first && e.draw_ms == 900.0 && e.pulse_ms == 0.0));
}

#[test]
fn removed_and_changed_objects_fade_and_pulse() {
    let mut s = yard(true);
    let id = add_box(&mut s, 10.0, 10.0);
    wait(&mut s, 2000.0);
    s.run("agents.level", &json!({ "level": "full" })).unwrap();
    call(&mut s, "run", json!({ "id": "draw.select", "args": { "id": id } }));
    call(&mut s, "run", json!({ "id": "draw.delete" }));
    assert!(s.drawing.objects.is_empty());
    assert_eq!(s.show.effects.len(), 1);
    assert_eq!(s.show.effects[0].look, effect::Look::Ghost);
    call(&mut s, "run", json!({ "id": "edit.undo" }));
    assert_eq!(s.show.effects.last().unwrap().look, effect::Look::Draw, "undone, it draws itself in again");
}

#[test]
fn an_agents_click_lands_where_it_would_with_watch_off() {
    let line = |watch: bool| {
        let mut s = yard(true);
        s.run("agents.watch", &json!({ "on": watch })).unwrap();
        call(&mut s, "look", json!({}));
        let seen = s.camera.clone();
        // Work far away: with Watch on, the view follows it.
        add_box(&mut s, 300.0, 200.0);
        wait(&mut s, FOLLOW_MS + 50.0);
        assert_eq!(s.camera != seen, watch, "the view followed only with Watch on");
        let followed = s.camera.clone();
        // The agent draws a line by clicks at places it saw in its picture.
        call(&mut s, "key", json!({ "chord": "L" }));
        for (x, y) in [(500.0, 300.0), (700.0, 450.0)] {
            call(&mut s, "pointer", json!({ "action": "click", "at": { "x": x, "y": y } }));
            s.advance(400.0);
        }
        call(&mut s, "key", json!({ "chord": "Enter" }));
        assert_eq!(s.camera, followed, "the followed view is put back after each click");
        let o = s.drawing.objects.iter().find(|o| matches!(o.shape, Shape::Polyline { .. })).expect("a line was drawn").shape.points().to_vec();
        o
    };
    let (on, off) = (line(true), line(false));
    assert_eq!(on.len(), 2);
    for (a, b) in on.iter().zip(&off) {
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-6), "{a:?} vs {b:?}");
    }
}

#[test]
fn a_look_settles_the_view_and_pictures_are_drawn_clean() {
    let mut s = yard(true);
    add_box(&mut s, 300.0, 200.0);
    wait(&mut s, 100.0);
    let going = s.glide.as_ref().map(|g| g.to.clone()).expect("following");
    call(&mut s, "look", json!({}));
    assert_eq!(s.camera, going, "the look sees where the view was going");
    assert!(s.glide.is_none());
    wait(&mut s, 700.0);
    assert!(shown_over(&s) > 0);
    s.show_clean(true);
    assert_eq!(shown_over(&s), 0, "no effect in a picture");
    assert!(drawn(&s) > 0, "and nothing hidden");
    assert!(!s.point_fx().on);
    s.show_clean(false);
    assert!(shown_over(&s) > 0);
}

#[test]
fn without_motion_work_glows_instead_of_tracing() {
    let mut s = yard(false);
    add_box(&mut s, 300.0, 200.0);
    assert!(drawn(&s) > 0, "nothing hidden");
    assert!((s.camera.target - local_of(&s, at(300.0, 200.0, 1.0))).length() < 0.5, "the view jumps there");
    wait(&mut s, 200.0);
    assert!(shown_over(&s) > 0, "a glow");
}

#[test]
fn painted_points_are_marked_and_a_front_runs_through_them() {
    let mut s = yard(true);
    let (scan, total) = s.scan_key(0).unwrap();
    let painted: Vec<u32> = (0..total as u32).filter(|i| i % 3 == 0).collect();
    let code = s.drawing.objects.painted.code_of("ground").unwrap();
    s.agents.current = Some("Claude".into());
    let begin = s.show_begin();
    s.step_points("Paint Ground", code, vec![(scan, total, painted.clone())]).unwrap();
    s.show_end("Claude", "run", Some(begin), None);
    s.agents.current = None;
    let fx = s.point_fx();
    assert!(fx.on && fx.target == 1, "{fx:?}");
    assert_eq!(fx.front, 0.0, "the front waits at the middle");
    // Exactly the painted points carry the bit.
    for key in s.loaded_keys() {
        let node = s.node(key).unwrap();
        let mut aux = node.points.gpu_aux();
        let index = node.points.index.clone();
        s.fresh_bits(key, &mut aux);
        for (a, i) in aux.iter().zip(&index) {
            assert_eq!(a & points::FRESH_BIT != 0, i % 3 == 0, "point {i}");
        }
    }
    let rev = s.fresh_rev();
    assert!(rev > 0);
    wait(&mut s, 2500.0);
    assert!(!s.point_fx().on, "over");
}

#[test]
fn an_agents_analysis_that_changes_points_sweeps_the_cloud() {
    let mut s = yard(true);
    s.agents.acting = Some(("Claude".into(), true));
    s.drop_parts(0, &[0]);
    s.show_result(7, Some(&crate::analysis::Job::Denoise { k: 8, sigma: 2.5, radius: 1.0 }));
    s.agents.acting = None;
    let fx = s.point_fx();
    assert!(fx.on && fx.target == 2, "{fx:?}");
    assert_eq!(fx.mask[0], (1 << 7) | (1 << 18), "noise classes flash");
    // The user's own analysis is not shown.
    let mut s = yard(true);
    s.drop_parts(0, &[0]);
    s.agents.acting = Some(("Someone".into(), false));
    s.show_result(8, None);
    s.agents.acting = None;
    assert!(!s.point_fx().on);
}

#[test]
fn a_cloud_an_agent_opened_appears_from_its_middle() {
    let mut s = yard(true);
    s.agents.opening.push_back(9);
    s.agents.steps.push_back(crate::agent::StepRow { id: 9, at: 0, agent: "Claude".into(), tool: "open".into(), what: "open yard".into(), ok: None, answer: String::new(), done: String::new(), focus: None, objects: Vec::new() });
    s.agent_opened(9, 0);
    let fx = s.point_fx();
    assert!(fx.on && fx.ahead == 1.0, "points ahead are the background: {fx:?}");
    assert!(s.agents.steps.back().unwrap().focus.is_some(), "the step knows where");
}

#[test]
fn the_pointer_and_the_caption_are_reported_then_fade() {
    let mut s = yard(true);
    add_box(&mut s, 10.0, 10.0);
    wait(&mut s, 50.0);
    let hud = s.show_hud();
    assert_eq!(hud.len(), HUD_LEN);
    assert_eq!(hud[0], 1.0, "one pointer");
    assert_eq!(hud[1], 1.0, "in sight");
    assert!(hud[2] > 0.0 && hud[2] < W && hud[3] > 0.0 && hud[3] < H, "on the canvas: {hud:?}");
    let cap = 1 + MOST_CURSORS * 7;
    assert_eq!(hud[cap], 1.0, "the caption shows");
    assert_eq!(hud[cap + 1], -1.0, "no progress");
    let text: Value = serde_json::from_str(&s.show_text()).unwrap();
    assert_eq!(text["cursors"][0]["name"], "Claude");
    assert!(text["caption"]["text"].as_str().unwrap().len() > 3, "{text}");
    let rev = s.show_rev();
    wait(&mut s, (LINGER_MS + FADE_MS) as f32 + 200.0);
    let hud = s.show_hud();
    assert_eq!(hud[1], 0.0, "the pointer faded");
    assert_eq!(hud[cap], 0.0, "and the caption");
    assert_eq!(s.show_rev(), rev, "the words did not change");
    // A click ripples.
    call(&mut s, "pointer", json!({ "action": "click", "at": { "x": 600.0, "y": 400.0 } }));
    assert_eq!(s.show_hud()[5], 1.0, "one click");
}

#[test]
fn a_step_that_changed_something_can_be_located() {
    let mut s = yard(true);
    add_box(&mut s, 300.0, 200.0);
    wait(&mut s, 3000.0);
    let step = s.agents.steps.back().unwrap();
    assert!(step.focus.is_some() && step.objects.len() == 1);
    let n = step.id;
    let topic: Value = serde_json::from_str(&s.snapshot("agents")).unwrap();
    assert!(topic["steps"][0]["where"].is_array(), "the topic says where");
    // The panel lists it as a link.
    let panel = serde_json::to_value(s.panels()).unwrap();
    let agents = panel.as_array().unwrap().iter().find(|p| p["id"] == "agents").unwrap();
    assert!(agents["widgets"].as_array().unwrap().iter().any(|w| w["w"] == "link" && w["run"]["args"]["step"] == n));
    // The user goes back home, then locates the step.
    s.run("view.fit", &Value::Null).unwrap();
    wait(&mut s, 400.0);
    s.run("agents.locate", &json!({ "step": n })).unwrap();
    wait(&mut s, 400.0);
    assert!((s.camera.target - local_of(&s, at(300.0, 200.0, 1.0))).length() < 1.0);
    assert!(shown_over(&s) > 0, "its box pulses again");
    assert!(s.run("agents.locate", &json!({ "step": 9999 })).is_err());
}

#[test]
fn the_panel_has_the_switches_and_they_are_kept() {
    let mut s = yard(true);
    let panel = serde_json::to_value(s.panels()).unwrap();
    let agents = panel.as_array().unwrap().iter().find(|p| p["id"] == "agents").unwrap().to_string();
    assert!(agents.contains("Watch agents work") && agents.contains("Follow with the view"));
    s.run("agents.follow", &json!({ "on": false })).unwrap();
    s.run("agents.watch", &json!({ "on": false })).unwrap();
    let kept = s.settings();
    assert!(!kept.agents.watch && !kept.agents.follow);
    // Settings saved before Watch existed turn it on.
    let old: crate::settings::Settings = serde_json::from_value(json!({ "agents": { "allow": true } })).unwrap();
    assert!(old.agents.watch && old.agents.follow);
    // Agents cannot change these.
    let reply = s.agent(&json!({ "tool": "run", "args": { "id": "agents.watch" }, "agent": "Claude" }));
    assert_eq!(reply["ok"], false);
}
