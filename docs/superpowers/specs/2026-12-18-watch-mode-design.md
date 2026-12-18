# Watch mode: seeing an agent work, live — design

Date: 2026-12-18. Owner's words: "I want to see live changes that look
amazing", "make it possible that I would see live changes and annotation work
while Claude is doing it via MCP". The owner dropped Replay ("this is not a
video editor") and handed over every other decision ("you don't need my
approval, just build it professionally").

## Why

An agent already works in the same scene the tab draws, but its work lands
all at once, wherever it happens, with no sign of where to look. Following a
session means reading the Agents panel's step list. The owner wants to watch
the work happen in the view itself, and enjoy watching it.

## Goals

- See where the agent works: its own pointer, with its name, in the view.
- The view follows the agent's work, and stops following the moment the user
  takes the view; one chip brings it back.
- Work draws itself in: boxes trace their edges, lines and polygons grow,
  painted points light up in a front that runs through them, a classified or
  cleaned cloud is swept by a wave, an opened cloud materialises, a shown
  terrain surface rises into place, removed things fade out.
- A caption under the view says what the agent is doing, with progress for
  long jobs.
- A step in the Agents panel can be clicked: the view goes to where it worked
  and its work pulses again.

## Non-goals

- Replay, scrubbing, time-lapse, video export (dropped by the owner).
- Sound.
- Effects on the user's own work.

## Anti-goals (a failure even if it works)

- An agent slowed down by the show, or waiting for it.
- A project that differs with Watch on or off. An agent's click that lands
  somewhere else because the view followed it. An agent's picture
  (`alidian_look`) that shows a half-drawn box or a dimmed cloud.
- Frames dropped on the owner's UHD 620 at 2 M points.
- Motion forced on someone whose system asks for less motion.

## Constraints

- 90% Rust: what happens, when and where is decided in `alidian-core`; the
  page only draws text and a pointer where the engine says.
- No new dependencies. WebGL2 through `glow`. Commit and push after each task.

## Approaches considered

1. **Show layer in the engine (chosen).** The engine notes what an agent's
   call changed and where, turns each note into timed effects, and the
   renderer paints them. The project changes at once; the show is paint only.
2. Slow the agent's work down so it can be watched: slows the agent, changes
   timing, stalls while the tab is hidden. Rejected.
3. An HTML layer over the canvas: quick, but it cannot reach inside the cloud
   (fronts through points) and moves decisions out of Rust. Rejected (the
   pointer and caption are HTML, but only drawn where Rust says).

## The design

### Where changes are noticed

- Every change to drawn objects and painted points already goes through the
  drawing history (`History::apply*`, `undo`, `redo`). The history keeps a
  short journal of what it touched: each object before and after, and each
  set of painted points by scan and index.
- Measurements added or removed, clouds whose points changed (`drop_parts`,
  `scene_replace`), and a surface shown are noted beside it.
- The journal is read at the end of each *scope*, with who did it:
  an agent's call (`agent_inner`), an analysis result that an agent asked for
  (`analysis_result`), a recipe step run for an agent (`recipe_tick`), and a
  cloud an agent opened (`agent_opened`). Everything else (the user's own
  work) is read and dropped at the next frame.

### Effects (all paint, never project state)

| Change | Effect |
|---|---|
| Box made | The bottom edges trace, the uprights rise, the top traces; then a pulse. The real box is hidden until the trace ends. |
| Line or polygon made, measurement added | Grows along its length from its first corner; a polygon's fill fades in last. |
| Many objects in one step (over 24: contours, inventories) | All grow together, once. |
| Object changed | A ghost of the old shape fades; the new one pulses. |
| Object removed | Its shape fades and shrinks, tinted red. |
| Points painted | The painted points glow in their label's colour as a front runs out from their middle; ahead of it they are dimmed. |
| Cloud classified, ground found, coloured | A wave sweeps the cloud from its middle: ahead dimmed, the front glowing, a ring on the ground at the front. |
| Noise found | The same wave; only noise points (classes 7 and 18) flash red. |
| Cloud opened or moved by an agent | It materialises from the middle outward. |
| Terrain surface shown | It rises from its lowest point into place. |

Point effects run in the point shader from a few uniforms (a centre, how far
the front has gone, a box it stays in, which points it touches); painted
points are marked by a spare bit of the vertex's aux word, set when nodes go
to the GPU. Overlay effects are lines and triangles added to the overlay
each frame.

### Timing

- Effects start when the view has arrived (if it moves) and at least 180 ms
  apart, never more than 1.5 s behind the work: past that they overlap.
- With reduced motion: no glides, no traces or waves; a short glow that fades.
- While the tab is hidden, or Watch is off, no effect is made.

### The view follows

- When an agent's work is not comfortably in the main view, the camera glides
  there in 650 ms, keeping its direction: a pan at the same distance when the
  work fits, a zoom when it does not or is too small to see.
- The user pressing in the view, turning the wheel or moving the view pauses
  following; the caption shows a Follow chip.
- An agent that moves the view itself (a view command, a key) is not fought:
  following waits 2.5 s.

### Correctness: an agent's view stays its own

- At each `alidian_look`, a follow glide is finished at once, the picture is
  drawn without any effect (`frame_clean`), and the camera the agent saw is
  kept.
- An agent's pointer action in screen pixels after the view followed acts on
  the camera the agent last saw, then the followed view is put back. So a
  click lands where it would with Watch off.
- Saved pictures and the report are drawn clean too.

### The pointer and the caption

- One pointer per agent (up to four), in a colour of its own made from its
  name, with its name beside it. It glides to where the agent works and rides
  the tip of a line or box being traced. A click ripples.
- The caption, under the view: the agent's colour, its name, what it is doing
  (the engine's own message for the step, or the command's title), and a
  progress bar while its analysis runs. It fades 6 s after the agent's last
  call.
- The page reads a small array each frame (`show_hud`) and a text record when
  it changes (`show_text`, `show_rev`), as the measurement labels do.

### The Agents panel

- "Watch agents work" (on by default) and "Follow with the view" (on by
  default), kept with the settings.
- A step that changed something is a link: the view goes there and its work
  pulses again (`agents.locate`).

## Left to the builder

Colours, exact durations, how far around the work the view frames, how the
pointer is drawn.
