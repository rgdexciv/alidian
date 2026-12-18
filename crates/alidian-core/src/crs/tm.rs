//! Transverse Mercator, EPSG:9807, by the JHS formulas EPSG recommends
//! (Guidance Note 7-2 §3.2.3.1).

use super::ellipsoid::Ellipsoid;

/// A Transverse Mercator projection: angles in radians, lengths in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tm {
    pub ellipsoid: Ellipsoid,
    pub lat0: f64,
    pub lon0: f64,
    pub k0: f64,
    pub false_easting: f64,
    pub false_northing: f64,
}

/// The constants a projection's formulas use.
#[derive(Clone, Copy, Debug)]
pub struct Constants {
    pub n: f64,
    pub b: f64,
    pub e: f64,
    pub h: [f64; 4],
    pub h_reverse: [f64; 4],
    pub m0: f64,
}

impl Tm {
    pub fn constants(&self) -> Constants {
        let f = self.ellipsoid.f();
        let n = f / (2.0 - f);
        let (n2, n3, n4) = (n * n, n * n * n, n * n * n * n);
        let b = self.ellipsoid.a / (1.0 + n) * (1.0 + n2 / 4.0 + n4 / 64.0);
        let e = self.ellipsoid.e2().sqrt();
        let h = [n / 2.0 - 2.0 / 3.0 * n2 + 5.0 / 16.0 * n3 + 41.0 / 180.0 * n4, 13.0 / 48.0 * n2 - 3.0 / 5.0 * n3 + 557.0 / 1440.0 * n4, 61.0 / 240.0 * n3 - 103.0 / 140.0 * n4, 49561.0 / 161280.0 * n4];
        let h_reverse = [n / 2.0 - 2.0 / 3.0 * n2 + 37.0 / 96.0 * n3 - 1.0 / 360.0 * n4, 1.0 / 48.0 * n2 + 1.0 / 15.0 * n3 - 437.0 / 1440.0 * n4, 17.0 / 480.0 * n3 - 37.0 / 840.0 * n4, 4397.0 / 161280.0 * n4];
        let half_pi = std::f64::consts::FRAC_PI_2;
        let m0 = if self.lat0 == 0.0 {
            0.0
        } else if (self.lat0 - half_pi).abs() < 1e-15 {
            b * half_pi
        } else if (self.lat0 + half_pi).abs() < 1e-15 {
            -b * half_pi
        } else {
            let q0 = self.lat0.tan().asinh() - e * (e * self.lat0.sin()).atanh();
            let xi00 = q0.sinh().atan();
            let xi0 = xi00 + (0..4).map(|k| h[k] * (2.0 * (k + 1) as f64 * xi00).sin()).sum::<f64>();
            b * xi0
        };
        Constants { n, b, e, h, h_reverse, m0 }
    }

    /// Latitude and longitude (radians) to easting and northing, and the
    /// intermediate ξ and η the worked examples list.
    pub fn forward_with(&self, c: &Constants, lat: f64, lon: f64) -> ([f64; 2], [f64; 2]) {
        let q = lat.tan().asinh() - c.e * (c.e * lat.sin()).atanh();
        let beta = q.sinh().atan();
        let eta0 = (beta.cos() * (lon - self.lon0).sin()).atanh();
        let xi0 = (beta.sin() * eta0.cosh()).asin();
        let (mut xi, mut eta) = (xi0, eta0);
        for (k, hk) in c.h.iter().enumerate() {
            let m = 2.0 * (k + 1) as f64;
            xi += hk * (m * xi0).sin() * (m * eta0).cosh();
            eta += hk * (m * xi0).cos() * (m * eta0).sinh();
        }
        let e = self.false_easting + self.k0 * c.b * eta;
        let n = self.false_northing + self.k0 * (c.b * xi - c.m0);
        ([e, n], [xi, eta])
    }

    pub fn forward(&self, lat: f64, lon: f64) -> [f64; 2] {
        self.forward_with(&self.constants(), lat, lon).0
    }

    /// Easting and northing to latitude and longitude (radians).
    pub fn reverse(&self, easting: f64, northing: f64) -> [f64; 2] {
        let c = self.constants();
        let eta1 = (easting - self.false_easting) / (c.b * self.k0);
        let xi1 = ((northing - self.false_northing) + self.k0 * c.m0) / (c.b * self.k0);
        let (mut xi0, mut eta0) = (xi1, eta1);
        for (k, hk) in c.h_reverse.iter().enumerate() {
            let m = 2.0 * (k + 1) as f64;
            xi0 -= hk * (m * xi1).sin() * (m * eta1).cosh();
            eta0 -= hk * (m * xi1).cos() * (m * eta1).sinh();
        }
        let beta = (xi0.sin() / eta0.cosh()).asin();
        let q1 = beta.tan().asinh();
        let mut q = q1;
        for _ in 0..30 {
            let next = q1 + c.e * (c.e * q.tanh()).atanh();
            let done = (next - q).abs() < 1e-12;
            q = next;
            if done {
                break;
            }
        }
        [q.sinh().atan(), self.lon0 + (eta0.tanh() / beta.cos()).asin()]
    }
}
