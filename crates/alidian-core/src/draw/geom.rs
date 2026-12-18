//! Geometry for drawing: areas and filling, arcs and curves, offsets, cuts
//! and plane fits. "In plan" means in the x-y plane; heights ride along.

use glam::{DVec2, DVec3};

/// Signed area of an outline in plan: positive when it runs anticlockwise.
pub fn signed_area(p: &[DVec2]) -> f64 {
    let n = p.len();
    if n < 3 {
        return 0.0;
    }
    (0..n).map(|i| p[i].perp_dot(p[(i + 1) % n])).sum::<f64>() / 2.0
}

/// Area of an outline in plan.
pub fn area(p: &[DVec2]) -> f64 {
    signed_area(p).abs()
}

fn in_triangle(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    (b - a).perp_dot(p - a) >= 0.0 && (c - b).perp_dot(p - b) >= 0.0 && (a - c).perp_dot(p - c) >= 0.0
}

/// Triangles that fill a simple outline in plan, as indices into it, by
/// clipping ears. An outline that crosses itself is filled as far as it can be.
pub fn triangulate(p: &[DVec2]) -> Vec<[usize; 3]> {
    let n = p.len();
    if n < 3 {
        return Vec::new();
    }
    let mut ring: Vec<usize> = (0..n).collect();
    if signed_area(p) < 0.0 {
        ring.reverse();
    }
    let mut out = Vec::with_capacity(n - 2);
    while ring.len() > 3 {
        let m = ring.len();
        let corner = |i: usize| (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
        let ear = (0..m).find(|&i| {
            let (a, b, c) = corner(i);
            (p[b] - p[a]).perp_dot(p[c] - p[b]) > 1e-12 && !ring.iter().any(|&k| k != a && k != b && k != c && in_triangle(p[k], p[a], p[b], p[c]))
        });
        match ear {
            Some(i) => {
                let (a, b, c) = corner(i);
                out.push([a, b, c]);
                ring.remove(i);
            }
            // Corners on a straight edge add no area: drop one and go on.
            None => match (0..m).find(|&i| {
                let (a, b, c) = corner(i);
                (p[b] - p[a]).perp_dot(p[c] - p[b]).abs() <= 1e-12
            }) {
                Some(i) => {
                    ring.remove(i);
                }
                None => return out,
            },
        }
    }
    if ring.len() == 3 {
        out.push([ring[0], ring[1], ring[2]]);
    }
    out
}

/// The points with each one that repeats its neighbour within `eps` left out.
pub fn dedup(points: &[DVec3], eps: f64) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = Vec::with_capacity(points.len());
    for &p in points {
        if out.last().is_none_or(|q| (*q - p).length() > eps) {
            out.push(p);
        }
    }
    out
}

/// Distance along a line in plan at each vertex, from its start.
pub fn chainage(points: &[DVec3]) -> Vec<f64> {
    let mut at = 0.0;
    let mut out = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            at += (p.truncate() - points[i - 1].truncate()).length();
        }
        out.push(at);
    }
    out
}

