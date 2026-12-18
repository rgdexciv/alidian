//! Engineering quantities worked out in the engine from kept grids and
//! drawn objects: profiles along lines (with the cloud's points near the
//! line from its worker).

use super::chart::{profile, sections};
use super::volume::{stockpile, volume, Against, Volume};
use super::drainage::{drainage, flood};
use super::slope::{aspect, cut_fill, slope};
use super::{NamedGrid, Table};
use super::Job;
use crate::draw::Shape;
use crate::session::Session;
use serde_json::Value;

impl Session {
    /// The line a tool works along: the one named by its id, else the
    /// selected one.
    pub(crate) fn chosen_line(&self, args: &Value) -> Result<(String, Vec<[f64; 3]>), String> {
        let is_line = |o: &&crate::draw::Object| matches!(o.shape, Shape::Polyline { .. });
        let found = match args.get("line").and_then(Value::as_str) {
            Some(id) => self.drawing.objects.iter().find(|o| o.id.0 == id).filter(is_line),
            None => self.drawing.objects.iter().filter(is_line).find(|o| self.drawing.selected.contains(&o.id)),
        };
        found.map(|o| (o.name.clone(), o.shape.points().to_vec())).ok_or_else(|| "Select a line to work along (draw one with the line tool).".into())
    }

