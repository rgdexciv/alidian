//! Coordinate systems for the Philippines: WGS 84 and PRS92 (latitude and
//! longitude), WGS 84 / UTM zone 51N and PRS92 / Philippines zones 1 to 5
//! (PTM), with ellipsoidal or EGM2008 heights, and the PRS92 datum shift as
//! EPSG defines it. See
//! docs/superpowers/specs/2026-12-18-philippine-coordinates-design.md.
//!
//! x is east (easting, or longitude in degrees), y is north (northing, or
//! latitude in degrees), z is up, for every system.

pub mod ellipsoid;
pub mod geoid;
pub mod helmert;
pub mod records;
pub mod session;
pub mod tm;

use ellipsoid::{CLARKE_1866, WGS84};
use helmert::PRS92_TO_WGS84;
use serde::{Deserialize, Serialize};
use tm::Tm;

/// The horizontal system, by its EPSG code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Horizontal {
    /// EPSG:4326, latitude and longitude.
    Wgs84,
    /// EPSG:32651.
    Utm51N,
    /// EPSG:4683, latitude and longitude.
    Prs92,
    /// PRS92 / Philippines zone 1 to 5 (EPSG:3121 to 3125), the PTM zones.
    Ptm(u8),
}

/// The kind of height.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Vertical {
    /// Above the system's own ellipsoid.
    Ellipsoidal,
    /// EGM2008 height (EPSG:3855): above the EGM2008 geoid, close to mean sea level.
    Egm2008,
}

/// A coordinate system: where in plan, and what a height is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "CrsFile", into = "CrsFile")]
pub struct Crs {
    pub horizontal: Horizontal,
    pub vertical: Vertical,
}

/// How a system is saved: `{"horizontal": 3123, "vertical": 3855}`, the
/// vertical null for ellipsoidal heights.
#[derive(Serialize, Deserialize)]
struct CrsFile {
    horizontal: u32,
    #[serde(default)]
    vertical: Option<u32>,
}

impl TryFrom<CrsFile> for Crs {
    type Error = String;
    fn try_from(f: CrsFile) -> Result<Crs, String> {
        Crs::from_epsg(f.horizontal, f.vertical.unwrap_or(0))
    }
}

impl From<Crs> for CrsFile {
    fn from(c: Crs) -> CrsFile {
        CrsFile { horizontal: c.horizontal.epsg(), vertical: c.vertical.epsg() }
    }
}

/// Where EPSG says the PRS92 to WGS 84 transformation holds, in degrees.
pub const PRS92_AREA: ([f64; 2], [f64; 2]) = ([3.0, 22.18], [116.04, 129.95]);

/// The furthest a projected place may lie from its central meridian, in degrees.
const MOST_FROM_MERIDIAN: f64 = 20.0;

impl Horizontal {
    pub const ALL: [Horizontal; 8] = [Horizontal::Wgs84, Horizontal::Utm51N, Horizontal::Prs92, Horizontal::Ptm(1), Horizontal::Ptm(2), Horizontal::Ptm(3), Horizontal::Ptm(4), Horizontal::Ptm(5)];
    /// The systems a project, a cloud or a drawing can be in: in metres.
    pub const PROJECTED: [Horizontal; 6] = [Horizontal::Ptm(1), Horizontal::Ptm(2), Horizontal::Ptm(3), Horizontal::Ptm(4), Horizontal::Ptm(5), Horizontal::Utm51N];

    pub fn epsg(self) -> u32 {
        match self {
            Horizontal::Wgs84 => 4326,
            Horizontal::Utm51N => 32651,
            Horizontal::Prs92 => 4683,
            Horizontal::Ptm(zone) => 3120 + u32::from(zone),
        }
    }

    pub fn from_epsg(code: u32) -> Option<Horizontal> {
        match code {
            4326 => Some(Horizontal::Wgs84),
            32651 => Some(Horizontal::Utm51N),
            4683 => Some(Horizontal::Prs92),
            3121..=3125 => Some(Horizontal::Ptm((code - 3120) as u8)),
            _ => None,
        }
    }

    /// EPSG's name.
    pub fn name(self) -> String {
        match self {
            Horizontal::Wgs84 => "WGS 84".into(),
            Horizontal::Utm51N => "WGS 84 / UTM zone 51N".into(),
            Horizontal::Prs92 => "PRS92".into(),
            Horizontal::Ptm(zone) => format!("PRS92 / Philippines zone {zone}"),
        }
    }