/// A circular arc in plan from `a` through `mid` to `b`, as vertices whose
/// chords stray at most `tolerance` from the circle. Heights run along the
/// arc from `a`'s through `mid`'s to `b`'s.
pub fn arc(a: DVec3, mid: DVec3, b: DVec3, tolerance: f64) -> Result<Vec<DVec3>, String> {
    // Worked out from the first point: squaring survey coordinates in the
    // millions would cost the arc its millimetres.
    let base = a.truncate();
    let (p, q, r) = (DVec2::ZERO, mid.truncate() - base, b.truncate() - base);
    let d = 2.0 * (p.x * (q.y - r.y) + q.x * (r.y - p.y) + r.x * (p.y - q.y));
    let scale = (q - p).length().max((r - p).length()).max((r - q).length());
    if !d.is_finite() || d.abs() <= 1e-9 * scale * scale || (q - p).length() < 1e-9 || (r - q).length() < 1e-9 || (r - p).length() < 1e-9 {
        return Err("These three points lie on one line, so no arc passes through them.".into());
    }
    let (pp, qq, rr) = (p.length_squared(), q.length_squared(), r.length_squared());
    let centre = DVec2::new((pp * (q.y - r.y) + qq * (r.y - p.y) + rr * (p.y - q.y)) / d, (pp * (r.x - q.x) + qq * (p.x - r.x) + rr * (q.x - p.x)) / d);
    let radius = (p - centre).length();
    if !(radius.is_finite() && radius >= 1e-4) {
        return Err("These three points are too close together for an arc.".into());
    }
    let angle = |v: DVec2| (v - centre).y.atan2((v - centre).x);
    let turn = |from: f64, to: f64| (to - from).rem_euclid(std::f64::consts::TAU);
    let (start, through, end) = (angle(p), angle(q), angle(r));
    // Anticlockwise when the middle point comes before the end going that way.
    let sweep = if turn(start, through) < turn(start, end) { turn(start, end) } else { turn(start, end) - std::f64::consts::TAU };
    let mid_share = if sweep.abs() > 0.0 { (if sweep > 0.0 { turn(start, through) } else { std::f64::consts::TAU - turn(start, through) }) / sweep.abs() } else { 0.5 };
    let tolerance = tolerance.clamp(1e-6, radius);
    let step = 2.0 * (1.0 - tolerance / radius).clamp(-1.0, 1.0).acos();
    // Two pieces, so the middle point the user clicked is a vertex, height and all.
    let first = sweep * mid_share;
    let mut out = vec![a];
    let mut piece = |from: f64, by: f64, z0: f64, z1: f64, end: DVec3| {
        let n = ((by.abs() / step.max(1e-9)).ceil() as usize).clamp(1, 5_000);
        for i in 1..n {
            let f = i as f64 / n as f64;
            let t = from + by * f;
            out.push(DVec3::new(base.x + centre.x + radius * t.cos(), base.y + centre.y + radius * t.sin(), z0 + (z1 - z0) * f));
        }
        out.push(end);
    };
    piece(start, first, a.z, mid.z, mid);
    piece(start + first, sweep - first, mid.z, b.z, b);
    Ok(out)
}

/// A smooth curve through every point (centripetal Catmull-Rom), as
/// vertices whose chords stray at most `tolerance` from it.
pub fn spline(points: &[DVec3], tolerance: f64) -> Vec<DVec3> {
    let pts = dedup(points, 1e-9);
    let n = pts.len();
    if n < 3 {
        return pts;
    }
    let tolerance = tolerance.max(1e-6);
    let mut out = vec![pts[0]];
    for i in 0..n - 1 {
        let p0 = if i == 0 { pts[0] * 2.0 - pts[1] } else { pts[i - 1] };
        let (p1, p2) = (pts[i], pts[i + 1]);
        let p3 = if i + 2 < n { pts[i + 2] } else { pts[n - 1] * 2.0 - pts[n - 2] };
        let knot = |a: DVec3, b: DVec3| (b - a).length().sqrt().max(1e-9);
        let t1 = knot(p0, p1);
        let t2 = t1 + knot(p1, p2);
        let t3 = t2 + knot(p2, p3);
        let at = |u: f64| -> DVec3 {
            let t = t1 + (t2 - t1) * u;
            let a1 = p0 * ((t1 - t) / t1) + p1 * (t / t1);
            let a2 = p1 * ((t2 - t) / (t2 - t1)) + p2 * ((t - t1) / (t2 - t1));
            let a3 = p2 * ((t3 - t) / (t3 - t2)) + p3 * ((t - t2) / (t3 - t2));
            let b1 = a1 * ((t2 - t) / t2) + a2 * (t / t2);
            let b2 = a2 * ((t3 - t) / (t3 - t1)) + a3 * ((t - t1) / (t3 - t1));
            b1 * ((t2 - t) / (t2 - t1)) + b2 * ((t - t1) / (t2 - t1))
        };
        // Halve the pieces until no chord strays further than the tolerance.
        let mut pieces = 1usize;
        while pieces < 1024 {
            let worst = (0..pieces).map(|j| {
                let (u0, u1) = (j as f64 / pieces as f64, (j + 1) as f64 / pieces as f64);
                (at((u0 + u1) / 2.0) - (at(u0) + at(u1)) / 2.0).length()
            });
            if worst.fold(0.0, f64::max) <= tolerance {
                break;
            }
            pieces *= 2;
        }
        for j in 1..pieces {
            out.push(at(j as f64 / pieces as f64));
        }
        out.push(p2);
    }
    out
}

/// Where segments `p`-`q` and `r`-`s` cross in plan, as the share of the way
/// along each; `None` when they run parallel.
fn crossing(p: DVec2, q: DVec2, r: DVec2, s: DVec2) -> Option<(f64, f64)> {
    let (d1, d2) = (q - p, s - r);
    let den = d1.perp_dot(d2);
    if den.abs() < 1e-15 {
        return None;
    }
    let w = r - p;
    Some((w.perp_dot(d2) / den, w.perp_dot(d1) / den))
}

