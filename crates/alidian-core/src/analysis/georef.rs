//! Georeferencing: control points marked in the cloud with the Point tool,
//! each paired with where it should be (typed, or pasted from a survey's
//! list), solved as a similarity — a turn, a shift and a scale — by Horn's
//! closed form with unit quaternions. Each point's residual is shown; the
//! solved move is a result, applied like a registration's.

use super::session::AnalysisResult;
use super::{Job, Table};
use crate::measure::Kind;
use crate::session::Session;
use glam::{DMat4, DQuat, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Control points a project holds at most.
const MOST_CONTROLS: usize = 1000;
/// Points spread across their line less than this share of along it lie on one line.
const LEAST_SPREAD: f64 = 1e-6;

/// A similarity solved from control points.
#[derive(Clone, Debug, PartialEq)]
pub struct Similarity {
    /// Column-major 4x4: from the cloud's coordinates to the targets'.
    pub transform: [f64; 16],
    pub scale: f64,
    /// The turn, in degrees.
    pub turn: f64,
    /// For each pair: the miss in x, y and z, and in all (target minus moved).
    pub residuals: Vec<[f64; 4]>,
    pub rms: f64,
}

/// The eigenvector of a symmetric 4x4 matrix with the largest eigenvalue,
/// by cyclic Jacobi turns.
fn largest_eigenvector(mut a: [[f64; 4]; 4]) -> Option<[f64; 4]> {
    let mut v = [[0.0f64; 4]; 4];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..64 {
        let off: f64 = (0..4).map(|i| (0..4).filter(|&j| j != i).map(|j| a[i][j] * a[i][j]).sum::<f64>()).sum();
        let all: f64 = (0..4).map(|i| (0..4).map(|j| a[i][j] * a[i][j]).sum::<f64>()).sum();
        if off <= all * 1e-30 {
            break;
        }
        for p in 0..3 {
            for q in p + 1..4 {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = if theta >= 0.0 { 1.0 } else { -1.0 } / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in a.iter_mut() {
                    let (kp, kq) = (row[p], row[q]);
                    row[p] = c * kp - s * kq;
                    row[q] = s * kp + c * kq;
                }
                for k in 0..4 {
                    let (pk, qk) = (a[p][k], a[q][k]);
                    a[p][k] = c * pk - s * qk;
                    a[q][k] = s * pk + c * qk;
                }
                for row in v.iter_mut() {
                    let (kp, kq) = (row[p], row[q]);
                    row[p] = c * kp - s * kq;
                    row[q] = s * kp + c * kq;
                }
            }
        }
    }
    let best = (0..4).max_by(|&i, &j| a[i][i].total_cmp(&a[j][j]))?;
    let e = [v[0][best], v[1][best], v[2][best], v[3][best]];
    e.iter().all(|x| x.is_finite()).then_some(e)
}

/// Whether points spread in two directions at least (not one point, not one line).
fn spread_out(points: &[DVec3]) -> bool {
    let mean = points.iter().fold(DVec3::ZERO, |a, p| a + *p) / points.len().max(1) as f64;
    let mut m = [[0.0f64; 3]; 3];
    for p in points {
        let d = (*p - mean).to_array();
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += d[i] * d[j];
            }
        }
    }
    let e = super::classify::eigen_sym3(m);
    e[0] > 0.0 && e[1] > e[0] * LEAST_SPREAD
}