    /// The name with its code, as panels list it.
    pub fn label(self) -> String {
        format!("{} (EPSG:{})", self.name(), self.epsg())
    }

    /// Latitude and longitude, not metres.
    pub fn geographic(self) -> bool {
        matches!(self, Horizontal::Wgs84 | Horizontal::Prs92)
    }

    fn prs92(self) -> bool {
        matches!(self, Horizontal::Prs92 | Horizontal::Ptm(_))
    }

    /// The projection; none for latitude and longitude.
    pub fn projection(self) -> Option<Tm> {
        match self {
            Horizontal::Utm51N => Some(Tm { ellipsoid: WGS84, lat0: 0.0, lon0: 123f64.to_radians(), k0: 0.9996, false_easting: 500_000.0, false_northing: 0.0 }),
            Horizontal::Ptm(zone) => Some(Tm { ellipsoid: CLARKE_1866, lat0: 0.0, lon0: (115.0 + 2.0 * f64::from(zone)).to_radians(), k0: 0.99995, false_easting: 500_000.0, false_northing: 0.0 }),
            Horizontal::Wgs84 | Horizontal::Prs92 => None,
        }
    }

    /// The system's place as latitude and longitude in radians on its own datum.
    fn geodetic(self, x: f64, y: f64) -> Result<[f64; 2], String> {
        if !x.is_finite() || !y.is_finite() {
            return Err("A coordinate is not a number.".into());
        }
        match self.projection() {
            None => {
                if !(-90.0..=90.0).contains(&y) || !(-180.0..=180.0).contains(&x) {
                    return Err(format!("{y}, {x} is not a latitude and longitude: in {}, x is the longitude and y the latitude, in degrees.", self.name()));
                }
                Ok([y.to_radians(), x.to_radians()])
            }
            Some(tm) => {
                let [lat, lon] = tm.reverse(x, y);
                if !lat.is_finite() || !lon.is_finite() || (lon - tm.lon0).to_degrees().abs() > MOST_FROM_MERIDIAN {
                    return Err(format!("{x:.3}, {y:.3} lies too far from {}'s central meridian.", self.name()));
                }
                Ok([lat, lon])
            }
        }
    }

    /// Latitude and longitude in radians on the system's datum to its x and y.
    fn place(self, lat: f64, lon: f64) -> Result<[f64; 2], String> {
        match self.projection() {
            None => Ok([lon.to_degrees(), lat.to_degrees()]),
            Some(tm) => {
                if (lon - tm.lon0).to_degrees().abs() > MOST_FROM_MERIDIAN {
                    return Err(format!("{:.6}° E lies too far from {}'s central meridian.", lon.to_degrees(), self.name()));
                }
                Ok(tm.forward(lat, lon))
            }
        }
    }
}

impl Vertical {
    pub fn epsg(self) -> Option<u32> {
        match self {
            Vertical::Ellipsoidal => None,
            Vertical::Egm2008 => Some(3855),
        }
    }

    /// 0 (or none) for ellipsoidal heights, 3855 for EGM2008 heights.
    pub fn from_epsg(code: u32) -> Option<Vertical> {
        match code {
            0 => Some(Vertical::Ellipsoidal),
            3855 => Some(Vertical::Egm2008),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Vertical::Ellipsoidal => "Ellipsoidal heights",
            Vertical::Egm2008 => "EGM2008 heights (EPSG:3855)",
        }
    }
}

impl Crs {
    pub fn new(horizontal: Horizontal, vertical: Vertical) -> Crs {
        Crs { horizontal, vertical }
    }

    /// A system by its EPSG codes; the vertical 0 for ellipsoidal heights.
    pub fn from_epsg(horizontal: u32, vertical: u32) -> Result<Crs, String> {
        let h = Horizontal::from_epsg(horizontal).ok_or_else(|| format!("EPSG:{horizontal} is not one of the systems Alidian knows: {}.", Horizontal::ALL.map(|h| h.epsg().to_string()).join(", ")))?;
        let v = Vertical::from_epsg(vertical).ok_or_else(|| format!("Heights are 0 (ellipsoidal) or 3855 (EGM2008), not {vertical}."))?;
        Ok(Crs::new(h, v))
    }

    pub fn name(self) -> String {
        let heights = match self.vertical {
            Vertical::Ellipsoidal => "ellipsoidal heights",
            Vertical::Egm2008 => "EGM2008 heights (EPSG:3855)",
        };
        format!("{}, {heights}", self.horizontal.label())
    }

