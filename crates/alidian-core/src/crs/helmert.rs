//! The seven-parameter Helmert transformation in the Coordinate Frame
//! convention (EPSG:1032 in the geocentric domain, EPSG:9607 through
//! geographic coordinates; Guidance Note 7-2 §4.2.3).

/// Translations in metres, rotations in radians, the scale difference as a
/// plain number (parts per million times 1e-6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Helmert {
    pub t: [f64; 3],
    pub r: [f64; 3],
    pub ds: f64,
}

/// One second of arc, in radians.
pub const ARC_SECOND: f64 = std::f64::consts::PI / 648_000.0;

/// EPSG:15708, "PRS92 to WGS 84 (1)": Coordinate Frame rotation, from the
/// GPS campaign that set PRS92 coordinates at 330 first-order stations;
/// accuracy 0.05 m.
pub const PRS92_TO_WGS84: Helmert = Helmert { t: [-127.62, -67.24, -47.04], r: [3.068 * ARC_SECOND, -4.903 * ARC_SECOND, -1.578 * ARC_SECOND], ds: -1.06e-6 };

impl Helmert {
    /// The Coordinate Frame formula applied to geocentric X, Y, Z.
    pub fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        let m = 1.0 + self.ds;
        let [x, y, z] = p;
        let [rx, ry, rz] = self.r;
        [m * (x + rz * y - ry * z) + self.t[0], m * (-rz * x + y + rx * z) + self.t[1], m * (ry * x - rx * y + z) + self.t[2]]
    }

    /// The reverse as EPSG documents it: the same formula with every
    /// parameter's sign changed. It misses the exact reverse by up to about
    /// 4.5 mm in the Philippines.
    pub fn reversed(&self) -> Helmert {
        Helmert { t: self.t.map(|v| -v), r: self.r.map(|v| -v), ds: -self.ds }
    }

    /// The exact reverse of `apply` (Guidance Note 7-2: VS = R⁻¹ (VT − T) /
    /// (1 + dS)), so that a point taken there and back lands where it was.
    pub fn inverse(&self, p: [f64; 3]) -> [f64; 3] {
        let [rx, ry, rz] = self.r;
        // The Coordinate Frame matrix, by its columns.
        let r = glam::DMat3::from_cols(glam::DVec3::new(1.0, -rz, ry), glam::DVec3::new(rz, 1.0, -rx), glam::DVec3::new(-ry, rx, 1.0));
        let v = (glam::DVec3::from_array(p) - glam::DVec3::from_array(self.t)) / (1.0 + self.ds);
        (r.inverse() * v).to_array()
    }
}
