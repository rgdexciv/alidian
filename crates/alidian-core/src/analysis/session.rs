//! Analyses in the session: a job is queued for the page to hand to the
//! cloud's worker, the outcome comes back as a result, and parts whose
//! points changed are read again.

use super::{Grid, GridStats, Job, NamedGrid, Outcome, Table};
use crate::octree::Octree;
use crate::session::Session;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What an analysis gave, kept for the Results panel.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AnalysisResult {
    pub id: u32,
    pub scene: u32,
    /// The cloud it ran on, by name.
    pub cloud: String,
    pub job: Job,
    pub title: &'static str,
    pub message: String,
    pub failed: bool,
    pub updated: u64,
    pub undo: Option<u32>,
    pub tables: Vec<Table>,
    pub transform: Option<[f64; 16]>,
    /// Its move was applied to the cloud.
    pub applied: bool,
    /// Its move was found before the cloud last moved, so it no longer fits.
    pub stale: bool,
    /// How many points its cloud had: a cloud of the same name and size is its cloud.
    pub points: u64,
    /// Grids it made.
    pub grids: Vec<KeptGrid>,
    /// Charts it made.
    pub charts: Vec<super::chart::Chart>,
    /// What a deviation was measured from.
    pub reference: Option<super::inspect::Reference>,
    /// The surface of heights its grids were worked out from, which they are drawn on.
    pub source: Option<(u32, usize)>,
    /// A change detection's two occupancies, held while the project is open to colour points.
    #[serde(skip)]
    pub held: Option<Box<ChangeHeld>>,
    /// The other cloud a result was made from (a change detection's earlier
    /// scan): the result no longer holds when that cloud moves.
    #[serde(skip)]
    pub(crate) also: Option<u32>,
}

impl AnalysisResult {
    /// The cloud whose move leaves its figures behind: either scan of a
    /// change detection, else its own cloud.
    pub(crate) fn measured_on(&self) -> String {
        match &self.job {
            Job::ChangeDetect { earlier, later, .. } => format!("{earlier} or {later}"),
            _ => self.cloud.clone(),
        }
    }
}

/// The two scans of a change detection and their occupancies.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeHeld {
    pub a: u32,
    pub earlier: super::track::Occupancy,
    pub b: u32,
    pub later: super::track::Occupancy,
}

/// A result's grid: its cells, or only its size when it was too large to
/// keep in the project file and has not been made again yet.
#[derive(Clone, Debug, PartialEq)]
pub struct KeptGrid {
    pub name: String,
    pub cols: usize,
    pub rows: usize,
    pub cell: f64,
    pub grid: Option<Grid>,
    /// What it holds, worked out once.
    pub stats: GridStats,
}

impl KeptGrid {
    fn of(g: NamedGrid) -> KeptGrid {
        let stats = g.grid.stats();
        KeptGrid { name: g.name, cols: g.grid.cols, rows: g.grid.rows, cell: g.grid.cell, grid: Some(g.grid), stats }
    }
}

/// The topic names a grid and says what it holds; its cells stay in the engine.
impl Serialize for KeptGrid {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let stats = self.grid.as_ref().map(|_| self.stats);
        let mut st = s.serialize_struct("KeptGrid", 7)?;
        st.serialize_field("name", &self.name)?;
        st.serialize_field("cols", &self.cols)?;
        st.serialize_field("rows", &self.rows)?;
        st.serialize_field("cell", &self.cell)?;
        st.serialize_field("held", &self.grid.is_some())?;
        st.serialize_field("min", &stats.filter(|s| s.cells > 0).map(|s| s.min))?;
        st.serialize_field("max", &stats.filter(|s| s.cells > 0).map(|s| s.max))?;
        st.end()
    }
}

/// Grids with more cells than this keep only their job in the project file.
const KEEP_CELLS: usize = 1_000_000;
/// A result whose cloud is not open.
pub(crate) const NO_SCENE: u32 = u32::MAX;

#[derive(serde::Deserialize)]
struct SavedGrid {
    name: String,
    cols: usize,
    rows: usize,
    cell: f64,
    #[serde(default)]
    grid: Option<Grid>,
}

#[derive(serde::Deserialize)]
struct SavedResult {
    id: u32,
    cloud: String,
    job: Job,
    #[serde(default)]
    message: String,
    #[serde(default)]
    failed: bool,
    #[serde(default)]
    updated: u64,
    #[serde(default)]
    tables: Vec<Table>,
    #[serde(default)]
    transform: Option<[f64; 16]>,
    #[serde(default)]
    applied: bool,
    #[serde(default)]
    stale: bool,
    #[serde(default)]
    points: u64,
    #[serde(default)]
    grids: Vec<SavedGrid>,
    #[serde(default)]
    charts: Vec<super::chart::Chart>,
    #[serde(default)]
    reference: Option<super::inspect::Reference>,
    #[serde(default)]
    source: Option<(u32, usize)>,
}

/// Results read from a project file, checked; their clouds are found again by name.
pub(crate) fn parse_results(v: Option<Value>) -> Result<Vec<AnalysisResult>, String> {
    let Some(v) = v else {
        return Ok(Vec::new());
    };
    let saved: Vec<SavedResult> = serde_json::from_value(v).map_err(|e| format!("The project's results could not be read: {e}"))?;
    Ok(saved
        .into_iter()
        .take(200)
        .map(|r| {
            let grids = r
                .grids
                .into_iter()
                .take(16)
                .map(|g| match g.grid {
                    Some(grid) => KeptGrid::of(NamedGrid { name: g.name, grid }),
                    None => KeptGrid { name: g.name, cols: g.cols, rows: g.rows, cell: g.cell, grid: None, stats: GridStats::default() },
                })
                .collect();
            let title = r.job.title();
            AnalysisResult { id: r.id, scene: NO_SCENE, cloud: r.cloud, job: r.job.light(), reference: r.reference, title, message: r.message, failed: r.failed, updated: r.updated, undo: None, tables: r.tables, transform: r.transform, applied: r.applied, stale: r.stale, points: r.points, grids, charts: r.charts.into_iter().take(super::chart::MOST_CHARTS).map(super::chart::Chart::tidy).collect(), source: r.source, held: None, also: None }
        })
        .collect())
}

