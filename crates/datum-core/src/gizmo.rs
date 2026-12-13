//! Things drawn over the cloud to help find one's way: the ground grid and
//! the view cube. They are built here as plain coloured lines and triangles;
//! the renderer just draws them.

use crate::camera::{Camera, Preset};
use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// Relative to the eye of the camera the overlay is drawn with.
    pub pos: [f32; 3],
    pub rgba: [u8; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Overlay {
    /// Pairs of line ends.
    pub lines: Vec<Vertex>,
    /// Triples of corners.
    pub tris: Vec<Vertex>,
}

impl Overlay {
    fn line(&mut self, a: Vec3, b: Vec3, rgba: [u8; 4]) {
        self.lines.push(Vertex { pos: a.to_array(), rgba });
        self.lines.push(Vertex { pos: b.to_array(), rgba });
    }

    fn quad(&mut self, corners: [Vec3; 4], rgba: [u8; 4]) {
        for i in [0, 1, 2, 0, 2, 3] {
            self.tris.push(Vertex { pos: corners[i].to_array(), rgba });
        }
    }
}

// --- ground grid -------------------------------------------------------------

/// Lines each side of the centre.
const GRID_HALF: i32 = 40;

/// Distance between grid lines for a camera `dist` from its target: a power
/// of ten that puts between about four and forty lines across the view.
pub fn grid_spacing(dist: f32) -> f32 {
    if !(dist.is_finite() && dist > 0.0) {
        return 1.0;
    }
    10f32.powf((dist * 0.25).log10().floor())
}

/// A grid on the horizontal plane at height `z`, centred under the camera's
/// target and fading out with distance. Every tenth line is stronger.
pub fn grid(camera: &Camera, z: f32) -> Overlay {
    let mut out = Overlay::default();
    let step = grid_spacing(camera.dist);
    let eye = camera.eye();
    // Snap the centre to whole major cells so lines do not slide as the
    // camera moves.
    let snap = |v: f32| (v / (step * 10.0)).round() * step * 10.0;
    let centre = Vec3::new(snap(camera.target.x), snap(camera.target.y), z);
    let reach = GRID_HALF as f32 * step;
    for i in -GRID_HALF..=GRID_HALF {
        let offset = i as f32 * step;
        let major = i % 10 == 0;
        let strength = (1.0 - (i.abs() as f32 / GRID_HALF as f32)).max(0.0);
        let alpha = (strength * if major { 150.0 } else { 70.0 }) as u8;
        if alpha == 0 {
            continue;
        }
        let colour = [120, 132, 150, alpha];
        let clear = [120, 132, 150, 0];
        for (along, across) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::X)] {
            // Each line is two halves so it can fade towards both ends.
            let mid = centre + across * offset - eye;
            for end in [-reach, reach] {
                out.lines.push(Vertex { pos: mid.to_array(), rgba: colour });
                out.lines.push(Vertex { pos: (mid + along * end).to_array(), rgba: clear });
            }
        }
    }
    out
}

// --- view cube ---------------------------------------------------------------

/// One face of the cube: which way it points, the view it stands for, and the
/// letter drawn on it with the directions the letter reads in.
struct Face {
    normal: Vec3,
    preset: Preset,
    right: Vec3,
    up: Vec3,
    letter: &'static [[(u8, u8); 2]],
}

// Letters as strokes on a grid 4 wide and 6 tall.
const T: &[[(u8, u8); 2]] = &[[(0, 6), (4, 6)], [(2, 6), (2, 0)]];
const B: &[[(u8, u8); 2]] = &[
    [(0, 0), (0, 6)],
    [(0, 6), (3, 6)],
    [(3, 6), (4, 5)],
    [(4, 5), (4, 4)],
    [(4, 4), (3, 3)],
    [(3, 3), (0, 3)],
    [(3, 3), (4, 2)],
    [(4, 2), (4, 1)],
    [(4, 1), (3, 0)],
    [(3, 0), (0, 0)],
];
const N: &[[(u8, u8); 2]] = &[[(0, 0), (0, 6)], [(0, 6), (4, 0)], [(4, 0), (4, 6)]];
const S: &[[(u8, u8); 2]] = &[
    [(4, 5), (3, 6)],
    [(3, 6), (1, 6)],
    [(1, 6), (0, 5)],
    [(0, 5), (0, 4)],
    [(0, 4), (1, 3)],
    [(1, 3), (3, 3)],
    [(3, 3), (4, 2)],
    [(4, 2), (4, 1)],
    [(4, 1), (3, 0)],
    [(3, 0), (1, 0)],
    [(1, 0), (0, 1)],
];
const E: &[[(u8, u8); 2]] = &[[(4, 6), (0, 6)], [(0, 6), (0, 0)], [(0, 0), (4, 0)], [(0, 3), (3, 3)]];
const W: &[[(u8, u8); 2]] = &[[(0, 6), (1, 0)], [(1, 0), (2, 4)], [(2, 4), (3, 0)], [(3, 0), (4, 6)]];