/// Solve the similarity taking each pair's first point to its second; with
/// `scale` false, a turn and a shift only.
pub fn solve(pairs: &[([f64; 3], [f64; 3])], scale: bool) -> Result<Similarity, String> {
    if pairs.len() < 3 {
        return Err("Georeferencing needs three control points or more, away from one line.".into());
    }
    if !pairs.iter().all(|(a, b)| a.iter().chain(b).all(|v| v.is_finite())) {
        return Err("A control point has a coordinate that is not a number.".into());
    }
    let a: Vec<DVec3> = pairs.iter().map(|(a, _)| DVec3::from_array(*a)).collect();
    let b: Vec<DVec3> = pairs.iter().map(|(_, b)| DVec3::from_array(*b)).collect();
    if !spread_out(&a) || !spread_out(&b) {
        return Err("The control points lie on one line (or nearly): the turn about that line cannot be found. Add a point away from the line.".into());
    }
    let n = pairs.len() as f64;
    let (ma, mb) = (a.iter().fold(DVec3::ZERO, |s, p| s + *p) / n, b.iter().fold(DVec3::ZERO, |s, p| s + *p) / n);
    let mut s = [[0.0f64; 3]; 3];
    for (p, q) in a.iter().zip(&b) {
        let (p, q) = ((*p - ma).to_array(), (*q - mb).to_array());
        for (i, row) in s.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += p[i] * q[j];
            }
        }
    }
    let [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = s;
    let big = [
        [xx + yy + zz, yz - zy, zx - xz, xy - yx],
        [yz - zy, xx - yy - zz, xy + yx, zx + xz],
        [zx - xz, xy + yx, -xx + yy - zz, yz + zy],
        [xy - yx, zx + xz, yz + zy, -xx - yy + zz],
    ];
    let q = largest_eigenvector(big).ok_or("The control points give no turn: check they are paired right.")?;
    let turn = DQuat::from_xyzw(q[1], q[2], q[3], q[0]);
    if !(turn.length() > 0.5) {
        return Err("The control points give no turn: check they are paired right.".into());
    }
    let turn = turn.normalize();
    let factor = if scale {
        let along: f64 = a.iter().zip(&b).map(|(p, q)| (*q - mb).dot(turn * (*p - ma))).sum();
        let size: f64 = a.iter().map(|p| (*p - ma).length_squared()).sum();
        along / size
    } else {
        1.0
    };
    if !(factor.is_finite() && factor > 0.0) {
        return Err("The control points give no scale: check they are paired right.".into());
    }
    let shift = mb - turn * (ma * factor);
    let m = DMat4::from_scale_rotation_translation(DVec3::splat(factor), turn, shift);
    let residuals: Vec<[f64; 4]> = a
        .iter()
        .zip(&b)
        .map(|(p, q)| {
            let d = *q - m.transform_point3(*p);
            [d.x, d.y, d.z, d.length()]
        })
        .collect();
    let rms = (residuals.iter().map(|r| r[3] * r[3]).sum::<f64>() / n).sqrt();
    let transform = m.to_cols_array();
    if !transform.iter().all(|v| v.is_finite()) {
        return Err("The control points give no move.".into());
    }
    Ok(Similarity { transform, scale: factor, turn: turn.to_axis_angle().1.to_degrees(), residuals, rms })
}

/// A control point: where it is in the cloud, once marked, and where it should be.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub id: u32,
    pub name: String,
    /// The marked place in the cloud, in world coordinates.
    pub source: Option<[f64; 3]>,
    pub target: [f64; 3],
    /// The Point tool's mark it was paired with.
    #[serde(default)]
    pub mark: Option<u64>,
    /// Whether the solve uses it.
    #[serde(default = "yes")]
    pub on: bool,
    /// Its miss in the last solve: x, y, z and in all.
    #[serde(default)]
    pub residual: Option<[f64; 4]>,
}

fn yes() -> bool {
    true
}

/// The project's control points.
#[derive(Clone, Debug, Default)]
pub struct Controls {
    pub list: Vec<Control>,
    next: u32,
}

impl Controls {
    pub fn replace(&mut self, list: Vec<Control>) {
        self.next = list.iter().map(|c| c.id).max().unwrap_or(0);
        self.list = list
            .into_iter()
            .take(MOST_CONTROLS)
            .map(|mut c| {
                c.name = c.name.chars().take(60).collect();
                c
            })
            .collect();
    }

    fn add(&mut self, name: Option<String>, source: Option<[f64; 3]>, target: [f64; 3], mark: Option<u64>) -> Result<u32, String> {
        if self.list.len() >= MOST_CONTROLS {
            return Err(format!("A project holds at most {MOST_CONTROLS} control points."));
        }
        self.next = self.next.wrapping_add(1).max(1);
        let id = self.next;
        let name = name.map(|n| n.trim().chars().take(60).collect::<String>()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("P{}", self.list.len() + 1));
        self.list.push(Control { id, name, source, target, mark, on: true, residual: None });
        Ok(id)
    }
}

/// The numbers and the leading name of a pasted line.
/// How a list's coordinates come: northings before eastings or not.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Columns {
    pub northing_first: bool,
}

