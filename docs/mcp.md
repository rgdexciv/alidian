# Alidian for AI agents (MCP)

`alidian-mcp` is a small program that lets AI agents work in the Alidian tab you
have open: Claude Code, Antigravity, Cursor, VS Code, Gemini CLI, Codex, and
any other agent that speaks MCP (the Model Context Protocol). The agent
calls tools, alidian-mcp passes them to your Alidian tab over a local
connection, and Alidian does the work on your computer. Nothing is uploaded.

```
agent  <-- MCP (stdio or HTTP) -->  alidian-mcp  <-- socket on 127.0.0.1 -->  your Alidian tab
```

## Set it up

1. Download the program for your computer from Alidian's Agents panel (press
   **Let an AI agent work here** on the empty page to open it):
   - Windows: `alidian-mcp-windows-x64.exe`
   - Linux: `alidian-mcp-linux-x64` (then `chmod +x alidian-mcp-linux-x64`)

2. Double-click it and answer **Y**. It copies itself to your programs
   folder (`%LOCALAPPDATA%\Programs\alidian-mcp` on Windows, `~/.local/bin`
   elsewhere), sets itself up for every agent it finds, and says what to do
   next. (Started by an agent, it opens no window: agents talk to it directly.)

   Or, from a terminal, register it with your agents all at once:

   ```
   alidian-mcp install
   ```

   It finds Claude Code, Antigravity, Cursor, VS Code, Gemini CLI and Codex
   and adds `alidian` to each one it finds. It changes only its own entry, and
   keeps a copy of any settings file it edits beside it
   (`<file>.alidian-backup`, made once). Running it again changes nothing.
   For some agents only: `alidian-mcp install --only claude,agy`.
   `alidian-mcp uninstall` takes the entries out again.

   By hand, if you prefer:

   ```
   claude mcp add --scope user alidian -- /path/to/alidian-mcp
   agy mcp add alidian /path/to/alidian-mcp
   ```

3. Open Alidian and press **Let an AI agent work here** (or, with a cloud
   open, switch on **Allow agents** in the Agents panel).
4. Start your agent and ask it to work in Alidian: "open site.las from my Alidian
   folder, classify it and save the ground as a DTM".

`alidian-mcp doctor` says, in plain words, whether each part works: the
folder, the port, the tab, the switch and the level.

## What agents may do

The Agents panel decides, and you can change it at any time:

| Level | What agents may do |
|---|---|
| Look only | Read the project, take pictures of the view, ask the cloud for numbers, move the view. The project and your settings do not change; pictures, reports and results it saves go into your folders as new files (never over one). |
| Work | Also edit: measure, draw, label, run analyses, open files, change settings (units, saved layouts), record and run recipes. |
| Full control | Also delete and replace: delete objects, restore checkpoints, clear things, replace a recipe you kept, throw away your recording or stop your recipe run. |

- **Stop every agent** refuses every agent's next call until you press
  **Resume**. A recipe an agent started stops with it.
- The panel lists every step each agent took, under the agent's name.
- Before an agent changes the project, a **checkpoint** is kept (the newest
  100 within 1 GB, in `Alidian/checkpoints`). An agent with Full control can put one back
  with `alidian_checkpoint`. Point changes made since (classify, denoise,
  colours, moves) stay in the clouds, and stay in the processing log.
- Every change an agent makes is written in the project's processing log,
  under the agent's name, which the report prints as "How this was made".
- When a different Alidian tab takes over (the one an agent worked in closed
  or reloaded), the agent's next call is refused once, saying so, so nothing
  lands on a project it has not seen.
- A recipe you kept can be saved as a file from the Agents panel (**Save as
  file**). A recipe is at most 64 KB, and the recipes kept at most 1 MB together.

## Projects in tabs

Alidian holds up to six projects at once, each in a tab over the panels.
An agent works in its own tab: the one in front when it made its first call.
When you switch to another tab, the agent stays where it was and works on
there, and its tab shows its colour while it is busy. `alidian_status` says
which project the agent is in (`project`) and lists them all (`projects`).

An agent moves between tabs only with the tabs' own commands, through
`alidian_run`: `project.switch` (by the id from `projects`), `project.next`,
`project.previous`, `project.new`, `project.rename`, `project.close`. Your view
goes along only when you were looking at the agent's tab. At Work an agent may
close only a tab it opened itself and in which you have changed nothing;
closing any other tab, or throwing away changes not saved to a file, needs
Full control. Pictures an agent takes are of its own tab, wherever you are.

Agents are told apart by their connection, not by the name they give: two
Claude sessions both calling themselves "claude-code" are two agents, each in
its own tab with its own ownership.