    /// The LAS record that says the system: OGC WKT (user "LASF_Projection",
    /// record 2112), the text ending in a zero byte, as LAS 1.4 asks.
    pub fn las_records(self) -> Vec<crate::io::Vlr> {
        let mut data = self.wkt().into_bytes();
        data.push(0);
        vec![crate::io::Vlr { user: "LASF_Projection".into(), record: 2112, description: "OGC WKT".into(), data }]
    }

    /// Lines saying the system, for files whose format has no place for it.
    pub fn lines(self) -> [String; 2] {
        let heights = match self.vertical {
            Vertical::Ellipsoidal => "ellipsoidal".to_string(),
            Vertical::Egm2008 => "EGM2008 height (EPSG:3855)".to_string(),
        };
        [format!("Coordinate system: {}", self.horizontal.label()), format!("Heights: {heights}")]
    }

    /// The system as OGC WKT 1, as PROJ writes it for the EPSG code: a
    /// compound system when the heights are EGM2008.
    pub fn wkt(self) -> String {
        let horizontal = wkt_horizontal(self.horizontal);
        match self.vertical {
            Vertical::Ellipsoidal => horizontal,
            Vertical::Egm2008 => format!(r#"COMPD_CS["{} + EGM2008 height",{horizontal},{VERT_CS_EGM2008}]"#, self.horizontal.name()),
        }
    }
}

const GEOGCS_WGS84: &str = r#"GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563,AUTHORITY["EPSG","7030"]],AUTHORITY["EPSG","6326"]],PRIMEM["Greenwich",0,AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],AUTHORITY["EPSG","4326"]]"#;
const GEOGCS_PRS92: &str = r#"GEOGCS["PRS92",DATUM["Philippine_Reference_System_1992",SPHEROID["Clarke 1866",6378206.4,294.978698213898,AUTHORITY["EPSG","7008"]],AUTHORITY["EPSG","6683"]],PRIMEM["Greenwich",0,AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],AUTHORITY["EPSG","4683"]]"#;
const VERT_CS_EGM2008: &str = r#"VERT_CS["EGM2008 height",VERT_DATUM["EGM2008 geoid",2005,AUTHORITY["EPSG","1027"]],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Gravity-related height",UP],AUTHORITY["EPSG","3855"]]"#;

fn wkt_horizontal(h: Horizontal) -> String {
    let (geog, meridian, scale) = match h {
        Horizontal::Wgs84 => return GEOGCS_WGS84.into(),
        Horizontal::Prs92 => return GEOGCS_PRS92.into(),
        Horizontal::Utm51N => (GEOGCS_WGS84, 123, "0.9996"),
        Horizontal::Ptm(zone) => (GEOGCS_PRS92, 115 + 2 * u32::from(zone), "0.99995"),
    };
    format!(
        r#"PROJCS["{}",{geog},PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",{meridian}],PARAMETER["scale_factor",{scale}],PARAMETER["false_easting",500000],PARAMETER["false_northing",0],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Easting",EAST],AXIS["Northing",NORTH],AUTHORITY["EPSG","{}"]]"#,
        h.name(),
        h.epsg()
    )
}

/// Latitude, longitude (radians) and ellipsoidal height on PRS92 to WGS 84.
pub fn prs92_to_wgs84(lat: f64, lon: f64, h: f64) -> Result<[f64; 3], String> {
    in_prs92_area(lat, lon)?;
    Ok(WGS84.to_geographic(PRS92_TO_WGS84.apply(CLARKE_1866.to_geocentric(lat, lon, h))))
}

/// Latitude, longitude (radians) and ellipsoidal height on WGS 84 to PRS92,
/// by the exact reverse of the shift, so a point taken there and back lands
/// where it was (EPSG's sign-change reverse would miss by up to 4.5 mm).
pub fn wgs84_to_prs92(lat: f64, lon: f64, h: f64) -> Result<[f64; 3], String> {
    let p = CLARKE_1866.to_geographic(PRS92_TO_WGS84.inverse(WGS84.to_geocentric(lat, lon, h)));
    in_prs92_area(p[0], p[1])?;
    Ok(p)
}

fn in_prs92_area(lat: f64, lon: f64) -> Result<(), String> {
    let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
    let ([south, north], [west, east]) = PRS92_AREA;
    if (south..=north).contains(&lat) && (west..=east).contains(&lon) {
        Ok(())
    } else {
        Err(format!("{lat:.5}° N, {lon:.5}° E is outside the Philippines, where EPSG defines the PRS92 datum shift ({south}° to {north}° N, {west}° to {east}° E)."))
    }
}

/// The EGM2008 undulation at a WGS 84 place (radians), or why there is none.
fn undulation(lat: f64, lon: f64) -> Result<f64, String> {
    let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
    geoid::undulation(lat, lon).ok_or_else(|| format!("{lat:.5}° N, {lon:.5}° E is outside the EGM2008 grid Alidian holds ({}° to {}° N, {}° to {}° E).", geoid::SOUTH, geoid::NORTH, geoid::WEST, geoid::EAST))
}

/// A point to WGS 84 latitude and longitude (radians) and ellipsoidal height.
pub fn to_wgs84(p: [f64; 3], from: Crs) -> Result<[f64; 3], String> {
    if !p[2].is_finite() {
        return Err("A height is not a number.".into());
    }
    let [lat, lon] = from.horizontal.geodetic(p[0], p[1])?;
    let shift = |h: f64| if from.horizontal.prs92() { prs92_to_wgs84(lat, lon, h) } else { Ok([lat, lon, h]) };
    match from.vertical {
        Vertical::Ellipsoidal => shift(p[2]),
        Vertical::Egm2008 => {
            // The ellipsoidal height on the source datum is not known yet:
            // h = H + N in WGS 84, found by rounds that each move the WGS 84
            // place by far less than a millimetre.
            let mut h = p[2];
            let mut w = shift(h)?;
            for _ in 0..3 {
                let want = p[2] + undulation(w[0], w[1])?;
                h += want - w[2];
                w = shift(h)?;
            }
            w[2] = p[2] + undulation(w[0], w[1])?;
            Ok(w)
        }
    }
}

/// WGS 84 latitude and longitude (radians) and ellipsoidal height to a system.
pub fn from_wgs84(w: [f64; 3], to: Crs) -> Result<[f64; 3], String> {
    let [lat, lon, h] = if to.horizontal.prs92() { wgs84_to_prs92(w[0], w[1], w[2])? } else { w };
    let z = match to.vertical {
        Vertical::Ellipsoidal => h,
        Vertical::Egm2008 => w[2] - undulation(w[0], w[1])?,
    };
    let [x, y] = to.horizontal.place(lat, lon)?;
    Ok([x, y, z])
}

/// A point from one system to another. Systems on the same datum go
/// straight from one to the other; only the height, when its kind changes,
/// is found through WGS 84.
pub fn convert(p: [f64; 3], from: Crs, to: Crs) -> Result<[f64; 3], String> {
    if from == to {
        return Ok(p);
    }
    if from.horizontal.prs92() != to.horizontal.prs92() {
        return from_wgs84(to_wgs84(p, from)?, to);
    }
    let [lat, lon] = from.horizontal.geodetic(p[0], p[1])?;
    let z = if from.vertical == to.vertical {
        p[2]
    } else {
        let w = to_wgs84(p, from)?;
        match to.vertical {
            Vertical::Egm2008 => w[2] - undulation(w[0], w[1])?,
            Vertical::Ellipsoidal if to.horizontal.prs92() => wgs84_to_prs92(w[0], w[1], w[2])?[2],
            Vertical::Ellipsoidal => w[2],
        }
    };
    let [x, y] = to.horizontal.place(lat, lon)?;
    Ok([x, y, z])
}

/// An angle as typed: decimal degrees, or degrees, minutes and seconds with
/// marks (°, ', ", ′, ″) or spaces, with N, S, E or W before or after (S and
/// W make it negative).
pub fn parse_angle(text: &str) -> Option<f64> {
    let t = text.trim();
    let upper = t.to_uppercase();
    let negative_letter = upper.starts_with('S') || upper.starts_with('W') || upper.ends_with('S') || upper.ends_with('W');
    let cleaned: String = upper.chars().map(|c| if c.is_ascii_digit() || c == '.' || c == '-' || c == '+' { c } else { ' ' }).collect();
    let parts: Vec<f64> = cleaned.split_whitespace().map(str::parse).collect::<Result<_, _>>().ok()?;
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let negative = negative_letter || parts[0] < 0.0 || cleaned.trim_start().starts_with('-');
    if parts[1..].iter().any(|v| *v < 0.0 || *v >= 60.0) {
        return None;
    }
    let value = parts[0].abs() + parts.get(1).copied().unwrap_or(0.0) / 60.0 + parts.get(2).copied().unwrap_or(0.0) / 3600.0;
    value.is_finite().then_some(if negative { -value } else { value })
}