/// A line's fields: split on commas, semicolons or tabs when it has any (so
/// names may hold spaces), else on spaces.
fn fields(line: &str) -> Vec<&str> {
    let parts: Vec<&str> = if line.contains([',', ';', '\t']) { line.split([',', ';', '\t']).collect() } else { line.split_whitespace().collect() };
    parts.into_iter().map(str::trim).filter(|p| !p.is_empty()).collect()
}

/// A header line (one without numbers): which way round its coordinates come.
pub(crate) fn header(line: &str) -> Option<Columns> {
    let tokens = fields(line);
    if tokens.is_empty() || tokens.iter().any(|t| t.parse::<f64>().is_ok()) {
        return None;
    }
    let up: Vec<String> = tokens.iter().map(|t| t.to_uppercase()).collect();
    let n = up.iter().position(|t| matches!(t.as_str(), "N" | "NORTHING" | "NORTH" | "Y"));
    let e = up.iter().position(|t| matches!(t.as_str(), "E" | "EASTING" | "EAST" | "X"));
    Some(Columns { northing_first: matches!((n, e), (Some(n), Some(e)) if n < e) })
}

/// A line's name and numbers: three (where the point should be) or six
/// (where it is in the cloud, then where it should be). A leading word, or a
/// number ahead of three or six coordinates, is the point's name; words after
/// the coordinates (a description) are left. None when it cannot be read.
pub(crate) fn line_of(line: &str, cols: Columns) -> Option<(Option<String>, Vec<f64>)> {
    let tokens = fields(line);
    let named = tokens.first().is_some_and(|t| t.parse::<f64>().is_err());
    let rest = if named { tokens.get(1..).unwrap_or(&[]) } else { &tokens[..] };
    let numbers: Vec<f64> = rest.iter().map_while(|t| t.parse::<f64>().ok().filter(|v| v.is_finite())).collect();
    let (name, mut v) = match (named, numbers.len()) {
        (true, _) => (tokens.first().map(|t| t.to_string()), numbers),
        (false, 4 | 7) => (rest.first().map(|t| t.to_string()), numbers.get(1..).map(<[f64]>::to_vec).unwrap_or_default()),
        (false, _) => (None, numbers),
    };
    if !matches!(v.len(), 3 | 6) {
        return None;
    }
    if cols.northing_first {
        for k in (0..v.len()).step_by(3) {
            v.swap(k, k + 1);
        }
    }
    Some((name, v))
}

impl Session {
    /// The newest Point mark no control point is paired with yet.
    fn free_mark(&self) -> Result<(u64, [f64; 3]), String> {
        let used: Vec<u64> = self.georef.list.iter().filter_map(|c| c.mark).collect();
        self.measures
            .iter()
            .rev()
            .filter(|m| m.kind == Kind::Point && !used.contains(&m.id))
            .find_map(|m| m.points.first().map(|p| (m.id, *p)))
            .ok_or_else(|| "Mark the point in the cloud with the Point tool first, then pair it with where it should be.".into())
    }

    fn georef_solve(&mut self, args: &Value) -> Result<(), String> {
        let scene = self.analysis_scene(args)?;
        let scale = args.get("scale").and_then(Value::as_bool).unwrap_or(true);
        let used: Vec<&Control> = self.georef.list.iter().filter(|c| c.on && c.source.is_some()).collect();
        let pairs: Vec<([f64; 3], [f64; 3])> = used.iter().filter_map(|c| c.source.map(|s| (s, c.target))).collect();
        let found = super::georef::solve(&pairs, scale)?;
        let m = DMat4::from_cols_array(&found.transform);
        let mut rows = Vec::new();
        for c in self.georef.list.iter_mut() {
            c.residual = c.source.map(|s| {
                let d = DVec3::from_array(c.target) - m.transform_point3(DVec3::from_array(s));
                [d.x, d.y, d.z, d.length()]
            });
            if let Some(r) = c.residual {
                let name = if c.on { c.name.clone() } else { format!("{} (left out)", c.name) };
                rows.push(vec![name, format!("{:.4}", r[0]), format!("{:.4}", r[1]), format!("{:.4}", r[2]), format!("{:.4}", r[3])]);
            }
        }
        let cloud = self.scene(scene).map(|s| s.name.clone()).unwrap_or_default();
        let message = format!(
            "Solved from {} control points: RMS {:.1} mm, scale {:.6}, turned {:.3}°. Apply moves {cloud}.",
            pairs.len(),
            found.rms * 1000.0,
            found.scale,
            found.turn
        );
        let table = Table { title: "Control points".into(), columns: vec!["Point".into(), "dX (m)".into(), "dY (m)".into(), "dZ (m)".into(), "Miss (m)".into()], rows };
        let id = self.analyses.next_result_id();
        self.analyses.results.push(AnalysisResult {
            id,
            scene,
            cloud,
            job: Job::Georef { scale },
            title: "Georeference",
            message: message.clone(),
            failed: false,
            updated: 0,
            undo: None,
            tables: vec![table],
            transform: Some(found.transform),
            applied: false,
            stale: false,
            points: self.scene(scene).map_or(0, |s| s.tree.total),
            reference: None,
            source: None,
            held: None,
            also: None,
            grids: Vec::new(),
            charts: Vec::new(),
        });
        self.say(&message);
        Ok(())
    }

