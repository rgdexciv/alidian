//! Tracking in the session: its commands.

use super::session::Follow;
use super::Job;
use crate::session::Session;
use serde_json::Value;

/// How many change detections keep their occupancies to colour points.
const MOST_HELD: usize = 2;

impl Session {
    pub(crate) fn tracking_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "analysis.progress" => (|| {
                let chosen = self.chosen_polygons(args)?;
                if chosen.len() > 100 {
                    return Err(format!("Progress is measured in up to 100 zones; {} are selected.", chosen.len()));
                }
                let zones: Vec<(String, Vec<[f64; 2]>)> = chosen.into_iter().map(|(name, ring)| (name, ring.iter().map(|p| [p[0], p[1]]).collect())).collect();
                let surface = self.named_grid(args)?;
                let label = self.grid_label(args);
                let tolerance = args.get("tolerance").and_then(Value::as_f64).unwrap_or(0.05);
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Progress { zones, tolerance, surface: Some(surface), label })?;
                self.touch("analysis");
                Ok(())
            })(),
            "analysis.change_detect" => self.change_detect(args),
            "analysis.change_show" => (|| {
                let id = args.get("result").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or("This needs the \"result\" to show.")?;
                if !self.analyses.results.iter().any(|r| r.id == id && r.held.is_some()) {
                    return Err("That change is not held now: detect it again to see it in colour.".into());
                }
                self.change_show(id);
                Ok(())
            })(),
            _ => return None,
        };
        Some(result)
    }
}

impl Session {
    /// Detect change between an earlier scan `a` and a later `b`: a chain
    /// of A's occupancy, B against it, then A against B's.
    pub(crate) fn change_detect(&mut self, args: &Value) -> Result<(), String> {
        let scene = |key: &str| args.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        let (Some(a), Some(b)) = (scene("a"), scene("b")) else {
            return Err("Name the earlier scan \"a\" and the later \"b\".".into());
        };
        if a == b {
            return Err("Change is detected between two scans: choose another.".into());
        }
        let (Some(sa), Some(sb)) = (self.scene_stamp(a), self.scene_stamp(b)) else {
            return Err("There is no such cloud.".into());
        };
        let tolerance = args.get("tolerance").and_then(Value::as_f64).unwrap_or(0.1);
        if !(0.01..=10.0).contains(&tolerance) {
            return Err("A change is looked for within 1 cm to 10 m.".into());
        }
        let job = self.analysis_queue(a, Job::Occupancy { voxel: tolerance * 0.5 })?;
        self.analyses.follow.insert(job, Follow::ChangeA { a, b, tolerance, stamps: [sa, sb] });
        let names = (self.scene(a).map(|s| s.name.clone()).unwrap_or_default(), self.scene(b).map(|s| s.name.clone()).unwrap_or_default());
        self.say(&format!("Change detection, {} against {}: reading {}.", names.1, names.0, names.0));
        self.touch("analysis");
        Ok(())
    }

