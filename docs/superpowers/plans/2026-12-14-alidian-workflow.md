# Alidian Workflow Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Run the task, review and rework loop for a small team with no server: a person picks a hat and types a name, the Lead splits a scene into tasks, sends each as a package file, merges the returned packages per task, a Reviewer pins issues and accepts or rejects, rework resolves issues one by one, and a permanent log and metrics record who did what.

**Architecture:** A new `workflow` module in `alidian-core` holds roles, task states and their transitions, scopes, review comments, the permanent log and metrics, all pure and natively tested. Every change to drawn objects and painted points already goes through the undo history; it is routed through one `Session::step` that checks the open task's ownership, stamps new objects with their task and appends to the log, so read-only neighbours, scope limits and the log cannot be bypassed by any tool. The project file carries tasks, comments and the log; a package is the project file marked with the task it was sent for. Three new panels (Tasks, Review, Metrics) are data like every other panel.

**Tech Stack:** Rust (serde, glam), existing alidian-core / alidian-wasm; Next.js shell (page actions only: save a package, pick returned packages, save the metrics CSV; the status line shows the hat and the task).

**Spec:** `docs/superpowers/specs/2026-12-13-alidian-design.md` (section 8 Workflow; section 7 project file and global ids; section 2 "Workflow without logins")

## Global Constraints

