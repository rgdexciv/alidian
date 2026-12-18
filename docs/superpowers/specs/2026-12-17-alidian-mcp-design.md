# Alidian MCP: AI agents drive Alidian — design

Date: 2026-12-17. Status: approved by the owner on 2026-12-17, with the seven
additions of the section "Additions the owner approved".

## Why

The owner wants AI agents (Claude Code, Antigravity `agy`, ChatGPT, and any
other agent that speaks MCP) to control everything Alidian does, so an agent
can carry out survey work end to end: open scans, clean and classify them,
build terrain, measure, report and save. Other people will use Alidian and
this server on their own computers, so nothing may assume the owner's PC.

## Goals

1. One local program, `alidian-mcp`, that any MCP client can connect to:
   local clients over stdio, web clients over Streamable HTTP.
2. Full control of the open Alidian tab: every one of the 275 commands, all 20
   topics read as data (the "panels" topic holds every panel's widgets),
   opening files from disk, every export written to disk, clicks, drags,
   keys, and a screenshot of the view.
3. Agents can do what today needs mouse clicks (the 21 click-only tools:
   measuring, drawing, boxes, painting, picking, linking) by giving
   coordinates instead.
4. Every command explains its own arguments, from the Rust command table, so
   the help an agent reads always matches the running app.
5. A safety net: anything an agent changes in the project can be taken back.
6. Tuned first for survey pipelines (the owner's pick, by my recommendation:
   agents are strongest at multi-step jobs with numbers): open → clean →
   classify → DTM → contours, volumes, inspections → report → save.
7. Agents read the cloud as numbers (queries), see marked pictures, run and
   record recipes, and report progress; the user sees every agent step in an
   Agents panel, can stop it, and chooses how much agents may do; the project
   keeps a processing log; setting it up is one command.

## Non-goals (this build)

- Batch mode (the engine running with no browser). It is the next block and
  will reuse the same tools; this build must not block it.
- A macOS build of `alidian-mcp` (Windows and Linux first).
- Setting up tunnels for the user, accounts, logins, or any server of ours.
- A chat panel inside Alidian.

## Anti-goals (would make it a failure even if it works)

- Scan data leaving the computer by default. Only a tunnel the user starts
  themselves may expose the HTTP endpoint.
- An agent reading or writing files outside the folders allowed to it.
- A web page other than Alidian able to drive the server.
- Silent agent work: the user must see that an agent is connected and what it
  last did.
- Any change to how Alidian behaves for people who never switch agents on.

## Constraints (carried from the project)

- Rust does the deciding; TypeScript only carries messages and displays.
  The server is Rust. The page side is one small bridge file.
- Rust builds only in Kali WSL (`bash scripts/win.sh cargo …`).
- Crates only under permissive licences, versions at least two weeks old.
  Chosen: `tokio`, `axum` (MIT, with its WebSocket support),
  `tokio-tungstenite` (MIT), `dirs` (MIT/Apache-2.0), `base64`
  (MIT/Apache-2.0), `serde_json`.
- The MCP protocol itself is written in the crate, not taken from an SDK. It
  is small for a tools server (JSON-RPC 2.0: initialize, ping, tools,
  prompts, progress, cancel; over stdio and Streamable HTTP), the official
  Rust SDK's newest line is days old, and the build machine is short of
  disk and memory. (My call. Cost if wrong: a client that needs a protocol
  corner we skipped. Guard: tests with three independent real clients, the
  official MCP Inspector, Claude CLI and `agy`, over both stdio and HTTP.)
- No panics on data from the page, files or the network (no unwrap, expect,
  unchecked indexing, or unbounded allocation).
- No logins. No licence file.
- Commit and push after each task.

## Approaches considered

1. **Bridge to the open tab (picked).** `alidian-mcp` talks to the Alidian page
   over a local WebSocket; the page runs each call on the same engine the
   user sees. Covers 100% of what the user can do, including screenshots.
   Costs: the tab must stay open; the page needs a small bridge.
2. **Engine without a browser.** `alidian-mcp` links `alidian-core` and works
   alone. Covers all data work but nothing visual (drawing is WebGL in the
   browser). Kept for batch mode, next block.
3. **Expose each of the 275 commands as its own MCP tool.** Rejected: agents
   choose badly among hundreds of tools, and the list would drift from the
   app. A small set of tools plus a searchable command list instead.

## The design

### Shape

```
MCP client (Claude CLI, agy, Cursor, …) ──stdio──┐
web client (ChatGPT via the user's tunnel) ─HTTP─┤
                                                 ▼
                                   alidian-mcp (Rust, this PC)
                                                 │ WebSocket, 127.0.0.1
                                                 ▼
                                   the open Alidian tab (agent bridge)
                                                 │
                                   the same Rust engine the user sees
```

### `alidian-mcp`, the program

- New crate `crates/alidian-mcp`, a native binary (not built for wasm).
- `alidian-mcp` with no arguments speaks MCP over stdio (what `claude mcp add`
  and `agy mcp add` run).
- `alidian-mcp --http` also serves MCP over Streamable HTTP on
  `127.0.0.1:<port>`, at a secret path (`/mcp/<random>`) made on first run
  and kept in the config file. That is what a user's tunnel points at for
  ChatGPT. It never listens on anything but 127.0.0.1.
- **One hub, many clients.** Several agents may run at once (Claude and agy
  each start their own `alidian-mcp`). The page connects to one fixed local
  port (47130 unless configured). The first `alidian-mcp` to bind it is the
  hub; any later one passes its calls through the hub. When the hub exits,
  a waiting one takes the port and the page reconnects (it retries every
  2 s while agents are allowed).
- The page's WebSocket is accepted only from Alidian's own origins:
  `https://alidian.vercel.app`, `http://localhost:5190`,
  `http://127.0.0.1:5190`, plus any given with `--origin` (for people who host
  Alidian themselves). Browsers set the Origin header, so another website open
  in the browser cannot connect.

### Files

- Default folder, the same on every computer: `Alidian` in the user's home
  folder (`C:\Users\<name>\Alidian`, `/Users/<name>/Alidian`, `/home/<name>/Alidian`,
  from `dirs::home_dir()`). Made on first run. Not `Documents`: on Windows,
  OneDrive often moves Documents into the cloud (it does on the owner's PC),
  which would upload every export and checkpoint by default.
- More folders with `--allow <dir>` (repeatable) or a `folders` list in the
  config file `~/Alidian/alidian-mcp.json`.
- Every path is resolved (`..` and links followed) and refused unless it is
  inside an allowed folder.
- Saving never overwrites: an existing name gets ` (2)`, ` (3)`, … added.
- Opening sends the file's bytes to the page in chunks; the page opens them
  exactly like a dropped file (large files take the same indexed path).
  Folders (KITTI, nuScenes) are sent as their file lists the same way.

### Tools (14)

| Tool | Does |
|---|---|
| `alidian_status` | Connected tab or not, Alidian version, open clouds, running jobs, allowed folders |
| `alidian_commands` | Search the commands by words or group; each with title, arguments (name, type, required, meaning), an example, keys, and whether it needs a cloud |
| `alidian_run` | Run one command with arguments; returns Alidian's own message, or its error |
| `alidian_read` | Read one topic as JSON (all 20, including "panels", which holds every panel's widgets) |
| `alidian_files` | List files and folders inside the allowed folders |
| `alidian_open` | Open a cloud, folder, project, labels, orthophoto or control-point file |
| `alidian_save` | Any export to a path: clouds (LAS/LAZ/E57/PLY/PCD/XYZ), drawings (GeoJSON/DXF/OBJ), measurements and results (CSV), grids (ASC), labels (KITTI/nuScenes), the report (HTML), the project, the view (PNG) |
| `alidian_look` | A PNG of the view (or one of the split views), scaled to at most 1600 px wide; with `marks`, numbered marks on everything in view and the list of what each number is |
| `alidian_query` | Numbers from the cloud itself: height at a place, the points inside a box or outline (count, per class, height range), a section along a line, the nearest point, class counts |
| `alidian_recipe` | List, show, run, record, save and delete recipes (a pipeline in one call) |
| `alidian_pointer` | Click, double-click or drag, at screen pixels or at world coordinates |
| `alidian_key` | Press a key chord, as the user would |
| `alidian_wait` | Wait until loading and analyses are done (or a timeout), then report what finished or failed |
| `alidian_checkpoint` | List, save or restore safety-net checkpoints |

The server's MCP `instructions` text is a short guide for agents, written
around survey pipelines: open, `alidian_wait`, the Survey commands in order,
reading results from panels, saving outputs, and checking with `alidian_look`.

### Command help from the Rust command table

- Each command spec in `crates/alidian-core/src/command.rs` gains its
  arguments (name, type, required, one line of meaning) and one example.
- A test runs every command's example in a fixture session and fails if
  Alidian answers that an argument is missing, unknown or of the wrong kind.
  The help cannot drift from the code without a test going red.
- The engine gives the list as JSON; the page hands it to `alidian-mcp`, so
  the help always matches the version of Alidian that is open.

### New commands for click-only work (Rust, `alidian-core`)

- `measure.add` — `{kind, points, name?}` — any of the 7 measurement kinds.
- `draw.add` — `{shape, name?, label?}` — polyline, polygon, arc, spline or
  box (centre, size, heading); labelled boxes are how annotation is done.
- `seg.paint` — `{inside: box | polygon, label, ground_only?}` — paint every
  point of the cloud inside a shape, whatever the camera shows. The brush
  only reaches the parts loaded at the current zoom, so this runs as a
  worker job over all parts (like an analysis) and is recorded as one undo
  step when it finishes. (My call: an agent's result must not depend on
  where the camera happens to be.)
- `view.frame` — `{min, max}` or `{center, radius}` — frame a place in the
  view, so an agent can look at what it is working on.

`measure.add`, `draw.add` and `view.frame` go through the same code as the
clicks, so they are undone and saved the same way.

### Strict arguments on the agent path

Commands quietly ignore unknown arguments and fall back on defaults when an
optional one has the wrong type; fine for the page, a trap for an agent that
misspells a name. Calls from agents are checked against the command's
documented arguments first: an unknown name or a wrong type is refused with
the list of what the command takes. The page's own calls are unchanged.

### Safety net

What can be taken back, and how:

| Change | Taken back by |
|---|---|
| Drawings, boxes, painted points, labels | Alidian's undo (`edit.undo`), as today |
| Measurements, clips, results list, the rest of the project | Checkpoints (below) |
| Point changes: classify, denoise, colour from photo, a move | `analysis.undo`, the last 4 per cloud, as today |
| A closed cloud | Opening its file again |

- Before every agent call that can change anything (`alidian_run`,
  `alidian_pointer`, `alidian_key`, `alidian_open`), `alidian-mcp` saves a checkpoint:
  the project file plus the clips, in `~/Alidian/checkpoints/` (the newest 100
  kept, identical ones skipped).
- `alidian_checkpoint restore` puts one back, but never drops a result that
  holds a cloud's put-back: those stay, so `analysis.undo` keeps working. It
  then says plainly what a checkpoint cannot put back (point changes made
  since, beyond what `analysis.undo` still holds).
- Large clouds keep their index in browser storage, found by name, size and
  date, so a changed large cloud opens changed again. A new command,
  `scene.forget_index {name}`, drops that kept index so the next open reads
  the untouched source file. (My call.)
- Alidian never writes to source files, so the original scan on disk is
  always there.

### When the tab is hidden

The page drives the engine from animation frames, and browsers stop those
when the tab is hidden or the window is covered. While an agent is
connected, a small timer in a worker keeps the engine stepping (loading
parts, starting analyses) even when hidden, and `alidian_look` draws a frame on
demand before taking the picture. `alidian_status` reports when the tab is
hidden. (My call: an agent's job must not stall because a terminal covers
the browser.)

### The page side

- An "Allow agents" switch in Settings, off by default, kept as a Rust
  setting like the others. Off means no connection is ever attempted.
- `apps/web/src/engine/agent.ts` (small): connects to the local hub,
  passes each call to the engine (`run`, `snapshot`, `pointer`, `key`, the
  export functions, opening bytes as a file, the picture), returns results.
  Nothing is decided in it.
- While an agent is connected the status line shows "Agent connected" and
  the last thing it did.
- Chromium browsers ask once whether the Alidian site may reach the computer's
  local network (Local Network Access). Alidian explains this the first time
  agents are switched on.
- Settings → Agents shows the connect line for Claude CLI, `agy`, Cursor,
  VS Code and ChatGPT, and where to download `alidian-mcp`.

### Getting `alidian-mcp` to other people

Built for Windows x86-64 (cross-compiled from WSL with mingw-w64) and
Linux x86-64, and served from the Alidian site's downloads, linked from
Settings → Agents. macOS later, through a GitHub Actions build. (My call;
revisit if binary size in the repository becomes a problem.)

### Testing

- Rust: the tools against a fake page over a real WebSocket (call, reply,
  errors, timeouts, chunked files); the folder guard (escapes, links, names
  that exist); hub and pass-through with two servers, hub exit and takeover;
  Origin refusal; every command's example; strict arguments refusing
  unknown names and wrong types; the new commands (`seg.paint` reaching
  parts not loaded); checkpoint save and restore round-trips measurements
  and clips and keeps put-back results.
- Browser: with agents allowed, a test client connects through the hub and
  runs a survey pipeline: open a file, classify, DTM, read the result, save
  the grid, take a picture, restore a checkpoint; the same pipeline with the
  tab hidden; `scene.forget_index` making a changed large cloud open from
  its source again.
- A real check with `claude mcp add` and `agy mcp add` before the block ends,
  over stdio and over HTTP, and with the official MCP Inspector.
- The additions: each query against a cloud whose answer is known by
  construction, with parts not loaded; marks numbered the same in the list
  and on the picture; a recipe recorded by hand and replayed on a second
  file; each level refusing what it must and allowing what it must; Stop
  ending a wait and refusing the next call; `install` editing a config that
  already holds other servers without touching them, twice running the same;
  the log in the project and in the report; progress notifications arriving
  before the answer.

## Additions the owner approved (2026-12-17)

### 1. Queries: the cloud as numbers

Agents judge pictures poorly and numbers well. `alidian_query` asks the cloud
itself, every point of it (not only the parts loaded for the view), in the
cloud's worker like an analysis, and answers with numbers:

| Query | Answers |
|---|---|
| `height` `{at: [x, y], radius?}` | Lowest, highest and mean height of the points near a place, ground height when the cloud is classified, how many points |
| `region` `{box | polygon, z?}` | Count, counts per class, height range and mean, the bounds actually filled, point density |
| `section` `{line, width?, step?}` | Distance along the line against lowest, highest and ground height, a row every `step` |
| `nearest` `{to: [x, y, z]}` | The nearest point: its place, distance, class, intensity and colour when it has them |
| `classes` `{}` | Points per class for the whole cloud |
| `sample` `{box | polygon, count?}` | Up to 1,000 points spread evenly through the place, with their attributes |

A query never changes anything, adds nothing to Results, and its answer is
capped (rows and points) so it cannot flood an agent.

### 2. Marked pictures

`alidian_look {marks: true}` draws a small numbered mark at every drawn object,
box, measurement and clip in view, and returns beside the picture the list:
number, what it is, its id, name, label, where it is in the world and on the
picture. The numbering and the places come from the engine; the page only
paints the marks onto the copy of the picture it sends (the view itself is
not changed). With `grid: true` the picture carries world coordinates along
its edges when the view is from above.

### 3. Recipes, and record and replay

- A recipe is a named list of steps: commands with their arguments, written
  for "the cloud being worked on" instead of a fixed cloud, so it runs on any
  file. Alidian waits for each step's work (loading, analyses) before the next,
  stops at the first failure and says which step failed and why.
- Built in: "Topo survey" (clean noise, classify, DTM, contours),
  "Clean and classify", "Volumes against a level", "Inspection report".
- Recording: start, do the work by hand, stop and name it. Commands are
  recorded with their arguments; things made with the mouse are recorded as
  their coordinate commands (`measure.add`, `draw.add`); view and layout
  changes are left out; a brush stroke is not recorded and the recipe says so.
- Recipes are kept with the settings, shown in the Agents panel (run, delete,
  save as a file), and `alidian-mcp` keeps them as files in `~/Alidian/recipes/`
  so they travel between computers and agents.
- `alidian_recipe run {name, files?}` runs one on the open cloud, or on each
  file of a list in turn (open, run, save what the recipe says, close).

### 4. The Agents panel, Stop, and three levels

- A new panel, Agents: the "Allow agents" switch, who is connected (each
  agent's name as it gave it), a live list of steps (time, agent, what it
  did, Alidian's answer or error), a Stop button, the recipes, and how to
  connect.
- **Stop** refuses every agent call from that moment, ends a recipe or wait
  in progress, and stays in force until the user presses Resume. A running
  analysis is cancelled the way the user would cancel it.
- **Levels**, the user's choice, kept as a setting; the default for a new
  user is Work:
  - *Look only*: read topics, queries, pictures, list files.
  - *Work*: everything except what destroys: closing clouds, deleting or
    clearing, replacing the project, restoring a checkpoint, changing
    settings or keys. Each command says in the command table whether it
    destroys.
  - *Full control*: everything the user can do. (The owner uses this.)
- The level is enforced in the engine (Rust), on every call, not in the
  server: a changed or foreign server cannot get past it.

### 5. Setup in one command

- `alidian-mcp install` registers the server with every agent it finds: Claude
  Code (`claude mcp add`), Antigravity (`agy mcp add`), Cursor
  (`~/.cursor/mcp.json`), VS Code (its user `mcp.json`), Gemini CLI
  (`~/.gemini/settings.json`), Codex CLI (`~/.codex/config.toml`). It changes
  only its own entry, keeps a copy of any file it edits beside it, and says
  what it did for each. `alidian-mcp uninstall` takes the entries out again.
- `alidian-mcp doctor` checks, and says in plain words what is wrong: the
  folder and config, the port, whether a hub is running, whether an Alidian tab
  is connected and its version, whether agents are allowed, stopped, and at
  what level.
- `alidian-mcp --help` and `--version`.

### 6. The processing log

- The project keeps a log of every step that changed the data: when, who
  (the user's name from the work panel, or the agent's name), what (the
  command, its arguments, Alidian's answer). It is saved in the project file,
  survives reloads, and is capped at the newest 2,000 entries.
- The report prints it as "How this was made", so a deliverable shows its
  own processing, and a later agent session can read where the last stopped.
- View, layout and selection changes are not logged.

### 7. Progress on long jobs

Tools that wait (`alidian_open`, `alidian_wait`, `alidian_query`, `alidian_recipe`,
`seg.paint` through `alidian_run`) send MCP progress notifications when the
client asks for them: a fraction and a line of text ("Classify 40%"). When
a wait times out the answer says how far each job has come.

## Left to the builder

Port fallback when 47130 is taken by something else; the exact chunk size
for files; the wording of the instructions text; how `alidian_commands` ranks
search results; the PNG scaling method; checkpoint file names.

## Open for the owner

None blocking. The owner chose: full control; a default folder that works on
anyone's computer; live first, batch later; and asked me to pick the first
job (survey pipelines).

Calls I made after the builder check, for the owner to look over: the
default folder is `~/Alidian`, not `Documents` (OneDrive); `seg.paint` paints
every point, as a worker job; agent calls get strict argument checking;
checkpoints keep put-back results, point changes stay with
`analysis.undo`, and `scene.forget_index` is added; the engine keeps
stepping for agents when the tab is hidden; 20 topics (an earlier count of
32 was wrong). After the owner's approval: the protocol is written in the
crate (no SDK); the default level for a new user is Work, and Stop holds
until Resume.