    /// The next step of a change detection, or its result.
    pub(crate) fn change_step(&mut self, step: Follow, outcome: super::Outcome, failure: Option<String>) {
        let (a, b, tolerance, stamps) = match &step {
            Follow::ChangeA { a, b, tolerance, stamps } | Follow::ChangeB { a, b, tolerance, stamps, .. } | Follow::ChangeC { a, b, tolerance, stamps, .. } => (*a, *b, *tolerance, *stamps),
            _ => return,
        };
        // A scan moved, or closed and its slot given to another file: what the chain holds no longer fits.
        let name = |s: &Session, id: u32, stamp: u64| s.scene(id).filter(|x| x.stamp == stamp).map(|x| x.name.clone());
        let (Some(a_name), Some(b_name)) = (name(self, a, stamps[0]), name(self, b, stamps[1])) else {
            return self.change_failed(a, b, tolerance, stamps, "one of the scans was moved or closed while it ran.");
        };
        match step {
            Follow::ChangeA { .. } => {
                let earlier = match (failure, outcome.occupancy) {
                    (Some(why), _) => return self.change_failed(a, b, tolerance, stamps, &format!("reading {a_name}: {why}")),
                    (None, None) => return self.change_failed(a, b, tolerance, stamps, "the earlier scan gave no occupancy."),
                    (None, Some(o)) => o,
                };
                let job = Job::Compare { name: b_name.clone(), other_name: a_name.clone(), found: "added".into(), other: Some(earlier.clone()), own: true };
                match self.analysis_queue(b, job) {
                    Ok(n) => {
                        self.analyses.follow.insert(n, Follow::ChangeB { a, b, tolerance, stamps, earlier: Box::new(earlier) });
                        self.say(&format!("Change detection: {b_name} against {a_name}."));
                    }
                    Err(why) => self.change_failed(a, b, tolerance, stamps, &why),
                }
            }
            Follow::ChangeB { earlier, .. } => {
                let later = match (failure, outcome.occupancy) {
                    (Some(why), _) => return self.change_failed(a, b, tolerance, stamps, &format!("reading {b_name}: {why}")),
                    (None, None) => return self.change_failed(a, b, tolerance, stamps, "the later scan gave no occupancy."),
                    (None, Some(o)) => o,
                };
                let added = (outcome.boxes, outcome.change.unwrap_or_default());
                let job = Job::Compare { name: a_name.clone(), other_name: b_name.clone(), found: "removed".into(), other: Some(later.clone()), own: false };
                match self.analysis_queue(a, job) {
                    Ok(n) => {
                        self.analyses.follow.insert(n, Follow::ChangeC { a, b, tolerance, stamps, earlier, later: Box::new(later), added: Box::new(added) });
                        self.say(&format!("Change detection: {a_name} against {b_name}."));
                    }
                    Err(why) => self.change_failed(a, b, tolerance, stamps, &why),
                }
            }
            Follow::ChangeC { earlier, later, added, .. } => {
                if let Some(why) = failure {
                    return self.change_failed(a, b, tolerance, stamps, &format!("reading {a_name}: {why}"));
                }
                let (added_boxes, [b_same, b_added, b_away, b_clusters]) = *added;
                let [a_same, a_removed, a_away, a_clusters] = outcome.change.unwrap_or_default();
                let plural = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
                let mut message = format!(
                    "{b_name} against {a_name}, within {tolerance} m: {b_added} points added in {}, {a_removed} points removed in {}; {b_same} unchanged in {b_name}, {a_same} in {a_name}; {b_away} points of {b_name} where {a_name} has no points, {a_away} of {a_name} where {b_name} has no points.",
                    plural(b_clusters, "cluster", "clusters"),
                    plural(a_clusters, "cluster", "clusters")
                );
                // Most points changed on both sides: more likely the scans' noise or spacing than the site.
                if b_added > b_same && a_removed > a_same {
                    message.push_str(&format!(" Most points changed in both scans: the tolerance ({tolerance} m) may be finer than the scans' noise or spacing; try a larger one."));
                }
                let rows = vec![
                    vec![b_name.clone(), b_same.to_string(), b_added.to_string(), String::new(), b_away.to_string(), b_clusters.to_string()],
                    vec![a_name.clone(), a_same.to_string(), String::new(), a_removed.to_string(), a_away.to_string(), a_clusters.to_string()],
                ];
                let table = super::Table { title: "Change".into(), columns: ["Scan", "Unchanged", "Added", "Removed", "Where the other has no points", "Clusters"].map(String::from).to_vec(), rows };
                // Both kinds share the drawing's room: half each, the rest to whichever has more.
                let most = super::extraction::MOST_A_RUN;
                let removed_boxes = outcome.boxes;
                let take_added = added_boxes.len().min(most.saturating_sub(removed_boxes.len().min(most / 2)));
                let take_removed = removed_boxes.len().min(most - take_added);
                let boxes: Vec<_> = added_boxes.into_iter().take(take_added).chain(removed_boxes.into_iter().take(take_removed)).collect();
                match self.found_boxes(&boxes) {
                    Err(why) => message.push_str(&format!(" Not drawn: {why}")),
                    Ok(drawn) if (drawn as u64) < b_clusters + a_clusters => message.push_str(&format!(" The {drawn} largest of {} clusters are drawn.", b_clusters + a_clusters)),
                    Ok(_) => {}
                }
                let id = self.engine_result(b, b_name.clone(), Job::ChangeDetect { earlier: a_name, later: b_name, tolerance }, message, vec![table], Vec::new(), Vec::new());
                if let Some(r) = self.analyses.results.iter_mut().find(|r| r.id == id) {
                    r.held = Some(Box::new(super::session::ChangeHeld { a, earlier: *earlier, b, later: *later }));
                    r.also = Some(a);
                }
                // Only the newest detections keep their occupancies: each holds up to tens of megabytes.
                let mut kept = 0;
                for r in self.analyses.results.iter_mut().rev().filter(|r| r.held.is_some()) {
                    kept += 1;
                    if kept > MOST_HELD {
                        r.held = None;
                    }
                }
                self.change_show(id);
            }
            _ => {}
        }
    }

