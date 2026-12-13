//! Orbit camera. Z is up, angles are radians, and the camera looks at
//! `target` from `dist` away.

use crate::math;
use glam::{Mat4, Vec3};

const PITCH_LIMIT: f32 = 89.9 * std::f32::consts::PI / 180.0;
const DIST_MIN: f32 = 1e-3;
const DIST_MAX: f32 = 1e7;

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
            yaw: (-60.0_f32).to_radians(),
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
        self.right().cross(-self.back())
    }

    /// Rotation part of the view: the world as seen from an eye at the origin.
    /// Drawing with this and positions already made relative to the eye keeps
    /// far-away scenes from shaking.
    pub fn view_rot(&self) -> Mat4 {
        math::look_to(-self.back(), Vec3::Z)
    }

    pub fn view(&self) -> Mat4 {
        self.view_rot() * Mat4::from_translation(-self.eye())
    }

    fn half_height(&self) -> f32 {
        self.dist * (self.fov_y * 0.5).tan()
    }

    pub fn proj(&self, aspect: f32) -> Mat4 {
        let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 1.0 };
        let reach = self.span * 2.5;
        if self.ortho {
            let hh = self.half_height();
            math::orthographic(hh * aspect, hh, -reach, self.dist + reach)
        } else {
            let far = (self.dist + reach).max(self.dist * 4.0);
            let near = (far * 1e-5).max(self.dist * 0.005);
            math::perspective(self.fov_y, aspect, near, far)
        }
    }

    /// Turn around the target. Positive `dx` moves the eye counter-clockwise,
    /// positive `dy` raises it.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() {
            self.yaw = (self.yaw + dx).rem_euclid(std::f32::consts::TAU);
        }
        if dy.is_finite() {
            self.pitch = (self.pitch + dy).clamp(-PITCH_LIMIT, PITCH_LIMIT);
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
}