/// What follows when an analysis comes back.
#[derive(Clone, Debug)]
pub(crate) enum Follow {
    /// A sample for a registration: register `moving` onto it next.
    Register { moving: u32, voxel: f64 },
    /// A registration onto the cloud named.
    Onto { fixed: String },
    /// A move applying a result's.
    Apply { result: u32 },
    /// A cloud converted to the project's coordinate system.
    Convert,
    /// Putting back what a result changed.
    Undo { result: u32 },
    /// Making a result's grids again, which were too large to keep.
    Refill { result: u32 },
    /// The cloud's points near a profile's line, for its chart.
    Dots { result: u32 },
    /// Change detection, step one: the earlier scan's occupancy came back.
    ChangeA { a: u32, b: u32, tolerance: f64, stamps: [u64; 2] },
    /// Step two: the later scan against it (its additions, and its occupancy).
    ChangeB { a: u32, b: u32, tolerance: f64, stamps: [u64; 2], earlier: Box<super::track::Occupancy> },
    /// A query: its answer is kept for the agent that asked.
    Query,
    /// Painting what is inside a place: the label (none clears) and the command's arguments.
    Paint { label: Option<String>, args: Value },
    /// Step three: the earlier scan against the later's (its removals).
    ChangeC { a: u32, b: u32, tolerance: f64, stamps: [u64; 2], earlier: Box<super::track::Occupancy>, later: Box<super::track::Occupancy>, added: Box<(Vec<super::inspect::FoundBox>, [u64; 4])> },
}

/// The analyses waiting, running and done.
#[derive(Clone, Debug, Default)]
pub struct Analyses {
    next: u32,
    /// Waiting for the page: job number, scene, the job as JSON.
    queue: Vec<(u32, u32, String)>,
    /// Handed to a worker: job number to its scene and job.
    pub(crate) running: BTreeMap<u32, (u32, Job)>,
    /// How far each running analysis has come, 0 to 1.
    pub(crate) progress: BTreeMap<u32, f32>,
    pub(crate) follow: BTreeMap<u32, Follow>,
    pub results: Vec<AnalysisResult>,
    /// The last result's number: numbers are never used twice, even after a removal.
    pub(crate) last_result: u32,
    /// Results whose grids could not be made again this visit: not tried again.
    refill_failed: std::collections::BTreeSet<u32>,
    /// The grid shown in the view as a surface: its result and its place in it.
    shown: Option<(u32, usize)>,
    /// Counts changes to what the surface shows.
    surface_rev: u32,
    /// The deviation the Deviation colour mode shows, and a count of its changes.
    pub(crate) deviation: Option<u32>,
    pub(crate) deviation_rev: u32,
    /// The change detection the Change colour mode shows, and a count of its changes.
    pub(crate) change: Option<u32>,
    pub(crate) change_rev: u32,
    /// The newest queries' answers, by query number.
    pub(crate) answers: std::collections::VecDeque<(u32, Result<Value, String>)>,
}

impl Analyses {
    pub(crate) fn next_result_id(&mut self) -> u32 {
        self.last_result = self.last_result.wrapping_add(1).max(1);
        self.last_result
    }

    /// The title of the analysis running on a cloud, if one is.
    pub(crate) fn running_on(&self, scene: u32) -> Option<&'static str> {
        self.running.values().find(|(s, _)| *s == scene).map(|(_, job)| job.title())
    }

    /// The grid shown in the view: its result and its place in it.
    pub(crate) fn shown(&self) -> Option<(u32, usize)> {
        self.shown
    }

    /// Each running analysis: its cloud, title and how far it has come.
    pub(crate) fn running_list(&self) -> Vec<(u32, &'static str, f32)> {
        self.running.iter().map(|(n, (scene, job))| (*scene, job.title(), self.progress.get(n).copied().unwrap_or(0.0))).collect()
    }
}

impl Session {
    /// The cloud an analysis runs on: the one named, else the first cloud open
    /// that is not a recording's frame.
    /// Keep a result made in the engine (not by a worker); its number.
    pub(crate) fn engine_result(&mut self, scene: u32, cloud: String, job: Job, message: String, tables: Vec<Table>, grids: Vec<NamedGrid>, charts: Vec<super::chart::Chart>) -> u32 {
        let id = self.analyses.next_result_id();
        let title = job.title();
        let points = self.scene(scene).map_or(0, |s| s.tree.total);
        self.analyses.results.push(AnalysisResult { id, scene, cloud, job, title, points, message: message.clone(), failed: false, updated: 0, undo: None, tables, transform: None, applied: false, stale: false, grids: grids.into_iter().map(KeptGrid::of).collect(), charts: charts.into_iter().take(super::chart::MOST_CHARTS).collect(), reference: None, source: None, held: None, also: None });
        self.say(&message);
        self.touch_all(&["analysis", "status"]);
        id
    }

    /// Ask the worker of a result's cloud for the points near a profile's line.
    pub(crate) fn profile_dots(&mut self, scene: u32, result: u32, line: Vec<[f64; 3]>, width: f64) {
        if self.scene(scene).is_none() {
            return;
        }
        if let Ok(number) = self.analysis_queue(scene, Job::Profile { line, width }) {
            self.analyses.follow.insert(number, Follow::Dots { result });
        }
    }

    pub(crate) fn analysis_scene(&self, args: &Value) -> Result<u32, String> {
        if let Some(scene) = args.get("scene").and_then(Value::as_u64) {
            let scene = u32::try_from(scene).map_err(|_| "There is no such cloud.".to_string())?;
            return self.scene(scene).map(|_| scene).ok_or_else(|| "There is no such cloud.".into());
        }
        let frames: Vec<u32> = self.recording.as_ref().map(|r| r.open.values().copied().collect()).unwrap_or_default();
        self.scenes().map(|(id, _)| id).find(|id| !frames.contains(id)).ok_or_else(|| "Open a cloud to analyse: a file, not a recording's frames.".into())
    }

    /// A cloud named by a number in `args`, open and not a recording's frame.
    fn analysis_cloud(&self, args: &Value, key: &str) -> Result<u32, String> {
        let scene = args.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or_else(|| format!("This needs the \"{key}\" cloud."))?;
        self.scene(scene).ok_or("There is no such cloud.")?;
        if self.recording.as_ref().is_some_and(|r| r.open.values().any(|id| *id == scene)) {
            return Err("A recording's frame is not analysed: open the file itself.".into());
        }
        Ok(scene)
    }

