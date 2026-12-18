use alidian_core::camera::Camera;
use glam::{Vec3, Vec4};

fn corners(min: Vec3, max: Vec3) -> Vec<Vec3> {
    let mut out = Vec::new();
    for i in 0..8 {
        out.push(Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        ));
    }
    out
}

#[test]
fn fit_of_unit_box_sees_all_corners() {
    for ortho in [false, true] {
        let mut cam = Camera::default();
        cam.ortho = ortho;
        cam.fit(Vec3::ZERO, Vec3::ONE);
        let vp = cam.proj(1.5) * cam.view();
        for c in corners(Vec3::ZERO, Vec3::ONE) {
            let clip = vp * Vec4::new(c.x, c.y, c.z, 1.0);
            assert!(clip.w > 0.0, "corner {c:?} is behind the camera (ortho={ortho})");
            let ndc = clip.truncate() / clip.w;
            assert!(ndc.abs().max_element() <= 1.0, "corner {c:?} lands at {ndc:?} (ortho={ortho})");
        }
    }
}

#[test]
fn fit_of_far_away_box_sees_all_corners() {
    let min = Vec3::new(4000.0, -2500.0, 80.0);
    let max = min + Vec3::new(300.0, 120.0, 15.0);
    let mut cam = Camera::default();
    cam.fit(min, max);
    let vp = cam.proj(1.5) * cam.view();
    for c in corners(min, max) {
        let clip = vp * Vec4::new(c.x, c.y, c.z, 1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(clip.w > 0.0 && ndc.abs().max_element() <= 1.0, "corner {c:?} lands at {ndc:?}");
    }
}

#[test]
fn fit_of_degenerate_box_is_finite() {
    let p = Vec3::new(12.0, -7.0, 3.0);
    let mut cam = Camera::default();
    cam.fit(p, p);
    assert!(cam.dist.is_finite() && cam.dist > 0.0);
    assert!(cam.view().is_finite());
    assert!(cam.proj(1.5).is_finite());
    assert_eq!(cam.target, p);
}

#[test]
fn fit_ignores_non_finite_bounds() {
    let mut cam = Camera::default();
    let before = cam.clone();
    cam.fit(Vec3::splat(f32::NAN), Vec3::splat(f32::INFINITY));
    assert_eq!(cam.target, before.target);
    assert_eq!(cam.dist, before.dist);
}

#[test]
fn orbit_keeps_distance() {
    let mut cam = Camera::default();
    cam.fit(Vec3::ZERO, Vec3::ONE);
    let dist = cam.dist;
    cam.orbit(0.3, -0.2);
    assert_eq!(cam.dist, dist);
    assert!(((cam.eye() - cam.target).length() - dist).abs() < 1e-4);
}

#[test]
fn orbit_never_flips_over_the_pole() {
    let mut cam = Camera::default();
    cam.orbit(0.0, 1000.0);
    assert!(cam.pitch <= 89.9_f32.to_radians() + 1e-6);
    cam.orbit(0.0, -2000.0);
    assert!(cam.pitch >= -89.9_f32.to_radians() - 1e-6);
    assert!(cam.view().is_finite());
}

#[test]
fn zoom_stays_in_a_sane_range() {
    let mut cam = Camera::default();
    for _ in 0..500 {
        cam.zoom(0.5);
    }
    assert!(cam.dist > 0.0 && cam.dist.is_finite());
    for _ in 0..500 {
        cam.zoom(2.0);
    }
    assert!(cam.dist.is_finite());
    cam.zoom(f32::NAN);
    assert!(cam.dist.is_finite());
}

#[test]
fn pan_moves_the_target_one_pixel_worth() {
    let mut cam = Camera::default();
    cam.fit(Vec3::ZERO, Vec3::ONE);
    let before = cam.target;
    let viewport_h = 900.0;
    cam.pan(10.0, 0.0, viewport_h);
    let world_per_px = 2.0 * cam.dist * (cam.fov_y * 0.5).tan() / viewport_h;
    assert!(((cam.target - before).length() - 10.0 * world_per_px).abs() < 1e-4);
}

#[test]
fn camera_relative_matrices_match_the_full_view() {
    let mut cam = Camera::default();
    cam.fit(Vec3::new(100.0, 200.0, 5.0), Vec3::new(140.0, 260.0, 20.0));
    cam.orbit(0.7, 0.2);
    let p = Vec3::new(120.0, 230.0, 11.0);
    let full = cam.view() * p.extend(1.0);
    let relative = cam.view_rot() * (p - cam.eye()).extend(1.0);
    assert!((full - relative).abs().max_element() < 1e-3);
}
