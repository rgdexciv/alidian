//! Labels written in other tools' formats.

use datum_core::annotate::export::{kitti_box, kitti_object_line, kitti_tracking_line};
use datum_core::annotate::track::BoxPose;
use datum_core::io::kitti;
use glam::{DMat3, DMat4, DVec3, DVec4};

const P2: [f64; 12] = [7.215377e+02, 0.0, 6.095593e+02, 4.485728e+01, 0.0, 7.215377e+02, 1.728540e+02, 2.163791e-01, 0.0, 0.0, 1.0, 2.745884e-03];
const RECT: [f64; 9] = [9.999239e-01, 9.837760e-03, -7.445048e-03, -9.869795e-03, 9.999421e-01, -4.278459e-03, 7.402527e-03, 4.351614e-03, 9.999631e-01];
const VELO_R: [f64; 9] = [7.533745e-03, -9.999714e-01, -6.166020e-04, 1.480249e-02, 7.280733e-04, -9.998902e-01, 9.998621e-01, 7.523790e-03, 1.480755e-02];
const VELO_T: [f64; 3] = [-4.069766e-03, -7.631618e-02, -2.717806e-01];
const IMAGE: [f64; 2] = [1242.0, 375.0];

fn rows(r: [f64; 9], t: [f64; 3]) -> DMat4 {
    let mut m = DMat4::from_mat3(DMat3::from_cols_array(&r).transpose());
    m.w_axis = DVec4::new(t[0], t[1], t[2], 1.0);
    m
}

/// Rectified camera 0 coordinates, as KITTI's label files use.
fn reference(p: DVec3) -> DVec3 {
    (rows(RECT, [0.0; 3]) * rows(VELO_R, VELO_T)).transform_point3(p)
}

/// The pixel in camera 2's photo by the book: P2 · R_rect · Tr_velo_to_cam · x.
fn pixel(p: DVec3) -> [f64; 2] {
    let x = reference(p).extend(1.0);
    let row = |i: usize| P2[i * 4] * x.x + P2[i * 4 + 1] * x.y + P2[i * 4 + 2] * x.z + P2[i * 4 + 3] * x.w;
    [row(0) / row(2), row(1) / row(2)]
}

fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

#[test]
fn kitti_object_lines_match_the_official_layout() {
    let cam = kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap();
    // A car 12 m ahead and 1.5 m to the left, on the road 1.73 m below the lidar, turned 20 degrees.
    let pose = BoxPose { center: [12.0, 1.5, -0.98], size: [4.0, 1.8, 1.5], yaw: 20f64.to_radians() };
    let b = kitti_box("Car", &pose, &cam, IMAGE, 1).expect("in the photo");

    let bottom = reference(DVec3::new(12.0, 1.5, -0.98 - 0.75));
    let ry = wrap(-pose.yaw - std::f64::consts::FRAC_PI_2);
    let alpha = wrap(ry - bottom.x.atan2(bottom.z));
    let (s, c) = pose.yaw.sin_cos();
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for (u, v, w) in [(1.0, 1.0, 1.0), (1.0, -1.0, 1.0), (-1.0, 1.0, 1.0), (-1.0, -1.0, 1.0), (1.0, 1.0, -1.0), (1.0, -1.0, -1.0), (-1.0, 1.0, -1.0), (-1.0, -1.0, -1.0)] {
        let (du, dv) = (u * 2.0, v * 0.9);
        let px = pixel(DVec3::new(12.0 + du * c - dv * s, 1.5 + du * s + dv * c, -0.98 + w * 0.75));
        for k in 0..2 {
            lo[k] = lo[k].min(px[k]);
            hi[k] = hi[k].max(px[k]);
        }
    }
    let bbox = [lo[0].max(0.0), lo[1].max(0.0), hi[0].min(IMAGE[0]), hi[1].min(IMAGE[1])];

    let line = kitti_object_line(&b);
    let tokens: Vec<&str> = line.split(' ').collect();
    assert_eq!(tokens.len(), 15, "{line}");
    assert_eq!((tokens[0], tokens[1], tokens[2]), ("Car", "0.00", "1"));
    let want = [alpha, bbox[0], bbox[1], bbox[2], bbox[3], 1.5, 1.8, 4.0, bottom.x, bottom.y, bottom.z, ry];
    for (token, w) in tokens[3..].iter().zip(want) {
        assert_eq!(*token, format!("{w:.2}"), "{line}");
    }
}

#[test]
fn a_box_cut_by_the_photo_edge_is_truncated_and_one_behind_is_left_out() {
    let cam = kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap();
    // Far to the left: partly out of the picture.
    let edge = kitti_box("Car", &BoxPose { center: [8.0, 7.0, -0.98], size: [4.0, 1.8, 1.5], yaw: 0.0 }, &cam, IMAGE, 0).expect("partly in the photo");
    assert!(edge.truncated > 0.05 && edge.truncated < 1.0, "{}", edge.truncated);
    assert_eq!(edge.bbox[0], 0.0);
    // Behind the car: not in the photo at all.
    assert!(kitti_box("Car", &BoxPose { center: [-10.0, 0.0, -0.98], size: [4.0, 1.8, 1.5], yaw: 0.0 }, &cam, IMAGE, 0).is_none());
}

#[test]
fn kitti_tracking_lines_carry_frame_and_track_id() {
    let cam = kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap();
    let b = kitti_box("Pedestrian", &BoxPose { center: [9.0, -1.0, -0.85], size: [0.8, 0.6, 1.75], yaw: 0.0 }, &cam, IMAGE, 0).unwrap();
    let line = kitti_tracking_line(14, 3, &b);
    let tokens: Vec<&str> = line.split(' ').collect();
    assert_eq!(tokens.len(), 17, "{line}");
    assert_eq!((tokens[0], tokens[1], tokens[2], tokens[3], tokens[4]), ("14", "3", "Pedestrian", "0", "0"));
}