Between projects, an agent can take up another tab's labels
(`labels.copy_from` with the tab's `id`; `"mode": "replace"` needs Full
control) and copy drawn objects to another tab of the same place
(`draw.copy_to` with the tab's `id`, `"which": "all"` or the selection).

## Watching an agent work

With **Watch agents work** on (it is, unless you switch it off in the Agents
panel), you see an agent's work in the view as it happens:

- Its pointer, in a colour of its own and with its name, goes where it works
  and rides the tip of whatever it is drawing. A click ripples.
- What it makes draws itself in: a box traces its bottom, its uprights, then
  its top; lines and polygons grow from their first corner; many lines made at
  once (contours) grow together. Something changed pulses; something removed
  fades out in red.
- Points it paints glow in their label's colour as a front runs out from their
  middle. A cloud it classifies is swept by a wave with a ring on the ground;
  noise it finds flashes red. A cloud it opens appears from its middle, and a
  terrain surface it shows rises into place.
- A caption at the top of the view says what it is doing, with a progress bar
  while its analysis runs.
- The view follows the work (**Follow with the view**). Press in the view or
  turn the wheel and it stops following; **Follow** in the caption hands it
  back. An agent that moves the view itself is not fought.
- A step in the Agents panel that changed something is a link: it takes the
  view there and its work pulses again.

The project changes at once; what you see is only paint. The agent is never
slowed down, nothing is shown while the tab is hidden, and with reduced motion
set in your system the work glows instead of tracing. Pictures an agent takes
are drawn without any of it, and a click an agent makes after the view
followed acts on the view the agent last looked at, so its work is the same
with Watch on or off.

## Files

Agents read and write files only inside the **Alidian folder** in your home
folder (`C:\Users\<you>\Alidian` on Windows, `~/Alidian` elsewhere), and inside
any extra folders you allow:

```
alidian-mcp --allow D:\Scans --allow E:\Projects
```

or, kept for every start, in `Alidian/alidian-mcp.json`:

```json
{ "folders": ["D:\\Scans", "E:\\Projects"] }
```

A path outside these folders is refused, links and `..` included. A saved
file never replaces one already there: it is called `name (2).ext` instead.
A folder on a mapped network drive works once you allow it
(`--allow Z:\Scans`): agents use it by that name.
Set `ALIDIAN_HOME` to use another folder in place of `Alidian`.

## The tools

| Tool | What it does |
|---|---|
| `alidian_status` | Whether a tab is connected, its version, the clouds open, what runs, the level. |
| `alidian_commands` | Alidian's commands, searched by words or group, each with its arguments and an example. |
| `alidian_run` | Run one command with its arguments. |
| `alidian_read` | Read one of Alidian's topics as JSON (scene, analysis, measure, draw, labels, ...). |
| `alidian_files` | List a folder agents may use. |
| `alidian_open` | Open a cloud, recording folder, project, labels, orthophoto or control points. |
| `alidian_wait` | Wait until reading and analyses finish, with progress. |
| `alidian_query` | Numbers from every point: height at a place, a region, a section, nearest point, classes, a sample. |
| `alidian_look` | A picture of the view; with marks every object is numbered on it, with grid the edges carry coordinates. |
| `alidian_pointer` | Click, drag or move as your mouse would. |
| `alidian_key` | Press a key chord as you would. |
| `alidian_save` | Save measurements, drawings, results, grids, labels, the project, the cloud, a picture or the report. |
| `alidian_recipe` | Run a recipe (a pipeline in one call), over the open cloud or over files; record your own. |
| `alidian_checkpoint` | List, keep or restore checkpoints. |

## Agents on the web (ChatGPT and others)

An agent that runs on a server cannot start a program on your computer. Run
alidian-mcp with HTTP as well, and give the agent the address through a tunnel
you trust (such as Cloudflare Tunnel or ngrok):

```
alidian-mcp --http
```

It prints an address like `http://127.0.0.1:47131/mcp/<secret>`. The secret
is made on the first run and kept in `Alidian/alidian-mcp.json`: treat the
address like a password, and stop the program when you are done. Browser
sites are refused unless you allow one with `--http-origin`.

## Safety

- alidian-mcp listens only on `127.0.0.1`: nothing on your network can reach it.
- Your Alidian tab connects to it only while **Allow agents** is on, and only
  from the Alidian site or `localhost:5190`.
- Agents work at the level the Agents panel gives them, and **Stop every
  agent** refuses their calls at once.
- Network paths (`\\host\share`) are refused: copy files into the Alidian
  folder first, or allow the drive the share is mapped to.
- On a computer that other people sign in to with their own accounts,
  another account's program could take port 47130 before yours and drive
  your tab at the level you allowed. Switch on Allow agents only while you
  use an agent there, or choose a port of your own with `--port` and the
  same port in the Agents panel.

## Settings

Watch agents work and Follow with the view are kept with your settings.

| Option | Meaning | Default |
|---|---|---|
| `--port N` | The port the Alidian tab connects to. Set the same port in the Agents panel. | 47130 |
| `--http-port N` | The HTTP port. | 47131 |
| `--allow DIR` | A folder agents may use besides the Alidian folder (repeat). | |
| `--origin URL` | A site hosting Alidian whose tab may connect (repeat). | the Alidian site and localhost:5190 |
| `--http-origin URL` | A browser site allowed to call the HTTP endpoint (repeat). | none |
| `--home DIR` | The program's folder. | `Alidian` in your home folder |

Several agents may work at once: the first alidian-mcp holds the port and the
others pass their calls through it. When it ends, another takes over.

## When something is wrong

Run `alidian-mcp doctor`. Common answers:

- "No Alidian tab is connected": open Alidian and switch on Allow agents.
- "Port 47130 is held by another program": choose another with `--port`, and
  the same one in the Agents panel's Port field.
- "Another Alidian tab is connected to the agents": only one tab at a time;
  switch agents off in the other tab, or close it.
- "Agents are stopped": press Resume in the Agents panel.
