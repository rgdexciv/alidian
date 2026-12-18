//! Labels written in other tools' formats. KITTI's object and tracking
//! label lines follow the official devkit layout: the object's type, how far
//! it is cut by the photo's edge, how hidden it is, its observation angle,
//! its box in the photo, its height, width and length, the middle of its
//! base in the rectified reference camera, and its turn about that camera's
//! y axis.

use super::camera::clip_to_photo;
use super::track::BoxPose;
use crate::draw::geom::cuboid_corners;
use crate::draw::export::BOX_EDGES;
use crate::sequence::Camera;
use glam::{DMat4, DVec2, DVec3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// One box as KITTI describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct KittiBox {
    pub kind: String,
    /// Share of the box in the photo that the photo's edge cuts away, 0 to 1.
    pub truncated: f64,
    /// 0 fully seen, 1 partly hidden, 2 largely hidden, 3 not known.
    pub occluded: u8,
    pub alpha: f64,
    /// Left, top, right, bottom, in pixels.
    pub bbox: [f64; 4],
    /// Height, width, length, in metres.
    pub dims: [f64; 3],
    /// Middle of the base in the rectified reference camera, in metres.
    pub location: [f64; 3],
    pub rotation_y: f64,
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

/// A box given in the frame's lidar coordinates, as KITTI describes it in
/// `camera`'s photo of `image` pixels (width, height). `None` when no part
/// of it is in the photo.
pub fn kitti_box(kind: &str, pose: &BoxPose, camera: &Camera, image: [f64; 2], occluded: u8) -> Option<KittiBox> {
    let center = DVec3::from(pose.center);
    let size = DVec3::from(pose.size);
    let corners = cuboid_corners(center, size, pose.yaw);
    let mut lo = DVec2::splat(f64::MAX);
    let mut hi = DVec2::splat(f64::MIN);
    for &(a, b) in &BOX_EDGES {
        let (Some(a), Some(b)) = (corners.get(a), corners.get(b)) else {
            continue;
        };
        for piece in clip_to_photo(camera, DMat4::IDENTITY, &[*a, *b], false) {
            for p in piece {
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
    }
    if !(lo.is_finite() && hi.is_finite() && hi.x > lo.x && hi.y > lo.y) {
        return None;
    }
    let (clo, chi) = (lo.max(DVec2::ZERO), hi.min(DVec2::new(image[0], image[1])));
    if chi.x <= clo.x || chi.y <= clo.y {
        return None;
    }
    let whole = (hi.x - lo.x) * (hi.y - lo.y);
    let seen = (chi.x - clo.x) * (chi.y - clo.y);
    let truncated = (1.0 - seen / whole).clamp(0.0, 1.0);
    let base = camera.to_reference.transform_point3(center - DVec3::new(0.0, 0.0, size.z / 2.0));
    let rotation_y = wrap(-pose.yaw - FRAC_PI_2);
    let alpha = wrap(rotation_y - base.x.atan2(base.z));
    Some(KittiBox {
        kind: kind.to_string(),
        truncated: if truncated < 1e-9 { 0.0 } else { truncated },
        occluded: occluded.min(3),
        alpha,
        bbox: [clo.x, clo.y, chi.x, chi.y],
        dims: [size.z, size.y, size.x],
        location: base.to_array(),
        rotation_y,
    })
}

/// Everything after the type and the truncation, as KITTI writes it.
fn rest(b: &KittiBox) -> String {
    let [l, t, r, bottom] = b.bbox;
    let [h, w, len] = b.dims;
    let [x, y, z] = b.location;
    format!("{} {:.2} {l:.2} {t:.2} {r:.2} {bottom:.2} {h:.2} {w:.2} {len:.2} {x:.2} {y:.2} {z:.2} {:.2}", b.occluded, b.alpha, b.rotation_y)
}

/// A line of a KITTI object label file.
pub fn kitti_object_line(b: &KittiBox) -> String {
    format!("{} {:.2} {}", b.kind, b.truncated, rest(b))
}

/// A line of a KITTI tracking label file: the frame and the track first,
/// and the truncation as a level (0 none, 1 partly, 2 largely).
pub fn kitti_tracking_line(frame: usize, track: usize, b: &KittiBox) -> String {
    let level = if b.truncated < 0.05 {
        0
    } else if b.truncated < 0.5 {
        1
    } else {
        2
    };
    format!("{frame} {track} {} {level} {}", b.kind, rest(b))
}
