//! Steering the camera with the pointer and the wheel, and gliding between
//! views.

use crate::camera::{Camera, Preset};
use crate::gizmo;
use crate::keymap::SHIFT;
use crate::pick;
use crate::session::Session;
use crate::views;
use glam::Vec3;
use std::f32::consts::PI;

/// How the pointer steers the main view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Left turns around the target, right slides.
    Orbit,
    /// Left looks around from where the eye is, the wheel moves ahead.
    Fly,
    /// A map: left slides, right turns it, and the view never tilts.
    TopDown,
}

impl Style {
    pub fn name(self) -> &'static str {
        match self {
            Style::Orbit => "orbit",
            Style::Fly => "fly",
            Style::TopDown => "topdown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Down,
    Move,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    None,
    Left,
    Middle,
    Right,
}

/// What the pointer did. `x`, `y` are canvas pixels from the top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    pub kind: PointerKind,
    pub x: f32,
    pub y: f32,
    pub button: Button,
    pub mods: u8,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Orbit,
    Pan,
    Look,
    Turn,
}

/// A press that has not been released yet.
pub(crate) struct Drag {
    view: usize,
    mode: Mode,
    start: (f32, f32),
    last: (f32, f32),
    /// The pointer has travelled far enough that this is not a click.
    moved: bool,
    on_cube: bool,
    button: Button,
    /// The cloud point that was under the pointer when turning began.
    pivot: Option<Vec3>,
    /// The press took hold of a drawn corner: the drag moves it, not the view.
    edit: bool,
    /// The press began a painting stroke: the drag paints, not turns the view.
    paint: bool,
}

/// A camera move in progress.
pub(crate) struct Glide {
    pub(crate) from: Camera,
    pub(crate) to: Camera,
    pub(crate) elapsed: f32,
    /// How long it takes, and whether it eases in as well as out (the view
    /// following an agent does; a jump between views only settles).
    pub(crate) ms: f32,
    pub(crate) both: bool,
}

impl Glide {
    /// The view following an agent's work: slower, easing in and out.
    pub(crate) fn follow(from: Camera, to: Camera, ms: f32) -> Glide {
        Glide { from, to, elapsed: 0.0, ms, both: true }
    }
}

/// How long a glide between views takes.
const GLIDE_MS: f32 = 250.0;
/// Side of the view cube and its distance from the view's corner, in pixels.
const CUBE_PX: f32 = 84.0;
const CUBE_MARGIN: f32 = 14.0;
/// Travel beyond which a press is a drag, not a click.
const CLICK_SLOP: f32 = 3.0;

fn inside(rect: [f32; 4], x: f32, y: f32) -> bool {
    x >= rect[0] && x < rect[0] + rect[2] && y >= rect[1] && y < rect[1] + rect[3]
}