- No logins, no passwords, no server: the hat (role and typed name) is the owner's trust-based choice and is kept in the browser's settings, not in the project.
- Roles: Annotator, Reviewer, Lead. States: To do, In progress, Submitted, In review, Rework, Accepted.
- An object belongs to the task it was made in and is read-only while another task is open. Merge is per task: the returned version of a task replaces the master's version of that task (its objects, the points it painted, its record and comments); its log is appended. Two returned copies of one task are a conflict the Lead settles by picking one. No per-object merge.
- Every object, task, comment and log entry has a globally unique id (the session's random prefix plus a counter).
- Rust decides, TypeScript displays. A panic in WASM kills the engine: no `unwrap`, `expect` or unchecked indexing on data from files, storage or the page.
- Projects saved before this block open unchanged (every new field has a serde default); with no tasks defined, nothing is read-only and the app behaves as before.
- Builds and tests: `bash scripts/win.sh cargo test -p alidian-core -p alidian-render`, `bash scripts/win.sh wasm`, `cd apps/web && npx playwright test`. Commit and push after every task; ledger line per task. No licence file, no co-author trailer.

## Review Focus

1. A returned package that is damaged, from another master, for a task the master no longer has, or carrying objects owned by other tasks — refused or ignored with a message; the master is never half-merged.
2. Two packages for the same task, and a package returned twice — a conflict the Lead settles, never a silent overwrite; merging the same package twice changes nothing the second time.
3. A tool or command that changes objects without going through `Session::step` (drag, delete, join, offset, label, attribute, link, track, follow, accept proposal, paint, undo/redo) — read-only neighbours must stay unchanged whatever the input.
4. Undo and redo across ownership: undoing a step whose objects belong to another task (after switching tasks) is refused with a message, not applied.
5. Long sessions: the log grows by one entry a step; panels show the most recent entries only and the project file stays loadable with tens of thousands of entries.

---

## File Structure

- `crates/alidian-core/src/workflow/mod.rs` — `Role`, `Person`, `TaskState`, `Action`, `transition(state, action, role) -> Result<TaskState, String>`, `Scope`, `WorkTask`, `TaskId`, `IssueKind`, `Comment`, `LogEntry`, `Metrics`, `metrics(...)`, `runs_add` / `runs_contains` (sorted index runs).
- `crates/alidian-core/src/workflow/session.rs` — `impl Session`: the hat, tasks, open task, `step`, scope checks, Tasks panel, status line, commands `who.*`, `task.*`.
- `crates/alidian-core/src/workflow/merge.rs` — package marking, `merge_packages`, conflicts.
- `crates/alidian-core/src/workflow/review.rs` — comments, review and rework commands, the Review panel, pins in the view.
- `crates/alidian-core/src/workflow/metrics.rs` — active time, the Metrics panel, CSV.
- `crates/alidian-core/src/draw/mod.rs` — `Object` gains `task: Option<TaskId>` (serde default).
- `crates/alidian-core/src/draw/project.rs` — `tasks`, `comments`, `log`, `package` in the file.
- `crates/alidian-core/tests/workflow_*.rs` — one test file per task.
- `apps/web/src/components/Widgets.tsx` (page actions `save-package`, `merge-packages`, `metrics-csv`), `apps/web/src/components/FileDrop.tsx` (package input), status line shows `work`; `apps/web/tests/workflow.spec.ts`.

---

### Task 1: The workflow model

**Files:** Create `workflow/mod.rs`; modify `lib.rs`; Test `tests/workflow_model.rs`.

**Interfaces:**
- Produces: `pub enum Role { Annotator, Reviewer, Lead }` (serde snake_case, `title()`); `pub enum TaskState { ToDo, InProgress, Submitted, InReview, Rework, Accepted }` (`title()`: "To do", "In progress", ...); `pub enum Action { Start, Submit, Review, Accept, Reject, Reopen }`; `pub fn transition(from: TaskState, action: Action, role: Role) -> Result<TaskState, String>`:
  - Start: To do or Rework → In progress (Annotator, Lead).
  - Submit: In progress → Submitted (Annotator, Lead).
  - Review: Submitted → In review (Reviewer, Lead).
  - Accept: In review → Accepted (Reviewer, Lead). Reject: In review → Rework (Reviewer, Lead).
  - Reopen: Accepted → In review (Lead).
  - Anything else is refused with a sentence naming the state and who may do it.
- `pub struct TaskId(pub String)`; `pub enum Scope { Whole, Frames { from: usize, to: usize }, Area { ring: Vec<[f64; 2]> } }` with `contains_frame`, `contains_xy`, `title()` ("Frames 1–10", "Area 2 of 4"); `pub struct WorkTask { id, name, scope, state, assignee: Option<String>, rejects: u32, reworks: u32, active_ms: u64, touched: BTreeMap<String, Vec<[u32; 2]>> }` (painted index runs per scan, start and length).
- `pub enum IssueKind { MissingLabel, WrongLabel, Geometry, Attributes, Links, Other }`; `pub struct Comment { id, task: TaskId, author: String, role: Role, at: u64, kind: IssueKind, text: String, object: Option<ObjectId>, place: Option<[f64; 3]>, resolved: Option<(String, u64)> }`.
- `pub struct LogEntry { id, at: u64, who: String, role: Role, task: Option<TaskId>, what: String, objects: Vec<ObjectId> /* at most 20 */ }`.
- `pub fn runs_add(runs: &mut Vec<[u32; 2]>, indices: &[u32])`, `pub fn runs_contains(runs, index) -> bool` (sorted, merged runs).
- `pub struct TaskMetrics { active_ms, objects, per_hour, edits, findings, rejects, reworks }`; `pub fn task_metrics(task, objects_owned, log_entries_for_task, findings) -> TaskMetrics` (per hour = objects ÷ active hours, 0 when under a minute).

- [ ] Step 1: Tests `every_state_change_follows_the_rules_for_each_role` (table of all state × action × role), `a_refusal_names_who_may_do_it`, `scopes_hold_frames_and_areas`, `index_runs_merge_and_answer`, `metrics_count_objects_edits_and_time`, `the_model_round_trips_through_json`.
- [ ] Step 2–4: fail, implement, pass. Commit.

### Task 2: The hat, tasks and ownership in the session

**Files:** Create `workflow/session.rs`; modify `draw/mod.rs` (`Object.task`), every `history.apply` / `apply_points` / undo / redo site (route through `Session::step`, `Session::step_points`, `Session::undo_step`), `draw/project.rs`, `layout.rs` (panel `tasks`), `command.rs`, `ui.rs` (topic `work`), `panel.rs` (status), `settings.rs` (the person); Test `tests/workflow_tasks.rs`.

**Interfaces:**
- Consumes Task 1's model.
- `who.set {name, role}`: name trimmed, 1 to 40 characters, refused when empty; kept in `Settings` (so the browser remembers it). The status line shows `Task 3 of 12 · In progress · Annotator: Ken` (or the hat alone with no task open).
- `task.split_frames {per}` (Lead; recordings), `task.split_area {columns, rows}` (Lead; the scene's extent in tiles), `task.from_polygon` (Lead; the selected polygon's outline), `task.rename {id, name}`, `task.assign {id, name}` (Lead), `task.delete {id}` (Lead; refused while objects belong to it), `task.open {id}` / `task.close`, `task.act {action}` (the open task, through `transition` with the hat's role; Reject needs an open issue — Task 4).
- `Session::step(name, changes) -> Result<bool, String>`: refuses when any changed object (before or after) belongs to a task other than the open one, naming it ("Car 3 belongs to Task 2; open Task 2 to change it."); stamps new objects with the open task; refuses objects outside the open task's scope (a frame outside its range, a box or outline whose middle is outside its area); appends a `LogEntry`. With no tasks defined, nothing is checked. `step_points` drops points outside an area scope and records `touched` runs. Undo/redo of a step that touches other tasks' objects is refused.
- Read-only objects are drawn at half strength and can be selected, framed and commented, not changed.
- Panel `tasks` (title Tasks): the hat (name field, role choice); the task list (name, scope, state, assignee, open button, counts); for the Lead the split controls; for the open task the actions the hat may take.
- Project file: `tasks`, `log` (and `Object.task`), all optional.

- [ ] Step 1: Tests `the_hat_is_kept_and_shown`, `splitting_by_frames_and_area_makes_tasks`, `new_objects_belong_to_the_open_task`, `other_tasks_objects_are_read_only_to_every_tool` (drag, delete, join, offset, cut, label, attribute, link, track key, follow, accept proposal, paint, undo across tasks), `drawing_outside_the_scope_is_refused`, `painting_in_an_area_task_keeps_to_the_area_and_records_its_points`, `state_changes_follow_the_hat`, `without_tasks_nothing_is_read_only`, `older_projects_open_and_tasks_round_trip`.
- [ ] Step 2–4: fail, implement, pass. Commit.

### Task 3: Task packages and merging them

**Files:** Create `workflow/merge.rs`; modify `draw/project.rs` (package mark), Tasks panel, `Widgets.tsx` / `FileDrop.tsx` / `bridge.ts` (page actions); Test `tests/workflow_merge.rs`.

**Interfaces:**
- `Session::package_json(task) -> Result<String, String>` (Lead): the project file with `"package": { "task": id, "master": master_id, "sent": at }`; opening a package opens its task and keeps the rest read-only.
- `Session::merge_packages(texts: &[String]) -> Result<String, String>` (Lead, master open): each package is checked (readable, same master id, task known); valid ones are grouped by task; a task returned once is merged; a task returned twice or more is held as a conflict listed in the Tasks panel with "Use this one" per copy (`task.merge_pick {task, copy}`). Merging a task: the master's objects of that task are replaced by the package's objects of that task (other objects in the package are ignored); painted codes at the union of both versions' `touched` runs are copied from the package; the task record and its comments are replaced; log entries are appended (de-duplicated by id). Objects and points change as one undoable step "Merge Task 3". The message says what was merged, what was refused and why.
- `Engine.package_json(task)`, `Engine.merge_packages(json array of texts)`.

- [ ] Step 1: Tests `a_package_holds_its_task_and_opens_on_it`, `merging_replaces_only_that_task`, `painted_points_of_the_task_come_back`, `two_copies_of_a_task_are_a_conflict_the_lead_settles`, `merging_the_same_package_twice_changes_nothing_more`, `a_package_from_another_master_or_damaged_is_refused`, `merge_is_one_undoable_step`. Browser: `a lead sends a task and merges it back`.
- [ ] Step 2–4: fail, implement, pass. Commit.

### Task 4: Review and rework

**Files:** Create `workflow/review.rs`; modify `layout.rs` (panel `review`), overlay (pins), `command.rs`; Test `tests/workflow_review.rs`.

**Interfaces:**
- `review.comment {kind, text}`: pinned to the one selected object, else the marked place (`labels.marked`), else refused; on the open task; anyone may comment. `review.resolve {id}` (Annotator, Lead: marks it resolved, who and when), `review.reopen {id}` (Reviewer, Lead), `review.go {id}` (frames the object or place, goes to its frame), `review.delete {id}` (its author or the Lead).
- `task.act {action: "reject"}` needs at least one open issue ("A rejected task goes back with its issues: write them first."); Accept is refused while issues are open, naming how many; Reject counts `rejects`, Start from Rework counts `reworks`.
- Pins: each comment of the open task drawn at its object's middle or its place, open ones in the warning colour, resolved ones dim, numbered as in the panel.
- Panel `review` (title "Review (N)" with open issues): the comment form (issue kind choice, text field, Pin button), the open task's comments (kind, text, author, object name, Go to, Resolve/Reopen), Accept / Reject for the hat that may.

- [ ] Step 1: Tests `a_comment_pins_to_the_selection_or_the_marked_place`, `reject_needs_issues_and_accept_needs_them_resolved`, `rework_resolves_issues_one_by_one`, `rejects_and_reworks_are_counted`, `comments_round_trip_and_go_to_their_object`. Browser: `a reviewer rejects and the annotator reworks`.
- [ ] Step 2–4: fail, implement, pass. Commit.

### Task 5: The permanent log and metrics

**Files:** Create `workflow/metrics.rs`; modify `draw/panels.rs` (History panel shows the log), `layout.rs` (panel `metrics`), `nav.rs` (active time on each advance); Test `tests/workflow_metrics.rs`.

**Interfaces:**
- Active time: the open task gains the time between frames while the last input (any command, pointer or key) is under 2 minutes old.
- History panel: under the undo steps, "Log" with the newest 50 entries ("10:42 · Ken (Annotator) · Task 3 · Draw box · Car 3"), and a count of all.
- Panel `metrics` (title Metrics): a row per task (state, assignee, active time, objects, objects per hour, edits, findings, rejects, reworks) and totals; page action `metrics-csv` → `Engine.metrics_csv()` with the same columns.

- [ ] Step 1: Tests `active_time_counts_only_while_someone_works`, `every_step_and_state_change_is_logged_with_its_hat`, `undo_is_logged_too`, `metrics_csv_has_a_row_per_task`, `a_long_log_stays_small_in_the_panel`.
- [ ] Step 2–5: fail, implement, pass. Then recount the Rust share, update the spec table, add Workflow states to `tests/tour.mjs`, push (deploys), and run the block's final review.
