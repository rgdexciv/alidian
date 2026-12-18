# Alidian MCP Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A local program, `alidian-mcp`, through which any MCP agent controls everything the open Alidian tab can do, with queries, marked pictures, recipes, an Agents panel, one-command setup, a processing log and progress.

**Architecture:** The engine (Rust, `alidian-core`) gains one entry, `Session::agent(request) -> reply`, that checks the level, the arguments and the Stop switch, logs the step and carries out the call; the page adds one small file that carries messages between a local WebSocket and that entry, and does the three things only a page can (hand bytes to the importer, read the canvas, take worker exports). `alidian-mcp` (Rust, native) speaks MCP to agents over stdio and Streamable HTTP, and is either the hub the page connects to or a peer that passes its calls through the hub.

**Tech Stack:** Rust 1.100 (Kali WSL), `tokio` 1.54.1, `axum` 0.8.9 (feature `ws`), `tokio-tungstenite` 0.30.0, `futures-util` 0.3.34, `base64` 0.23.1, `dirs` 7.0.0, `serde`/`serde_json` (workspace); Next.js page (TypeScript); Playwright with Edge.

**Spec:** `docs/superpowers/specs/2026-12-17-alidian-mcp-design.md` (approved 2026-12-17). The project's main design is `docs/superpowers/specs/2026-12-13-alidian-design.md`.

## Global Constraints

