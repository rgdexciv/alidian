//! The work of a small team without a server: who is working (a hat and a
//! typed name, trusted as given), the tasks a scene is split into and the
//! states they pass through, review comments, the permanent log of changes,
//! and the metrics drawn from them.

use crate::draw::ObjectId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Annotator,
    Reviewer,
    Lead,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::Annotator, Role::Reviewer, Role::Lead];

    pub fn title(self) -> &'static str {
        match self {
            Role::Annotator => "Annotator",
            Role::Reviewer => "Reviewer",
            Role::Lead => "Lead",
        }
    }
}

/// Who is working: the hat they picked and the name they typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub name: String,
    pub role: Role,
}

impl Person {
    /// A name as kept: trimmed, single spaces, at most 40 characters.
    pub fn clean_name(name: &str) -> Result<String, String> {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
        if name.is_empty() {
            Err("Type your name: it goes beside everything you change.".into())
        } else {
            Ok(name)
        }
    }

    /// "Reviewer: Mia", or the hat alone before a name is typed.
    pub fn title(&self) -> String {
        if self.name.is_empty() {
            self.role.title().to_string()
        } else {
            format!("{}: {}", self.role.title(), self.name)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    #[default]
    ToDo,
    InProgress,
    Submitted,
    InReview,
    Rework,
    Accepted,
}

impl TaskState {
    pub const ALL: [TaskState; 6] = [TaskState::ToDo, TaskState::InProgress, TaskState::Submitted, TaskState::InReview, TaskState::Rework, TaskState::Accepted];

    pub fn title(self) -> &'static str {
        match self {
            TaskState::ToDo => "To do",
            TaskState::InProgress => "In progress",
            TaskState::Submitted => "Submitted",
            TaskState::InReview => "In review",
            TaskState::Rework => "Rework",
            TaskState::Accepted => "Accepted",
        }
    }
}

/// A step a task takes from one state to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Start,
    Submit,
    Review,
    Accept,
    Reject,
    Reopen,
}

impl Action {
    pub const ALL: [Action; 6] = [Action::Start, Action::Submit, Action::Review, Action::Accept, Action::Reject, Action::Reopen];

    pub fn title(self) -> &'static str {
        match self {
            Action::Start => "Start",
            Action::Submit => "Submit",
            Action::Review => "Start review",
            Action::Accept => "Accept",
            Action::Reject => "Reject",
            Action::Reopen => "Reopen",
        }
    }

    /// Who may take this step, the states it starts from, and where it leads.
    fn rule(self) -> (&'static [Role], &'static [TaskState], TaskState) {
        use Role::{Annotator, Lead, Reviewer};
        use TaskState::{Accepted, InProgress, InReview, Rework, Submitted, ToDo};
        match self {
            Action::Start => (&[Annotator, Lead], &[ToDo, Rework], InProgress),
            Action::Submit => (&[Annotator, Lead], &[InProgress], Submitted),
            Action::Review => (&[Reviewer, Lead], &[Submitted], InReview),
            Action::Accept => (&[Reviewer, Lead], &[InReview], Accepted),
            Action::Reject => (&[Reviewer, Lead], &[InReview], Rework),
            Action::Reopen => (&[Lead], &[Accepted], InReview),
        }
    }
}

/// Where a task goes when `role` takes `action` on it, or why it cannot.
pub fn transition(from: TaskState, action: Action, role: Role) -> Result<TaskState, String> {
    let (roles, starts, to) = action.rule();
    if !roles.contains(&role) {
        let who = roles.iter().map(|r| r.title()).collect::<Vec<_>>().join(" or ");
        return Err(format!("{} is for the {who}; you wear the {} hat.", action.title(), role.title()));
    }
    if !starts.contains(&from) {
        let when = starts.iter().map(|s| s.title()).collect::<Vec<_>>().join(" or ");
        return Err(format!("{} works on a task that is {when}; this one is {}.", action.title(), from.title()));
    }
    Ok(to)
}

/// A task's name for good: unique across sessions and saved files.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(pub String);

