//! Orbit camera. Z is up, angles are radians, and the camera looks at
//! `target` from `dist` away.

use crate::math;
use glam::{Mat4, Vec3};
use std::f32::consts::{PI, TAU};

const PITCH_LIMIT: f32 = 89.9 * PI / 180.0;
const DIST_MIN: f32 = 1e-3;
const DIST_MAX: f32 = 1e7;

/// The standard directions to look from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Top,
    Bottom,
    /// From the south, looking north.
    Front,
    Back,
    Left,
    /// From the east, looking west.
    Right,
    Iso,
}

impl Preset {
    pub const ALL: [Preset; 7] = [Preset::Top, Preset::Bottom, Preset::Front, Preset::Back, Preset::Left, Preset::Right, Preset::Iso];

    /// Yaw and pitch of the eye, in degrees.
    fn degrees(self) -> (f32, f32) {
        match self {
            Preset::Top => (-90.0, 89.9),
            Preset::Bottom => (90.0, -89.9),
            Preset::Front => (-90.0, 0.0),
            Preset::Back => (90.0, 0.0),
            Preset::Left => (180.0, 0.0),
            Preset::Right => (0.0, 0.0),
            Preset::Iso => (-135.0, 35.264),
        }
    }

    /// Yaw and pitch of the eye, in radians, yaw between 0 and a full turn.
    pub fn angles(self) -> (f32, f32) {
        let (yaw, pitch) = self.degrees();
        (yaw.to_radians().rem_euclid(TAU), pitch.to_radians())
    }

    pub fn name(self) -> &'static str {
        match self {
            Preset::Top => "top",
            Preset::Bottom => "bottom",
            Preset::Front => "front",
            Preset::Back => "back",
            Preset::Left => "left",
            Preset::Right => "right",
            Preset::Iso => "iso",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub target: Vec3,
    /// Compass angle of the eye around the target, counter-clockwise from +X.
    pub yaw: f32,
    /// Height angle of the eye above the horizon.
    pub pitch: f32,
    pub dist: f32,
    pub fov_y: f32,
    pub ortho: bool,
    /// Radius of what should stay inside the depth range, set by `fit`.
    pub span: f32,
}

impl Default for Camera {
    fn default() -> Camera {
        Camera {
            target: Vec3::ZERO,
            yaw: (-60.0_f32).to_radians().rem_euclid(TAU),
            pitch: 30.0_f32.to_radians(),
            dist: 10.0,
            fov_y: 45.0_f32.to_radians(),
            ortho: false,
            span: 10.0,
        }
    }
}

impl Camera {
    /// Unit vector from the target to the eye.
    fn back(&self) -> Vec3 {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(cp * cy, cp * sy, sp)
    }

    /// The direction the camera looks in.
    pub fn forward(&self) -> Vec3 {
        -self.back()
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.dist
    }

    /// Screen-right in world space. Always horizontal.
    pub fn right(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(-sy, cy, 0.0)
    }

    /// Screen-up in world space.
    pub fn up(&self) -> Vec3 {
        self.right().cross(self.forward())
    }

    /// Rotation part of the view: the world as seen from an eye at the origin.
    /// Drawing with this and positions already made relative to the eye keeps
    /// far-away scenes from shaking.
    pub fn view_rot(&self) -> Mat4 {
        math::look_to(self.forward(), Vec3::Z)
    }

    pub fn view(&self) -> Mat4 {
        self.view_rot() * Mat4::from_translation(-self.eye())
    }

    /// Half the height of the view at the target's distance.
    pub fn half_height(&self) -> f32 {
        self.dist * (self.fov_y * 0.5).tan()
    }

    pub fn proj(&self, aspect: f32) -> Mat4 {
        let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 1.0 };
        let (near, far) = self.clip_planes();
        if self.ortho {
            let hh = self.half_height();
            math::orthographic(hh * aspect, hh, near, far)
        } else {
            math::perspective(self.fov_y, aspect, near, far)
        }
    }

    /// How near and how far the camera draws, as distances along its view
    /// direction. A flat view also takes in what lies behind the eye.
    pub fn clip_planes(&self) -> (f32, f32) {
        let reach = self.span * 2.5;
        if self.ortho {
            (-reach, self.dist + reach)
        } else {
            let far = (self.dist + reach).max(self.dist * 4.0);
            ((far * 1e-5).max(self.dist * 0.005), far)
        }
    }

    /// Pixels a world unit covers in a view `viewport_h` pixels tall: at
    /// distance 1 in perspective, everywhere in a flat view.
    pub fn px_per_unit(&self, viewport_h: f32) -> f32 {
        let half = if self.ortho { self.half_height() } else { (self.fov_y * 0.5).tan() };
        viewport_h / (2.0 * half.max(1e-9))
    }

    // --- looking through the view --------------------------------------------

    /// The ray through a place in the view: `u`, `v` run 0 to 1 from the top
    /// left. Returns where it starts and its unit direction.
    pub fn ray(&self, u: f32, v: f32, aspect: f32) -> (Vec3, Vec3) {
        let (x, y) = (2.0 * u - 1.0, 1.0 - 2.0 * v);
        if self.ortho {
            let hh = self.half_height();
            (self.eye() + self.right() * (x * hh * aspect) + self.up() * (y * hh), self.forward())
        } else {
            let hh = (self.fov_y * 0.5).tan();
            let dir = self.forward() + self.right() * (x * hh * aspect) + self.up() * (y * hh);
            (self.eye(), dir.normalize_or(self.forward()))
        }
    }