    /// A change detection that could not finish: a failed result, saying why.
    fn change_failed(&mut self, a: u32, b: u32, tolerance: f64, stamps: [u64; 2], why: &str) {
        // A scan is named only while it is the one the chain began with.
        let fits = |s: &Session, id: u32, stamp: u64| s.scene_stamp(id) == Some(stamp);
        let name = |s: &Session, id: u32, stamp: u64, or: &str| s.scene(id).filter(|_| fits(s, id, stamp)).map_or_else(|| or.to_string(), |x| x.name.clone());
        let (a_name, b_name) = (name(self, a, stamps[0], "the earlier scan"), name(self, b, stamps[1], "the later scan"));
        let (scene, cloud) = if fits(self, b, stamps[1]) {
            (b, b_name.clone())
        } else if fits(self, a, stamps[0]) {
            (a, a_name.clone())
        } else {
            (super::session::NO_SCENE, b_name.clone())
        };
        let id = self.engine_result(scene, cloud, Job::ChangeDetect { earlier: a_name, later: b_name, tolerance }, format!("Change detection failed: {why}"), Vec::new(), Vec::new(), Vec::new());
        if let Some(r) = self.analyses.results.iter_mut().find(|r| r.id == id) {
            r.failed = true;
        }
    }

    /// Show a change detection in the Change colour mode.
    pub(crate) fn change_show(&mut self, result: u32) {
        self.analyses.change = Some(result);
        self.analyses.change_rev = self.analyses.change_rev.wrapping_add(1);
        self.set_mode(crate::color::Mode::Change);
        self.touch_all(&["analysis", "settings"]);
    }

    /// After results or clouds go: a change no longer held is not shown, and its mode gives way.
    pub(crate) fn change_check(&mut self) {
        if self.analyses.change.is_some_and(|id| !self.analyses.results.iter().any(|r| r.id == id && r.held.is_some())) {
            self.analyses.change = None;
        }
        self.analyses.change_rev = self.analyses.change_rev.wrapping_add(1);
        if self.color_mode() == crate::color::Mode::Change && !self.mode_available(crate::color::Mode::Change) {
            self.pick_mode();
            self.touch("look");
        }
    }

    /// The change detection shown: the chosen one, else the newest held.
    pub(crate) fn change_shown(&self) -> Option<(u32, &super::session::ChangeHeld)> {
        let results = &self.analyses.results;
        let chosen = self.analyses.change.and_then(|id| results.iter().find(|r| r.id == id));
        let r = chosen.filter(|r| r.held.is_some()).or_else(|| results.iter().rev().find(|r| r.held.is_some()))?;
        Some((r.id, r.held.as_deref()?))
    }

    /// The colours of a part's points under the Change mode: the earlier
    /// scan's points red where removed, the later's green where added, grey
    /// where unchanged, darker grey where the other scan has no points.
    pub(crate) fn change_rgba(&self, key: u32) -> Option<Vec<[u8; 4]>> {
        const SAME: [u8; 4] = [176, 178, 184, 255];
        const AWAY: [u8; 4] = [84, 86, 94, 255];
        let (_, held) = self.change_shown()?;
        let (scene, _) = crate::session::split_key(key);
        let (other, changed) = if scene == held.a {
            (&held.later, [222u8, 66, 58, 255])
        } else if scene == held.b {
            (&held.earlier, [64, 186, 96, 255])
        } else {
            return None;
        };
        let origin = self.scene(scene)?.tree.origin;
        let node = self.node(key)?;
        Some(
            node.points
                .pos
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let w = [0, 1, 2].map(|k| origin[k] + f64::from(p[k]));
                    if matches!(node.points.class.get(i), Some(7 | 18)) {
                        AWAY
                    } else if other.holds(w) {
                        SAME
                    } else if other.covers(w) {
                        changed
                    } else {
                        AWAY
                    }
                })
                .collect(),
        )
    }
}