/// A copy moved sideways in plan by `distance`, to the left of the way the
/// line runs when positive, heights kept. Corners are mitred, the mitre held
/// to four times the distance. Refused when any segment would turn round.
pub fn offset(points: &[DVec3], distance: f64, closed: bool) -> Result<Vec<DVec3>, String> {
    let mut pts = dedup(points, 1e-9);
    if closed && pts.len() > 1 && (pts[0] - pts[pts.len() - 1]).length() <= 1e-9 {
        pts.pop();
    }
    let n = pts.len();
    if n < 2 || (closed && n < 3) || !distance.is_finite() {
        return Err("There is nothing to offset.".into());
    }
    let segments = if closed { n } else { n - 1 };
    let normal = |i: usize| {
        let d = (pts[(i + 1) % n] - pts[i]).truncate().normalize_or_zero();
        DVec2::new(-d.y, d.x)
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let shift = if !closed && i == 0 {
            normal(0) * distance
        } else if !closed && i == n - 1 {
            normal(n - 2) * distance
        } else {
            let (before, after) = (normal((i + segments - 1) % segments), normal(i % segments));
            let mitre = (before + after).normalize_or_zero();
            let reach = (distance / mitre.dot(after).max(1e-9)).clamp(-4.0 * distance.abs(), 4.0 * distance.abs());
            if mitre == DVec2::ZERO { after * distance } else { mitre * reach }
        };
        out.push(DVec3::new(pts[i].x + shift.x, pts[i].y + shift.y, pts[i].z));
    }
    for i in 0..segments {
        let (a, b) = ((pts[(i + 1) % n] - pts[i]).truncate(), (out[(i + 1) % n] - out[i]).truncate());
        if a.dot(b) <= 0.0 {
            return Err("The offset is larger than the shape allows: a side would turn round.".into());
        }
    }
    if closed {
        let (before, after) = (signed_area(&pts.iter().map(|p| p.truncate()).collect::<Vec<_>>()), signed_area(&out.iter().map(|p| p.truncate()).collect::<Vec<_>>()));
        if before.signum() != after.signum() || after.abs() < 1e-12 {
            return Err("The offset is larger than the shape allows: it would turn inside out.".into());
        }
    }
    Ok(out)
}

/// What cutting a polygon with a segment gave.
#[derive(Clone, Debug, PartialEq)]
pub enum Cut {
    Two(Vec<DVec3>, Vec<DVec3>),
    /// The segment crossed the outline this many times, not twice.
    Crossings(usize),
    /// It crossed twice, but ran outside the polygon between the crossings.
    Outside,
}

/// Whether a place in plan lies inside a closed outline.
pub fn inside(points: &[DVec3], at: DVec2) -> bool {
    let n = points.len();
    let mut within = false;
    for i in 0..n {
        let (p, q) = (points[i].truncate(), points[(i + n - 1) % n].truncate());
        if (p.y > at.y) != (q.y > at.y) && at.x < (q.x - p.x) * (at.y - p.y) / (q.y - p.y) + p.x {
            within = !within;
        }
    }
    within
}

/// Cut a polygon along the segment from `a` to `b` in plan. The segment
/// must cross the outline exactly twice; the new corners take the height of
/// the outline where they lie.
pub fn cut_polygon(points: &[DVec3], a: DVec3, b: DVec3) -> Cut {
    let n = points.len();
    let mut hits: Vec<(usize, f64, DVec3)> = Vec::new();
    for i in 0..n {
        let (p, q) = (points[i], points[(i + 1) % n]);
        if let Some((s, t)) = crossing(a.truncate(), b.truncate(), p.truncate(), q.truncate()) {
            // Each corner belongs to the side that starts there, so it counts once.
            if (0.0..=1.0).contains(&s) && (0.0..1.0).contains(&t) {
                hits.push((i, t, p + (q - p) * t));
            }
        }
    }
    if hits.len() != 2 {
        return Cut::Crossings(hits.len());
    }
    hits.sort_by(|x, y| (x.0, x.1).partial_cmp(&(y.0, y.1)).unwrap_or(std::cmp::Ordering::Equal));
    let ((i, _, first), (j, _, second)) = (hits[0], hits[1]);
    if !inside(points, (first.truncate() + second.truncate()) / 2.0) {
        return Cut::Outside;
    }
    let mut one = vec![first];
    one.extend((i + 1..=j).map(|k| points[k % n]));
    one.push(second);
    let mut two = vec![second];
    two.extend((j + 1..=i + n).map(|k| points[k % n]));
    two.push(first);
    Cut::Two(dedup(&one, 1e-9), dedup(&two, 1e-9))
}