    /// Where that ray meets the plane through the target that faces the
    /// camera: the point "under the cursor" when nothing else is known.
    pub fn focus_point(&self, u: f32, v: f32, aspect: f32) -> Vec3 {
        let (origin, dir) = self.ray(u, v, aspect);
        let forward = self.forward();
        let along = dir.dot(forward);
        if along.abs() < 1e-6 {
            return self.target;
        }
        origin + dir * ((self.target - origin).dot(forward) / along)
    }

    /// Where a point lands in the view, 0 to 1 from the top left. `None` for
    /// a point behind a perspective camera.
    pub fn project(&self, p: Vec3, aspect: f32) -> Option<(f32, f32)> {
        let clip = self.proj(aspect) * self.view() * p.extend(1.0);
        if clip.w <= 1e-6 {
            return None;
        }
        Some(((clip.x / clip.w + 1.0) * 0.5, (1.0 - clip.y / clip.w) * 0.5))
    }

    // --- moving ----------------------------------------------------------------

    /// Turn around the target. Positive `dx` moves the eye counter-clockwise,
    /// positive `dy` raises it.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() {
            self.yaw = (self.yaw + dx).rem_euclid(TAU);
        }
        if dy.is_finite() {
            self.pitch = (self.pitch + dy).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        }
    }

    /// Turn around `pivot` instead of the target: the pivot keeps its place
    /// on screen, which is what grabbing a point and turning should feel like.
    pub fn orbit_about(&mut self, pivot: Vec3, dx: f32, dy: f32) {
        if !pivot.is_finite() {
            return self.orbit(dx, dy);
        }
        let offset = self.target - pivot;
        let (across, upward, ahead) = (offset.dot(self.right()), offset.dot(self.up()), offset.dot(self.forward()));
        self.orbit(dx, dy);
        self.target = pivot + self.right() * across + self.up() * upward + self.forward() * ahead;
    }

    /// Turn the view about the eye, which stays where it is.
    pub fn look_around(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        self.orbit(dx, dy);
        self.target = eye - self.back() * self.dist;
    }

    /// Move the whole camera along its view direction.
    pub fn dolly(&mut self, distance: f32) {
        if distance.is_finite() {
            self.target += self.forward() * distance;
        }
    }

    /// Slide the target by a drag of `dx`, `dy` pixels (y up) in a viewport
    /// `viewport_h` pixels tall, so the scene follows the cursor.
    pub fn pan(&mut self, dx: f32, dy: f32, viewport_h: f32) {
        if !(dx.is_finite() && dy.is_finite() && viewport_h > 0.0) {
            return;
        }
        let world_per_px = 2.0 * self.half_height() / viewport_h;
        self.target += (self.right() * -dx + self.up() * -dy) * world_per_px;
    }

    /// Multiply the distance: below 1 moves in, above 1 moves out.
    pub fn zoom(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.dist = (self.dist * factor).clamp(DIST_MIN, DIST_MAX);
        }
    }

    /// Zoom so that `anchor` stays where it is on screen.
    pub fn zoom_toward(&mut self, factor: f32, anchor: Vec3) {
        if !(factor.is_finite() && factor > 0.0 && anchor.is_finite()) {
            return;
        }
        let dist = (self.dist * factor).clamp(DIST_MIN, DIST_MAX);
        let applied = dist / self.dist;
        self.target = anchor + (self.target - anchor) * applied;
        self.dist = dist;
    }

    /// Frame a box so all of it is in view from the current direction.
    pub fn fit(&mut self, min: Vec3, max: Vec3) {
        if !(min.is_finite() && max.is_finite()) {
            return;
        }
        let half_diagonal = (max - min).length() * 0.5;
        // A single point or an empty box still needs a neighbourhood to look at.
        let radius = if half_diagonal < 1e-4 { 1.0 } else { half_diagonal };
        self.target = (min + max) * 0.5;
        self.span = radius;
        self.dist = (radius / (self.fov_y * 0.5).sin() * 1.05).clamp(DIST_MIN, DIST_MAX);
    }

    // --- presets -----------------------------------------------------------------

    /// Look from a standard direction, at the same target from the same distance.
    pub fn set_preset(&mut self, preset: Preset) {
        (self.yaw, self.pitch) = preset.angles();
    }

    /// The preset the camera is looking from, if it is exactly on one.
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| {
            let (yaw, pitch) = p.angles();
            let turn = (self.yaw - yaw + PI).rem_euclid(TAU) - PI;
            turn.abs() < 1e-4 && (self.pitch - pitch).abs() < 1e-4
        })
    }

    /// A camera part of the way from `a` to `b`: `t` runs 0 to 1. Turning
    /// takes the short way round and distance changes in even steps of scale.
    pub fn blend(a: &Camera, b: &Camera, t: f32) -> Camera {
        if !(t > 0.0) {
            return a.clone();
        }
        if t >= 1.0 {
            return b.clone();
        }
        let turn = (b.yaw - a.yaw + PI).rem_euclid(TAU) - PI;
        Camera {
            target: a.target.lerp(b.target, t),
            yaw: (a.yaw + turn * t).rem_euclid(TAU),
            pitch: a.pitch + (b.pitch - a.pitch) * t,
            dist: a.dist * (b.dist / a.dist).powf(t),
            fov_y: a.fov_y + (b.fov_y - a.fov_y) * t,
            ortho: b.ortho,
            span: a.span + (b.span - a.span) * t,
        }
    }
}
