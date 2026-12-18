//! Time and metrics: the open task gains the time someone works with it
//! open (input in the last two minutes); each task's objects, objects per
//! hour, edits, findings, rejects and reworks, as a panel and as CSV; and
//! the newest lines of the permanent log for the History panel.

use super::{task_metrics, TaskMetrics};
use crate::panel::{action, group, heading, text, Widget};
use crate::session::Session;
use serde_json::Value;

/// Work stops counting this long after the last input, in milliseconds.
const IDLE_MS: f64 = 120_000.0;
/// The log lines the History panel shows.
const LOG_ROWS: usize = 50;

/// A wall-clock time as year, month, day, hour, minute and second, in the
/// page's time zone.
pub(crate) fn civil(ms: u64, zone_minutes: i32) -> (u32, u32, u32, u32, u32, u32) {
    let seconds = (ms / 1000) as i64 + i64::from(zone_minutes) * 60;
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let u = |v: i64| u32::try_from(v.max(0)).unwrap_or(0);
    (u(year), u(month), u(day), u(of_day / 3600), u(of_day / 60 % 60), u(of_day % 60))
}

/// A wall-clock time as "2026-12-14 10:42", in the page's time zone.
pub(crate) fn clock_text(ms: u64, zone_minutes: i32) -> String {
    let minutes = (ms / 60_000) as i64 + i64::from(zone_minutes);
    let (days, of_day) = (minutes.div_euclid(1440), minutes.rem_euclid(1440));
    // Days since 1970 to a calendar date (the proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", of_day / 60, of_day % 60)
}