/// Split an open line where `at` lies on it. `None` when `at` is not on the
/// line or is one of its ends.
pub fn split_polyline(points: &[DVec3], at: DVec3) -> Option<(Vec<DVec3>, Vec<DVec3>)> {
    let n = points.len();
    if n < 2 {
        return None;
    }
    let mut best: Option<(usize, f64, f64)> = None;
    for i in 0..n - 1 {
        let (p, q) = (points[i].truncate(), points[i + 1].truncate());
        let d = q - p;
        let t = if d.length_squared() > 0.0 { ((at.truncate() - p).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        let gap = (p + d * t - at.truncate()).length();
        if best.is_none_or(|(_, _, g)| gap < g) {
            best = Some((i, t, gap));
        }
    }
    let (i, t, gap) = best?;
    let eps = 1e-6;
    if gap > 1e-6 || (i == 0 && t <= eps) || (i == n - 2 && t >= 1.0 - eps) {
        return None;
    }
    let cut = points[i] + (points[i + 1] - points[i]) * t;
    let mut first: Vec<DVec3> = points[..=i].to_vec();
    first.push(cut);
    let mut second = vec![cut];
    second.extend_from_slice(&points[i + 1..]);
    Some((dedup(&first, 1e-9), dedup(&second, 1e-9)))
}

/// The plane z = a·x + b·y + c nearest the points by least squares; `None`
/// when they do not fix one (fewer than three, or all on one line in plan).
pub fn fit_plane(points: &[DVec3]) -> Option<(f64, f64, f64)> {
    if points.len() < 3 {
        return None;
    }
    let n = points.len() as f64;
    let mean = points.iter().fold(DVec3::ZERO, |s, p| s + *p) / n;
    let (mut sxx, mut syy, mut sxy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points {
        let d = *p - mean;
        sxx += d.x * d.x;
        syy += d.y * d.y;
        sxy += d.x * d.y;
        sxz += d.x * d.z;
        syz += d.y * d.z;
    }
    let det = sxx * syy - sxy * sxy;
    if !det.is_finite() || det <= 1e-12 * (sxx + syy).powi(2) {
        return None;
    }
    let a = (sxz * syy - syz * sxy) / det;
    let b = (syz * sxx - sxz * sxy) / det;
    Some((a, b, mean.z - a * mean.x - b * mean.y))
}

/// Whether a line, or an outline when `closed`, crosses itself in plan.
pub fn self_crossing(points: &[DVec3], closed: bool) -> bool {
    let n = points.len();
    let segments = if closed { n } else { n.saturating_sub(1) };
    let seg = |i: usize| (points[i].truncate(), points[(i + 1) % n].truncate());
    for i in 0..segments {
        for j in i + 1..segments {
            let neighbours = j == i + 1 || (closed && i == 0 && j == segments - 1);
            if neighbours {
                continue;
            }
            let ((p, q), (r, s)) = (seg(i), seg(j));
            if let Some((t, u)) = crossing(p, q, r, s) {
                if (1e-12..=1.0 - 1e-12).contains(&t) && (1e-12..=1.0 - 1e-12).contains(&u) {
                    return true;
                }
            }
        }
    }
    false
}

/// The eight corners of an upright box: the bottom four anticlockwise from
/// the back left (seen from above, length along the heading), then the top
/// four in the same order.
pub fn cuboid_corners(center: DVec3, size: DVec3, yaw: f64) -> [DVec3; 8] {
    let (s, c) = yaw.sin_cos();
    let (hl, hw, hh) = (size.x / 2.0, size.y / 2.0, size.z / 2.0);
    let mut out = [DVec3::ZERO; 8];
    for (i, (u, v)) in [(-hl, -hw), (hl, -hw), (hl, hw), (-hl, hw)].into_iter().enumerate() {
        let (x, y) = (center.x + u * c - v * s, center.y + u * s + v * c);
        out[i] = DVec3::new(x, y, center.z - hh);
        out[i + 4] = DVec3::new(x, y, center.z + hh);
    }
    out
}
