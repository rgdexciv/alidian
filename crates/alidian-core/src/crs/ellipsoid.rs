//! The two ellipsoids, and places on them as latitude, longitude and height
//! or as geocentric X, Y, Z (EPSG:9602, Guidance Note 7-2 §4.1.1).

/// An ellipsoid by its semi-major axis and inverse flattening.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ellipsoid {
    pub a: f64,
    pub inv_f: f64,
}

/// WGS 84 (EPSG:7030).
pub const WGS84: Ellipsoid = Ellipsoid { a: 6_378_137.0, inv_f: 298.257_223_563 };

/// Clarke 1866 (EPSG:7008), the ellipsoid of PRS92.
pub const CLARKE_1866: Ellipsoid = Ellipsoid { a: 6_378_206.4, inv_f: 294.978_698_213_898 };

impl Ellipsoid {
    pub fn f(self) -> f64 {
        1.0 / self.inv_f
    }

    /// The first eccentricity, squared.
    pub fn e2(self) -> f64 {
        let f = self.f();
        f * (2.0 - f)
    }

    /// Latitude and longitude in radians and height in metres to X, Y, Z.
    pub fn to_geocentric(self, lat: f64, lon: f64, h: f64) -> [f64; 3] {
        let e2 = self.e2();
        let (s, c) = lat.sin_cos();
        let nu = self.a / (1.0 - e2 * s * s).sqrt();
        [(nu + h) * c * lon.cos(), (nu + h) * c * lon.sin(), ((1.0 - e2) * nu + h) * s]
    }

    /// X, Y, Z to latitude and longitude in radians and height in metres;
    /// the latitude is iterated until it moves less than 1e-14 radians.
    pub fn to_geographic(self, p: [f64; 3]) -> [f64; 3] {
        let e2 = self.e2();
        let [x, y, z] = p;
        let horizontal = x.hypot(y);
        let lon = y.atan2(x);
        let mut lat = z.atan2(horizontal * (1.0 - e2));
        let mut h = 0.0;
        for _ in 0..20 {
            let s = lat.sin();
            let nu = self.a / (1.0 - e2 * s * s).sqrt();
            h = horizontal / lat.cos() - nu;
            let next = z.atan2(horizontal * (1.0 - e2 * nu / (nu + h)));
            let done = (next - lat).abs() < 1e-14;
            lat = next;
            if done {
                break;
            }
        }
        [lat, lon, h]
    }
}