impl Session {
    /// The project as one printable HTML page: its date (given by the page),
    /// the view's picture (a PNG as base64, else none), the clouds, and every
    /// result with its message, tables and charts. All text is escaped; the
    /// page has no scripts and reads nothing from outside.
    pub fn report_html(&self, date: &str, picture: Option<&str>) -> String {
        use super::track::{chart_svg, escape, png_data_url};
        let mut out = String::from("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Alidian report</title><style>body{font:14px/1.45 system-ui,sans-serif;color:#111;margin:32px;max-width:960px}h1{font-size:22px;margin:0}h2{font-size:17px;margin:28px 0 8px}h3{font-size:15px;margin:20px 0 4px}.date{color:#555}table{border-collapse:collapse;margin:6px 0 12px}th,td{border:1px solid #ccc;padding:3px 8px;text-align:left;font-size:13px}caption{text-align:left;font-weight:600;padding:4px 0}img{max-width:100%;border:1px solid #ccc}section{break-inside:avoid}@media print{body{margin:12mm}}</style></head><body>");
        out.push_str(&format!("<h1>Alidian report</h1><p class=\"date\">{}</p>", escape(date)));
        match picture {
            Some(p) if png_data_url(p) => out.push_str(&format!("<img src=\"{p}\" alt=\"The view\">")),
            Some(_) => out.push_str("<p>The view's picture could not be included (not a PNG, or larger than 20 MB).</p>"),
            None => {}
        }
        out.push_str("<h2>Clouds</h2><table><tr><th>Cloud</th><th>Points</th><th>East (m)</th><th>North (m)</th><th>Height (m)</th></tr>");
        for (_, s) in self.scenes() {
            let range = |k: usize| format!("{:.2} to {:.2}", s.tree.origin[k] + f64::from(s.tree.min[k]), s.tree.origin[k] + f64::from(s.tree.max[k]));
            out.push_str(&format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>", escape(&s.name), s.tree.total, range(0), range(1), range(2)));
        }
        out.push_str("</table>");
        out.push_str(&format!("<h2>Results</h2><p>{} results; the drawing holds {} objects.</p>", self.analyses.results.len(), self.drawing.objects.iter().count()));
        for r in &self.analyses.results {
            out.push_str(&format!("<section><h3>{} &mdash; {}</h3><p>{}</p>", escape(r.title), escape(&r.cloud), escape(&r.message)));
            // The panel's warnings travel with the figures.
            if r.failed {
                out.push_str("<p><strong>This did not finish: it has no figures.</strong></p>");
            } else if r.stale && r.transform.is_none() {
                out.push_str(&format!("<p><strong>Measured before {} moved: its figures no longer hold.</strong></p>", escape(&r.measured_on())));
            } else if r.stale {
                out.push_str(&format!("<p><strong>Found before {} last moved: it no longer fits.</strong></p>", escape(&r.cloud)));
            }
            for t in &r.tables {
                out.push_str(&format!("<table><caption>{}</caption><tr>", escape(&t.title)));
                for c in &t.columns {
                    out.push_str(&format!("<th>{}</th>", escape(c)));
                }
                out.push_str("</tr>");
                for row in t.rows.iter().take(500) {
                    out.push_str("<tr>");
                    for cell in row {
                        out.push_str(&format!("<td>{}</td>", escape(cell)));
                    }
                    out.push_str("</tr>");
                }
                if t.rows.len() > 500 {
                    out.push_str(&format!("<tr><td colspan=\"{}\">{} more rows are in the result's CSV.</td></tr>", t.columns.len().max(1), t.rows.len() - 500));
                }
                out.push_str("</table>");
            }
            for c in r.charts.iter().take(20) {
                let svg = chart_svg(c);
                if !svg.is_empty() {
                    out.push_str(&format!("<figure><figcaption>{}</figcaption>{svg}</figure>", escape(&c.title)));
                }
            }
            out.push_str("</section>");
        }
        out.push_str(&self.process_html());
        out.push_str("</body></html>");
        out
    }
}