    /// Hand a job to a cloud's worker; one at a time per cloud.
    pub(crate) fn analysis_queue(&mut self, scene: u32, job: Job) -> Result<u32, String> {
        if let Some((_, (_, busy))) = self.analyses.running.iter().find(|(_, (s, _))| *s == scene) {
            let name = self.scene(scene).map(|s| s.name.clone()).unwrap_or_default();
            return Err(format!("{name} is busy with {}: wait for it to finish.", busy.title()));
        }
        let spec = serde_json::to_string(&job).map_err(|e| e.to_string())?;
        let a = &mut self.analyses;
        a.next = a.next.wrapping_add(1).max(1);
        let number = a.next;
        a.queue.push((number, scene, spec));
        a.running.insert(number, (scene, job));
        let who = self.process_who();
        self.agents.queued_by.insert(number, who);
        if self.agents.current.is_some() {
            self.show.pending_job = Some(number);
        }
        Ok(number)
    }

    /// Drop those of `jobs` no worker has started; the ones dropped come back.
    pub(crate) fn drop_queued_analyses(&mut self, jobs: &[u32]) -> Vec<u32> {
        let dropped: Vec<u32> = self.analyses.queue.iter().map(|(n, _, _)| *n).filter(|n| jobs.contains(n)).collect();
        if dropped.is_empty() {
            return dropped;
        }
        self.analyses.queue.retain(|(n, _, _)| !dropped.contains(n));
        for n in &dropped {
            self.analyses.running.remove(n);
            self.analyses.progress.remove(n);
        }
        self.touch_all(&["analysis"]);
        dropped
    }

    /// Ask a cloud a question: queued for its worker; the number comes back.
    pub(crate) fn query_ask(&mut self, args: &Value) -> Result<u32, String> {
        let given = args.get("ask").cloned().ok_or("This needs the \"ask\": a question such as {\"query\": \"classes\"}.")?;
        let ask: super::query::Ask = serde_json::from_value(given).map_err(|e| format!("The question could not be read: {e}."))?;
        super::query::check(&ask)?;
        let scene = self.analysis_scene(args)?;
        let n = self.analysis_queue(scene, Job::Query { ask })?;
        self.analyses.follow.insert(n, Follow::Query);
        Ok(n)
    }