    /// The polygons a tool measures within: the ones named by id, else the selected ones.
    pub(crate) fn chosen_polygons(&self, args: &Value) -> Result<Vec<(String, Vec<[f64; 3]>)>, String> {
        let named: Option<Vec<String>> = args.get("polygons").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect());
        let found: Vec<(String, Vec<[f64; 3]>)> = self
            .drawing
            .objects
            .iter()
            .filter(|o| matches!(o.shape, Shape::Polygon { .. }))
            .filter(|o| match &named {
                Some(ids) => ids.iter().any(|id| *id == o.id.0),
                None => self.drawing.selected.contains(&o.id),
            })
            .map(|o| (o.name.clone(), o.shape.points().to_vec()))
            .collect();
        if found.is_empty() {
            return Err("Select a polygon (or several) to measure within.".into());
        }
        Ok(found)
    }

    /// The cloud a result's grid came from: its place in the list and its name.
    pub(crate) fn grid_source(&self, args: &Value) -> (u32, String) {
        let id = args.get("result").and_then(Value::as_u64).unwrap_or(0);
        self.analyses.results.iter().find(|r| u64::from(r.id) == id).map_or((super::session::NO_SCENE, String::new()), |r| (r.scene, r.cloud.clone()))
    }

    pub(crate) fn engineering_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let number = |key: &str, or: f64| args.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(or);
        let result = match id {
            "analysis.profile" => (|| {
                let grid = self.named_grid(args)?;
                let (name, line) = self.chosen_line(args)?;
                let mut chart = profile(&grid, &line, number("step", grid.cell * 0.5))?;
                chart.title = format!("Profile along {name}");
                // The line's own plan length, known ground or not.
                let length: f64 = line.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
                let (lo, hi) = chart.line.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
                let width = number("width", 1.0).clamp(0.05, 1000.0);
                let (scene, cloud) = self.grid_source(args);
                let gaps = if chart.breaks.is_empty() { String::new() } else { format!(" ({} gaps over unknown ground)", chart.breaks.len()) };
                let message = format!("Profile along {name}: {length:.2} m, heights {lo:.2} to {hi:.2} m{gaps}. From {}.", self.grid_label(args));
                let made = self.engine_result(scene, cloud, Job::Profile { line: line.clone(), width }, message, Vec::new(), Vec::new(), vec![chart]);
                self.profile_dots(scene, made, line, width);
                Ok(())
            })(),
            "analysis.sections" => (|| {
                let grid = self.named_grid(args)?;
                let (name, line) = self.chosen_line(args)?;
                let (every, width) = (number("every", 20.0), number("width", 40.0));
                let found = sections(&grid, &line, every, width, number("step", grid.cell * 0.5))?;
                let rows = found
                    .iter()
                    .map(|(s, c)| {
                        let (lo, hi) = c.line.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
                        let middle = c.line.iter().min_by(|a, b| a[0].abs().total_cmp(&b[0].abs())).map_or(String::new(), |p| format!("{:.3}", p[1]));
                        vec![format!("{s:.2}"), middle, format!("{lo:.3}"), format!("{hi:.3}")]
                    })
                    .collect();
                let table = Table { title: "Sections".into(), columns: vec!["Station (m)".into(), "On the line (m)".into(), "Lowest (m)".into(), "Highest (m)".into()], rows };
                let (scene, cloud) = self.grid_source(args);
                let message = format!("{} sections along {name}, every {every} m and {width} m wide, offsets to the right positive. From {}.", found.len(), self.grid_label(args));
                let charts = found.into_iter().map(|(_, c)| c).collect();
                self.engine_result(scene, cloud, Job::Sections { line, every, width }, message, vec![table], Vec::new(), charts);
                Ok(())
            })(),
            "analysis.volume" | "analysis.stockpiles" => (|| {
                let grid = self.named_grid(args)?;
                let polygons = self.chosen_polygons(args)?;
                let piles = id == "analysis.stockpiles";
                let level = args.get("level").and_then(Value::as_f64).filter(|v| v.is_finite());
                let other = match (piles, level, args.get("against")) {
                    (false, None, Some(a)) => Some(self.named_grid(a)?),
                    (false, None, None) => return Err("Give a level, or another surface to measure against.".into()),
                    _ => None,
                };
                let mut rows = Vec::new();
                let mut total = Volume::default();
                for (name, points) in &polygons {
                    let v = if piles {
                        stockpile(&grid, points)
                    } else {
                        match (&other, level) {
                            (Some(o), _) => volume(&grid, points, Against::Surface(o)),
                            (None, Some(z)) => volume(&grid, points, Against::Level(z)),
                            (None, None) => Err("Give a level.".into()),
                        }
                    }
                    .map_err(|e| format!("{name}: {e}"))?;
                    for (t, x) in [(&mut total.cut, v.cut), (&mut total.fill, v.fill), (&mut total.cut_area, v.cut_area), (&mut total.fill_area, v.fill_area), (&mut total.area, v.area), (&mut total.unknown_area, v.unknown_area), (&mut total.off_area, v.off_area)] {
                        *t += x;
                    }
                    rows.push(row_of(name, &v));
                }
                total.net = total.cut - total.fill;
                if polygons.len() > 1 {
                    rows.push(row_of("Total", &total));
                }
                let columns = ["Polygon", "Cut (m³)", "Fill (m³)", "Net (m³)", "Cut area (m²)", "Fill area (m²)", "Area (m²)", "Unknown (m²)", "Off the grid (m²)"].map(String::from).to_vec();
                let against = match (piles, level) {
                    (true, _) => "above bases fitted to their edges".to_string(),
                    (false, Some(z)) => format!("against the level {z} m"),
                    _ => format!("against {}", args.get("against").map_or_else(|| "the other surface".to_string(), |a| self.grid_label(a))),
                };
                let unknown = if total.unknown_area > 0.0 { format!("; {:.1} m² unknown, not counted", total.unknown_area) } else { String::new() };
                let off = if total.off_area > 0.0 { format!("; {:.1} m² off the grid, not counted", total.off_area) } else { String::new() };
                let message = format!("{} over {} polygon{} {against}: cut {:.2} m³, fill {:.2} m³, net {:.2} m³{unknown}{off}. From {}.", if piles { "Stockpiles" } else { "Volume" }, polygons.len(), if polygons.len() == 1 { "" } else { "s" }, total.cut, total.fill, total.net, self.grid_label(args));
                let (scene, cloud) = self.grid_source(args);
                let job = if piles { Job::Stockpiles } else { Job::Volume { level } };
                self.engine_result(scene, cloud, job, message, vec![Table { title: if piles { "Stockpiles".into() } else { "Volume".into() }, columns, rows }], Vec::new(), Vec::new());
                Ok(())
            })(),
            "analysis.cutfill" => (|| {
                let a = self.named_grid(args.get("a").ok_or("This needs the first surface, \"a\".")?)?;
                let b = self.named_grid(args.get("b").ok_or("This needs the second surface, \"b\".")?)?;
                let d = cut_fill(&a, &b)?;
                let area = d.cell * d.cell;
                let (mut cut, mut fill, mut cut_area, mut fill_area, mut unknown) = (0.0, 0.0, 0.0, 0.0, 0usize);
                for v in &d.values {
                    match f64::from(*v) {
                        x if x.is_nan() => unknown += 1,
                        x if x > 0.0 => {
                            cut += x * area;
                            cut_area += area;
                        }
                        x if x < 0.0 => {
                            fill -= x * area;
                            fill_area += area;
                        }
                        _ => {}
                    }
                }
                let table = Table { title: "Cut/fill".into(), columns: vec!["Measure".into(), "Value".into()], rows: vec![vec!["Cut".into(), format!("{cut:.3} m³")], vec!["Fill".into(), format!("{fill:.3} m³")], vec!["Net".into(), format!("{:.3} m³", cut - fill)], vec!["Cut area".into(), format!("{cut_area:.2} m²")], vec!["Fill area".into(), format!("{fill_area:.2} m²")], vec!["Unknown cells".into(), unknown.to_string()]] };
                let (scene, cloud) = self.grid_source(args.get("a").unwrap_or(&Value::Null));
                let (a_args, b_args) = (args.get("a").cloned().unwrap_or(Value::Null), args.get("b").cloned().unwrap_or(Value::Null));
                let message = format!("{} stands above {} by {cut:.2} m³ (cut) and below it by {fill:.2} m³ (fill); net {:.2} m³.", self.grid_label(&a_args), self.grid_label(&b_args), cut - fill);
                let made = self.engine_result(scene, cloud, Job::CutFill, message, vec![table], vec![NamedGrid { name: "Cut/fill".into(), grid: d }], Vec::new());
                self.result_source(made, &a_args);
                Ok(())
            })(),
            "analysis.slope" => (|| {
                let grid = self.named_grid(args)?;
                let (s, a) = (slope(&grid), aspect(&grid));
                let st = s.stats();
                let steep = s.values.iter().filter(|v| !v.is_nan() && **v > 30.0).count();
                let share = if st.cells > 0 { 100.0 * steep as f64 / st.cells as f64 } else { 0.0 };
                let table = Table { title: "Slope".into(), columns: vec!["Measure".into(), "Value".into()], rows: vec![vec!["Mean slope".into(), format!("{:.2}°", st.mean)], vec!["Steepest".into(), format!("{:.2}°", st.max)], vec!["Steeper than 30°".into(), format!("{share:.1}%")]] };
                let (scene, cloud) = self.grid_source(args);
                let message = format!("Slope: mean {:.1}°, steepest {:.1}°; {share:.1}% steeper than 30°. Aspect: the way the ground faces. From {}.", st.mean, st.max, self.grid_label(args));
                let made = self.engine_result(scene, cloud, Job::Slope, message, vec![table], vec![NamedGrid { name: "Slope".into(), grid: s }, NamedGrid { name: "Aspect".into(), grid: a }], Vec::new());
                self.result_source(made, args);
                Ok(())
            })(),
            "analysis.drainage" => (|| {
                let grid = self.named_grid(args)?;
                let threshold = number("threshold", 500.0).clamp(2.0, 1e9) as usize;
                let d = drainage(&grid, threshold)?;
                let made = self.stream_lines(d.streams)?;
                let largest = d.outlets.iter().map(|(c, r)| d.accumulation.get(*c, *r).map_or(0.0, f64::from)).fold(0.0, f64::max) * grid.cell * grid.cell;
                let table = Table { title: "Drainage".into(), columns: vec!["Measure".into(), "Value".into()], rows: vec![vec!["Streams".into(), made.to_string()], vec!["Outlets".into(), d.outlets.len().to_string()], vec!["Largest catchment".into(), format!("{largest:.0} m²")]] };
                let (scene, cloud) = self.grid_source(args);
                let message = format!("{made} streams where water from {threshold} cells or more gathers; the largest catchment is {largest:.0} m². From {}.", self.grid_label(args));
                let result = self.engine_result(scene, cloud, Job::Drainage { threshold }, message, vec![table], vec![NamedGrid { name: "Flow".into(), grid: d.accumulation }], Vec::new());
                self.result_source(result, args);
                Ok(())
            })(),
            "analysis.flood" => (|| {
                let grid = self.named_grid(args)?;
                let level = args.get("level").and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or("Give the water level.")?;
                // From a place: the last Point mark.
                let from = match args.get("from").and_then(Value::as_str) {
                    Some("mark") => Some(self.measures.iter().rev().find(|m| m.kind == crate::measure::Kind::Point).and_then(|m| m.points.first()).map(|p| [p[0], p[1]]).ok_or("Mark the place with the Point tool first.")?),
                    _ => None,
                };
                let f = flood(&grid, level, from)?;
                let st = grid.stats();
                let words = if f.area == 0.0 {
                    format!("The water level {level} m is below all the ground: nothing floods.")
                } else if f.depth.stats().cells == st.cells && from.is_none() {
                    format!("The water level {level} m is above all the ground: the whole grid floods, {:.1} m² holding {:.2} m³.", f.area, f.volume)
                } else {
                    format!("Water to {level} m covers {:.1} m² and holds {:.2} m³{}.", f.area, f.volume, if from.is_some() { " where it reaches from the mark" } else { "" })
                };
                let table = Table { title: "Flood".into(), columns: vec!["Measure".into(), "Value".into()], rows: vec![vec!["Level".into(), format!("{level} m")], vec!["Area".into(), format!("{:.2} m²", f.area)], vec!["Volume".into(), format!("{:.3} m³", f.volume)]] };
                let (scene, cloud) = self.grid_source(args);
                let grids = if f.area > 0.0 { vec![NamedGrid { name: "Flood depth".into(), grid: f.depth }] } else { Vec::new() };
                let words = format!("{words} From {}.", self.grid_label(args));
                let made = self.engine_result(scene, cloud, Job::Flood { level }, words, vec![table], grids, Vec::new());
                self.result_source(made, args);
                Ok(())
            })(),
            _ => return None,
        };
        Some(result)
    }
}

/// A table row of a volume.
fn row_of(name: &str, v: &Volume) -> Vec<String> {
    vec![name.to_string(), format!("{:.3}", v.cut), format!("{:.3}", v.fill), format!("{:.3}", v.net), format!("{:.2}", v.cut_area), format!("{:.2}", v.fill_area), format!("{:.2}", v.area), format!("{:.2}", v.unknown_area), format!("{:.2}", v.off_area)]
}
