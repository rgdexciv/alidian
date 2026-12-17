# Datum MCP: AI agents drive Datum — design

Date: 2026-12-17. Status: draft for the owner's approval.

## Why

The owner wants AI agents (Claude Code, Antigravity `agy`, ChatGPT, and any
other agent that speaks MCP) to control everything Datum does, so an agent
can carry out survey work end to end: open scans, clean and classify them,
build terrain, measure, report and save. Other people will use Datum and
this server on their own computers, so nothing may assume the owner's PC.

## Goals

1. One local program, `datum-mcp`, that any MCP client can connect to:
   local clients over stdio, web clients over Streamable HTTP.
2. Full control of the open Datum tab: every one of the 275 commands, all 20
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

## Non-goals (this build)

- Batch mode (the engine running with no browser). It is the next block and
  will reuse the same tools; this build must not block it.
- A macOS build of `datum-mcp` (Windows and Linux first).
- Setting up tunnels for the user, accounts, logins, or any server of ours.
- A chat panel inside Datum.

## Anti-goals (would make it a failure even if it works)

- Scan data leaving the computer by default. Only a tunnel the user starts
  themselves may expose the HTTP endpoint.
- An agent reading or writing files outside the folders allowed to it.
- A web page other than Datum able to drive the server.
- Silent agent work: the user must see that an agent is connected and what it
  last did.
- Any change to how Datum behaves for people who never switch agents on.

## Constraints (carried from the project)

- Rust does the deciding; TypeScript only carries messages and displays.
  The server is Rust. The page side is one small bridge file.
- Rust builds only in Kali WSL (`bash scripts/win.sh cargo …`).
- Crates only under permissive licences, versions at least two weeks old.
  Chosen: `rmcp` (Apache-2.0, the official MCP Rust SDK), `tokio`, `axum`
  (MIT), `tokio-tungstenite` (MIT), `dirs` (MIT/Apache-2.0), `serde_json`.
- No panics on data from the page, files or the network (no unwrap, expect,
  unchecked indexing, or unbounded allocation).
- No logins. No licence file.
- Commit and push after each task.

## Approaches considered

1. **Bridge to the open tab (picked).** `datum-mcp` talks to the Datum page
   over a local WebSocket; the page runs each call on the same engine the
   user sees. Covers 100% of what the user can do, including screenshots.
   Costs: the tab must stay open; the page needs a small bridge.
2. **Engine without a browser.** `datum-mcp` links `datum-core` and works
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
                                   datum-mcp (Rust, this PC)
                                                 │ WebSocket, 127.0.0.1
                                                 ▼
                                   the open Datum tab (agent bridge)
                                                 │
                                   the same Rust engine the user sees
```

### `datum-mcp`, the program

- New crate `crates/datum-mcp`, a native binary (not built for wasm).
- `datum-mcp` with no arguments speaks MCP over stdio (what `claude mcp add`
  and `agy mcp add` run).
- `datum-mcp --http` also serves MCP over Streamable HTTP on
  `127.0.0.1:<port>`, at a secret path (`/mcp/<random>`) made on first run
  and kept in the config file. That is what a user's tunnel points at for
  ChatGPT. It never listens on anything but 127.0.0.1.
- **One hub, many clients.** Several agents may run at once (Claude and agy
  each start their own `datum-mcp`). The page connects to one fixed local
  port (47130 unless configured). The first `datum-mcp` to bind it is the
  hub; any later one passes its calls through the hub. When the hub exits,
  a waiting one takes the port and the page reconnects (it retries every
  2 s while agents are allowed).
- The page's WebSocket is accepted only from Datum's own origins:
  `https://datum-lime.vercel.app`, `http://localhost:5190`,
  `http://127.0.0.1:5190`, plus any given with `--origin` (for people who host
  Datum themselves). Browsers set the Origin header, so another website open
  in the browser cannot connect.

### Files

