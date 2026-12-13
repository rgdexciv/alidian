//! Matrix builders for a right-handed world drawn with OpenGL clip space
//! (depth from -1 to 1). Written out here so the conventions are in one place.

use glam::{Mat4, Vec3, Vec4};

/// Rotation that turns world directions into view directions for an eye at the
/// origin looking along `dir`. `dir` and `up` must not be parallel.
pub fn look_to(dir: Vec3, up: Vec3) -> Mat4 {
    let f = dir.normalize_or_zero();
    let s = f.cross(up).normalize_or_zero();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::W,
    )
}

/// Perspective projection. `fov_y` in radians, `near` and `far` positive.
pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    let depth = near - far;
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, (far + near) / depth, -1.0),
        Vec4::new(0.0, 0.0, 2.0 * far * near / depth, 0.0),
    )
}

/// Orthographic projection of a box `half_w` by `half_h` around the view axis.
/// `near` may be negative to include what lies behind the eye.
pub fn orthographic(half_w: f32, half_h: f32, near: f32, far: f32) -> Mat4 {
    let depth = far - near;
    Mat4::from_cols(
        Vec4::new(1.0 / half_w, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / half_h, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -2.0 / depth, 0.0),
        Vec4::new(0.0, 0.0, -(far + near) / depth, 1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_to_maps_forward_to_minus_z_and_up_to_plus_y() {
        let m = look_to(Vec3::X, Vec3::Z);
        assert!((m.transform_vector3(Vec3::X) - Vec3::NEG_Z).length() < 1e-6);
        assert!((m.transform_vector3(Vec3::Z) - Vec3::Y).length() < 1e-6);
    }

    #[test]
    fn perspective_puts_near_at_minus_one_and_far_at_plus_one() {
        let m = perspective(1.0, 1.5, 0.5, 100.0);
        assert!((m.project_point3(Vec3::new(0.0, 0.0, -0.5)).z + 1.0).abs() < 1e-5);
        assert!((m.project_point3(Vec3::new(0.0, 0.0, -100.0)).z - 1.0).abs() < 1e-4);
    }

    #[test]
    fn orthographic_maps_the_box_to_the_unit_cube() {
        let m = orthographic(4.0, 2.0, -10.0, 30.0);
        let corner = m.project_point3(Vec3::new(4.0, 2.0, -30.0));
        assert!((corner - Vec3::ONE).length() < 1e-5);
        let other = m.project_point3(Vec3::new(-4.0, -2.0, 10.0));
        assert!((other + Vec3::ONE).length() < 1e-5);
    }
}