// A face is reached by the view that looks at it: the front view looks north
// and so sees the cube's south face.
const FACES: [Face; 6] = [
    Face { normal: Vec3::Z, preset: Preset::Top, right: Vec3::X, up: Vec3::Y, letter: T },
    Face { normal: Vec3::NEG_Z, preset: Preset::Bottom, right: Vec3::NEG_X, up: Vec3::Y, letter: B },
    Face { normal: Vec3::NEG_Y, preset: Preset::Front, right: Vec3::X, up: Vec3::Z, letter: S },
    Face { normal: Vec3::Y, preset: Preset::Back, right: Vec3::NEG_X, up: Vec3::Z, letter: N },
    Face { normal: Vec3::X, preset: Preset::Right, right: Vec3::Y, up: Vec3::Z, letter: E },
    Face { normal: Vec3::NEG_X, preset: Preset::Left, right: Vec3::NEG_Y, up: Vec3::Z, letter: W },
];

/// The camera the cube is drawn with: it looks at a unit cube at the origin
/// from the same direction the main camera looks at the scene.
pub fn cube_camera(main: &Camera) -> Camera {
    Camera { target: Vec3::ZERO, yaw: main.yaw, pitch: main.pitch, dist: 2.0, fov_y: 2.0 * 0.5_f32.atan(), ortho: true, span: 1.0 }
}

/// The face of the cube under a place in the cube's own little view (`u`,
/// `v` from 0 to 1, top left first), as the view it stands for.
pub fn cube_face(main: &Camera, u: f32, v: f32) -> Option<Preset> {
    let (origin, dir) = cube_camera(main).ray(u, v, 1.0);
    // Find where the ray enters the box and through which side.
    let mut enter = f32::NEG_INFINITY;
    let mut leave = f32::INFINITY;
    let mut side = None;
    for axis in 0..3 {
        let (o, d) = (origin[axis], dir[axis]);
        if d.abs() < 1e-6 {
            if o.abs() > 0.5 {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((-0.5 - o) / d, (0.5 - o) / d);
        let (near, far) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
        if near > enter {
            enter = near;
            // The ray comes in through the side it is moving away from.
            let mut normal = Vec3::ZERO;
            normal[axis] = -d.signum();
            side = Some(normal);
        }
        leave = leave.min(far);
    }
    if enter > leave {
        return None;
    }
    let normal = side?;
    FACES.iter().find(|f| f.normal == normal).map(|f| f.preset)
}

/// The cube as triangles and lines, relative to the cube camera's eye.
/// `hover` lights up the face the pointer is over.
pub fn view_cube(main: &Camera, hover: Option<Preset>) -> Overlay {
    let mut out = Overlay::default();
    let eye = cube_camera(main).eye();
    for face in &FACES {
        let centre = face.normal * 0.5;
        let (r, u) = (face.right * 0.5, face.up * 0.5);
        let shade: [u8; 4] = if hover == Some(face.preset) {
            [92, 106, 130, 255]
        } else if face.normal == Vec3::Z {
            [62, 69, 80, 255]
        } else if face.normal == Vec3::NEG_Z {
            [32, 36, 43, 255]
        } else if face.normal.y != 0.0 {
            [48, 54, 64, 255]
        } else {
            [41, 46, 55, 255]
        };
        let corners = [centre - r - u, centre + r - u, centre + r + u, centre - r + u];
        out.quad(corners.map(|c| c - eye), shade);
        for k in 0..4 {
            out.line(corners[k] * 1.002 - eye, corners[(k + 1) % 4] * 1.002 - eye, [118, 128, 144, 255]);
        }
        // The letter, 0.4 of the face high, just off the surface.
        let scale = 0.4 / 6.0;
        let lift = face.normal * 0.506;
        for stroke in face.letter {
            let place = |p: (u8, u8)| lift + face.right * ((f32::from(p.0) - 2.0) * scale) + face.up * ((f32::from(p.1) - 3.0) * scale) - eye;
            out.line(place(stroke[0]), place(stroke[1]), [214, 220, 230, 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cube_shows_six_faces_with_edges_and_letters() {
        let cube = view_cube(&Camera::default(), Some(Preset::Top));
        assert_eq!(cube.tris.len(), 6 * 6);
        assert!(cube.lines.len() >= 6 * 8 + 2 * (2 + 10 + 3 + 11 + 4 + 4));
        assert!(cube.tris.iter().any(|v| v.rgba == [92, 106, 130, 255]), "the hovered face is lit");
    }

    #[test]
    fn each_face_is_found_from_the_view_that_looks_at_it() {
        for face in &FACES {
            let mut cam = Camera::default();
            cam.set_preset(face.preset);
            assert_eq!(cube_face(&cam, 0.5, 0.5), Some(face.preset));
        }
        assert_eq!(cube_face(&Camera::default(), 0.01, 0.01), None, "the corner of the little view misses the cube");
    }
}
