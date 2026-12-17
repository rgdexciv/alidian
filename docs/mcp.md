# Datum for AI agents (MCP)

`datum-mcp` is a small program that lets AI agents work in the Datum tab you
have open: Claude Code, Antigravity, Cursor, VS Code, Gemini CLI, Codex, and
any other agent that speaks MCP (the Model Context Protocol). The agent
calls tools, datum-mcp passes them to your Datum tab over a local
connection, and Datum does the work on your computer. Nothing is uploaded.

```
agent  <-- MCP (stdio or HTTP) -->  datum-mcp  <-- socket on 127.0.0.1 -->  your Datum tab
```

## Set it up

1. Download the program for your computer from Datum's Agents panel (press
   **Let an AI agent work here** on the empty page to open it):
   - Windows: `datum-mcp-windows-x64.exe`
   - Linux: `datum-mcp-linux-x64` (then `chmod +x datum-mcp-linux-x64`)

2. Double-click it and answer **Y**. It copies itself to your programs
   folder (`%LOCALAPPDATA%\Programs\datum-mcp` on Windows, `~/.local/bin`
   elsewhere), sets itself up for every agent it finds, and says what to do
   next. (Started by an agent, it opens no window: agents talk to it directly.)

   Or, from a terminal, register it with your agents all at once:

   ```
   datum-mcp install
   ```

   It finds Claude Code, Antigravity, Cursor, VS Code, Gemini CLI and Codex
   and adds `datum` to each one it finds. It changes only its own entry, and
   keeps a copy of any settings file it edits beside it
   (`<file>.datum-backup`, made once). Running it again changes nothing.
   For some agents only: `datum-mcp install --only claude,agy`.
   `datum-mcp uninstall` takes the entries out again.

   By hand, if you prefer:

   ```
   claude mcp add --scope user datum -- /path/to/datum-mcp
   agy mcp add datum /path/to/datum-mcp
   ```

3. Open Datum and press **Let an AI agent work here** (or, with a cloud
   open, switch on **Allow agents** in the Agents panel).
4. Start your agent and ask it to work in Datum: "open site.las from my Datum
   folder, classify it and save the ground as a DTM".

`datum-mcp doctor` says, in plain words, whether each part works: the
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
  100 within 1 GB, in `Datum/checkpoints`). An agent with Full control can put one back
  with `datum_checkpoint`. Point changes made since (classify, denoise,
  colours, moves) stay in the clouds, and stay in the processing log.
- Every change an agent makes is written in the project's processing log,
  under the agent's name, which the report prints as "How this was made".
- When a different Datum tab takes over (the one an agent worked in closed
  or reloaded), the agent's next call is refused once, saying so, so nothing
  lands on a project it has not seen.
- A recipe you kept can be saved as a file from the Agents panel (**Save as
  file**). A recipe is at most 64 KB, and the recipes kept at most 1 MB together.

## Files

Agents read and write files only inside the **Datum folder** in your home
folder (`C:\Users\<you>\Datum` on Windows, `~/Datum` elsewhere), and inside
any extra folders you allow:

```
datum-mcp --allow D:\Scans --allow E:\Projects
```

or, kept for every start, in `Datum/datum-mcp.json`:

```json
{ "folders": ["D:\\Scans", "E:\\Projects"] }
```

A path outside these folders is refused, links and `..` included. A saved
file never replaces one already there: it is called `name (2).ext` instead.
A folder on a mapped network drive works once you allow it
(`--allow Z:\Scans`): agents use it by that name.
Set `DATUM_HOME` to use another folder in place of `Datum`.

## The tools

| Tool | What it does |
|---|---|
| `datum_status` | Whether a tab is connected, its version, the clouds open, what runs, the level. |
| `datum_commands` | Datum's commands, searched by words or group, each with its arguments and an example. |
| `datum_run` | Run one command with its arguments. |
| `datum_read` | Read one of Datum's topics as JSON (scene, analysis, measure, draw, labels, ...). |
| `datum_files` | List a folder agents may use. |
| `datum_open` | Open a cloud, recording folder, project, labels, orthophoto or control points. |
| `datum_wait` | Wait until reading and analyses finish, with progress. |
| `datum_query` | Numbers from every point: height at a place, a region, a section, nearest point, classes, a sample. |
| `datum_look` | A picture of the view; with marks every object is numbered on it, with grid the edges carry coordinates. |
| `datum_pointer` | Click, drag or move as your mouse would. |
| `datum_key` | Press a key chord as you would. |
| `datum_save` | Save measurements, drawings, results, grids, labels, the project, the cloud, a picture or the report. |
| `datum_recipe` | Run a recipe (a pipeline in one call), over the open cloud or over files; record your own. |
| `datum_checkpoint` | List, keep or restore checkpoints. |

## Agents on the web (ChatGPT and others)

An agent that runs on a server cannot start a program on your computer. Run
datum-mcp with HTTP as well, and give the agent the address through a tunnel
you trust (such as Cloudflare Tunnel or ngrok):

```
datum-mcp --http
```

It prints an address like `http://127.0.0.1:47131/mcp/<secret>`. The secret
is made on the first run and kept in `Datum/datum-mcp.json`: treat the
address like a password, and stop the program when you are done. Browser
sites are refused unless you allow one with `--http-origin`.

## Safety

- datum-mcp listens only on `127.0.0.1`: nothing on your network can reach it.
- Your Datum tab connects to it only while **Allow agents** is on, and only
  from the Datum site or `localhost:5190`.
- Agents work at the level the Agents panel gives them, and **Stop every
  agent** refuses their calls at once.
- Network paths (`\\host\share`) are refused: copy files into the Datum
  folder first, or allow the drive the share is mapped to.
- On a computer that other people sign in to with their own accounts,
  another account's program could take port 47130 before yours and drive
  your tab at the level you allowed. Switch on Allow agents only while you
  use an agent there, or choose a port of your own with `--port` and the
  same port in the Agents panel.

## Settings

| Option | Meaning | Default |
|---|---|---|
| `--port N` | The port the Datum tab connects to. Set the same port in the Agents panel. | 47130 |
| `--http-port N` | The HTTP port. | 47131 |
| `--allow DIR` | A folder agents may use besides the Datum folder (repeat). | |
| `--origin URL` | A site hosting Datum whose tab may connect (repeat). | the Datum site and localhost:5190 |
| `--http-origin URL` | A browser site allowed to call the HTTP endpoint (repeat). | none |
| `--home DIR` | The program's folder. | `Datum` in your home folder |

Several agents may work at once: the first datum-mcp holds the port and the
others pass their calls through it. When it ends, another takes over.

## When something is wrong

Run `datum-mcp doctor`. Common answers:

- "No Datum tab is connected": open Datum and switch on Allow agents.
- "Port 47130 is held by another program": choose another with `--port`, and
  the same one in the Agents panel's Port field.
- "Another Datum tab is connected to the agents": only one tab at a time;
  switch agents off in the other tab, or close it.
- "Agents are stopped": press Resume in the Agents panel.
