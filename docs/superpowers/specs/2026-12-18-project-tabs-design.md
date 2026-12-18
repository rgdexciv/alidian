# Project tabs: several projects open at once — design

Date: 2026-12-18. Owner's words: "I want to work two projects at a time, I
could open two projects and each project is clickable through like a tab on
the top with name on it"; "if I change tab to it, so does the function along
with that project and settings". The owner approved the split of settings, the
extra features below, the approach, and these calls: Open project opens a new
tab, the three bugs of the Autzen mix-up are fixed on the way, six tabs at
most. "You don't need my approval", commit and push each step.

## Why

One browser tab held one project: every cloud opened went into the same
coordinates, drawing, labels and history. Opening Autzen with Golden Gate open
put it 600 km away in the same view, twice. The owner wants unrelated jobs
side by side, each whole, one click apart.

## Goals

- A strip of tabs over the panels, one per project, each with its name.
  Clicking one brings that whole project in front: clouds, drawing, labels,
  history, view, colour mode, point size, clips, measurements, units, results,
  tasks and review. `+` opens a new project, `×` closes one.
- What is the user's own stays the same in every tab: theme, keys, panel
  layout, who they are, agent permissions and port, ramps they made, the point
  budget.
- A project with changes not saved to a file shows a dot, and closing it asks.
- Tabs come back after a reload, with their names, drawings and labels.
- A file already open in the project is not opened a second time.
- Tabs behind give back the memory their points take, and read them again when
  brought in front.
- An agent works in the tab it started in while the user works in another;
  that tab shows the agent's colour.
- Alt+Shift+1 to Alt+Shift+6 go to a tab (Alt+1 to Alt+5 and Ctrl+Alt+digits already turn the view); drag to reorder; double-click to rename;
  middle-click to close.
- Later, as a second build: copying objects and label lists between tabs, and
  two tabs side by side.

## Non-goals

- Reopening a tab's cloud files after a reload without asking: a page cannot
  read files from the disk by itself. The tab lists the files it had.
- Different panels per tab.

## Anti-goals

- A switch that loses anything: undo history, a running analysis, a selection.
- An agent's call landing in the wrong project because the user switched tabs.
- A picture an agent takes showing another project.
- Tabs behind eating the 8 GB laptop's memory.

## Approaches considered

1. **Many projects inside one engine (chosen).** The engine holds the session
   in front and the others parked beside it; only the one in front is on the
   GPU. Projects behind stay alive: analyses end there, agents work there.
2. Swap on switch (one session, saved and loaded): slow switches, history and
   running work lost, no agent in a tab behind. Rejected.
3. One engine and canvas per project: each holds its own GPU memory, browsers
   cap the contexts, and the switching ends up in TypeScript. Rejected.

## The design

### The workspace (Rust, `alidian-core::workspace`)

- `Workspace` owns the session in front (`session`) and the parked ones. The
  rest of the engine keeps talking to `session`.
- `enter(id)` / `leave()` put another project's session in `session` for the
  length of a call and put the front one back. Everything a project's own
  workers report (parts read, analyses done) and everything an agent does in
  its own tab goes in this way. The GPU follows lazily: a frame drawn for a
  project whose points are not on the GPU hands them over first.
- Switching (`project.switch`) carries the user's own settings over, puts the
  other session in front, and changes every topic's revision so the page
  reads everything again.
- User-level: theme, keys, dock and saved layouts, ramps made, point budget,
  how large files are read, snapping, the person, agents' settings, reduced
  motion, and the agent link's state (who is connected, Stop, hidden). They
  are copied to every project whenever they change.
- Project-level: everything else in the session.

### Tabs

- A tab has an id, a name (the first cloud's or the project file's until the
  user renames it), whether it has unsaved changes (its project text differs
  from what was last saved, opened or started with), and the cloud files it
  had before a reload.
- Commands: `project.new`, `project.switch`, `project.close` (asks when there
  are unsaved changes, `force` closes), `project.close_cancel`,
  `project.rename`, `project.move`, `project.next`, `project.previous`,
  `project.tab_1` … `project.tab_6`. Six tabs at most.
- Closing the last tab leaves one empty project.
- Opening a project file loads it into the tab in front when that is empty,
  else into a new tab; one already open (same name, same content) is brought
  in front instead.
- A new topic, `tabs`, describes the strip; the page draws it.

### The page

- One carrier of files and workers (`Bridge`) per project, talking to the
  engine through `enter`/`leave`. Workers of a closed tab are let go.
- Each project is kept in the browser under its own name, and the list of
  tabs beside it; both are read back when the page opens. The project kept
  before tabs existed becomes the first tab.

### Agents

- An agent's calls go to its own tab: the one in front at its first call. It
  stays there when the user switches. `project.new` and `project.switch` run
  by an agent move the agent; the user's view follows only if they were
  looking at the agent's tab.
- Its tab shows its colour while it works. Watch mode plays in the tab in
  front only. Pictures it takes are of its own tab.
- `alidian_status` says which project the agent is in and lists the tabs.
- Closing a tab is Full control's, except a tab the agent opened itself.

### Memory

- A tab behind for 30 s with nothing running gives back its points; its
  clouds stay open (their workers keep the files), and the points are read
  again when it comes in front. A tab an agent is working in keeps its points.

### The three bugs fixed on the way

1. A cloud opened where the view does not show it is brought into view.
2. The Files panel lists every open cloud with Close, not only those with a
   card.
3. A file already open in the project (same name and size) is not read again.
   A cloud more than 50 km from the others is opened with a note that a tab of
   its own keeps its precision.
