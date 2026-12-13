//! Cloud places in a camera's photo, and photo pixels back into the cloud.

use datum_core::annotate::camera::{clip_to_photo, ray_of_pixel, to_pixel, NEAR};
use datum_core::io::kitti;
use datum_core::sequence::Camera;
use glam::{DMat3, DMat4, DVec2, DVec3, DVec4};

// KITTI raw 2011_09_26, camera 2: projection, rectification and lidar to camera.
const P2: [f64; 12] = [7.215377e+02, 0.0, 6.095593e+02, 4.485728e+01, 0.0, 7.215377e+02, 1.728540e+02, 2.163791e-01, 0.0, 0.0, 1.0, 2.745884e-03];
const RECT: [f64; 9] = [9.999239e-01, 9.837760e-03, -7.445048e-03, -9.869795e-03, 9.999421e-01, -4.278459e-03, 7.402527e-03, 4.351614e-03, 9.999631e-01];
const VELO_R: [f64; 9] = [7.533745e-03, -9.999714e-01, -6.166020e-04, 1.480249e-02, 7.280733e-04, -9.998902e-01, 9.998621e-01, 7.523790e-03, 1.480755e-02];
const VELO_T: [f64; 3] = [-4.069766e-03, -7.631618e-02, -2.717806e-01];

/// A 4×4 from a row-by-row 3×3 turn and a shift.
fn rows(r: [f64; 9], t: [f64; 3]) -> DMat4 {
    let mut m = DMat4::from_mat3(DMat3::from_cols_array(&r).transpose());
    m.w_axis = DVec4::new(t[0], t[1], t[2], 1.0);
    m
}

fn camera() -> Camera {
    kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap()
}

/// The pixel by the book: P2 · R_rect · Tr_velo_to_cam · x.
fn by_the_book(p: DVec3) -> DVec2 {
    let x = rows(RECT, [0.0; 3]) * rows(VELO_R, VELO_T) * p.extend(1.0);
    let row = |i: usize| P2[i * 4] * x.x + P2[i * 4 + 1] * x.y + P2[i * 4 + 2] * x.z + P2[i * 4 + 3] * x.w;
    DVec2::new(row(0) / row(2), row(1) / row(2))
}

#[test]
fn a_point_ahead_projects_to_its_pixel() {
    let cam = camera();
    for p in [DVec3::new(10.0, 0.0, 0.0), DVec3::new(25.0, 4.0, -1.5), DVec3::new(6.0, -2.0, 0.5)] {
        let px = to_pixel(&cam, DMat4::IDENTITY, p).expect("ahead of the camera");
        assert!((px - by_the_book(p)).length() < 1e-6, "{px} vs {}", by_the_book(p));
    }
    // The frame's sensor 5 m along the world's x: a world place 15 m along is 10 m ahead of it.
    let from_world = DMat4::from_translation(DVec3::new(-5.0, 0.0, 0.0));
    let px = to_pixel(&cam, from_world, DVec3::new(15.0, 0.0, 0.0)).unwrap();
    assert!((px - by_the_book(DVec3::new(10.0, 0.0, 0.0))).length() < 1e-6);
}

#[test]
fn points_behind_the_camera_project_to_nothing() {
    let cam = camera();
    assert_eq!(to_pixel(&cam, DMat4::IDENTITY, DVec3::new(-10.0, 0.0, 0.0)), None);
    // A hand's width in front of the lidar is still behind the camera's near plane.
    assert_eq!(to_pixel(&cam, DMat4::IDENTITY, DVec3::new(0.05, 0.0, 0.0)), None);
    assert_eq!(to_pixel(&cam, DMat4::IDENTITY, DVec3::new(f64::NAN, 0.0, 0.0)), None);
}

#[test]
fn a_line_crossing_the_near_plane_is_cut_not_wrapped() {
    let cam = camera();
    let pieces = clip_to_photo(&cam, DMat4::IDENTITY, &[DVec3::new(10.0, 1.0, 0.0), DVec3::new(-10.0, 1.0, 0.0)], false);
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].len(), 2);
    assert!((pieces[0][0] - by_the_book(DVec3::new(10.0, 1.0, 0.0))).length() < 1e-6);
    assert!(pieces[0].iter().all(|p| p.is_finite()));
    // A square around the camera, half behind it: what is ahead is kept, nothing wraps.
    let square = [DVec3::new(8.0, 4.0, 0.0), DVec3::new(-8.0, 4.0, 0.0), DVec3::new(-8.0, -4.0, 0.0), DVec3::new(8.0, -4.0, 0.0)];
    let cut = clip_to_photo(&cam, DMat4::IDENTITY, &square, true);
    assert!(!cut.is_empty() && cut.iter().flatten().all(|p| p.is_finite()));
    // Wholly behind: nothing.
    assert!(clip_to_photo(&cam, DMat4::IDENTITY, &[DVec3::new(-5.0, 1.0, 0.0), DVec3::new(-9.0, -1.0, 0.0)], false).is_empty());
    // Wholly ahead and closed: one loop back to its start.
    let ahead = clip_to_photo(&cam, DMat4::IDENTITY, &[DVec3::new(9.0, 1.0, 0.0), DVec3::new(9.0, -1.0, 0.0), DVec3::new(12.0, 0.0, 1.0)], true);
    assert_eq!((ahead.len(), ahead[0].len()), (1, 4));
    assert!(NEAR > 0.0);
}

#[test]
fn a_pixel_ray_passes_through_the_place_that_made_it() {
    let cam = camera();
    let from_world = DMat4::from_translation(DVec3::new(-5.0, 2.0, -1.0));
    for p in [DVec3::new(15.0, 0.0, 0.0), DVec3::new(30.0, 6.0, -1.5), DVec3::new(9.0, -2.0, 1.0)] {
        let px = to_pixel(&cam, from_world, p).unwrap();
        let (o, d) = ray_of_pixel(&cam, from_world, px);
        assert!((d.length() - 1.0).abs() < 1e-12);
        let t = (p - o).dot(d);
        assert!(t > 0.0 && (o + d * t - p).length() < 1e-6, "{}", (o + d * t - p).length());
    }
}