    pub(crate) fn georef_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let number = |key: &str| args.get(key).and_then(Value::as_f64).filter(|v| v.is_finite());
        let control = |s: &Session| -> Result<usize, String> {
            let id = args.get("id").and_then(Value::as_u64).ok_or("This needs the control point's \"id\".")?;
            s.georef.list.iter().position(|c| u64::from(c.id) == id).ok_or_else(|| "There is no such control point.".into())
        };
        let result = match id {
            "georef.add" => (|| {
                let target = [number("x").ok_or("Type the point's x.")?, number("y").ok_or("Type the point's y.")?, number("z").ok_or("Type the point's z.")?];
                let (mark, source) = self.free_mark()?;
                let name = args.get("name").and_then(Value::as_str).map(str::to_string);
                self.georef.add(name, Some(source), target, Some(mark))?;
                Ok(())
            })(),
            "georef.paste" => (|| {
                let text = args.get("text").and_then(Value::as_str).ok_or("Paste the control points' coordinates.")?;
                let (mut added, mut skipped) = (0usize, 0usize);
                let mut cols = Columns::default();
                let mut first = true;
                for line in text.lines().take(MOST_CONTROLS * 2) {
                    if line.trim().is_empty() {
                        continue;
                    }
                    // A first line without numbers is a header; it may say northings come first.
                    if first {
                        first = false;
                        if let Some(h) = header(line) {
                            cols = h;
                            continue;
                        }
                    }
                    let Some((name, v)) = line_of(line, cols) else {
                        skipped += 1;
                        continue;
                    };
                    let (source, target) = match v[..] {
                        [x, y, z] => (None, [x, y, z]),
                        [a, b, c, x, y, z] => (Some([a, b, c]), [x, y, z]),
                        _ => {
                            skipped += 1;
                            continue;
                        }
                    };
                    self.georef.add(name, source, target, None)?;
                    added += 1;
                }
                if added == 0 {
                    return Err("No coordinates could be read: a line a point, its name or number and then x, y, z (or the cloud's x, y, z, then where it should be); a header with N before E reads northings first.".into());
                }
                let unread = match skipped {
                    0 => String::new(),
                    1 => " 1 line could not be read.".to_string(),
                    n => format!(" {n} lines could not be read."),
                };
                self.say(&format!("{added} control point{} added.{unread}", if added == 1 { "" } else { "s" }));
                Ok(())
            })(),
            "georef.pick" => (|| {
                let at = control(self)?;
                let (mark, source) = self.free_mark()?;
                if let Some(c) = self.georef.list.get_mut(at) {
                    c.source = Some(source);
                    c.mark = Some(mark);
                    c.residual = None;
                }
                Ok(())
            })(),
            "georef.toggle" => control(self).map(|at| {
                if let Some(c) = self.georef.list.get_mut(at) {
                    c.on = !c.on;
                }
            }),
            "georef.remove" => control(self).map(|at| {
                self.georef.list.remove(at);
            }),
            "georef.clear" => {
                self.georef.list.clear();
                Ok(())
            }
            "georef.solve" => self.georef_solve(args),
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["analysis", "status"]);
        }
        Some(result)
    }

    pub(crate) fn georef_snapshot(&self) -> Value {
        json!(self.georef.list)
    }
}