impl Session {
    /// The canvas changed size, in pixels.
    pub fn resize(&mut self, w: f32, h: f32) {
        if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
            self.canvas = (w, h);
        }
    }

    pub fn nav_style(&self) -> Style {
        self.style
    }

    fn rects(&self) -> Vec<[f32; 4]> {
        views::rects(self.layout.count, self.canvas.0, self.canvas.1)
    }

    // --- gliding ----------------------------------------------------------------

    /// Send the main camera somewhere: a short glide, or at once when motion
    /// is turned off.
    pub(crate) fn go(&mut self, to: Camera) {
        // A move asked for (not the view following an agent): the user's
        // own pauses following.
        self.show_glide_started();
        self.show_user_view();
        if self.motion {
            self.glide = Some(Glide { from: self.camera.clone(), to, elapsed: 0.0, ms: GLIDE_MS, both: false });
        } else {
            self.glide = None;
            self.camera = to;
            self.view_moved();
        }
    }

    /// As `go`, for a move the program makes itself (a cloud just opened is
    /// brought into view): it is not the user taking the view.
    pub(crate) fn go_itself(&mut self, to: Camera) {
        self.show_glide_started();
        if self.motion {
            self.glide = Some(Glide { from: self.camera.clone(), to, elapsed: 0.0, ms: GLIDE_MS, both: false });
        } else {
            self.glide = None;
            self.camera = to;
            self.view_moved();
        }
    }

    /// Let `dt_ms` milliseconds pass.
    pub fn advance(&mut self, dt_ms: f32) {
        if dt_ms.is_finite() && dt_ms > 0.0 {
            self.clock_ms += f64::from(dt_ms);
        }
        self.frames_advance(dt_ms);
        self.follow_step();
        self.work_tick(dt_ms);
        self.show_tick(dt_ms);
        let Some(glide) = self.glide.as_mut() else {
            return;
        };
        if dt_ms.is_finite() && dt_ms > 0.0 {
            glide.elapsed += dt_ms;
        }
        let t = glide.elapsed / glide.ms.max(1.0);
        if t >= 1.0 {
            self.camera = glide.to.clone();
            self.glide = None;
        } else if glide.both {
            // Easing in and out.
            let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
            self.camera = Camera::blend(&glide.from, &glide.to, e);
        } else {
            // Fast at first, settling at the end.
            self.camera = Camera::blend(&glide.from, &glide.to, 1.0 - (1.0 - t).powi(3));
        }
        self.view_moved();
    }

    /// The main camera changed: let the panels know if what they show did.
    pub(crate) fn view_moved(&mut self) {
        let now = (self.camera.preset(), self.camera.ortho);
        if now != self.shown_view {
            self.shown_view = now;
            self.touch("view");
        }
    }

    // --- the view cube ------------------------------------------------------------

    /// Where the view cube sits, in canvas pixels. `None` when the main view
    /// is too small for one.
    pub fn cube_rect(&self) -> Option<[f32; 4]> {
        let main = self.rects().first().copied()?;
        (main[2] >= 240.0 && main[3] >= 200.0).then(|| [main[0] + main[2] - CUBE_PX - CUBE_MARGIN, main[1] + CUBE_MARGIN, CUBE_PX, CUBE_PX])
    }

    /// The view a click at this place on the cube would turn to.
    pub fn cube_face_at(&self, x: f32, y: f32) -> Option<Preset> {
        let rect = self.cube_rect().filter(|r| inside(*r, x, y))?;
        gizmo::cube_face(&self.camera, (x - rect[0]) / rect[2], (y - rect[1]) / rect[3])
    }

    /// The cube face the pointer is over, for lighting it up.
    pub fn cube_hover(&self) -> Option<Preset> {
        self.cube_hover
    }

    // --- pointer and wheel ----------------------------------------------------------

    fn mode_for(&self, view: usize, button: Button, mods: u8) -> Option<Mode> {
        if button == Button::None {
            return None;
        }
        if view != 0 {
            // Side views show a fixed direction: they can only be slid.
            return Some(Mode::Pan);
        }
        let left = button == Button::Left;
        Some(match self.style {
            Style::Orbit if left && mods & SHIFT == 0 => Mode::Orbit,
            Style::Orbit => Mode::Pan,
            Style::TopDown if left => Mode::Pan,
            Style::TopDown => Mode::Turn,
            Style::Fly if left => Mode::Look,
            Style::Fly => Mode::Pan,
        })
    }

    fn store_camera(&mut self, view: usize, camera: Camera) {
        if view == 0 {
            self.camera = camera;
        } else if self.layout.linked {
            // The main view follows where a side view was slid or zoomed to.
            self.camera.target = camera.target;
            self.camera.dist = camera.dist;
        } else if let Some(own) = self.layout.own.get_mut(view - 1) {
            *own = camera;
        }
        self.view_moved();
    }

    pub fn pointer(&mut self, ev: PointerEvent) {
        self.pointer_event(ev);
        // A click may have moved the selection: the Draw list follows it.
        self.list_tidy();
    }

    fn pointer_event(&mut self, ev: PointerEvent) {
        self.someone_works();
        if !(ev.x.is_finite() && ev.y.is_finite()) {
            return;
        }
        match ev.kind {
            PointerKind::Down => {
                // Taking hold of the view stops any glide where it is, and
                // the user's hand pauses the view following an agent.
                self.glide = None;
                self.show_user_view();
                let Some(view) = views::hit(&self.rects(), ev.x, ev.y) else {
                    return;
                };
                // With the edit tool, a press on a selected object's corner or
                // middle handle takes hold of it.
                if ev.button == Button::Left && self.grab(view, ev.x, ev.y, ev.mods & SHIFT != 0) {
                    self.drag = Some(Drag { view, mode: Mode::Orbit, start: (ev.x, ev.y), last: (ev.x, ev.y), moved: false, on_cube: false, button: ev.button, pivot: None, edit: true, paint: false });
                    return;
                }
                // With a painting tool, a press starts a stroke.
                if ev.button == Button::Left && self.paint_start(view, ev.x, ev.y) {
                    self.drag = Some(Drag { view, mode: Mode::Orbit, start: (ev.x, ev.y), last: (ev.x, ev.y), moved: false, on_cube: false, button: ev.button, pivot: None, edit: false, paint: true });
                    return;
                }
                let Some(mode) = self.mode_for(view, ev.button, ev.mods) else {
                    return;
                };
                let on_cube = view == 0 && self.cube_rect().is_some_and(|r| inside(r, ev.x, ev.y));
                // Turning pivots on whatever part of the cloud was grabbed.
                let pivot = if mode == Mode::Orbit && !on_cube { pick::pick(self, view, ev.x, ev.y, pick::RADIUS_PX).map(|hit| hit.local) } else { None };
                self.drag = Some(Drag { view, mode, start: (ev.x, ev.y), last: (ev.x, ev.y), moved: false, on_cube, button: ev.button, pivot, edit: false, paint: false });
            }
            PointerKind::Move => {
                let Some(mut drag) = self.drag.take() else {
                    self.cube_hover = self.cube_face_at(ev.x, ev.y);
                    let view = views::hit(&self.rects(), ev.x, ev.y);
                    self.tool_hover(view, ev.x, ev.y);
                    self.draw_hover(view, ev.x, ev.y);
                    return;
                };
                if drag.paint {
                    self.paint_move(ev.x, ev.y);
                    self.drag = Some(drag);
                    return;
                }
                if drag.edit {
                    drag.moved |= (ev.x - drag.start.0).abs() + (ev.y - drag.start.1).abs() > CLICK_SLOP;
                    if drag.moved {
                        self.grab_move(ev.x, ev.y);
                    }
                    self.drag = Some(drag);
                    return;
                }
                let (dx, dy) = (ev.x - drag.last.0, ev.y - drag.last.1);
                drag.last = (ev.x, ev.y);
                drag.moved |= (ev.x - drag.start.0).abs() + (ev.y - drag.start.1).abs() > CLICK_SLOP;
                if let Some(rect) = self.rects().get(drag.view).copied() {
                    let h = rect[3].max(1.0);
                    let mut camera = self.layout.camera(&self.camera, drag.view);
                    match drag.mode {
                        // A drag across the height of the view is half a turn.
                        Mode::Orbit => match drag.pivot {
                            Some(pivot) => camera.orbit_about(pivot, -dx / h * PI, dy / h * PI),
                            None => camera.orbit(-dx / h * PI, dy / h * PI),
                        },
                        Mode::Turn => camera.orbit(-dx / h * PI, 0.0),
                        Mode::Pan => camera.pan(dx, -dy, h),
                        Mode::Look => camera.look_around(dx / h * camera.fov_y, dy / h * camera.fov_y),
                    }
                    self.store_camera(drag.view, camera);
                }
                self.drag = Some(drag);
            }
            PointerKind::Up => {
                let Some(drag) = self.drag.take() else {
                    return;
                };
                if drag.edit {
                    self.grab_release();
                    return;
                }
                if drag.paint {
                    self.paint_move(ev.x, ev.y);
                    self.paint_end();
                    return;
                }
                if drag.moved {
                    return;
                }
                // A press and release in one place is a click.
                if drag.on_cube {
                    if let Some(preset) = self.cube_face_at(ev.x, ev.y) {
                        let mut to = self.camera.clone();
                        to.set_preset(preset);
                        self.go(to);
                    }
                } else if drag.button == Button::Left && !self.draw_click(drag.view, ev.x, ev.y, ev.mods & SHIFT != 0) {
                    self.click(drag.view, ev.x, ev.y);
                }
            }
        }
    }

    /// The wheel turned by `delta` pixels (down is positive) at a place on
    /// the canvas.
    pub fn wheel(&mut self, x: f32, y: f32, delta: f32, _mods: u8) {
        self.someone_works();
        if !(x.is_finite() && y.is_finite() && delta.is_finite()) {
            return;
        }
        let delta = delta.clamp(-2000.0, 2000.0);
        self.glide = None;
        self.show_user_view();
        let rects = self.rects();
        let Some(view) = views::hit(&rects, x, y) else {
            return;
        };
        let rect = rects[view];
        let mut camera = self.layout.camera(&self.camera, view);
        if view == 0 && self.style == Style::Fly {
            camera.dolly(-delta * 0.002 * camera.dist);
        } else {
            let (u, v) = ((x - rect[0]) / rect[2], (y - rect[1]) / rect[3]);
            // Zoom on the cloud under the pointer; over empty space, on the
            // plane the camera is looking at.
            let anchor = pick::pick(self, view, x, y, pick::RADIUS_PX).map_or_else(|| camera.focus_point(u, v, rect[2] / rect[3]), |hit| hit.local);
            camera.zoom_toward((delta * 0.0015).exp(), anchor);
        }
        self.store_camera(view, camera);
    }
}
