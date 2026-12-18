//! Places in the cloud in a camera's photo, and photo pixels back into the
//! cloud. `from_world` takes world coordinates into the frame's lidar frame
//! (the inverse of the frame's pose; the identity for a frame without one).

use crate::sequence::Camera;
use glam::{DMat4, DVec2, DVec3};

/// Nothing nearer the camera than this, in metres, is drawn in its photo.
pub const NEAR: f64 = 0.1;

fn pixel(cam: &Camera, c: DVec3) -> DVec2 {
    let k = &cam.intrinsic;
    let (x, y) = (c.x / c.z, c.y / c.z);
    DVec2::new(k[0][0] * x + k[0][1] * y + k[0][2], k[1][1] * y + k[1][2])
}

/// Where a world place shows in the photo, in pixels; `None` behind the
/// near plane or for a place that is not a number.
pub fn to_pixel(cam: &Camera, from_world: DMat4, p: DVec3) -> Option<DVec2> {
    let c = (cam.from_lidar * from_world).transform_point3(p);
    if !(c.is_finite() && c.z >= NEAR) {
        return None;
    }
    Some(pixel(cam, c)).filter(|px| px.is_finite())
}

/// A line (or a closed outline) in the photo, cut where it passes behind the
/// near plane: the pieces ahead of the camera, each as pixels. A closed
/// outline wholly ahead comes back as one piece ending where it began.
pub fn clip_to_photo(cam: &Camera, from_world: DMat4, path: &[DVec3], closed: bool) -> Vec<Vec<DVec2>> {
    let m = cam.from_lidar * from_world;
    let pts: Vec<DVec3> = path.iter().map(|p| m.transform_point3(*p)).collect();
    if pts.iter().any(|p| !p.is_finite()) {
        return Vec::new();
    }
    let n = pts.len();
    let segments = if closed && n > 2 { n } else { n.saturating_sub(1) };
    let mut out: Vec<Vec<DVec2>> = Vec::new();
    let mut piece: Vec<DVec2> = Vec::new();
    let near = |a: DVec3, b: DVec3| a + (b - a) * ((NEAR - a.z) / (b.z - a.z));
    for i in 0..segments {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        match (a.z >= NEAR, b.z >= NEAR) {
            (true, true) => {
                if piece.is_empty() {
                    piece.push(pixel(cam, a));
                }
                piece.push(pixel(cam, b));
            }
            (true, false) => {
                if piece.is_empty() {
                    piece.push(pixel(cam, a));
                }
                piece.push(pixel(cam, near(a, b)));
                out.push(std::mem::take(&mut piece));
            }
            (false, true) => piece = vec![pixel(cam, near(a, b)), pixel(cam, b)],
            (false, false) => {}
        }
    }
    if piece.len() >= 2 {
        out.push(piece);
    }
    out.retain(|p| p.len() >= 2 && p.iter().all(|q| q.is_finite()));
    out
}

/// The ray through a photo pixel, in world coordinates: where the camera is,
/// and the way it looks there (unit length).
pub fn ray_of_pixel(cam: &Camera, from_world: DMat4, px: DVec2) -> (DVec3, DVec3) {
    let k = &cam.intrinsic;
    let y = (px.y - k[1][2]) / k[1][1];
    let x = (px.x - k[0][2] - k[0][1] * y) / k[0][0];
    let back = (cam.from_lidar * from_world).inverse();
    (back.transform_point3(DVec3::ZERO), back.transform_vector3(DVec3::new(x, y, 1.0)).normalize_or_zero())
}