/// What part of the scene a task covers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scope {
    Whole,
    /// Frames `from` to `to`, both included, counted from 0.
    Frames { from: usize, to: usize },
    /// The ground inside a ring of world x, y places.
    Area { ring: Vec<[f64; 2]> },
}

/// Whether a place is inside a ring (even-odd rule).
fn inside(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let n = ring.len();
    let mut within = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            within = !within;
        }
    }
    within
}

impl Scope {
    /// An area scope, refused unless the ring has three or more finite corners.
    pub fn area(ring: Vec<[f64; 2]>) -> Result<Scope, String> {
        if ring.len() < 3 || ring.iter().flatten().any(|v| !v.is_finite()) {
            return Err("An area needs three or more corners.".into());
        }
        Ok(Scope::Area { ring })
    }

    pub fn contains_frame(&self, frame: usize) -> bool {
        match self {
            Scope::Frames { from, to } => (*from..=*to).contains(&frame),
            _ => true,
        }
    }

    pub fn contains_xy(&self, p: [f64; 2]) -> bool {
        match self {
            Scope::Area { ring } => inside(ring, p),
            _ => true,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Scope::Whole => "The whole scene".into(),
            Scope::Frames { from, to } if from == to => format!("Frame {}", from + 1),
            Scope::Frames { from, to } => format!("Frames {}–{}", from + 1, to + 1),
            Scope::Area { ring } => {
                let n = ring.len();
                let twice: f64 = (0..n).map(|i| ring[i][0] * ring[(i + 1) % n][1] - ring[(i + 1) % n][0] * ring[i][1]).sum();
                format!("An area of {:.0} m²", twice.abs() / 2.0)
            }
        }
    }
}

/// One part of the scene's work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkTask {
    pub id: TaskId,
    pub name: String,
    pub scope: Scope,
    #[serde(default)]
    pub state: TaskState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    #[serde(default)]
    pub rejects: u32,
    #[serde(default)]
    pub reworks: u32,
    /// Time someone was working with this task open, in milliseconds.
    #[serde(default)]
    pub active_ms: u64,
    /// When the main file last sent this task as a package (ms since 1970); 0 never.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sent_ms: u64,
    /// Points painted while this task was open: per scan, runs of original
    /// point indices as (start, length).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub touched: BTreeMap<String, Vec<[u32; 2]>>,
}