- Default folder, the same on every computer: `Datum` in the user's home
  folder (`C:\Users\<name>\Datum`, `/Users/<name>/Datum`, `/home/<name>/Datum`,
  from `dirs::home_dir()`). Made on first run. Not `Documents`: on Windows,
  OneDrive often moves Documents into the cloud (it does on the owner's PC),
  which would upload every export and checkpoint by default.
- More folders with `--allow <dir>` (repeatable) or a `folders` list in the
  config file `~/Datum/datum-mcp.json`.
- Every path is resolved (`..` and links followed) and refused unless it is
  inside an allowed folder.
- Saving never overwrites: an existing name gets ` (2)`, ` (3)`, … added.
- Opening sends the file's bytes to the page in chunks; the page opens them
  exactly like a dropped file (large files take the same indexed path).
  Folders (KITTI, nuScenes) are sent as their file lists the same way.

### Tools (12)

| Tool | Does |
|---|---|
| `datum_status` | Connected tab or not, Datum version, open clouds, running jobs, allowed folders |
| `datum_commands` | Search the commands by words or group; each with title, arguments (name, type, required, meaning), an example, keys, and whether it needs a cloud |
| `datum_run` | Run one command with arguments; returns Datum's own message, or its error |
| `datum_read` | Read one topic as JSON (all 20, including "panels", which holds every panel's widgets) |
| `datum_files` | List files and folders inside the allowed folders |
| `datum_open` | Open a cloud, folder, project, labels, orthophoto or control-point file |
| `datum_save` | Any export to a path: clouds (LAS/LAZ/E57/PLY/PCD/XYZ), drawings (GeoJSON/DXF/OBJ), measurements and results (CSV), grids (ASC), labels (KITTI/nuScenes), the report (HTML), the project, the view (PNG) |
| `datum_look` | A PNG of the view (or one of the split views), scaled to at most 1600 px wide |
| `datum_pointer` | Click, double-click or drag, at screen pixels or at world coordinates |
| `datum_key` | Press a key chord, as the user would |
| `datum_wait` | Wait until loading and analyses are done (or a timeout), then report what finished or failed |
| `datum_checkpoint` | List, save or restore safety-net checkpoints |

The server's MCP `instructions` text is a short guide for agents, written
around survey pipelines: open, `datum_wait`, the Survey commands in order,
reading results from panels, saving outputs, and checking with `datum_look`.

### Command help from the Rust command table

- Each command spec in `crates/datum-core/src/command.rs` gains its
  arguments (name, type, required, one line of meaning) and one example.
- A test runs every command's example in a fixture session and fails if
  Datum answers that an argument is missing, unknown or of the wrong kind.
  The help cannot drift from the code without a test going red.
- The engine gives the list as JSON; the page hands it to `datum-mcp`, so
  the help always matches the version of Datum that is open.

### New commands for click-only work (Rust, `datum-core`)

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
| Drawings, boxes, painted points, labels | Datum's undo (`edit.undo`), as today |
| Measurements, clips, results list, the rest of the project | Checkpoints (below) |
| Point changes: classify, denoise, colour from photo, a move | `analysis.undo`, the last 4 per cloud, as today |
| A closed cloud | Opening its file again |

- Before every agent call that can change anything (`datum_run`,
  `datum_pointer`, `datum_key`, `datum_open`), `datum-mcp` saves a checkpoint:
  the project file plus the clips, in `~/Datum/checkpoints/` (the newest 100
  kept, identical ones skipped).
- `datum_checkpoint restore` puts one back, but never drops a result that
  holds a cloud's put-back: those stay, so `analysis.undo` keeps working. It
  then says plainly what a checkpoint cannot put back (point changes made
  since, beyond what `analysis.undo` still holds).
- Large clouds keep their index in browser storage, found by name, size and
  date, so a changed large cloud opens changed again. A new command,
  `scene.forget_index {name}`, drops that kept index so the next open reads
  the untouched source file. (My call.)
- Datum never writes to source files, so the original scan on disk is
  always there.

### When the tab is hidden

The page drives the engine from animation frames, and browsers stop those
when the tab is hidden or the window is covered. While an agent is
connected, a small timer in a worker keeps the engine stepping (loading
parts, starting analyses) even when hidden, and `datum_look` draws a frame on
demand before taking the picture. `datum_status` reports when the tab is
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
- Chromium browsers ask once whether the Datum site may reach the computer's
  local network (Local Network Access). Datum explains this the first time
  agents are switched on.
- Settings → Agents shows the connect line for Claude CLI, `agy`, Cursor,
  VS Code and ChatGPT, and where to download `datum-mcp`.

### Getting `datum-mcp` to other people

Built for Windows x86-64 (cross-compiled from WSL with mingw-w64) and
Linux x86-64, and served from the Datum site's downloads, linked from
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
- A real check with `claude mcp add` and `agy mcp add` before the block ends.

## Left to the builder

Port fallback when 47130 is taken by something else; the exact chunk size
for files; the wording of the instructions text; how `datum_commands` ranks
search results; the PNG scaling method; checkpoint file names.

## Open for the owner

None blocking. The owner chose: full control; a default folder that works on
anyone's computer; live first, batch later; and asked me to pick the first
job (survey pipelines).

Calls I made after the builder check, for the owner to look over: the
default folder is `~/Datum`, not `Documents` (OneDrive); `seg.paint` paints
every point, as a worker job; agent calls get strict argument checking;
checkpoints keep put-back results, point changes stay with
`analysis.undo`, and `scene.forget_index` is added; the engine keeps
stepping for agents when the tab is hidden; 20 topics (an earlier count of
32 was wrong).