/// Hours and minutes, "1:05".
fn duration_text(ms: u64) -> String {
    let minutes = ms / 60_000;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// A CSV cell: quoted when it holds a comma, a quote or a line break.
fn cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

impl Session {
    /// The page's time zone, in minutes east of UTC, for times shown in the log.
    pub fn set_time_zone(&mut self, minutes: i32) {
        self.work.zone_minutes = minutes.clamp(-14 * 60, 14 * 60);
    }

    /// Someone did something: a command, a key or the pointer.
    pub(crate) fn someone_works(&mut self) {
        self.work.last_input_ms = self.clock_ms;
    }

    /// Time passed on the session clock: the open task gains it while someone works.
    pub(crate) fn work_tick(&mut self, dt_ms: f32) {
        let dt = f64::from(dt_ms);
        if !(dt > 0.0) || self.clock_ms - self.work.last_input_ms > IDLE_MS {
            return;
        }
        let Some(id) = self.work.open.clone() else {
            return;
        };
        self.work.pending_ms += dt;
        let whole = self.work.pending_ms.floor();
        self.work.pending_ms -= whole;
        let Some(task) = self.work.tasks.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let before = task.active_ms / 60_000;
        task.active_ms = task.active_ms.saturating_add(whole as u64);
        // The panels show minutes: they change when a minute passes.
        if task.active_ms / 60_000 != before {
            self.touch("work");
        }
    }

    /// Every task's metrics, counted in one pass over the objects, the log
    /// and the findings.
    fn all_metrics(&self) -> Vec<TaskMetrics> {
        let tasks = &self.work.tasks;
        let place: std::collections::HashMap<&super::TaskId, usize> = tasks.iter().enumerate().map(|(k, t)| (&t.id, k)).collect();
        let (mut objects, mut edits, mut found) = (vec![0usize; tasks.len()], vec![0usize; tasks.len()], vec![0usize; tasks.len()]);
        let mut owner: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for o in self.drawing.objects.iter() {
            if let Some(&k) = o.task.as_ref().and_then(|t| place.get(t)) {
                objects[k] += 1;
                owner.insert(o.id.0.as_str(), k);
            }
        }
        for e in &self.work.log {
            if let Some(&k) = e.task.as_ref().and_then(|t| place.get(t)) {
                edits[k] += 1;
            }
        }
        for f in self.findings() {
            if let Some(&k) = owner.get(f.object.as_str()) {
                found[k] += 1;
            }
        }
        tasks.iter().enumerate().map(|(k, t)| task_metrics(t, objects[k], edits[k], found[k])).collect()
    }

    /// Every task's metrics and the total, as CSV.
    pub fn metrics_csv(&self) -> String {
        let all = self.all_metrics();
        let mut out = String::from("task,state,assignee,active minutes,objects,objects per hour,edits,findings,rejects,reworks\n");
        let mut total = TaskMetrics::default();
        for (t, m) in self.work.tasks.iter().zip(&all) {
            out.push_str(&format!(
                "{},{},{},{},{},{:.1},{},{},{},{}\n",
                cell(&t.name),
                cell(t.state.title()),
                cell(t.assignee.as_deref().unwrap_or("")),
                m.active_ms / 60_000,
                m.objects,
                m.per_hour,
                m.edits,
                m.findings,
                m.rejects,
                m.reworks
            ));
            total.active_ms = total.active_ms.saturating_add(m.active_ms);
            total.objects += m.objects;
            total.edits += m.edits;
            total.findings += m.findings;
            total.rejects = total.rejects.saturating_add(m.rejects);
            total.reworks = total.reworks.saturating_add(m.reworks);
        }
        let per_hour = if total.active_ms >= 60_000 { total.objects as f64 / (total.active_ms as f64 / 3_600_000.0) } else { 0.0 };
        out.push_str(&format!("Total,,,{},{},{per_hour:.1},{},{},{},{}\n", total.active_ms / 60_000, total.objects, total.edits, total.findings, total.rejects, total.reworks));
        out
    }

    /// The Metrics panel.
    pub(crate) fn metrics_panel(&self) -> Vec<Widget> {
        if self.work.tasks.is_empty() {
            return vec![text("Metrics are kept per task: the Lead splits the scene into tasks in the Tasks panel.", "dim")];
        }
        let all = self.all_metrics();
        let mut out: Vec<Widget> = self
            .work
            .tasks
            .iter()
            .zip(&all)
            .take(500)
            .flat_map(|(t, m)| {
                let rows = vec![
                    ["State".to_string(), t.state.title().to_string()],
                    ["Assigned to".to_string(), t.assignee.clone().unwrap_or_else(|| "nobody".into())],
                    ["Active time".to_string(), duration_text(m.active_ms)],
                    ["Objects".to_string(), m.objects.to_string()],
                    ["Objects an hour".to_string(), format!("{:.1}", m.per_hour)],
                    ["Edits".to_string(), m.edits.to_string()],
                    ["Findings".to_string(), m.findings.to_string()],
                    ["Rejected".to_string(), m.rejects.to_string()],
                    ["Reworked".to_string(), m.reworks.to_string()],
                ];
                // Each task under its own name, shown.
                [heading(&t.name), Widget::Pairs { rows }]
            })
            .collect();
        out.push(action("Metrics as CSV", "metrics-csv", Value::Null, false));
        out
    }

    /// The newest lines of the permanent log, for the History panel.
    pub(crate) fn log_widgets(&self) -> Vec<Widget> {
        let log = &self.work.log;
        if log.is_empty() {
            return Vec::new();
        }
        let rows: Vec<Widget> = log
            .iter()
            .rev()
            .take(LOG_ROWS)
            .map(|e| {
                let task = e.task.as_ref().and_then(|t| self.task(t)).map_or(String::new(), |t| format!(" · {}", t.name));
                let names: Vec<String> = e.objects.iter().take(3).filter_map(|id| self.drawing.objects.get(id).map(|o| o.name.clone())).collect();
                let on = if names.is_empty() { String::new() } else { format!(" · {}", names.join(", ")) };
                text(format!("{} · {} ({}){task} · {}{on}", clock_text(e.at, self.work.zone_minutes), e.who, e.role.title(), e.what), "dim")
            })
            .collect();
        let n = log.len();
        vec![group(if n == 1 { "Log (1 line)".to_string() } else { format!("Log ({n} lines, newest first)") }, rows)]
    }
}

#[cfg(test)]
mod tests {
    use super::clock_text;

    #[test]
    fn clock_text_reads_the_calendar() {
        assert_eq!(clock_text(0, 0), "1970-01-01 00:00");
        assert_eq!(clock_text(1_765_000_000_000, 0), "2025-12-06 05:46");
        assert_eq!(clock_text(1_765_000_000_000, 9 * 60), "2025-12-06 14:46");
        assert_eq!(clock_text(951_782_400_000, 0), "2000-02-29 00:00");
    }
}