- Rust decides, TypeScript carries and displays: no rule, limit, name or check lives in `agent.ts`.
- Rust builds only in Kali WSL: `bash scripts/win.sh cargo test -p alidian-core -p alidian-render -p alidian-mcp`; the engine with `bash scripts/win.sh wasm`. `alidian-wasm` builds only for wasm32, `alidian-mcp` never for wasm32.
- No panics on data from the page, files, the network or an agent: no `unwrap`, `expect`, unchecked indexing or unbounded allocation on it. Every size from outside is capped.
- Crates only under permissive licences, at the versions named above (each at least two weeks old on 2026-12-17). No MCP SDK: the protocol is written in the crate.
- `alidian-mcp` listens only on `127.0.0.1`. The page's socket is accepted only from `https://alidian.vercel.app`, `http://localhost:5190`, `http://127.0.0.1:5190` and origins given with `--origin`.
- Files: the default folder is `Alidian` in the user's home folder (`dirs::home_dir()`), overridden by the environment variable `ALIDIAN_HOME` (tests use it). Every path is made canonical and refused unless inside an allowed folder. Saving never overwrites: ` (2)`, ` (3)`, … is added before the extension.
- Nothing changes for people who never switch agents on: with `allow` off the page opens no socket and the engine refuses every agent call.
- Ports: hub `47130`, HTTP `47131`; both can be changed (`--port`, `--http-port`, and the engine's `agents.port`).
- Levels: `look`, `work` (the default), `full`. Effects of commands: `View` (allowed at look), `Edit` (work), `Destroy` (full).
- Caps: steps shown 200; processing log 2,000 entries, arguments kept to 400 characters; checkpoints 100; query rows 2,000 and sample points 1,000; painted points a call 5,000,000; file chunk 1 MiB, at most 32 chunks unacknowledged; a JSON message at most 64 MiB; a recipe at most 200 steps and 64 recipes kept.
- No logins, no licence file, no Co-Authored-By trailer. Commit and push after every task.
- Text people read follows the project's style: plain words, full sentences, what happened and what to do next.

## Review Focus

1. A second Alidian tab connects while the first is driving: the hub keeps the first, tells the second why it is not used, and takes the second when the first goes.
2. The user presses Stop while a file is still being sent or an analysis runs: the call ends with the stop message, the transfer is dropped, nothing half-opened is left as a scene.
3. A path that is inside an allowed folder by name but leaves it through a link or `..`, or names a Windows device (`CON`, `NUL`, `\\?\`): refused with the folder list.
4. An agent sends arguments that are valid JSON but huge or deep (a 50 MB polygon, 10,000 nested arrays): refused by size before any work, with no panic.
5. `alidian-mcp` is started twice at the same moment by two agents: exactly one becomes the hub, the other a peer, and both serve calls.

Each has its test in the owning task (T12 for 1 and 5, T3 and T14 for 2, T11 for 3, T3 and T13 for 4).

## File Structure

```
crates/alidian-core/src/
  command_docs.rs        arguments, example and effect of every command; strict check
  agent/mod.rs           Agents state, settings, the `agent` entry, levels, Stop, steps, topic
  agent/process.rs       the processing log
  agent/recipe.rs        recipes: built in, kept, recorder, runner
  agent/page.rs          look (marks, edge ticks), save, open, checkpoint data and restore
  agent/panel.rs         the Agents panel
  analysis/query.rs      queries over a cloud
crates/alidian-core/tests/ command_docs.rs agent_*.rs query.rs seg_paint.rs recipe.rs
crates/alidian-mcp/        Cargo.toml, src/{main,lib,config,paths,wire,hub,mcp,stdio,http,tools,checkpoint,install,doctor}.rs, tests/*.rs
apps/web/src/engine/agent.ts          the page's carrier
apps/web/tests/agents.spec.ts         the journey with the real program
scripts/build-mcp.sh                  release builds for Windows and Linux
apps/web/public/downloads/            alidian-mcp-windows-x64.exe, alidian-mcp-linux-x64
docs/mcp.md                           how to connect and use it
```

---

### Task 1: Command documentation, effects and strict arguments

**Files:** Create `crates/alidian-core/src/command_docs.rs`, `crates/alidian-core/tests/command_docs.rs`. Modify `crates/alidian-core/src/lib.rs` (module), `crates/alidian-core/src/command.rs` (expose `number`, `whole`, `text` as `pub(crate)` if needed).

**Interfaces — Produces:**
```rust
pub enum Effect { View, Edit, Destroy }
pub enum Kind { Number, Whole, Text, Bool, Point2, Point3, Points, Json, Choice(&'static [&'static str]) }
pub struct Arg { pub name: &'static str, pub kind: Kind, pub required: bool, pub about: &'static str }
pub struct Doc { pub id: &'static str, pub effect: Effect, pub args: &'static [Arg], pub example: &'static str, pub needs_cloud: bool }
pub fn doc(id: &str) -> Option<&'static Doc>;
/// Refuses an unknown argument name, a wrong kind, a missing required one; lists what the command takes.
pub fn check(id: &str, args: &serde_json::Value) -> Result<(), String>;
/// Commands matching every word of `search` (id, title, group, argument names), as JSON for agents.
pub fn commands_json(search: &str, group: &str, most: usize) -> serde_json::Value;
```

- [ ] **Step 1: tests first** (`tests/command_docs.rs`):
  - `every_command_is_documented`: `command::all()` ids equal the documented ids, both ways; each `example` parses as a JSON object (or is empty for none).
  - `every_example_is_accepted_by_its_command`: in a fixture session (a small cloud open, one polyline, one polygon and one box drawn and selected, a label, a task, a result with a grid) run each command with its example; fail when the error starts with "This needs" or names an argument; other refusals ("No point there", "busy") pass.
  - `required_arguments_are_required`: for each required argument, the example without it is refused by `check`, and by the command itself.
  - `check_refuses_unknown_and_wrong_kinds`: `check("view.zoom", {"factr": 2})` → error naming `factr` and listing `factor`; `check("view.zoom", {"factor": "2"})` → error naming the kind; `check("view.zoom", {"factor": 2})` → Ok.
  - `what_the_panels_send_passes_the_check`: walk every `run` object in the `panels`, `toolbar` and `palette` topics of the fixture (and of an empty session); each passes `check`.
  - `effects_are_sane`: every id ending `.delete`, `.clear`, `.remove`, `.reset`, and `scene.close`, `job.dismiss`, `keys.*`, `settings.reset`, `task.delete`, `review.delete` is `Destroy`; every `view.*`, `nav.*`, `layout.*`, `palette.*`, `look.*`, `color.*` is `View`.
  - `commands_json_finds_by_words`: `commands_json("dtm", "", 20)` holds `analysis.dtm` with its arguments; a limit is kept.
- [ ] **Step 2:** run `bash scripts/win.sh cargo test -p alidian-core --test command_docs` — fails to compile (no module).
- [ ] **Step 3:** write the table. Draft it by script (scan each command's match arm for `number|whole|text|vec3|num|…(args, "name")` and `args.get("name")`), then read every arm and write the `about` lines and examples by hand. One `Doc` per command, in the order of `COMMANDS`.
- [ ] **Step 4:** run the test file, then the whole suite. Expected: all pass.
- [ ] **Step 5:** commit "Every command says what it takes…", push.

### Task 2: Commands that take coordinates

**Files:** Modify `crates/alidian-core/src/tool.rs` (`measure_add`), `command.rs`, `draw/session.rs` (`draw.add`), `nav`/`command.rs` (`view.frame`), `command_docs.rs`. Test `crates/alidian-core/tests/agent_coords.rs`.

**Interfaces — Produces:** commands `measure.add {kind, points, name?}`, `draw.add {shape: {kind: "polyline"|"polygon"|"arc"|"spline"|"cuboid", …}, name?, label?}`, `view.frame {min, max} | {center, radius}`; `Session::measure_add(kind, points, name) -> Result<u64, String>`. `Session::run` returns `{"id": …}` for both adds.

- [ ] **Step 1: tests:** `a_measurement_is_added_from_points` (each of the 7 kinds; too few points refused with the kind's own words; non-finite refused; value equals the clicked one: distance 3-4-5 → "5.000 m"); `a_drawing_is_added_from_coordinates` (polyline, polygon, cuboid by centre/size/yaw, arc through 3 points, spline through 4; with a label by id or name; undone by `edit.undo`; a polygon of 2 corners refused); `the_view_frames_a_place` (after `view.frame`, the box's corners project inside the view and its centre near the middle; a zero or non-finite box refused); `adds_work_with_no_tool_in_hand_and_leave_the_tool_alone`.
- [ ] **Step 2:** run — fails ("There is no command").
- [ ] **Step 3:** implement; `finish_measure` and the pointer's draw finish call the same functions as the commands.
- [ ] **Step 4:** run file and suite. **Step 5:** commit, push.

### Task 3: The agent entry, levels, Stop and the step list

**Files:** Create `crates/alidian-core/src/agent/mod.rs`. Modify `lib.rs`, `session.rs` (field `agents`), `settings.rs` (`agents: AgentSettings`), `ui.rs` (topic `agents`, 21 topics), `command.rs` + `command_docs.rs` (commands). Test `crates/alidian-core/tests/agent_entry.rs`.

**Interfaces — Produces:**
```rust
pub enum Level { Look, Work, Full }               // serde lowercase
pub struct AgentSettings { pub allow: bool, pub level: Level, pub port: u16, pub recipes: Vec<Recipe> } // default: false, Work, 47130, []
impl Session {
    /// One call from an agent. `request`: {"tool", "args", "agent"}. Reply: {"ok": true, "value"} or {"ok": false, "error"},
    /// always with "rev" (changes when the project or clips change).
    pub fn agent(&mut self, request: &Value) -> Value;
    /// The page tells how a call it carried out itself ended.
    pub fn agent_done(&mut self, step: u64, ok: bool, message: &str);
    pub fn agent_connected(&mut self, names: Vec<String>);   // the hub's list; empty when the socket closes
    pub(crate) fn agent_name(&self) -> Option<&str>;         // while inside `agent`
}
```
Tools handled here: `state` (version, clouds, jobs with progress, analyses with progress, loading, recipe, level, stopped, hidden flag as told, rev), `commands`, `run` (strict check, level by effect, then `Session::run`; returns the value and the status message), `read {topic, panel?}`, `pointer`, `key`, `hello`. Commands: `agents.allow {on?, port?}`, `agents.level {level}`, `agents.stop`, `agents.resume`, `agents.clear`. Request size cap: `args` serialised over 8 MiB or nested deeper than 64 → refused.

- [ ] **Step 1: tests:** `calls_are_refused_until_agents_are_allowed`; `each_level_allows_what_it_must` (a table: look → state, commands, read, run view.top ok; run measure.add refused naming the level and where to change it; work → measure.add ok, measure.clear refused; full → all); `stop_refuses_until_resume` (Stop, then every tool but `state` is refused with the stop message; Resume clears it); `strict_arguments_apply_to_agents_only` (`agent run view.zoom {factr}` refused; `Session::run` with the same unchanged); `steps_are_listed` (agent, tool, command, answer or error, time; newest 200 kept); `a_pointer_click_at_world_coordinates_measures` (tool in hand by `run`, two `pointer` calls with `world`, one measurement, value right); `a_key_runs_what_the_user's_key_would` (and a key bound to a Destroy command is refused at work level); `huge_or_deep_arguments_are_refused`; `the_agents_topic_says_who_is_connected`; `settings_keep_allow_level_and_port`.
- [ ] **Step 2:** fails to compile. **Step 3:** implement. **Step 4:** file + suite. **Step 5:** commit, push.

### Task 4: The processing log

**Files:** Create `crates/alidian-core/src/agent/process.rs`. Modify `command.rs` (`run` notes steps), `tool.rs`, `draw/session.rs` (pointer-made things note their coordinate command), `analysis/session.rs` (results noted), `draw/project.rs` (save, load), `analysis/tracking.rs` (`report_html` section). Test `crates/alidian-core/tests/agent_process.rs`.

**Interfaces — Produces:** `pub struct ProcessEntry { at: u64, who: String, agent: bool, command: String, args: String, answer: String }`; `Session::note_step(command: &str, args: &Value, answer: &str)` (called once per successful Edit or Destroy command and per pointer-made thing; never for View); `Session::process_log() -> &[ProcessEntry]`; project key `"process"`.

- [ ] **Step 1: tests:** `edits_are_logged_views_are_not`; `the_log_says_who` (the person's name, "Someone" with none, the agent's name with `agent: true`); `a_measurement_made_by_clicks_is_logged_as_measure_add`; `a_finished_analysis_is_logged_with_its_message`; `the_log_is_saved_and_comes_back` (through `project_json`/`project_load`); `the_log_keeps_the_newest_2000`; `long_arguments_are_cut_to_400`; `the_report_says_how_it_was_made` (section title "How this was made", rows escaped); `a_refused_command_is_not_logged`.
- [ ] **Steps 2–5** as above.

### Task 5: Queries

**Files:** Create `crates/alidian-core/src/analysis/query.rs`. Modify `analysis/mod.rs` (`Job::Query { ask }`, `Outcome.answer`), `analysis/session.rs` (`Follow::Query`, command `query.ask`), `agent/mod.rs` (tool `answer`), `command_docs.rs`. Test `crates/alidian-core/tests/query.rs`.

**Interfaces — Produces:** `pub enum Ask { Height { at, radius }, Region { shape, z }, Section { line, width, step }, Nearest { to }, Classes, Sample { shape, count } }` (serde tag `"query"`, lowercase); `pub fn answer(ask: &Ask, cloud: &dyn Cloud, progress) -> Result<Value, String>`; command `query.ask {scene?, ask}` → `{"query": n}`; agent tool `answer {query}` → `{"done": bool, "progress": f, "answer"?, "error"?}`; answers are held for the newest 32 queries and never join Results or the processing log.

- [ ] **Step 1: tests** on a cloud known by construction (a 21 × 21 ground grid at z = 100 classed 2, a 2 m cube of points classed 6 on it, far from zero): `height_at_a_place` (ground 100.0, highest 102.0, count); `region_counts_by_class` (box and polygon; z range; density; the cube's exact count); `a_section_follows_the_line` (rows every `step`, lowest and highest per row, rows capped at 2,000 by widening the step, said in the answer); `the_nearest_point`; `classes_of_the_whole_cloud`; `a_sample_is_spread_and_capped`; `queries_reach_parts_that_are_not_loaded` (through `MemoryCloud` with a tree; session holds no nodes); `a_query_changes_nothing_and_adds_no_result`; `a_query_on_a_busy_or_closed_cloud_says_so`; `bad_asks_are_refused` (non-finite, empty polygon, radius ≤ 0, count 0).
- [ ] **Steps 2–5.**

### Task 6: Painting every point inside a shape

**Files:** Modify `analysis/mod.rs` (`Job::Inside`, `Outcome.indices`), `analysis/query.rs` (the gather), `analysis/session.rs` (`Follow::Paint`), `annotate/session.rs` or `paint.rs` (command `seg.paint`), `command_docs.rs`. Test `crates/alidian-core/tests/seg_paint.rs`.

**Interfaces — Produces:** command `seg.paint {scene?, box | polygon, z?, classes?, label}` (label by id or name; `null` clears) → `{"job": n}`; one undo step named as the brush names it when the job ends; refuses above 5,000,000 points with the count and "paint a smaller place".

- [ ] **Step 1: tests:** `every_point_inside_is_painted_whatever_is_loaded` (no nodes loaded; count equals the construction's); `only_the_classes_asked_for`; `z_keeps_a_height_range`; `it_is_one_undo_step`; `null_clears`; `an_unknown_label_is_refused_before_any_work`; `too_many_points_are_refused`; `the_processing_log_has_it`.
- [ ] **Steps 2–5.** (Ruling to ledger: `classes` replaces the spec's `ground_only`; ground only is `classes: [2]`.)

### Task 7: Recipes, recording and replay

**Files:** Create `crates/alidian-core/src/agent/recipe.rs`. Modify `agent/mod.rs`, `session.rs` (`update` advances a run), `command.rs`, `command_docs.rs`. Test `crates/alidian-core/tests/recipe.rs`.

**Interfaces — Produces:** `pub struct Recipe { name: String, about: String, steps: Vec<Step>, note: String }`, `pub struct Step { run: String, args: Value }`; `pub fn builtin() -> Vec<Recipe>` ("Topo survey", "Clean and classify", "Volumes against a level", "Inspection report"); commands `recipe.run {name}`, `recipe.cancel`, `recipe.record`, `recipe.record_stop {name, about?}`, `recipe.record_cancel`, `recipe.save {recipe}`, `recipe.delete {name}`; `state.recipe`: `{name, step, of, waiting}` or the last outcome `{name, done: true, failed_at?, why?}`; agent tool `recipes` → list with steps.

- [ ] **Step 1: tests:** `a_recipe_runs_its_steps_in_order_waiting_for_work` (a fake worker answers analyses between `update`s; the second step starts only after the first's result); `a_failed_step_stops_it_and_says_which`; `cancel_stops_before_the_next_step`; `recording_keeps_edits_and_leaves_views_out`; `things_made_by_clicks_are_recorded_as_coordinates`; `the_working_cloud_is_not_fixed_in_a_recording` (a `scene` argument equal to the working cloud is left out; replay on another cloud works); `a_brush_stroke_is_noted_not_recorded`; `recipes_are_kept_with_the_settings`; `builtin_names_cannot_be_overwritten_or_deleted`; `bad_recipes_are_refused` (unknown command, arguments failing `check`, over 200 steps, a 65th recipe); `every_builtin_step_passes_the_check`.
- [ ] **Steps 2–5.**

### Task 8: What the page carries out: look, save, open, checkpoints

**Files:** Create `crates/alidian-core/src/agent/page.rs`. Modify `agent/mod.rs`. Test `crates/alidian-core/tests/agent_page.rs`.

**Interfaces — Produces** (agent tools, all through `Session::agent`):
- `look {view?, width?, marks?, grid?}` → `{"page": "look", "step", "view", "width", "marks": [{n, what, id, name, label, world, at: [u, v]}], "ticks": [{edge, at, text}]}` (`at` as fractions of the picture; `ticks` only from above and flat).
- `save {what, …}` → either `{"file": {"name", "text"}}` / `{"file": {"name", "base64"}}` or `{"page": "export"|"picture"|"report", "step", "name", …}`. `what`: `cloud {scene?, format}`, `measurements`, `drawing {format: geojson|dxf|obj}`, `result {result}`, `grid {result, grid}`, `labels`, `label-files {kind}`, `project`, `clips`, `metrics`, `package {task}`, `report`, `picture {scale?}`.
- `open {files: [{name, size}], as?, fresh?}` → `{"page": "open", "step", "as"}` after the level check; `as` worked out from the names when not given (`.alidian` project, images and world files orthophoto, a folder flag).
- `checkpoint` → `{"project": text, "clips": text}`; `restore {project, clips}` (level full) → restores, keeps every current result holding a put-back, answers with what it could not put back.

- [ ] **Step 1: tests:** `marks_number_everything_in_view` (a line, a box, a measurement, a clip; numbers 1.., places inside 0..1, things behind the camera left out); `ticks_only_from_above`; `saves_made_in_the_engine_come_back_whole` (each kind: name with the right extension, content equal to the engine's own function); `saves_the_page_makes_come_back_as_plans`; `open_is_gated_by_level_and_names_the_kind`; `a_checkpoint_round_trips_measurements_and_clips`; `restore_keeps_put_back_results_and_says_what_it_cannot` ; `restore_needs_full_control`; `look_and_save_are_refused_when_stopped`.
- [ ] **Steps 2–5.**

### Task 9: The Agents panel

**Files:** Create `crates/alidian-core/src/agent/panel.rs`. Modify `layout.rs` (`PANELS` 20, default dock tab), `panel.rs` (`panels()`), `command.rs` (`layout.show_agents`), `ui.rs` (`PANEL_SOURCES` + `agents`, status text "Agent connected: …"), `command_docs.rs`. Test `crates/alidian-core/tests/agent_panel.rs`.

- [ ] **Step 1: tests:** `the_panel_shows_the_switch_level_and_steps`; `stop_and_resume_buttons_swap`; `the_recipes_are_listed_with_run_and_delete` (built-in ones without delete); `recording_shows_its_state`; `how_to_connect_names_the_commands` (`alidian-mcp install`, `claude mcp add alidian -- alidian-mcp`, `agy mcp add alidian alidian-mcp`); `the_status_line_names_a_connected_agent_and_its_last_step`; `an_old_saved_layout_still_loads` (19-panel docks).
- [ ] **Steps 2–5.**

### Task 10: `alidian-mcp`: the crate, its folder and its files

**Files:** Create `crates/alidian-mcp/Cargo.toml`, `src/lib.rs`, `src/main.rs` (prints version only, for now), `src/config.rs`, `src/paths.rs`, `tests/paths.rs`. Modify root `Cargo.toml` (member; `[profile.mcp]`: inherits release, `panic = "unwind"`, `lto = "thin"`, `opt-level = "s"`, `strip = true`), `scripts/wsl-cargo.sh` unchanged.

**Interfaces — Produces:**
```rust
pub struct Config { pub home: PathBuf, pub folders: Vec<PathBuf>, pub port: u16, pub http_port: u16, pub origins: Vec<String>, pub secret: String }
impl Config { pub fn load(home: Option<PathBuf>) -> Result<Config, String>; }   // makes the folder, the file and a 32-byte hex secret on first run
pub struct Folders(Vec<PathBuf>);
impl Folders {
    pub fn existing(&self, asked: &str) -> Result<PathBuf, String>;            // a file or folder to read
    pub fn new_file(&self, asked: &str, fallback_name: &str) -> Result<PathBuf, String>;  // never an existing name
    pub fn list(&self, asked: Option<&str>, most: usize) -> Result<Value, String>;
}
```
- [ ] **Step 1: tests:** `the_first_run_makes_the_folder_and_a_secret` (and a second load reads the same secret); `a_relative_path_is_inside_the_default_folder`; `paths_outside_are_refused_with_the_folder_list` (`..`, an absolute path elsewhere, a link pointing out, `\\?\`, `CON`, a name with NUL); `an_allowed_extra_folder_works`; `a_new_file_never_takes_an_existing_name` (`a.csv`, `a (2).csv`, `a (3).csv`; no extension; a missing sub-folder is made inside the allowed folder only); `listing_is_capped_and_sorted`; `a_damaged_config_is_set_aside_not_overwritten`.
- [ ] **Steps 2–5.** Run with `-p alidian-mcp`.

### Task 11: The link: hub, page socket, peers

**Files:** Create `crates/alidian-mcp/src/wire.rs` (frames), `src/hub.rs`. Test `crates/alidian-mcp/tests/hub.rs` (a fake page built on `tokio-tungstenite`).

**Interfaces — Produces:**
```rust
pub struct Call { pub agent: String, pub tool: String, pub args: Value, pub files: Vec<PathBuf> }
pub struct Reply { pub value: Value, pub bytes: Option<Vec<u8>> }
#[derive(Clone)] pub struct Link { /* hub or peer, chosen and re-chosen at run time */ }
impl Link {
    pub async fn start(config: Arc<Config>, name: String) -> Link;
    pub async fn call(&self, call: Call, progress: &(dyn Fn(f64, &str) + Send + Sync), cancel: CancellationFlag) -> Result<Reply, String>;
    pub fn page(&self) -> Option<PageInfo>;      // version, hidden
}
```
Wire (text frames JSON, binary frames `[u32 id][u32 seq][bytes]`, little endian): to the page `{"id", "agent", "tool", "args"}`, `{"id", "cancel": true}`, `{"tick": 1}` (10 a second while the page says it is hidden), `{"agents": [names]}`; from the page `{"hello": {"version", "protocol": 1}}`, `{"hidden": bool}`, `{"id", "progress", "note"}`, `{"id", "got": seq}`, `{"id", "ok", "value" | "error", "bytes"?: n}`. Routes on the hub port: `GET /page` (Origin checked), `GET /peer?key=<secret>`. A call with no page answers "No Alidian tab is connected: open Alidian and switch on Allow agents in the Agents panel." A call unanswered for 120 s without progress fails with a message; progress resets the clock.

- [ ] **Step 1: tests:** `a_call_reaches_the_page_and_its_answer_comes_back`; `progress_arrives_before_the_answer`; `a_file_is_sent_in_chunks_with_acks` (5 MiB + 1 byte; the page gets it whole; never more than 32 chunks ahead of the acks); `bytes_come_back_from_the_page`; `a_foreign_origin_is_refused` (and no Origin at all refused for `/page`); `a_wrong_peer_key_is_refused`; `a_second_page_waits_its_turn` (Review Focus 1); `two_started_together_make_one_hub_and_one_peer_and_both_serve` (Review Focus 5); `when_the_hub_goes_a_peer_takes_over`; `a_lost_page_fails_calls_in_flight_with_a_plain_message`; `ticks_go_only_to_a_hidden_page`; `cancel_reaches_the_page_and_ends_the_call`; `an_oversized_message_from_the_page_is_dropped_not_fatal`; `protocol_mismatch_is_said`.
- [ ] **Steps 2–5.**

### Task 12: The MCP protocol and stdio

**Files:** Create `crates/alidian-mcp/src/mcp.rs`, `src/stdio.rs`. Test `crates/alidian-mcp/tests/mcp.rs`.

**Interfaces — Produces:**
```rust
pub trait Tools: Send + Sync { fn list(&self) -> Value; fn prompts(&self) -> Value; fn prompt(&self, name: &str, args: &Value) -> Result<Value, String>;
    fn call<'a>(&'a self, name: &'a str, args: Value, ctx: Ctx) -> BoxFuture<'a, Result<Vec<Content>, String>>; }
pub enum Content { Text(String), Image { png: Vec<u8> } }
pub struct Ctx { pub client: String, pub progress: Progress, pub cancel: CancellationFlag }
pub struct Server { /* … */ }
impl Server { pub fn new(tools: Arc<dyn Tools>) -> Server;
    /// One message in; answers and notifications out through `out`. Requests run concurrently.
    pub async fn handle(&self, session: &Session, message: Value, out: mpsc::Sender<Value>); }
pub async fn serve_stdio(server: Arc<Server>) -> Result<(), String>;   // one JSON object a line; logs to stderr only
```
Versions accepted: `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05` (the client's when listed, else the newest). Methods: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`, `prompts/list`, `prompts/get`, `notifications/cancelled`; `resources/list` and `resources/templates/list` answer empty; anything else `-32601`. A tool's failure is a result with `isError: true`, never a protocol error. The client's name (from `clientInfo`) becomes the agent's name.

- [ ] **Step 1: tests:** `initialize_negotiates_the_version` (each listed version echoed; an unknown one gets the newest); `tools_are_listed_with_schemas`; `a_tool_call_answers_with_content`; `a_failed_tool_is_an_error_result`; `an_unknown_method_is_32601_and_a_notification_gets_no_answer`; `bad_json_is_32700_and_a_batch_is_refused_cleanly`; `progress_notifications_carry_the_token_and_come_first`; `cancel_stops_a_running_call`; `ping_answers`; `a_request_before_initialize_is_still_answered`; `stdio_reads_lines_and_writes_lines` (through pipes; a line of 65 MiB is refused without ending the server) (Review Focus 4).
- [ ] **Steps 2–5.**

### Task 13: The fourteen tools and checkpoints

**Files:** Create `crates/alidian-mcp/src/tools.rs`, `src/checkpoint.rs`. Test `crates/alidian-mcp/tests/tools.rs` (fake page that plays the engine's replies).

**Interfaces — Consumes:** `Link::call`, `Folders`, the engine's tools of Tasks 3, 5, 7, 8. **Produces:** `pub struct AlidianTools` implementing `Tools`: `alidian_status`, `alidian_commands`, `alidian_run`, `alidian_read`, `alidian_files`, `alidian_open`, `alidian_save`, `alidian_look`, `alidian_pointer`, `alidian_key`, `alidian_wait`, `alidian_query`, `alidian_recipe`, `alidian_checkpoint`; the `instructions` text; prompts `topo_survey`, `clean_and_classify`, `volumes`, `inspection`. `checkpoint::Store { fn save(&self, note, project, clips) -> Result<Option<Entry>>, fn list(), fn read(id) }` (identical content skipped, the newest 100 kept, names `YYYYMMDD-HHMMSS-n.json`).

- [ ] **Step 1: tests:** `status_without_a_tab_says_how_to_connect`; `run_takes_a_checkpoint_first_when_the_project_changed` (and none when `rev` is unchanged); `open_reads_inside_the_folder_and_sends_the_bytes` (name, size, modified time; a path outside refused before anything is sent; a folder sends its files with their places); `save_writes_what_the_engine_made_and_never_overwrites`; `save_takes_bytes_the_page_made`; `look_returns_a_picture_and_the_marks`; `wait_reports_progress_and_ends_when_idle` (and at its timeout says how far each job is; Stop ends it with the stop message) (Review Focus 2); `query_asks_then_waits_for_the_answer`; `a_recipe_runs_over_files` (open, wait, run, wait, save the kinds asked into `out/<stem>/`, close; a failure on one file is reported and the next still runs); `recipes_are_mirrored_to_files`; `checkpoints_are_listed_and_restored`; `every_tool_has_a_schema_that_refuses_unknown_arguments`.
- [ ] **Steps 2–5.**

### Task 14: Streamable HTTP

**Files:** Create `crates/alidian-mcp/src/http.rs`. Test `crates/alidian-mcp/tests/http.rs`.

**Interfaces — Produces:** `pub async fn serve_http(server: Arc<Server>, config: Arc<Config>) -> Result<SocketAddr, String>`: `POST /mcp/<secret>`: a notification or response → `202`; a request → `application/json`, or `text/event-stream` when it is a `tools/call` carrying a progress token (progress events, then the answer); `Mcp-Session-Id` given at `initialize` and required after (unknown → `404`); `GET` → `405`; `DELETE` ends the session; a present `Origin` not in `--http-origin` → `403`; any other path → `404`; a body over 64 MiB → `413`.

- [ ] **Step 1: tests:** `a_call_over_http_answers_json`; `progress_comes_as_events_then_the_answer`; `the_secret_path_is_needed`; `a_browser_origin_is_refused`; `sessions_are_kept_and_ended`; `notifications_get_202`; `get_is_405`; `too_large_is_413`.
- [ ] **Steps 2–5.**

### Task 15: `install`, `uninstall`, `doctor`, the command line

**Files:** Create `crates/alidian-mcp/src/install.rs`, `src/doctor.rs`. Modify `src/main.rs` (arguments: none = stdio; `--http`, `--port`, `--http-port`, `--allow`, `--origin`, `--http-origin`, `--home`; `install [--only a,b]`, `uninstall`, `doctor`, `--help`, `--version`). Test `crates/alidian-mcp/tests/install.rs`.

**Interfaces — Produces:** `pub fn install(env: &Env, only: &[String]) -> Vec<Outcome>` where `Env { home, path_dirs, exe, run: &dyn Fn(&str, &[&str]) -> Result<String, String> }` (tests pass a fake `run` and a temp home). Agents: Claude Code (`claude mcp add --scope user alidian -- <exe>`; `claude mcp remove --scope user alidian`), Antigravity (`agy mcp add alidian <exe>`; `agy mcp remove alidian`), Cursor (`~/.cursor/mcp.json`, `mcpServers.alidian`), VS Code (user `mcp.json`, `servers.alidian`), Gemini CLI (`~/.gemini/settings.json`, `mcpServers.alidian`, only when `gemini` is on the path), Codex (`~/.codex/config.toml`, section `[mcp_servers.alidian]`).

- [ ] **Step 1: tests:** `only_agents_that_are_there_are_touched`; `a_json_config_keeps_its_other_servers_and_gets_a_backup_once`; `installing_twice_changes_nothing_the_second_time`; `a_config_that_cannot_be_read_is_left_alone_and_said`; `codex_toml_gets_one_section_and_keeps_the_rest`; `uninstall_takes_only_our_entry`; `only_limits_the_agents`; `doctor_says_each_thing_in_plain_words` (no hub; hub and no page; page with agents stopped; all well); `help_lists_every_option`.
- [ ] **Steps 2–5.**

### Task 16: The page's carrier, and the journey with the real program

**Files:** Create `apps/web/src/engine/agent.ts`, `apps/web/tests/agents.spec.ts`, `scripts/build-mcp.sh`. Modify `crates/alidian-wasm/src/lib.rs` (`agent(json) -> String`, `agent_done`, `agent_connected`), `apps/web/src/components/Stage.tsx` (start the carrier, share the tick), `apps/web/src/engine/bridge.ts` (exports asked for by an agent go to it, not to a download; `fresh`), `apps/web/src/engine/import.worker.ts` + `crates/alidian-wasm/src/importer.rs` (`fresh` drops the kept index before reading), `apps/web/src/engine/store.ts` (topic type).

**Interfaces — Consumes:** the wire of Task 11, `Session::agent`. **Produces:** `startAgent(engine, bridge, pulse): () => void`.

- [ ] **Step 1: the journey first** (`agents.spec.ts`, the test starts `alidian-mcp.exe --http` with `ALIDIAN_HOME` in a temp folder and its own ports, and speaks MCP to it over HTTP): allow agents at full level; `alidian_status` sees the tab; `alidian_open` a LAS file written into the temp folder; `alidian_wait`; `alidian_run analysis.run {summary}`; `alidian_wait`; `alidian_read analysis` has the result; `alidian_query classes` equals the file's; `alidian_run measure.add`; `alidian_look {marks: true}` returns a PNG that is not blank and one mark; `alidian_save` the measurements and the cloud as LAS (the file on disk reads back with the same point count); `alidian_checkpoint` list has entries; restore puts back a deleted measurement; the Agents panel lists the steps; Stop refuses the next call; with agents off the socket closes and calls say so.
- [ ] **Step 2:** build the Windows program (`bash scripts/build-mcp.sh`), run the test: fails (no carrier).
- [ ] **Step 3:** implement the bindings and `agent.ts`.
- [ ] **Step 4:** `bash scripts/win.sh wasm`, the journey, then the whole browser suite and the Rust suite.
- [ ] **Step 5:** commit, push.

### Task 17: Hidden tabs, marked pictures, fresh opens, recipes over files

**Files:** Modify `apps/web/src/engine/agent.ts`, `apps/web/tests/agents.spec.ts` (second test), `apps/web/tests/tour.mjs` (state `20-agents`).

- [ ] **Step 1: tests:** `work goes on while the tab is hidden` (the page is told it is hidden through `document.visibilityState` override and its animation frames are stopped; open and summary still finish through the hub's ticks); `marks are painted on the picture and edge ticks from above` (the pixel at a mark's place differs from the same picture without marks); `a large cloud changed by an analysis opens from its source with fresh` (classes back to the file's); `a recorded recipe replays over two files and saves each file's results` (`out/<stem>/` holds the kinds asked).
- [ ] **Steps 2–5.**

### Task 18: Builds people can download, and the guide

**Files:** Create `docs/mcp.md`, `apps/web/public/downloads/alidian-mcp-windows-x64.exe`, `apps/web/public/downloads/alidian-mcp-linux-x64`. Modify `scripts/build-mcp.sh`, `crates/alidian-core/src/agent/panel.rs` (download links), `docs/superpowers/specs/2026-12-13-alidian-design.md` (share row), `apps/web/public/third-party-notices.txt` (the new crates).

- [ ] **Step 1: tests:** `the_panel_links_the_downloads` (Rust); browser: both download paths answer `200` with a size over 1 MB; `alidian-mcp.exe --version` prints the workspace version.
- [ ] **Steps 2–5.**

### Task 19: Real agents

**Files:** Create `scripts/mcp-check.cjs` (drives the official MCP Inspector's command line against stdio and HTTP: initialize, list, a call). No product code unless a check fails.

- [ ] **Step 1:** Inspector over stdio and over HTTP: tools listed (14), `alidian_status` answers. **Step 2:** `alidian-mcp install --only claude,agy`; `claude mcp list` and `agy mcp list` show `alidian` connected. **Step 3:** with the Alidian tab open and agents allowed, one real call from each (`claude -p`, `agy -p`): "use alidian_status" answers with the tab's version. **Step 4:** anything that fails becomes a failing test in the owning task's file, then a fix. **Step 5:** commit, push; write the results into the ledger.

### Task 20: Close the block

- [ ] Whole Rust suite and whole browser suite green; share row at the end of the block; memory file updated; the final review on the most capable model with the Review Focus list and the ledger's rulings; one fix pass, each fix test-first; rulings and deferred minors added to `docs/superpowers/2026-12-16-rulings-and-deferred-minors.md`; the workspace deleted.

## Self-review (done while writing)

- Spec coverage: goals 1–7, the fourteen tools, strict arguments, the safety net (T8, T13), hidden tabs (T11 ticks, T17), the seven additions (queries T5, marks T8/T17, recipes T7/T13/T17, panel and levels T3/T9, setup T15, log T4, progress T11–T14), distribution (T18), real clients (T19).
- Two spec items change shape, each a ruling for the ledger: `scene.forget_index` becomes the `fresh` option of `alidian_open` (the page knows a kept index only when it opens the file); `seg.paint`'s `ground_only` becomes `classes`.
- Names used across tasks were checked against each other: `Session::agent`, `agent_done`, `note_step`, `Link::call`, `Folders::new_file`, `Tools::call`, `AlidianTools`.
