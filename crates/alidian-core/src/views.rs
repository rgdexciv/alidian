//! Splitting the canvas into up to four views.

use crate::camera::{Camera, Preset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    /// The view the user steers freely.
    Main,
    Top,
    Front,
    Right,
}

impl ViewKind {
    /// The kinds shown for a split into `count` views, in drawing order.
    pub fn for_count(count: u8) -> &'static [ViewKind] {
        match count {
            0 | 1 => &[ViewKind::Main],
            2 => &[ViewKind::Main, ViewKind::Top],
            3 => &[ViewKind::Main, ViewKind::Top, ViewKind::Front],
            _ => &[ViewKind::Main, ViewKind::Top, ViewKind::Front, ViewKind::Right],
        }
    }

    pub fn preset(self) -> Option<Preset> {
        match self {
            ViewKind::Main => None,
            ViewKind::Top => Some(Preset::Top),
            ViewKind::Front => Some(Preset::Front),
            ViewKind::Right => Some(Preset::Right),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ViewKind::Main => "main",
            ViewKind::Top => "top",
            ViewKind::Front => "front",
            ViewKind::Right => "right",
        }
    }
}

/// One view of the canvas, as drawn in the current frame.
#[derive(Clone, Debug)]
pub struct Viewport {
    pub kind: ViewKind,
    /// x, y, width, height in pixels, y measured from the top of the canvas.
    pub rect: [f32; 4],
    pub camera: Camera,
    /// Renderer keys this view draws, parents before children.
    pub draw: Vec<u32>,
    /// For each key in `draw`, the world size its points are grown to so
    /// they close the gaps between them, or 0 to leave them at the set size.
    pub sizes: Vec<f32>,
}

/// Where each view of a split sits: x, y, width, height, y from the top.
/// One view fills the canvas; two sit side by side; three put the main view
/// on the left with two stacked on the right; four make a grid.
pub fn rects(count: u8, w: f32, h: f32) -> Vec<[f32; 4]> {
    let (w, h) = (w.max(1.0), h.max(1.0));
    let (left, top) = ((w * 0.5).floor(), (h * 0.5).floor());
    match count {
        0 | 1 => vec![[0.0, 0.0, w, h]],
        2 => vec![[0.0, 0.0, left, h], [left, 0.0, w - left, h]],
        3 => vec![[0.0, 0.0, left, h], [left, 0.0, w - left, top], [left, top, w - left, h - top]],
        _ => vec![[0.0, 0.0, left, top], [left, 0.0, w - left, top], [0.0, top, left, h - top], [left, top, w - left, h - top]],
    }
}

/// The index of the rectangle holding a point, if any.
pub fn hit(rects: &[[f32; 4]], x: f32, y: f32) -> Option<usize> {
    rects.iter().position(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
}

/// How the canvas is split, and the cameras of the side views.
#[derive(Clone, Debug)]
pub struct Layout {
    pub count: u8,
    /// Side views follow the main view's target and scale.
    pub linked: bool,
    /// The side views' own cameras, used when they are not linked.
    pub own: [Camera; 3],
}

impl Default for Layout {
    fn default() -> Layout {
        Layout { count: 1, linked: true, own: [Camera::default(), Camera::default(), Camera::default()] }
    }
}

impl Layout {
    /// The camera a side view shows when it follows the main view.
    pub fn following(main: &Camera, kind: ViewKind) -> Camera {
        let mut camera = main.clone();
        if let Some(preset) = kind.preset() {
            camera.set_preset(preset);
            camera.ortho = true;
        }
        camera
    }

    /// The camera of view `index` (0 is the main view).
    pub fn camera(&self, main: &Camera, index: usize) -> Camera {
        let kind = ViewKind::for_count(self.count).get(index).copied().unwrap_or(ViewKind::Main);
        match (kind, self.linked) {
            (ViewKind::Main, _) => main.clone(),
            (_, true) => Layout::following(main, kind),
            (_, false) => self.own.get(index.wrapping_sub(1)).cloned().unwrap_or_else(|| Layout::following(main, kind)),
        }
    }

    /// Stop following: each side view keeps the camera it has now.
    pub fn unlink(&mut self, main: &Camera) {
        for (slot, kind) in self.own.iter_mut().zip([ViewKind::Top, ViewKind::Front, ViewKind::Right]) {
            *slot = Layout::following(main, kind);
        }
        self.linked = false;
    }
}