    /// Paint every point of a cloud inside a place: refused before any work
    /// when the label, the place or the classes are wrong; the job's number
    /// comes back.
    pub(crate) fn seg_paint(&mut self, args: &Value) -> Result<u32, String> {
        let label = match args.get("label") {
            None => return Err("This needs \"label\": a points label's id or name, or null to clear what is painted.".into()),
            Some(Value::Null) => None,
            Some(v) => {
                let wanted = v.as_str().map(str::trim).unwrap_or("");
                let classes = &self.labels.taxonomy.classes;
                let c = classes.iter().find(|c| c.id == wanted).or_else(|| classes.iter().find(|c| c.name.eq_ignore_ascii_case(wanted))).ok_or_else(|| format!("There is no label \"{wanted}\": the labels topic lists them."))?;
                if c.geometry != crate::annotate::Geometry::Points {
                    return Err(format!("{} is not a points label; painting takes a points label, such as Ground or Building.", c.name));
                }
                Some(c.id.clone())
            }
        };
        fn get<T: serde::de::DeserializeOwned>(args: &Value, k: &str) -> Result<Option<T>, String> {
            match args.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => serde_json::from_value(v.clone()).map(Some).map_err(|_| format!("\"{k}\" could not be read.")),
            }
        }
        let ask = super::query::Ask::Region { min: get(args, "min")?, max: get(args, "max")?, polygon: get(args, "polygon")?, z: get(args, "z")? };
        super::query::check(&ask)?;
        let classes = match args.get("classes") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_array().ok_or("\"classes\" is a list of LAS class numbers.")?.iter().map(|c| c.as_u64().and_then(|c| u8::try_from(c).ok())).collect::<Option<Vec<u8>>>().ok_or("A class is a LAS class number from 0 to 255.")?),
        };
        let scene = self.analysis_scene(args)?;
        let n = self.analysis_queue(scene, Job::Inside { ask, classes })?;
        self.analyses.follow.insert(n, Follow::Paint { label, args: args.clone() });
        let name = self.scene(scene).map(|s| s.name.clone()).unwrap_or_default();
        self.say(&format!("Finding the points to paint in {name}."));
        Ok(n)
    }

    /// The points inside came back: painted as one step, logged as the command.
    fn paint_inside_done(&mut self, scene: u32, label: Option<String>, args: &Value, found: Option<Vec<[u32; 2]>>, failure: Option<&str>) {
        let runs = match (failure, found) {
            (Some(why), _) => return self.say(&format!("Painting failed: {why}")),
            (None, found) => found.unwrap_or_default(),
        };
        let Some((scan, total)) = self.scan_key(scene) else {
            return self.say("Painting failed: the cloud was closed.");
        };
        let indices: Vec<u32> = runs.iter().flat_map(|[first, n]| (0..*n).filter_map(move |k| first.checked_add(k))).filter(|i| (*i as usize) < total).collect();
        let found = indices.len();
        let class = label.as_deref().and_then(|id| self.labels.taxonomy.find(id)).map(|c| c.name.clone());
        let code = match &label {
            Some(id) => match self.drawing.objects.painted.code_of(id) {
                Some(code) => code,
                None => return self.say("Only 255 labels can be painted in one project."),
            },
            None => 0,
        };
        let step = class.as_ref().map_or_else(|| "Clear painted points".to_string(), |c| format!("Paint {c}"));
        let changed = match self.step_points(&step, code, vec![(scan, total, indices)]) {
            Ok(n) => n,
            Err(why) => return self.say(&format!("Painting failed: {why}")),
        };
        let points = |n: usize| if n == 1 { "1 point".to_string() } else { format!("{n} points") };
        let said = match (&class, changed) {
            (_, 0) if found == 0 => "No points were inside.".to_string(),
            (None, n) => format!("Cleared {}.", points(n)),
            (Some(name), 0) => format!("Those points are already {name}."),
            (Some(name), n) => format!("Painted {} {name}.", points(n)),
        };
        if changed > 0 && class.is_some() && self.color_mode() != crate::color::Mode::Label && self.mode_available(crate::color::Mode::Label) {
            self.set_mode(crate::color::Mode::Label);
        }
        self.say(&said);
        self.note_step("seg.paint", args, &said);
        self.touch_all(&["draw", "labels"]);
    }

    /// Where a query stands: running (how far), answered, or failed.
    pub(crate) fn query_state(&self, n: u32) -> Result<Value, String> {
        if let Some((_, answer)) = self.analyses.answers.iter().find(|(k, _)| *k == n) {
            return Ok(match answer {
                Ok(answer) => json!({ "done": true, "answer": answer }),
                Err(why) => json!({ "done": true, "error": why }),
            });
        }
        if self.analyses.running.contains_key(&n) {
            return Ok(json!({ "done": false, "progress": self.analyses.progress.get(&n).copied().unwrap_or(0.0) }));
        }
        Err(format!("There is no query {n}: answers are kept for the newest {} queries.", super::query::KEPT_ANSWERS))
    }

    pub(crate) fn analysis_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let name_of = |s: &Session, scene: u32| s.scene(scene).map(|c| c.name.clone()).unwrap_or_default();
        let result = match id {
            "analysis.run" => (|| {
                let job: Job = args.get("job").cloned().map(serde_json::from_value).transpose().map_err(|_| "There is no such analysis.".to_string())?.ok_or("This needs the \"job\" to run.")?;
                if matches!(job, Job::Move { .. } | Job::Convert { .. } | Job::Register { .. } | Job::Sample { .. } | Job::Undo { .. } | Job::Georef { .. } | Job::Colour { .. } | Job::Occupancy { .. } | Job::Compare { .. } | Job::ChangeDetect { .. }) {
                    return Err(format!("{} is run from its own tool.", job.title()));
                }
                let scene = self.analysis_scene(args)?;
                let title = job.title();
                self.analysis_queue(scene, job)?;
                self.say(&format!("{title} on {}: working.", name_of(self, scene)));
                Ok(())
            })(),
            "analysis.register" => (|| {
                let moving = self.analysis_cloud(args, "moving")?;
                let fixed = self.analysis_cloud(args, "fixed")?;
                if moving == fixed {
                    return Err("Registration moves one cloud onto another: pick two different clouds.".into());
                }
                if let Some((_, (_, busy))) = self.analyses.running.iter().find(|(_, (s, _))| *s == moving) {
                    return Err(format!("{} is busy with {}: wait for it to finish.", name_of(self, moving), busy.title()));
                }
                let voxel = args.get("voxel").and_then(Value::as_f64).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.5).clamp(0.01, 100.0);
                let number = self.analysis_queue(fixed, Job::Sample { voxel, most: super::register::MOST_SAMPLE })?;
                self.analyses.follow.insert(number, Follow::Register { moving, voxel });
                self.say(&format!("Registering {} onto {}: sampling {}.", name_of(self, moving), name_of(self, fixed), name_of(self, fixed)));
                Ok(())
            })(),
            "analysis.dtm" => (|| {
                let scene = self.analysis_scene(args)?;
                let number = |key: &str, or: f64| args.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(or);
                // Lines drawn with the Breakline label are burned in.
                let breaklines: Vec<Vec<[f64; 3]>> = self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some(super::terrain::BREAKLINE)).filter_map(|o| match &o.shape { crate::draw::Shape::Polyline { points } => Some(points.clone()), _ => None }).collect();
                let lines = breaklines.len();
                self.analysis_queue(scene, Job::Dtm { cell: number("cell", 1.0), fill: number("fill", 10.0), breaklines })?;
                let with = if lines == 0 { String::new() } else { format!(" with {lines} breakline{}", if lines == 1 { "" } else { "s" }) };
                self.say(&format!("DTM of {}{with}: working.", name_of(self, scene)));
                Ok(())
            })(),
            "analysis.colour" => (|| {
                let files: Vec<(String, Option<String>)> = args
                    .get("files")
                    .and_then(Value::as_array)
                    .ok_or("Pick the orthophoto with its world file.")?
                    .iter()
                    .take(64)
                    .filter_map(|f| Some((f.get("name")?.as_str()?.to_string(), f.get("text").and_then(Value::as_str).map(str::to_string))))
                    .collect();
                let (world, image) = super::colour::orthophoto(&files)?;
                // The cloud named, else the one the Survey panel works on.
                let scene = match args.get("scene") {
                    Some(_) => self.analysis_scene(args)?,
                    None => self.survey_cloud().map(|(id, _)| id).map_or_else(|| self.analysis_scene(args), Ok)?,
                };
                self.analysis_queue(scene, Job::Colour { world, image: image.clone() })?;
                self.say(&format!("Colouring {} from {image}: working.", name_of(self, scene)));
                Ok(())
            })(),
            "analysis.undo" => (|| {
                let id = args.get("result").and_then(Value::as_u64).ok_or("This needs the \"result\" to undo.")?;
                let found = self.analyses.results.iter().find(|r| u64::from(r.id) == id).cloned().ok_or("There is no such result.")?;
                let kept = found.undo.ok_or("That result has nothing to undo.")?;
                if self.scene(found.scene).is_none() {
                    return Err(format!("{} is no longer open.", found.cloud));
                }
                // Changes are put back newest first: an older one would bring back what a newer one changed.
                if let Some(newer) = self.analyses.results.iter().filter(|r| r.scene == found.scene && r.undo.is_some() && r.id > found.id).max_by_key(|r| r.id) {
                    return Err(format!("Undo the newer change on {} first: {}.", found.cloud, newer.title));
                }
                let number = self.analysis_queue(found.scene, Job::Undo { id: kept })?;
                self.analyses.follow.insert(number, Follow::Undo { result: found.id });
                self.say(&format!("Undoing {} on {}.", found.title, found.cloud));
                Ok(())
            })(),
            "analysis.remove" => (|| {
                let id = args.get("result").and_then(Value::as_u64).ok_or("This needs the \"result\" to remove.")?;
                let at = self.analyses.results.iter().position(|r| u64::from(r.id) == id).ok_or("There is no such result.")?;
                let removed = self.analyses.results.remove(at);
                // The surface shown goes with its result, or with the DTM it lies on.
                let keep = self.analyses.shown.filter(|(r, k)| *r != removed.id && self.surface_of(*r, *k).is_ok());
                self.surface_show(keep);
                self.deviation_check();
                self.change_check();
                Ok(())
            })(),
            "analysis.show" => (|| {
                let id = args.get("result").and_then(Value::as_u64).ok_or("This needs the \"result\" to show.")?;
                let k = args.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize;
                let r = self.analyses.results.iter().find(|r| u64::from(r.id) == id).ok_or("There is no such result.")?;
                let g = r.grids.get(k).ok_or("That result has no such grid.")?;
                if g.grid.is_none() {
                    return Err(format!("{} is made again when {} opens; it can be shown then.", g.name, r.cloud));
                }
                let shown = (r.id, k);
                self.surface_of(shown.0, shown.1)?;
                self.surface_show(Some(shown));
                Ok(())
            })(),
            "analysis.hide" => {
                self.surface_show(None);
                Ok(())
            }
            "analysis.apply" => (|| {
                let id = args.get("result").and_then(Value::as_u64).ok_or("This needs the \"result\" to apply.")?;
                let found = self.analyses.results.iter().find(|r| u64::from(r.id) == id).cloned().ok_or("There is no such result.")?;
                let transform = found.transform.filter(|_| !found.failed).ok_or("That result has no move to apply.")?;
                if found.applied {
                    return Err("That move was applied already.".into());
                }
                if found.stale {
                    return Err(format!("{} moved since this was found: register or georeference it again.", found.cloud));
                }
                if self.scene(found.scene).is_none() {
                    return Err(format!("{} is no longer open.", found.cloud));
                }
                super::register::check_move(&transform)?;
                let number = self.analysis_queue(found.scene, Job::Move { transform })?;
                self.analyses.follow.insert(number, Follow::Apply { result: found.id });
                self.say(&format!("Moving {}: building its index again.", found.cloud));
                Ok(())
            })(),
            _ => return None,
        };
        if result.is_ok() {
            self.touch("analysis");
        }
        Some(result)
    }

    /// The image the page hands the worker with a job (an orthophoto's), by name.
    pub fn analysis_image(&self, job: u32) -> Option<String> {
        match self.analyses.running.get(&job) {
            Some((_, Job::Colour { image, .. })) => Some(image.clone()),
            _ => None,
        }
    }

    /// Analyses for the page to hand to the clouds' workers: job number,
    /// scene, the job as JSON. Each is given once.
    pub fn take_analyses(&mut self) -> Vec<(u32, u32, String)> {
        std::mem::take(&mut self.analyses.queue)
    }

    /// An analysis ended: its result is made, and logged as the work of
    /// whoever asked for it.
    fn analysis_result(&mut self, job: u32, outcome: Option<Outcome>, failure: Option<&str>, tree: Option<Octree>) -> Result<(), String> {
        let last = self.analyses.last_result;
        // What changed before this result is not its own.
        self.show_forget();
        self.agents.acting = self.agents.queued_by.remove(&job);
        let kind = self.analyses.running.get(&job).map(|(_, j)| j.clone());
        let before = self.message.clone();
        let done = self.analysis_result_made(job, outcome, failure, tree);
        let made: Vec<(String, Value, String)> = self.analyses.results.iter().filter(|r| r.id > last).map(|r| (format!("result: {}", r.title), json!({ "result": r.id, "cloud": r.cloud }), r.message.clone())).collect();
        // What the caption says: the result's message, or what the engine said (a painting, say).
        let said = made.last().map(|m| m.2.clone()).or_else(|| (self.message != before).then(|| self.message.clone()));
        for (command, args, message) in made {
            self.note_step(&command, &args, &message);
        }
        // Shown as it happens when an agent asked for it.
        self.show_result(job, kind.as_ref());
        if let (Some((agent, true)), Some(said)) = (self.agents.acting.clone(), said) {
            self.show_say(&agent, &said, None);
        }
        self.agents.acting = None;
        done
    }

    fn analysis_result_made(&mut self, job: u32, outcome: Option<Outcome>, failure: Option<&str>, tree: Option<Octree>) -> Result<(), String> {
        let (scene, spec) = self.analyses.running.remove(&job).ok_or("That analysis is not running.")?;
        self.analyses.progress.remove(&job);
        let follow = self.analyses.follow.remove(&job);
        // A query's answer goes to the agent that asked, not to Results.
        if let Some(Follow::Query) = follow {
            let answer = match (failure, outcome.and_then(|o| o.answer)) {
                (Some(why), _) => Err(why.to_string()),
                (None, Some(answer)) => Ok(answer),
                (None, None) => Err("The query gave no answer.".to_string()),
            };
            let kept = &mut self.analyses.answers;
            kept.push_back((job, answer));
            while kept.len() > super::query::KEPT_ANSWERS {
                kept.pop_front();
            }
            let _ = (scene, spec);
            return Ok(());
        }
        if let Some(Follow::Paint { label, args }) = follow {
            let _ = spec;
            self.paint_inside_done(scene, label, &args, outcome.map(|o| o.inside), failure);
            return Ok(());
        }
        let cloud = self.scene(scene).map(|s| s.name.clone()).unwrap_or_else(|| "a closed cloud".into());
        let outcome = outcome.unwrap_or_default();
        let mut failure = failure.map(str::to_string);
        // A step of change detection: the next step, or the result.
        let follow = match follow {
            Some(step @ (Follow::ChangeA { .. } | Follow::ChangeB { .. } | Follow::ChangeC { .. })) => {
                self.change_step(step, outcome, failure);
                self.touch_all(&["analysis", "status"]);
                return Ok(());
            }
            // A conversion puts the cloud's new index in place and makes no
            // result (one each time a project opens would pile up): it says so.
            Some(Follow::Convert) => {
                let _ = (cloud, spec);
                if failure.is_none() {
                    match tree.map(|t| self.scene_replace(scene, t)) {
                        Some(Ok(())) => {
                            // The worker's kept changes name the old index's parts.
                            for r in self.analyses.results.iter_mut().filter(|r| r.scene == scene) {
                                r.undo = None;
                            }
                        }
                        Some(Err(why)) => failure = Some(why),
                        None => failure = Some("the converted cloud did not come back from its worker.".into()),
                    }
                }
                self.crs_converted(scene, failure.as_deref());
                if failure.is_none() {
                    // Grids too large to keep are made again, now in the project's system.
                    self.analysis_cloud_opened(scene);
                }
                self.touch_all(&["analysis", "status"]);
                return Ok(());
            }
            other => other,
        };
        // A sample is the first half of a registration: the second runs on the moving cloud.
        if let Some(Follow::Register { moving, voxel }) = follow {
            let moving_name = self.scene(moving).map(|s| s.name.clone());
            let next = match (&failure, moving_name) {
                (Some(why), _) => Err(format!("sampling {cloud} failed: {why}")),
                (None, None) => Err("the cloud to move was closed.".into()),
                (None, Some(_)) if outcome.points.is_empty() => Err(format!("{cloud} gave no points.")),
                (None, Some(_)) => self.analysis_queue(moving, Job::Register { fixed: outcome.points, voxel }),
            };
            match next {
                Ok(number) => {
                    self.analyses.follow.insert(number, Follow::Onto { fixed: cloud.clone() });
                    let name = self.scene(moving).map(|s| s.name.clone()).unwrap_or_default();
                    self.say(&format!("Registering {name} onto {cloud}: fitting."));
                    self.touch("analysis");
                }
                Err(why) => {
                    let id = self.analyses.next_result_id();
                    let name = self.scene(moving).map(|s| s.name.clone()).unwrap_or_else(|| "a closed cloud".into());
                    let message = format!("Registration failed: {why}");
                    self.analyses.results.push(AnalysisResult { id, scene: moving, cloud: name, job: Job::Register { fixed: Vec::new(), voxel }, title: "Registration", message: message.clone(), failed: true, updated: 0, undo: None, tables: Vec::new(), transform: None, applied: false, stale: false, points: 0, grids: Vec::new(), charts: Vec::new(), reference: None, source: None, held: None, also: None });
                    self.say(&message);
                    self.touch_all(&["analysis", "status"]);
                }
            }
            return Ok(());
        }
        // Points near a profile's line join its chart.
        if let Some(Follow::Dots { result }) = follow {
            if failure.is_none() {
                let dots: Vec<[f64; 2]> = outcome.charts.into_iter().flat_map(|c| c.tidy().dots).take(super::chart::MOST_POINTS).collect();
                if let Some(chart) = self.analyses.results.iter_mut().find(|r| r.id == result).and_then(|r| r.charts.first_mut()) {
                    chart.dots = dots;
                }
                self.say(&outcome.message);
            }
            self.touch_all(&["analysis", "status"]);
            return Ok(());
        }
        // Grids made again go back into the result that lost them.
        if let Some(Follow::Refill { result }) = follow {
            match &failure {
                None => {
                    if let Some(r) = self.analyses.results.iter_mut().find(|r| r.id == result) {
                        r.grids = outcome.grids.into_iter().take(16).map(KeptGrid::of).collect();
                        // What it says now is what this run gave.
                        r.message = outcome.message.clone();
                        r.tables = outcome.tables.clone();
                    }
                    if self.analyses.shown.is_some_and(|(r, _)| r == result) {
                        self.analyses.surface_rev = self.analyses.surface_rev.wrapping_add(1);
                    }
                    self.say(&format!("Made the grids of {} on {cloud} again.", spec.title()));
                    self.analysis_cloud_opened(scene);
                }
                Some(why) => {
                    self.analyses.refill_failed.insert(result);
                    self.say(&format!("The grids of {} on {cloud} could not be made again: {why}", spec.title()));
                    // The others still are.
                    self.analysis_cloud_opened(scene);
                }
            }
            self.touch_all(&["analysis", "status"]);
            return Ok(());
        }
        // A move puts the cloud's new index in place of the old.
        let mut note = String::new();
        if let Some(Follow::Apply { result }) = follow {
            if failure.is_none() {
                match tree.map(|t| self.scene_replace(scene, t)) {
                    Some(Ok(())) => {
                        let applied = self.analyses.results.iter().find(|r| r.id == result).map(|r| (r.transform, matches!(r.job, Job::Georef { .. })));
                        for r in self.analyses.results.iter_mut().filter(|r| r.scene == scene) {
                            // The worker's kept changes name the old index's parts.
                            r.undo = None;
                            if r.id == result {
                                r.applied = true;
                            } else if r.transform.is_some() && !r.applied {
                                // Found for the cloud where it was.
                                r.stale = true;
                            } else if matches!(r.job, Job::Deviation { .. } | Job::Verticality { .. } | Job::Flatness { .. } | Job::Clearance { .. } | Job::Encroachment { .. } | Job::Overbreak { .. } | Job::Inventory { .. } | Job::Wires { .. } | Job::Planes { .. } | Job::Progress { .. } | Job::ChangeDetect { .. }) {
                                // Measured on the cloud where it was: its figures no longer hold.
                                r.stale = true;
                            }
                        }
                        // A change detection was made from both clouds: when either moves, its figures and colours no longer hold.
                        for r in self.analyses.results.iter_mut().filter(|r| r.also == Some(scene) || r.held.as_ref().is_some_and(|h| h.a == scene || h.b == scene)) {
                            r.stale = true;
                            r.held = None;
                        }
                        self.change_check();
                        // Control points were marked on the cloud: they move with it.
                        if let Some((Some(m), true)) = applied {
                            let m = glam::DMat4::from_cols_array(&m);
                            for c in self.georef.list.iter_mut() {
                                if let Some(s) = c.source {
                                    c.source = Some(m.transform_point3(glam::DVec3::from_array(s)).to_array());
                                    c.mark = None;
                                    c.residual = None;
                                }
                            }
                        }
                        note = " Drawings, measurements and clip boxes stay where they were.".into();
                    }
                    Some(Err(why)) => failure = Some(why),
                    None => failure = Some("the moved cloud did not come back from its worker.".into()),
                }
            }
        }
        // An undo, done, cannot be done again.
        if let (Some(Follow::Undo { result }), None) = (&follow, &failure) {
            if let Some(r) = self.analyses.results.iter_mut().find(|r| r.id == *result) {
                r.undo = None;
            }
        }
        let title = spec.title();
        let failed = failure.is_some();
        let mut message = failure.as_deref().map_or_else(|| format!("{}{note}", outcome.message), |why| format!("{title} failed: {why}"));
        if let (Some(Follow::Onto { fixed }), false) = (&follow, failed) {
            message = format!("{cloud} onto {fixed}: {message}");
        }
        // A move's own result has nothing more to apply.
        let transform = if matches!(spec, Job::Move { .. }) { None } else { outcome.transform };
        // The worker keeps its four newest changes: older ones cannot be undone.
        if outcome.undo.is_some() {
            let mut kept: Vec<u32> = self.analyses.results.iter().filter(|r| r.scene == scene && r.undo.is_some()).map(|r| r.id).collect();
            kept.sort_unstable();
            let drop = kept.len().saturating_sub(3);
            for r in self.analyses.results.iter_mut().filter(|r| kept[..drop].contains(&r.id)) {
                r.undo = None;
            }
        }
        let id = self.analyses.next_result_id();
        let points = self.scene(scene).map_or(0, |s| s.tree.total);
        self.analyses.results.push(AnalysisResult { id, scene, cloud, job: spec.light(), title, points, message: message.clone(), failed, updated: outcome.updated, undo: outcome.undo, tables: outcome.tables, transform, applied: false, stale: false, grids: outcome.grids.into_iter().take(16).map(KeptGrid::of).collect(), charts: outcome.charts.into_iter().take(super::chart::MOST_CHARTS).map(super::chart::Chart::tidy).collect(), reference: if failed { None } else { outcome.reference }, source: None, held: None, also: None });
        // A deviation is shown as soon as it is measured.
        if matches!(spec, Job::Deviation { .. }) && !failed {
            self.deviation_show(id);
        }
        // Boxes, lines and polygons found are drawn; what could not be is said in the result.
        let mut not_drawn = Vec::new();
        if !failed && !outcome.boxes.is_empty() {
            if let Err(why) = self.found_boxes(&outcome.boxes) {
                not_drawn.push(why);
            }
        }
        if !failed && !outcome.shapes.is_empty() {
            if let Err(why) = self.found_shapes(title, &outcome.shapes) {
                not_drawn.push(why);
            }
        }
        if !not_drawn.is_empty() {
            let words = format!(" Not drawn: {}", not_drawn.join(" "));
            message.push_str(&words);
            if let Some(r) = self.analyses.results.iter_mut().find(|r| r.id == id) {
                r.message.push_str(&words);
            }
        }
        if outcome.classes_added {
            self.scene_attrs_add(scene, crate::cloud::Attrs::CLASS);
        }
        if outcome.colours_added {
            self.scene_attrs_add(scene, crate::cloud::Attrs::RGB);
        }
        if !outcome.changed.is_empty() {
            self.drop_parts(scene, &outcome.changed);
        }
        self.say(&message);
        self.touch_all(&["analysis", "status"]);
        Ok(())
    }

    /// An analysis came back from its worker (the outcome as JSON).
    pub fn analysis_done(&mut self, job: u32, outcome: &str) -> Result<(), String> {
        self.analysis_done_with(job, outcome, None)
    }

    /// An analysis came back with the cloud's index built again (a move).
    pub fn analysis_done_with(&mut self, job: u32, outcome: &str, tree: Option<Octree>) -> Result<(), String> {
        let outcome: Outcome = serde_json::from_str(outcome).map_err(|e| format!("The analysis gave an answer that could not be read: {e}"))?;
        self.analysis_result(job, Some(outcome), None, tree)
    }

    /// A cloud opened: results of a cloud of its name find it, and grids too
    /// large to have been kept are made again, one job at a time.
    pub(crate) fn analysis_cloud_opened(&mut self, scene: u32) {
        let Some(name) = self.scene(scene).map(|s| s.name.clone()) else {
            return;
        };
        let total = self.scene(scene).map_or(0, |s| s.tree.total);
        // A cloud of the same name and size is the result's cloud (an unknown size, from an older file, goes by name).
        for r in self.analyses.results.iter_mut().filter(|r| r.scene == NO_SCENE && r.cloud == name && (r.points == 0 || r.points == total)) {
            r.scene = scene;
        }
        // A change detection's earlier scan is found again by name too (after a close, or from a project file): its move still leaves the figures behind.
        for r in self.analyses.results.iter_mut().filter(|r| r.also.is_none() && !r.failed && matches!(&r.job, Job::ChangeDetect { earlier, .. } if *earlier == name)) {
            r.also = Some(scene);
        }
        if self.analyses.running.values().any(|(s, _)| *s == scene) {
            return;
        }
        // Only a DTM's or a DSM's grids are made again: a saved file never starts any other job.
        let failed = &self.analyses.refill_failed;
        let next = self
            .analyses
            .results
            .iter()
            .find(|r| r.scene == scene && !r.failed && !failed.contains(&r.id) && matches!(r.job, Job::Dtm { .. } | Job::Dsm { .. }) && r.grids.iter().any(|g| g.grid.is_none()))
            .map(|r| (r.id, r.job.clone()));
        if let Some((id, job)) = next {
            if let Ok(number) = self.analysis_queue(scene, job) {
                self.analyses.follow.insert(number, Follow::Refill { result: id });
            }
        }
        self.touch("analysis");
    }

    /// A cloud closed: its results wait for it, and its analyses stop.
    pub(crate) fn analysis_cloud_closed(&mut self, scene: u32) {
        // A change detection's colours go with either of its clouds.
        for r in self.analyses.results.iter_mut() {
            if r.held.as_ref().is_some_and(|h| h.a == scene || h.b == scene) {
                r.held = None;
            }
            // Its slot may hold another file next; the scan is found again by name when it opens.
            if r.also == Some(scene) {
                r.also = None;
            }
        }
        self.change_check();
        for r in self.analyses.results.iter_mut().filter(|r| r.scene == scene) {
            r.scene = NO_SCENE;
            // The worker that kept its changes is gone, and the file opens where it was.
            r.undo = None;
            r.applied = false;
        }
        let stopped: Vec<u32> = self.analyses.running.iter().filter(|(_, (s, _))| *s == scene).map(|(n, _)| *n).collect();
        for n in stopped {
            self.analysis_failed(n, "its cloud was closed.");
        }
        self.analyses.queue.retain(|(_, s, _)| *s != scene);
        self.touch("analysis");
    }

    /// The results as the project file keeps them: small grids whole, large
    /// ones by their size only.
    pub(crate) fn results_json(&self) -> Value {
        let list: Vec<Value> = self
            .analyses
            .results
            .iter()
            .take(200)
            .map(|r| {
                let grids: Vec<Value> = r.grids.iter().map(|g| json!({ "name": g.name, "cols": g.cols, "rows": g.rows, "cell": g.cell, "grid": g.grid.as_ref().filter(|x| x.values.len() <= KEEP_CELLS) })).collect();
                json!({ "id": r.id, "cloud": r.cloud, "job": r.job, "message": r.message, "failed": r.failed, "updated": r.updated, "tables": r.tables, "transform": r.transform, "applied": r.applied, "stale": r.stale, "points": r.points, "grids": grids, "charts": r.charts, "reference": r.reference, "source": r.source })
            })
            .collect();
        json!(list)
    }

    /// Put results read from a project file in place of the session's.
    pub(crate) fn results_replace(&mut self, results: Vec<AnalysisResult>) {
        self.analyses.last_result = results.iter().map(|r| r.id).max().unwrap_or(0).max(self.analyses.last_result);
        self.analyses.results = results;
        self.analyses.refill_failed.clear();
        // The surface and the deviation shown were another project's.
        self.surface_show(None);
        self.analyses.deviation = None;
        self.deviation_check();
        self.analyses.change = None;
        self.change_check();
        let open: Vec<u32> = self.scenes().map(|(id, _)| id).collect();
        for id in open {
            self.analysis_cloud_opened(id);
        }
        self.touch("analysis");
    }

    /// What a shown grid is drawn as: its own heights, or, for a grid that
    /// is not heights (slope, flow, depth, cut and fill), the surface it was
    /// worked out from, coloured by it, while that is held and of its size.
    pub(crate) fn surface_of(&self, id: u32, k: usize) -> Result<(&Grid, Option<&Grid>), String> {
        let results = &self.analyses.results;
        let r = results.iter().find(|r| r.id == id).ok_or("There is no such result.")?;
        let g = r.grids.get(k).ok_or("That result has no such grid.")?;
        let grid = g.grid.as_ref().ok_or_else(|| format!("{} is not held now.", g.name))?;
        if super::lines::is_height(&g.name) {
            return Ok((grid, None));
        }
        let (sr, sk) = r.source.ok_or_else(|| format!("{} is drawn on the DTM it was made from, which is not known.", g.name))?;
        let height = results
            .iter()
            .find(|s| s.id == sr)
            .and_then(|s| s.grids.get(sk))
            .and_then(|s| s.grid.as_ref())
            .filter(|h| h.cols == grid.cols && h.rows == grid.rows)
            .ok_or_else(|| format!("{} is drawn on the DTM it was made from, which is not held now: make it again first.", g.name))?;
        Ok((height, Some(grid)))
    }

    /// Note the surface of heights a result's grids were worked out from (`args`: its result and grid).
    pub(crate) fn result_source(&mut self, id: u32, args: &Value) {
        let source = args.get("result").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).map(|r| (r, args.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize));
        if let Some(r) = self.analyses.results.iter_mut().find(|r| r.id == id) {
            r.source = source;
        }
    }

    pub(crate) fn surface_show(&mut self, shown: Option<(u32, usize)>) {
        // A surface an agent shows rises into place (one already shown stays).
        self.show.surface = shown.is_some() && shown != self.analyses.shown;
        self.analyses.shown = shown;
        self.analyses.surface_rev = self.analyses.surface_rev.wrapping_add(1);
        self.touch_all(&["analysis", "scene"]);
    }

    /// Changes when the surface to draw changes (what is shown, or the colour
    /// ramp, or whether any cloud is open: see `surface_draw`).
    pub fn surface_key(&self) -> u64 {
        if self.scenes().next().is_none() {
            return 0;
        }
        // The colours come from the ramp alone: other Look changes keep the mesh.
        let ramp = self.paint().ramp;
        let hash = ramp.iter().flatten().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193));
        (u64::from(self.analyses.surface_rev) << 32) | u64::from(hash)
    }

    /// Whether a result's grids are being made again now.
    pub(crate) fn refilling(&self, result: u32) -> bool {
        self.analyses.follow.values().any(|f| matches!(f, Follow::Refill { result: r } if *r == result))
    }

    /// The surface to draw, and where its base is in session coordinates.
    /// None while no cloud is open: the page hides the Results panel then, so
    /// a surface left over the empty view could not be hidden.
    pub fn surface_draw(&self) -> Option<(super::surface::Mesh, [f32; 3])> {
        if self.scenes().next().is_none() {
            return None;
        }
        let (id, k) = self.analyses.shown?;
        let (height, colour) = self.surface_of(id, k).ok()?;
        let mesh = super::surface::mesh_over(height, colour, &self.paint().ramp, 512);
        if mesh.index.is_empty() {
            return None;
        }
        let o = self.origin();
        let base = [(mesh.base[0] - o[0]) as f32, (mesh.base[1] - o[1]) as f32, (mesh.base[2] - o[2]) as f32];
        Some((mesh, base))
    }

    /// A result's grid as an ESRI ASCII grid, for saving.
    pub fn result_grid_ascii(&self, result: u32, k: usize) -> Option<String> {
        let r = self.analyses.results.iter().find(|r| r.id == result)?;
        r.grids.get(k)?.grid.as_ref().map(Grid::to_ascii)
    }

    /// How far a running analysis has come, 0 to 1, as its worker says.
    pub fn analysis_progress(&mut self, job: u32, value: f32) {
        if !self.analyses.running.contains_key(&job) || !value.is_finite() {
            return;
        }
        let value = value.clamp(0.0, 1.0);
        let before = self.analyses.progress.insert(job, value).unwrap_or(0.0);
        // The panels follow in steps of a hundredth, not every message.
        if (value - before).abs() >= 0.01 {
            self.touch("analysis");
        }
    }

    /// An analysis could not be done; why is said.
    pub fn analysis_failed(&mut self, job: u32, why: &str) {
        let _ = self.analysis_result(job, None, Some(why), None);
    }

    pub(crate) fn analysis_snapshot(&self) -> Value {
        let running: Vec<Value> = self.analyses.running.iter().map(|(job, (scene, spec))| json!({ "job": job, "scene": scene, "title": spec.title() })).collect();
        json!({ "running": running, "results": self.analyses.results, "controls": self.georef_snapshot(), "shown": self.analyses.shown })
    }
}