impl WorkTask {
    pub fn new(id: TaskId, name: String, scope: Scope) -> WorkTask {
        WorkTask { id, name, scope, state: TaskState::ToDo, assignee: None, rejects: 0, reworks: 0, active_ms: 0, sent_ms: 0, touched: BTreeMap::new() }
    }
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

/// Add point indices to sorted runs of (start, length), joining runs that
/// meet or overlap.
pub fn runs_add(runs: &mut Vec<[u32; 2]>, indices: &[u32]) {
    if indices.is_empty() {
        return;
    }
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut all: Vec<[u32; 2]> = std::mem::take(runs);
    let mut i = 0;
    while let Some(&start) = sorted.get(i) {
        let mut len = 1usize;
        while sorted.get(i + len).is_some_and(|&next| u64::from(next) == u64::from(start) + len as u64) {
            len += 1;
        }
        all.push([start, u32::try_from(len).unwrap_or(u32::MAX)]);
        i += len;
    }
    all.sort_unstable();
    let end = |r: &[u32; 2]| u64::from(r[0]) + u64::from(r[1]);
    let mut out: Vec<[u32; 2]> = Vec::with_capacity(all.len());
    for run in all {
        match out.last_mut() {
            Some(last) if end(last) >= u64::from(run[0]) => {
                let reach = end(last).max(end(&run));
                last[1] = u32::try_from(reach - u64::from(last[0])).unwrap_or(u32::MAX);
            }
            _ => out.push(run),
        }
    }
    *runs = out;
}

/// Join more runs into sorted runs by their ends, never point by point, so
/// a run of any length costs the same.
pub fn runs_merge(runs: &mut Vec<[u32; 2]>, more: &[[u32; 2]]) {
    let mut all: Vec<[u32; 2]> = std::mem::take(runs);
    all.extend(more.iter().copied().filter(|r| r[1] > 0));
    all.sort_unstable();
    let end = |r: &[u32; 2]| u64::from(r[0]) + u64::from(r[1]);
    let mut out: Vec<[u32; 2]> = Vec::with_capacity(all.len());
    for run in all {
        match out.last_mut() {
            Some(last) if end(last) >= u64::from(run[0]) => {
                let reach = end(last).max(end(&run));
                last[1] = u32::try_from(reach - u64::from(last[0])).unwrap_or(u32::MAX);
            }
            _ => out.push(run),
        }
    }
    *runs = out;
}

/// Runs cut to a scan of `total` points: what lies past its end is dropped.
pub fn runs_within(runs: &[[u32; 2]], total: usize) -> Vec<[u32; 2]> {
    let total = total as u64;
    runs.iter()
        .filter(|r| u64::from(r[0]) < total)
        .map(|r| [r[0], u32::try_from((u64::from(r[0]) + u64::from(r[1])).min(total) - u64::from(r[0])).unwrap_or(0)])
        .filter(|r| r[1] > 0)
        .collect()
}

/// Whether sorted runs hold a point index.
pub fn runs_contains(runs: &[[u32; 2]], index: u32) -> bool {
    let at = runs.partition_point(|r| r[0] <= index);
    at.checked_sub(1).and_then(|k| runs.get(k)).is_some_and(|r| u64::from(index) < u64::from(r[0]) + u64::from(r[1]))
}

/// Every point index in sorted runs, in order.
pub fn runs_indices(runs: &[[u32; 2]]) -> impl Iterator<Item = u32> + '_ {
    runs.iter().flat_map(|r| (0..r[1]).map_while(move |k| r[0].checked_add(k)))
}

/// What a review comment is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    MissingLabel,
    WrongLabel,
    Geometry,
    Attributes,
    Links,
    #[default]
    Other,
}

impl IssueKind {
    pub const ALL: [IssueKind; 6] = [IssueKind::MissingLabel, IssueKind::WrongLabel, IssueKind::Geometry, IssueKind::Attributes, IssueKind::Links, IssueKind::Other];

    pub fn title(self) -> &'static str {
        match self {
            IssueKind::MissingLabel => "Missing label",
            IssueKind::WrongLabel => "Wrong label",
            IssueKind::Geometry => "Shape",
            IssueKind::Attributes => "Fields",
            IssueKind::Links => "Links",
            IssueKind::Other => "Other",
        }
    }
}

/// A review comment, pinned to an object or a place, on one task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    pub task: TaskId,
    pub author: String,
    pub role: Role,
    pub at: u64,
    #[serde(default)]
    pub kind: IssueKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<[f64; 3]>,
    /// Who resolved it and when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<(String, u64)>,
}

/// One line of the permanent log: who changed what, when, in which task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: String,
    pub at: u64,
    pub who: String,
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
    pub what: String,
    /// The objects the change touched, at most 20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<ObjectId>,
}

/// How a task's work went.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TaskMetrics {
    pub active_ms: u64,
    pub objects: usize,
    pub per_hour: f64,
    pub edits: usize,
    pub findings: usize,
    pub rejects: u32,
    pub reworks: u32,
}

/// A task's metrics from its record and counts of its objects, its log
/// entries and the validation findings on its objects. Objects per hour
/// needs a minute of work to say anything.
pub fn task_metrics(task: &WorkTask, objects: usize, edits: usize, findings: usize) -> TaskMetrics {
    let per_hour = if task.active_ms >= 60_000 { objects as f64 / (task.active_ms as f64 / 3_600_000.0) } else { 0.0 };
    TaskMetrics { active_ms: task.active_ms, objects, per_hour, edits, findings, rejects: task.rejects, reworks: task.reworks }
}

pub mod merge;
pub mod metrics;
pub mod review;
pub mod session;

pub use merge::{Conflict, Package};
pub use session::Work;
