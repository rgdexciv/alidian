//! Tracking: a site over time. Progress against a design surface, zone by
//! zone; change between two scans; and the project's report.

use super::volume::inside;
use super::{Cloud, Grid, Outcome, Table};

/// The most zones a progress run takes, and its tolerance's bounds.
const MOST_ZONES: usize = 100;
const LEAST_TOLERANCE: f64 = 0.001;
const MOST_TOLERANCE: f64 = 10.0;

fn is_noise(class: Option<u8>) -> bool {
    matches!(class, Some(7 | 18))
}

/// Per zone, the share of a design surface's cells the scan reaches: a cell
/// counts when a point of the scan lies within the tolerance of the surface
/// in it. With the mean height of the scan over the surface in the zone.
pub fn progress(cloud: &dyn Cloud, zones: &[(String, Vec<[f64; 2]>)], tolerance: f64, surface: Option<&Grid>, label: &str, report: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if !(LEAST_TOLERANCE..=MOST_TOLERANCE).contains(&tolerance) {
        return Err(format!("A tolerance is from {LEAST_TOLERANCE} m to {MOST_TOLERANCE} m."));
    }
    let g = surface.ok_or("Progress needs its design surface: measure again from the surface.")?;
    g.check()?;
    if zones.is_empty() || zones.len() > MOST_ZONES {
        return Err(format!("Progress is measured in 1 to {MOST_ZONES} zones."));
    }
    // Each cell: reached, and the sum and count of the scan's heights over the surface.
    let cells = g.values.len();
    let mut reached = vec![false; cells];
    let mut above = vec![(0.0f64, 0u32); cells];
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    let far = [g.origin[0] + g.cols as f64 * g.cell, g.origin[1] + g.rows as f64 * g.cell];
    cloud.each_in([g.origin[0], g.origin[1], f64::MIN], [far[0], far[1], f64::MAX], &mut |c| {
        for (i, p) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) {
                continue;
            }
            let (Some((cc, rr)), Some(design)) = (g.cell_of(p[0], p[1]), g.sample(p[0], p[1])) else {
                continue;
            };
            let d = p[2] - f64::from(design);
            let k = rr * g.cols + cc;
            if d.abs() <= tolerance {
                if let Some(r) = reached.get_mut(k) {
                    *r = true;
                }
            }
            if let Some(a) = above.get_mut(k) {
                a.0 += d;
                a.1 += 1;
            }
        }
        seen += c.world.len() as u64;
        let done = (seen as f64 / total) as f32;
        if done - told >= 0.05 {
            told = done;
            report(done.min(1.0));
        }
        true
    });
    let mut rows = Vec::with_capacity(zones.len());
    let mut words = Vec::with_capacity(zones.len());
    for (name, polygon) in zones {
        let ring: Vec<[f64; 3]> = polygon.iter().filter(|p| p.iter().all(|v| v.is_finite())).map(|p| [p[0], p[1], 0.0]).collect();
        let (mut design, mut got, mut sum, mut count) = (0u64, 0u64, 0.0f64, 0u64);
        if ring.len() >= 3 {
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in &ring {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            // Only the cells under the zone's box, kept on the grid before they become indexes.
            let span = |v: f64, o: f64, n: usize| ((v - o) / g.cell).floor().clamp(0.0, n.saturating_sub(1) as f64) as usize;
            let (c0, c1) = (span(lo[0], g.origin[0], g.cols), span(hi[0], g.origin[0], g.cols));
            let (r0, r1) = (span(lo[1], g.origin[1], g.rows), span(hi[1], g.origin[1], g.rows));
            let overlaps = hi[0] >= g.origin[0] && hi[1] >= g.origin[1] && lo[0] <= far[0] && lo[1] <= far[1];
            if overlaps {
                for r in r0..=r1 {
                    for c in c0..=c1 {
                        let [x, y] = g.centre(c, r);
                        if g.get(c, r).is_none() || !inside(x, y, &ring) {
                            continue;
                        }
                        design += 1;
                        let k = r * g.cols + c;
                        got += u64::from(reached.get(k).copied().unwrap_or(false));
                        if let Some((s, n)) = above.get(k) {
                            sum += s;
                            count += u64::from(*n);
                        }
                    }
                }
            }
        }
        let share = if design > 0 { format!("{:.1}%", 100.0 * got as f64 / design as f64) } else { "not known".to_string() };
        let mean = if count > 0 { format!("{:+.3}", sum / count as f64) } else { String::new() };
        words.push(format!("{name} {share}"));
        rows.push(vec![name.clone(), design.to_string(), got.to_string(), share, mean]);
    }
    let what = if label.is_empty() { "the design surface".to_string() } else { label.to_string() };
    let message = format!("Progress against {what}, within ±{tolerance} m: {}.", words.join(", "));
    let table = Table { title: "Progress".into(), columns: ["Zone", "Design cells", "Reached", "Share", "Scan above the design (m)"].map(String::from).to_vec(), rows };
    Ok(Outcome { message, tables: vec![table], ..Outcome::default() })
}
