//! Several projects open at once, each in a tab. The workspace owns the
//! session in front (`session`, which the rest of the engine talks to) and the
//! others parked beside it. A parked project stays alive: its analyses end,
//! and an agent can work in it. `enter` and `leave` put a parked project's
//! session in `session` for the length of a call; switching tabs puts another
//! one there for good and carries over what is the user's own (theme, keys,
//! panel layout, agents' settings), which is the same in every tab.

use crate::agent::AgentSettings;
use crate::command_docs::{self, Effect};
use crate::draw::DrawSettings;
use crate::keymap::Keymap;
use crate::layout::Dock;
use crate::ramp::Ramp;
use crate::session::{Session, DEFAULT_CPU_LIMIT};
use crate::workflow::Person;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Projects open at once at most.
pub const MOST_TABS: usize = 6;
/// A tab behind this long with nothing running gives back its points.
pub const SLEEP_AFTER_MS: f64 = 30_000.0;
/// A tab an agent called in this recently is kept awake, and shows the agent at work.
pub const AGENT_AWAKE_MS: f64 = 120_000.0;
pub const AGENT_BUSY_MS: f64 = 6_000.0;
/// A project's text is read (for its unsaved mark, and to keep it) once it has stopped changing this long.
pub const SETTLE_MS: f64 = 400.0;
/// Characters of a tab's name.
pub const NAME_MOST: usize = 60;

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// A file's name without its folder and ending.
fn stem(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cut = match base.rfind('.') {
        Some(i) if i > 0 => &base[..i],
        _ => base,
    };
    cut.trim().chars().take(NAME_MOST).collect()
}

/// One project's tab.
#[derive(Clone, Debug)]
struct Tab {
    id: u32,
    /// The name given by the user or by the project file; empty for a tab named after its first cloud.
    name: String,
    /// "Project N" until it has a name or a cloud.
    number: u32,
    /// The project file it was opened from or saved to, and that file's text as a number.
    file: Option<String>,
    file_hash: u64,
    /// The project's text as a number: when last saved, opened or started; and now.
    saved: u64,
    now: u64,
    /// The project's revision `now` was read at, the one seen last and when, and the one the page last kept.
    read_rev: u64,
    seen_rev: u64,
    seen_at: f64,
    kept_rev: u64,
    /// The cloud files it had before the page was loaded again.
    wanted: Vec<String>,
    /// The agent that opened it, and the agent last at work in it and when.
    by: Option<String>,
    agent: Option<String>,
    agent_at: f64,
    /// Since when it has been behind, and whether it gave back its points.
    behind_since: f64,
    asleep: bool,
}

/// What is the user's own, the same in every tab.
#[derive(Clone, PartialEq)]
struct Own {
    theme: String,
    keymap: Keymap,
    dock: Dock,
    docks: BTreeMap<String, Dock>,
    ramps: Vec<Ramp>,
    budget: u64,
    large_above: u64,
    min_px: f32,
    draw: DrawSettings,
    person: Person,
    agents: AgentSettings,
    motion: bool,
    connected: Vec<String>,
    hidden: bool,
    busy: Option<String>,
    stopped: bool,
}

fn own_of(s: &Session) -> Own {
    Own {
        theme: s.theme.clone(),
        keymap: s.keymap.clone(),
        dock: s.dock.clone(),
        docks: s.docks.clone(),
        ramps: s.ramps.clone(),
        budget: s.budget,
        large_above: s.large_above,
        min_px: s.min_px,
        draw: s.drawing.settings,
        person: s.work.person.clone(),
        agents: s.agents.settings.clone(),
        motion: s.motion,
        connected: s.agents.connected.clone(),
        hidden: s.agents.hidden,
        busy: s.agents.busy.clone(),
        stopped: s.agents.stopped,
    }
}

/// Give a session the user's own, if it differs.
fn give(s: &mut Session, own: &Own) {
    if &own_of(s) == own {
        return;
    }
    let o = own.clone();
    s.theme = o.theme;
    s.keymap = o.keymap;
    s.dock = o.dock;
    s.docks = o.docks;
    s.ramps = o.ramps;
    s.budget = o.budget;
    s.large_above = o.large_above;
    s.min_px = o.min_px;
    s.drawing.settings = o.draw;
    s.work.person = o.person;
    s.agents.settings = o.agents;
    s.motion = o.motion;
    s.agents.connected = o.connected;
    s.agents.hidden = o.hidden;
    s.agents.busy = o.busy;
    s.agents.stopped = o.stopped;
    s.touch_all(&["commands", "view", "settings", "look", "measure", "layout", "draw", "agents", "work"]);
}

pub struct Workspace {
    /// The project in front, or the one entered for the length of a call.
    pub session: Session,
    /// The others, each with its tab's id.
    parked: Vec<(u32, Session)>,
    /// The tabs in the order of the strip.
    tabs: Vec<Tab>,
    /// The tab the user sees, and the tab whose session is in `session` now.
    front: u32,
    at: u32,
    /// The tabs to go back to, innermost last, while projects are entered.
    stack: Vec<u32>,
    next_id: u32,
    /// Bumped when another project comes in front: every topic reads anew.
    epoch: u32,
    /// The tab each agent works in, by its connection (`who`, from
    /// alidian-mcp: two agents giving the same name are still two), and the
    /// name each connection gave.
    homes: BTreeMap<String, u32>,
    names: BTreeMap<String, String>,
    /// A tab with unsaved changes the user asked to close.
    confirm: Option<u32>,
    /// Tabs closed since the page last asked.
    closed: Vec<u32>,
    /// What every tab was last given of the user's own.
    own: Option<Own>,
    clock: f64,
    seed: u64,
}

impl Default for Workspace {
    fn default() -> Workspace {
        Workspace::new()
    }
}

impl Workspace {
    pub fn new() -> Workspace {
        let session = Session::new();
        let blank = hash(&session.project_json());
        let tab = Tab::new(1, 1, blank, session.project_rev());
        Workspace { session, parked: Vec::new(), tabs: vec![tab], front: 1, at: 1, stack: Vec::new(), next_id: 2, epoch: 0, homes: BTreeMap::new(), names: BTreeMap::new(), confirm: None, closed: Vec::new(), own: None, clock: 0.0, seed: 0 }
    }

    // --- which project ---------------------------------------------------------

    /// The tab the user sees.
    pub fn front(&self) -> u32 {
        self.front
    }

    /// The tab whose project is in `session` now.
    pub fn at(&self) -> u32 {
        self.at
    }

    pub fn tab_ids(&self) -> Vec<u32> {
        self.tabs.iter().map(|t| t.id).collect()
    }

    fn tab(&self, id: u32) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    fn tab_mut(&mut self, id: u32) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// A project's session, wherever it is.
    pub fn session_of(&self, id: u32) -> Option<&Session> {
        if id == self.at {
            Some(&self.session)
        } else {
            self.parked.iter().find(|(p, _)| *p == id).map(|(_, s)| s)
        }
    }

    fn session_of_mut(&mut self, id: u32) -> Option<&mut Session> {
        if id == self.at {
            Some(&mut self.session)
        } else {
            self.parked.iter_mut().find(|(p, _)| *p == id).map(|(_, s)| s)
        }
    }

    /// Put a project's session in `session`.
    fn put(&mut self, id: u32) {
        if id == self.at {
            return;
        }
        if let Some(i) = self.parked.iter().position(|(p, _)| *p == id) {
            std::mem::swap(&mut self.session, &mut self.parked[i].1);
            self.parked[i].0 = self.at;
            self.at = id;
        }
    }

    /// Work in a project for the length of a call: its session is `session`
    /// until `leave`. False when no such project is open (nothing changes).
    pub fn enter(&mut self, id: u32) -> bool {
        if self.tab(id).is_none() {
            return false;
        }
        self.stack.push(self.at);
        self.put(id);
        true
    }

    /// Go back to the project that was in `session` before the last `enter`.
    pub fn leave(&mut self) {
        if let Some(back) = self.stack.pop() {
            self.put(back);
        }
    }

    // --- the user's own --------------------------------------------------------

    /// Give every other project what is the user's own, as it is in the
    /// project in `session`, when it changed.
    fn share(&mut self) {
        let own = own_of(&self.session);
        if self.own.as_ref() == Some(&own) {
            return;
        }
        for (_, s) in &mut self.parked {
            give(s, &own);
        }
        self.own = Some(own);
    }

    /// Take up settings saved on an earlier visit, in every project.
    pub fn apply_settings(&mut self, settings: crate::settings::Settings) {
        self.session.apply_settings(settings.clone());
        for (_, s) in &mut self.parked {
            s.apply_settings(settings.clone());
        }
        self.own = None;
        self.share();
    }

    /// The page's random numbers: ids made in any project start from them.
    pub fn seed(&mut self, hi: u32, lo: u32) {
        self.seed = u64::from(hi) << 32 | u64::from(lo);
        let ids: Vec<u32> = self.tab_ids();
        for id in ids {
            let (hi, lo) = self.seed_for(id);
            let was = self.tab(id).is_some_and(Tab::dirty);
            if let Some(s) = self.session_of_mut(id) {
                s.seed(hi, lo);
            }
            // A project's text names its ids' start: an untouched one is still untouched.
            self.read_now(id);
            if let Some(t) = self.tab_mut(id).filter(|_| !was) {
                t.saved = t.now;
                t.kept_rev = t.read_rev;
            }
        }
    }

    /// A project's own start for its ids, so two projects never make the same one.
    fn seed_for(&self, id: u32) -> (u32, u32) {
        let mixed = if id == 1 { self.seed } else { (self.seed ^ u64::from(id).wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xBF58_476D_1CE4_E5B9) };
        ((mixed >> 32) as u32, mixed as u32)
    }

    /// The wall-clock time, told to every project.
    pub fn set_epoch(&mut self, ms: f64) {
        self.session.set_epoch(ms);
        for (_, s) in &mut self.parked {
            s.set_epoch(ms);
        }
    }

    /// The agents the server says are connected, told to every project.
    pub fn agent_connected(&mut self, names: Vec<String>) {
        self.session.agent_connected(names.clone());
        for (_, s) in &mut self.parked {
            s.agent_connected(names.clone());
        }
        if names.is_empty() {
            self.homes.clear();
            self.names.clear();
        }
        self.own = None;
        self.share();
    }

    /// Whether the page's tab is hidden, told to every project.
    pub fn agent_page(&mut self, hidden: bool) {
        self.session.agent_page(hidden);
        self.own = None;
        self.share();
    }

    /// Another browser tab holds the agents' link: said once, shown everywhere.
    pub fn agent_busy(&mut self, text: &str) {
        self.session.agent_busy(text);
        self.own = None;
        self.share();
    }

    // --- tabs ---------------------------------------------------------------------

    /// A session for a new tab: the user's own as it is, the look of the
    /// project in front to start with, and ids of its own.
    fn fresh(&mut self, id: u32) -> Session {
        let mut s = Session::new();
        s.apply_settings(self.session.settings());
        give(&mut s, &own_of(&self.session));
        let (hi, lo) = self.seed_for(id);
        s.seed(hi, lo);
        s.set_epoch(self.session.wall_ms() as f64);
        s.resize(self.session.canvas.0, self.session.canvas.1);
        s.show_behind(true);
        s
    }

    /// Add a tab behind the others; its id.
    fn add(&mut self) -> Result<u32, String> {
        if self.tabs.len() >= MOST_TABS {
            return Err(format!("{MOST_TABS} projects can be open at once: close one first."));
        }
        let id = self.next_id;
        self.next_id += 1;
        let session = self.fresh(id);
        // "Project N" takes the lowest number no open tab has.
        let number = (1..).find(|n| !self.tabs.iter().any(|t| t.number == *n)).unwrap_or(1);
        let mut tab = Tab::new(id, number, hash(&session.project_json()), session.project_rev());
        tab.behind_since = self.clock;
        self.parked.push((id, session));
        self.tabs.push(tab);
        Ok(id)
    }

    /// Bring a tab in front. Only between calls: never while a project is entered.
    fn bring(&mut self, id: u32) -> Result<(), String> {
        if self.tab(id).is_none() {
            return Err("That project is no longer open.".into());
        }
        if id == self.front || !self.stack.is_empty() {
            return Ok(());
        }
        let own = own_of(&self.session);
        let canvas = self.session.canvas;
        // What is in hand stays with its project; its show ends.
        self.session.show_behind(true);
        let old = self.front;
        self.put(id);
        self.front = id;
        let clock = self.clock;
        if let Some(t) = self.tab_mut(old) {
            t.behind_since = clock;
        }
        give(&mut self.session, &own);
        self.session.resize(canvas.0, canvas.1);
        self.session.show_behind(false);
        if let Some(t) = self.tab_mut(id) {
            if t.asleep {
                t.asleep = false;
                self.session.set_cpu_limit(DEFAULT_CPU_LIMIT);
            }
        }
        self.epoch = self.epoch.wrapping_add(1);
        Ok(())
    }

    /// Whether a tab has no project work of its own: no name, no project
    /// file, nothing drawn, measured or labelled (its clouds may be open: a
    /// project file opened there is that cloud's work).
    fn unworked(&mut self, id: u32) -> bool {
        self.read_now(id);
        self.tab(id).is_some_and(|t| t.name.is_empty() && t.file.is_none() && !t.dirty())
    }

    /// Whether a tab holds nothing yet: no cloud, no file being read, nothing drawn, no name.
    fn blank(&mut self, id: u32) -> bool {
        self.read_now(id);
        let (Some(t), Some(s)) = (self.tab(id), self.session_of(id)) else {
            return false;
        };
        t.name.is_empty() && t.file.is_none() && t.wanted.is_empty() && !t.dirty() && s.scenes().next().is_none() && !s.has_jobs()
    }

    /// Take a tab out; the tab beside it comes in front when it was.
    fn remove(&mut self, id: u32) {
        let Some(at) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        if self.tabs.len() == 1 {
            // The last project closes into an empty one, which takes its number.
            let number = self.tab(id).map(|t| t.number);
            if let Ok(new) = self.add() {
                let _ = self.bring(new);
                if let (Some(n), Some(t)) = (number, self.tab_mut(new)) {
                    t.number = n;
                }
            }
        } else if id == self.front {
            let next = self.tabs.get(at + 1).or_else(|| at.checked_sub(1).and_then(|i| self.tabs.get(i))).map(|t| t.id);
            if let Some(next) = next {
                let _ = self.bring(next);
            }
        }
        self.parked.retain(|(p, _)| *p != id);
        self.tabs.retain(|t| t.id != id);
        self.homes.retain(|_, home| *home != id);
        if self.confirm == Some(id) {
            self.confirm = None;
        }
        self.closed.push(id);
    }

    /// Tabs closed since the last call: the page lets their workers go and forgets what it kept of them.
    pub fn take_closed_tabs(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.closed)
    }

    /// The tab a command names by `id`, or the one in front.
    fn named(&self, args: &Value, or: u32) -> Result<u32, String> {
        match args.get("id") {
            None | Some(Value::Null) => Ok(or),
            Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| self.tab(*n).is_some()).ok_or_else(|| "There is no such project open: the tabs topic lists them.".to_string()),
        }
    }

    /// The tab `by` places along the strip from tab `from`, going round.
    fn beside(&self, from: u32, by: i64) -> u32 {
        let n = self.tabs.len() as i64;
        let at = self.tabs.iter().position(|t| t.id == from).unwrap_or(0) as i64;
        self.tabs[(at + by).rem_euclid(n.max(1)) as usize].id
    }

    /// Which tab a command that goes to a tab means, seen from tab `from`.
    fn target(&self, id: &str, args: &Value, from: u32) -> Result<u32, String> {
        match id {
            "project.switch" => args.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| self.tab(*n).is_some()).ok_or_else(|| "There is no such project open: the tabs topic lists them.".to_string()),
            "project.next" => Ok(self.beside(from, 1)),
            "project.previous" => Ok(self.beside(from, -1)),
            _ => {
                let n: usize = id.strip_prefix("project.tab_").and_then(|n| n.parse().ok()).ok_or_else(|| format!("There is no command \"{id}\"."))?;
                self.tabs.get(n.wrapping_sub(1)).map(|t| t.id).ok_or_else(|| format!("There is no tab {n}: {} {} open.", self.tabs.len(), if self.tabs.len() == 1 { "project is" } else { "projects are" }))
            }
        }
    }

    /// A tab command run by the user.
    fn tab_command(&mut self, id: &str, args: &Value) -> Result<Value, String> {
        if !self.stack.is_empty() {
            return Err("Tabs change between calls, not within one.".into());
        }
        match id {
            "project.new" => {
                let new = self.add()?;
                self.bring(new)?;
                Ok(json!({ "id": new }))
            }
            "project.close" => {
                let which = self.named(args, self.front)?;
                let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
                // The only project, holding nothing: there is nothing to close.
                if self.tabs.len() == 1 && self.blank(which) {
                    return Ok(Value::Null);
                }
                self.read_now(which);
                if !force && self.tab(which).is_some_and(Tab::dirty) {
                    // Asked first: the page shows the question.
                    self.confirm = Some(which);
                    return Ok(json!({ "asked": true }));
                }
                self.remove(which);
                Ok(Value::Null)
            }
            "project.close_cancel" => {
                self.confirm = None;
                Ok(Value::Null)
            }
            "project.rename" => {
                let which = self.named(args, self.front)?;
                let name: String = args.get("name").and_then(Value::as_str).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NAME_MOST).collect();
                if let Some(t) = self.tab_mut(which) {
                    t.name = name;
                }
                Ok(Value::Null)
            }
            "labels.copy_from" => {
                let front = self.front;
                let said = self.labels_from(front, args)?;
                Ok(json!({ "said": said }))
            }
            "draw.copy_to" => {
                let front = self.front;
                let said = self.copy_objects(front, args)?;
                self.session.say(&said);
                Ok(json!({ "said": said }))
            }
            "project.move" => {
                let which = self.named(args, self.front)?;
                let to = args.get("to").and_then(Value::as_u64).ok_or("This needs \"to\": the place along the strip, from 0.")? as usize;
                let from = self.tabs.iter().position(|t| t.id == which).unwrap_or(0);
                let tab = self.tabs.remove(from);
                self.tabs.insert(to.min(self.tabs.len()), tab);
                Ok(Value::Null)
            }
            _ => {
                let to = self.target(id, args, self.front)?;
                self.bring(to)?;
                Ok(Value::Null)
            }
        }
    }

    // --- running things ---------------------------------------------------------------

    /// Commands the workspace carries out itself: the tabs', and taking up another project's labels.
    fn is_tabs_own(id: &str) -> bool {
        (id.starts_with("project.") || id == "labels.copy_from" || id == "draw.copy_to") && crate::command::find(id).is_some()
    }

    /// Take up the labels of tab `from` in tab `into`. Says what was done.
    fn labels_from(&mut self, into: u32, args: &Value) -> Result<String, String> {
        let from = args.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| self.tab(*n).is_some()).ok_or("There is no such project open: the tabs topic lists them.")?;
        if from == into {
            return Err("That is this project's own list.".into());
        }
        let replace = match args.get("mode").and_then(Value::as_str).unwrap_or("add") {
            "add" => false,
            "replace" => true,
            _ => return Err("A mode is add or replace.".into()),
        };
        let classes = self.session_of(from).map(|s| s.labels.taxonomy.classes.clone()).unwrap_or_default();
        let name = self.name_of(from);
        if !self.enter(into) {
            return Err("That project is no longer open.".into());
        }
        let done = self.session.labels_take(classes, replace, &name);
        let said = self.session.message.clone();
        self.leave();
        done.map(|_| said)
    }

    /// Copy drawn objects of tab `from` to the tab `args` names, when its
    /// clouds are in the same place. Says what was done.
    fn copy_objects(&mut self, from: u32, args: &Value) -> Result<String, String> {
        let to = args.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| self.tab(*n).is_some()).ok_or("There is no such project open: the tabs topic lists them.")?;
        if to == from {
            return Err("Those objects are in this project already.".into());
        }
        let all = match args.get("which").and_then(Value::as_str).unwrap_or("selected") {
            "selected" => false,
            "all" => true,
            _ => return Err("Which objects: selected or all.".into()),
        };
        let (from_name, to_name) = (self.name_of(from), self.name_of(to));
        let s = self.session_of(from).ok_or("That project is no longer open.")?;
        let objects: Vec<crate::draw::Object> = s.drawing.objects.iter().filter(|o| all || s.drawing.selected.contains(&o.id)).cloned().collect();
        if objects.is_empty() {
            return Err(if all { "There is nothing drawn to copy.".into() } else { "Select the objects to copy, or copy all of them.".into() });
        }
        let classes: Vec<crate::annotate::LabelClass> = s.labels.taxonomy.classes.clone();
        // Where the objects are, and where the other project's clouds are.
        let lo_hi = objects.iter().flat_map(|o| crate::draw::corners(&o.shape)).fold(None, |b: Option<(glam::DVec3, glam::DVec3)>, p| Some(b.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p)))));
        let (lo, hi) = lo_hi.ok_or("There is nothing drawn to copy.")?;
        let target = self.session_of(to).ok_or("That project is no longer open.")?;
        let clouds = target.scenes().filter_map(|(id, _)| target.scene_box(id)).fold(None, |b: Option<(glam::DVec3, glam::DVec3)>, (a, z)| Some(b.map_or((a, z), |(lo, hi)| (lo.min(a), hi.max(z)))));
        let (clo, chi) = clouds.ok_or_else(|| format!("Open {to_name}'s cloud first: objects are copied only onto a project of the same place, and Alidian checks that by its clouds."))?;
        // The same place: the objects' box meets the clouds' box, give or take 25 m.
        let pad = glam::DVec3::splat(25.0);
        let meets = (0..3).all(|k| lo[k] <= chi[k] + pad[k] && hi[k] >= clo[k] - pad[k]);
        if !meets {
            let gap = ((lo + hi) * 0.5 - (clo + chi) * 0.5).length();
            let far = if gap >= 1000.0 { format!("{:.0} km", gap / 1000.0) } else { format!("{gap:.0} m") };
            return Err(format!("{from_name} and {to_name} are not the same place: the objects are {far} from {to_name}'s clouds, so they were not copied."));
        }
        // Each label goes with its objects: the same id there, else the same name, else it is added.
        let used: std::collections::BTreeSet<String> = objects.iter().filter_map(|o| o.label.clone()).collect();
        let mut labels = BTreeMap::new();
        let mut adding = Vec::new();
        for id in used {
            let Some(class) = classes.iter().find(|c| c.id == id) else {
                continue;
            };
            let there = &target.labels.taxonomy;
            match there.find(&id).map(|c| c.id.clone()).or_else(|| there.classes.iter().find(|c| c.name.eq_ignore_ascii_case(&class.name)).map(|c| c.id.clone())) {
                Some(here) => {
                    labels.insert(id, here);
                }
                None => {
                    labels.insert(id.clone(), id);
                    adding.push(class.clone());
                }
            }
        }
        if !self.enter(to) {
            return Err("That project is no longer open.".into());
        }
        let done = (|| {
            if !adding.is_empty() {
                self.session.labels_take(adding, false, &from_name)?;
            }
            self.session.objects_paste(objects, &labels, &from_name)
        })();
        self.leave();
        let n = done?;
        Ok(format!("Copied {n} object{} to {to_name}.", if n == 1 { "" } else { "s" }))
    }

    /// Keep the project in front told which other projects are open (for the Labels panel).
    fn refresh_others(&mut self) {
        let list: Vec<(u32, String)> = self.tabs.iter().filter(|t| t.id != self.front).map(|t| (t.id, self.name_of(t.id))).collect();
        if self.at == self.front && self.session.other_tabs != list {
            self.session.other_tabs = list;
            self.session.touch("labels");
        }
    }

    /// Run a command: the tabs' own here, the rest in the project in front.
    pub fn run(&mut self, id: &str, args: &Value) -> Result<Value, String> {
        if Self::is_tabs_own(id) {
            command_docs::check(id, args)?;
            let done = self.tab_command(id, args);
            self.share();
            self.refresh_others();
            return done;
        }
        let done = self.user(|s| s.run(id, args));
        self.settle();
        done
    }

    /// A key went down in the project in front.
    pub fn key(&mut self, key: &str, code: &str, mods: u8, typing: bool) -> bool {
        let used = self.user(|s| s.key(key, code, mods, typing));
        self.settle();
        used
    }

    /// Something the user does in the project in `session` (a command, a key,
    /// the pointer, a file of labels): when it changed the project, the
    /// project is marked as the user's too, so a tab an agent opened is no
    /// longer only the agent's.
    pub fn user<T>(&mut self, act: impl FnOnce(&mut Session) -> T) -> T {
        let before = self.session.project_rev();
        let out = act(&mut self.session);
        if self.session.project_rev() != before && !self.session.by_agent() {
            self.session.agents.user_changed = true;
        }
        out
    }

    /// Carry out the tab commands a key or the command list ran, and share what changed of the user's own.
    fn settle(&mut self) {
        for (id, args) in std::mem::take(&mut self.session.tab_requests) {
            if let Err(why) = self.tab_command(&id, &args) {
                self.session.say(&why);
            }
        }
        self.share();
        self.refresh_others();
    }

    // --- agents -------------------------------------------------------------------------

    /// The tab an agent works in: where it was, or the one in front at its first call.
    fn home_of(&mut self, key: &str) -> u32 {
        match self.homes.get(key).copied().filter(|id| self.tab(*id).is_some()) {
            Some(id) => id,
            None => {
                self.homes.insert(key.to_string(), self.front);
                self.front
            }
        }
    }

    /// How an agent is known here: by its connection when alidian-mcp says
    /// which (`who`), else by its name; its name is kept for showing.
    fn agent_key(&mut self, agent: &str, who: &str) -> (String, String) {
        let name = crate::agent::clean_name(agent);
        let who: String = who.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(48).collect();
        let key = if who.is_empty() { format!("name:{name}") } else { format!("who:{who}") };
        if self.names.len() < 64 || self.names.contains_key(&key) {
            self.names.insert(key.clone(), name.clone());
        }
        (key, name)
    }

    /// An agent's name, by how it is known here.
    fn agent_name(&self, key: &str) -> String {
        self.names.get(key).cloned().unwrap_or_else(|| key.trim_start_matches("name:").to_string())
    }

    /// One call from an agent, carried out in the agent's own tab. `who` is
    /// its connection, as alidian-mcp tells it ("" when not told: then its
    /// name). The reply as JSON text; a call the page finishes says which
    /// project it is for.
    pub fn agent_call(&mut self, tool: &str, args: &str, agent: &str, who: &str) -> String {
        let (key, name) = self.agent_key(agent, who);
        let home = self.home_of(&key);
        let parsed: Option<Value> = serde_json::from_str(args).ok();
        let command = parsed.as_ref().filter(|_| tool == "run").and_then(|a| a.get("id")).and_then(Value::as_str).filter(|id| Self::is_tabs_own(id)).map(str::to_string);
        let clock = self.clock;
        if let Some(t) = self.tab_mut(home) {
            t.agent = Some(key.clone());
            t.agent_at = clock;
        }
        if let Some(id) = command {
            let given = parsed.as_ref().and_then(|a| a.get("args")).cloned().unwrap_or(Value::Null);
            return self.agent_tab_command(home, &key, &name, &id, &given).to_string();
        }
        self.enter(home);
        // A project behind is brought up to date first: its views, the parts it wants.
        if home != self.front {
            let (w, h) = self.session.canvas;
            if w > 0.0 && h > 0.0 {
                self.session.update(w / h, h);
            }
        }
        let reply = self.session.agent_call(tool, args, agent);
        // An agent cannot change tabs from within a command; only by the tabs' own commands.
        self.session.tab_requests.clear();
        self.share();
        self.leave();
        match serde_json::from_str::<Value>(&reply) {
            Ok(mut v) => {
                if let Some(value) = v.get_mut("value").and_then(Value::as_object_mut) {
                    if tool == "state" {
                        value.insert("project".into(), json!({ "id": home, "name": self.name_of(home) }));
                        value.insert("projects".into(), self.listed());
                    } else if value.contains_key("page") {
                        value.insert("project".into(), json!(home));
                    }
                }
                v.to_string()
            }
            Err(_) => reply,
        }
    }

    /// The other project a command of an agent's reaches (`id`) lets agents in
    /// too. Agents' settings are the user's and the same in every project;
    /// this holds should that ever change.
    fn agents_reach(&self, args: &Value) -> Result<(), String> {
        let other = args.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        match other.and_then(|id| self.session_of(id)) {
            Some(s) if !s.agents.settings.allow => Err(crate::agent::NOT_ALLOWED.into()),
            Some(s) if s.agents.stopped => Err(crate::agent::STOPPED.into()),
            _ => Ok(()),
        }
    }

    /// A tab command an agent runs: it moves the agent, and the user's view only when they were looking at the agent's tab.
    fn agent_tab_command(&mut self, home: u32, key: &str, name: &str, id: &str, args: &Value) -> Value {
        let done = self.agent_tab_inner(home, key, id, args);
        // Listed as the agent's step, in the tab it is in now.
        let now = self.home_of(key);
        let rev = self.session_of(now).map_or(0, Session::project_rev);
        self.enter(now);
        let step = self.session.agent_step(name, "run", &format!("run {id}"));
        let answer = match &done {
            Ok(said) => said.clone(),
            Err(why) => why.clone(),
        };
        self.session.agent_done(step, done.is_ok(), &answer);
        self.leave();
        self.share();
        match done {
            Ok(said) => json!({ "ok": true, "value": { "value": { "project": now, "projects": self.listed() }, "said": said }, "rev": rev }),
            Err(why) => json!({ "ok": false, "error": why, "rev": rev }),
        }
    }

    fn agent_tab_inner(&mut self, home: u32, key: &str, id: &str, args: &Value) -> Result<String, String> {
        let agent = key;
        let (settings, stopped) = self.session_of(home).map(|s| (s.agents.settings.clone(), s.agents.stopped)).ok_or("That project is no longer open.")?;
        if !settings.allow {
            return Err(crate::agent::NOT_ALLOWED.into());
        }
        if stopped {
            return Err(crate::agent::STOPPED.into());
        }
        command_docs::check(id, args)?;
        let level = settings.level;
        let needs = |effect: Effect, what: &str, level_name: &str| -> Result<(), String> {
            if level.allows(effect) {
                Ok(())
            } else {
                Err(format!("\"{id}\" {what}, which {} does not allow. The user can give agents {level_name} in the Agents panel.", level.title()))
            }
        };
        let watched = self.front == home;
        match id {
            "project.new" => {
                needs(Effect::Edit, "opens a project", "Work")?;
                let new = self.add()?;
                if let Some(t) = self.tab_mut(new) {
                    t.by = Some(agent.to_string());
                }
                self.homes.insert(agent.to_string(), new);
                if watched {
                    self.bring(new)?;
                }
                Ok(format!("A new project is open in tab {new}: you work there now."))
            }
            "project.close" => {
                let which = self.named(args, home)?;
                // Its own: a tab it opened in which the user has changed nothing and opened nothing,
                // by any way in (commands, keys, the pointer, imports, logged steps, files).
                let user_changed = self.session_of(which).is_none_or(|s| s.agents.user_changed);
                let own = self.tab(which).is_some_and(|t| t.by.as_deref() == Some(agent)) && !user_changed;
                needs(if own { Effect::Edit } else { Effect::Destroy }, "closes a project", "Full control")?;
                self.read_now(which);
                if self.tab(which).is_some_and(Tab::dirty) {
                    if args.get("force").and_then(Value::as_bool) != Some(true) {
                        return Err(format!("{} has changes not saved to a file: save the project first (alidian_save), or close with \"force\": true.", self.name_of(which)));
                    }
                    // Throwing away unsaved work is Full control's, whoever made it.
                    needs(Effect::Destroy, "throws away changes not saved to a file", "Full control")?;
                }
                let name = self.name_of(which);
                self.remove(which);
                let now = self.home_of(agent);
                Ok(format!("{name} is closed. You work in {} now.", self.name_of(now)))
            }
            "project.rename" => {
                needs(Effect::Edit, "renames a project", "Work")?;
                let mut given = args.clone();
                if given.get("id").is_none() {
                    given["id"] = json!(home);
                }
                self.tab_command(id, &given)?;
                Ok("Renamed.".into())
            }
            "project.move" => {
                needs(Effect::Edit, "moves a tab", "Work")?;
                self.tab_command(id, args)?;
                Ok("Moved.".into())
            }
            "project.close_cancel" => Err("Only the user answers that question.".into()),
            "draw.copy_to" => {
                // Adds to another project, as one step Undo takes back there.
                needs(Effect::Edit, "copies objects to another project", "Work")?;
                self.agents_reach(args)?;
                self.copy_objects(home, args)
            }
            "labels.copy_from" => {
                // Replacing the list removes labels: Full control's.
                let replace = args.get("mode").and_then(Value::as_str) == Some("replace");
                needs(if replace { Effect::Destroy } else { Effect::Edit }, if replace { "replaces this project's label list" } else { "adds labels to this project" }, if replace { "Full control" } else { "Work" })?;
                self.agents_reach(args)?;
                self.labels_from(home, args)
            }
            _ => {
                let to = self.target(id, args, home)?;
                self.homes.insert(agent.to_string(), to);
                let clock = self.clock;
                if let Some(t) = self.tab_mut(to) {
                    t.agent = Some(agent.to_string());
                    t.agent_at = clock;
                }
                if watched {
                    self.bring(to)?;
                }
                Ok(format!("You work in {} now.", self.name_of(to)))
            }
        }
    }

    // --- names, marks and what the strip shows ---------------------------------------------------

    /// A tab's name: the one given, else its first cloud's, else the files it had, else its number.
    pub fn name_of(&self, id: u32) -> String {
        let Some(t) = self.tab(id) else {
            return String::new();
        };
        if !t.name.is_empty() {
            return t.name.clone();
        }
        let cloud = self.session_of(id).and_then(|s| s.scenes().next().map(|(_, scene)| stem(&scene.name)));
        cloud.or_else(|| t.wanted.first().map(|w| stem(w))).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Project {}", t.number))
    }

    /// The tabs as an agent is told them.
    fn listed(&self) -> Value {
        Value::Array(self.tabs.iter().map(|t| json!({ "id": t.id, "name": self.name_of(t.id), "front": t.id == self.front, "clouds": self.session_of(t.id).map_or(0, |s| s.scenes().count()) })).collect())
    }

    /// The strip of tabs, for the page.
    pub fn tabs_snapshot(&self) -> String {
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .map(|t| {
                let s = self.session_of(t.id);
                let agent = t.agent.as_ref().filter(|a| self.homes.get(*a) == Some(&t.id) && s.is_some_and(|s| s.agents.settings.allow && !s.agents.connected.is_empty())).map(|a| {
                    let busy = self.clock - t.agent_at < AGENT_BUSY_MS || s.is_some_and(Session::agent_at_work);
                    let name = self.agent_name(a);
                    let rgb = crate::show::agent_rgb(&name);
                    json!({ "name": crate::show::shown_name(&name), "rgb": format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]), "busy": busy })
                });
                // The only project, holding nothing, has nothing to close.
                let closable = self.tabs.len() > 1 || !(t.name.is_empty() && t.file.is_none() && t.wanted.is_empty() && !t.dirty() && s.is_some_and(|s| s.scenes().next().is_none() && !s.has_jobs() && s.state_rev() == t.read_rev));
                json!({
                    "id": t.id,
                    "name": self.name_of(t.id),
                    "closable": closable,
                    "front": t.id == self.front,
                    "dirty": t.dirty(),
                    "clouds": s.map_or(0, |s| s.scenes().count()),
                    "wanted": if s.is_some_and(|s| s.scenes().next().is_none() && !s.has_jobs()) { t.wanted.clone() } else { Vec::new() },
                    "agent": agent,
                })
            })
            .collect();
        let confirm = self.confirm.filter(|id| self.tab(*id).is_some()).map(|id| json!({ "id": id, "name": self.name_of(id) }));
        json!({ "tabs": tabs, "front": self.front, "most": MOST_TABS, "can_add": self.tabs.len() < MOST_TABS, "confirm": confirm }).to_string()
    }

    /// Changes whenever a topic's snapshot would; every topic changes when another project comes in front.
    pub fn revision(&self, topic: &str) -> u32 {
        if topic == "tabs" {
            return (hash(&self.tabs_snapshot()) as u32) | 1;
        }
        self.session.revision(topic).wrapping_add(self.epoch.wrapping_mul(0x9E37_79B1))
    }

    pub fn snapshot(&self, topic: &str) -> String {
        if topic == "tabs" {
            self.tabs_snapshot()
        } else {
            self.session.snapshot(topic)
        }
    }

    // --- time ------------------------------------------------------------------------------------

    /// Let time pass in the projects behind: their work goes on, the ones
    /// with something running keep asking for their points, and the idle ones
    /// give theirs back. The canvas is `aspect` times `h` pixels wide.
    pub fn tick(&mut self, dt_ms: f32, aspect: f32, h: f32) {
        if dt_ms.is_finite() && dt_ms > 0.0 {
            self.clock += f64::from(dt_ms);
        }
        let clock = self.clock;
        for i in 0..self.parked.len() {
            let id = self.parked[i].0;
            let s = &mut self.parked[i].1;
            s.advance(dt_ms);
            let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
                continue;
            };
            let awake = s.busy_now() || (t.agent.is_some() && clock - t.agent_at < AGENT_AWAKE_MS);
            if awake {
                if t.asleep {
                    t.asleep = false;
                    s.set_cpu_limit(DEFAULT_CPU_LIMIT);
                }
                s.update(aspect, h);
            } else if !t.asleep && clock - t.behind_since > SLEEP_AFTER_MS {
                t.asleep = true;
                s.sleep_points();
            }
        }
        // Each project's text is read once it has stopped changing.
        let ids = self.tab_ids();
        for id in ids {
            let Some(rev) = self.session_of(id).map(Session::state_rev) else {
                continue;
            };
            let Some(t) = self.tab_mut(id) else {
                continue;
            };
            if rev != t.seen_rev {
                t.seen_rev = rev;
                t.seen_at = clock;
            } else if rev != t.read_rev && clock - t.seen_at >= SETTLE_MS {
                self.read_now(id);
            }
        }
        // Names follow their clouds: the Labels panel's list of other projects too.
        if self.stack.is_empty() {
            self.refresh_others();
        }
    }

    /// Read a project's text now, for its unsaved mark.
    fn read_now(&mut self, id: u32) {
        let Some((rev, text)) = self.session_of(id).map(|s| (s.state_rev(), hash(&s.project_json()))) else {
            return;
        };
        if let Some(t) = self.tab_mut(id) {
            t.now = text;
            t.read_rev = rev;
            t.seen_rev = rev;
        }
    }

    // --- project files -------------------------------------------------------------------------------

    /// Open a project file the user chose: into the tab in front when it holds
    /// nothing, else into a tab of its own; one already open is brought in
    /// front instead. A refusal is said on the status line; false then.
    pub fn project_open(&mut self, text: &str, file: &str) -> bool {
        let file_hash = hash(text);
        for id in self.tab_ids() {
            self.read_now(id);
        }
        // Open already, and unchanged since: brought in front. One changed since gets the saved version beside it.
        if let Some(open) = self.tabs.iter().find(|t| t.file.as_deref() == Some(file) && t.file_hash == file_hash && !file.is_empty() && !t.dirty()).map(|t| t.id) {
            let _ = self.bring(open);
            self.session.say(&format!("{file} is open already: here it is."));
            return true;
        }
        let before = self.front;
        let front = self.front;
        // Into the tab in front when it has no project work of its own (a
        // cloud just opened takes its project file); else a tab of its own.
        let made = if self.unworked(front) {
            None
        } else {
            match self.add() {
                Ok(id) => {
                    let _ = self.bring(id);
                    Some(id)
                }
                Err(why) => {
                    self.session.say(&why);
                    return false;
                }
            }
        };
        // Into a tab already open it is one step: Undo takes it back out.
        match self.session.project_load(text, made.is_none()) {
            Ok(()) => {
                let (rev, now) = (self.session.state_rev(), hash(&self.session.project_json()));
                let front = self.front;
                if let Some(t) = self.tab_mut(front) {
                    t.name = stem(file);
                    t.file = (!file.is_empty()).then(|| file.to_string());
                    t.file_hash = file_hash;
                    t.saved = now;
                    t.now = now;
                    t.read_rev = rev;
                    t.seen_rev = rev;
                    // Kept in the browser as a tab of its own from now on.
                    t.kept_rev = 0;
                }
                true
            }
            Err(why) => {
                if let Some(id) = made {
                    let _ = self.bring(before);
                    self.remove(id);
                    self.closed.retain(|c| *c != id);
                }
                self.session.say(&why);
                false
            }
        }
    }

    /// An agent opens a project file: into its own tab when that holds
    /// nothing, else into a new tab it then works in (brought in front only
    /// when the user was looking at the agent's tab). False, said, when it
    /// cannot be read.
    pub fn project_open_agent(&mut self, text: &str, file: &str, agent: &str, who: &str) -> bool {
        let (name, _) = self.agent_key(agent, who);
        let home = self.home_of(&name);
        let watched = home == self.front;
        let into = if self.blank(home) {
            home
        } else {
            match self.add() {
                Ok(id) => id,
                Err(why) => {
                    self.session.say(&why);
                    return false;
                }
            }
        };
        let loaded = match self.session_of_mut(into) {
            Some(s) => s.project_load(text, false).map(|()| (s.state_rev(), hash(&s.project_json()))),
            None => return false,
        };
        match loaded {
            Ok((rev, now)) => {
                if let Some(t) = self.tab_mut(into) {
                    t.name = stem(file);
                    t.file = (!file.is_empty()).then(|| file.to_string());
                    t.file_hash = hash(text);
                    t.saved = now;
                    t.now = now;
                    t.read_rev = rev;
                    t.seen_rev = rev;
                    t.kept_rev = 0;
                    if into != home {
                        t.by = Some(name.clone());
                    }
                }
                self.homes.insert(name, into);
                if watched {
                    let _ = self.bring(into);
                }
                true
            }
            Err(why) => {
                if into != home {
                    self.remove(into);
                    self.closed.retain(|c| *c != into);
                }
                self.session.say(&why);
                false
            }
        }
    }

    /// The project kept in the browser before tabs existed: taken up in the
    /// first tab, and kept as a tab from now on.
    pub fn legacy_restore(&mut self, text: &str) -> Result<(), String> {
        let front = self.front;
        self.session.project_load(text, false)?;
        self.read_now(front);
        if let Some(t) = self.tab_mut(front) {
            t.saved = t.now;
            t.kept_rev = 0;
        }
        Ok(())
    }

    /// A project was saved to a file (`id`, or the one in front): it has no unsaved changes now.
    pub fn project_saved_in(&mut self, id: u32, file: &str) {
        self.read_now(id);
        if let Some(t) = self.tab_mut(id) {
            t.saved = t.now;
            if !file.is_empty() {
                t.file = Some(file.to_string());
            }
        }
    }

    /// The project in front was saved to a file: it has no unsaved changes now.
    pub fn project_saved(&mut self, file: &str) {
        let front = self.front;
        self.read_now(front);
        if let Some(t) = self.tab_mut(front) {
            t.saved = t.now;
            if !file.is_empty() {
                t.file = Some(file.to_string());
            }
        }
    }

    // --- kept in the browser ---------------------------------------------------------------------------

    /// The tabs whose project changed since the page last kept it, and stopped changing.
    pub fn keep_wanted(&self) -> Vec<u32> {
        self.tabs.iter().filter(|t| t.read_rev != t.kept_rev && t.read_rev == t.seen_rev).map(|t| t.id).collect()
    }

    /// A tab as the browser keeps it: its name, its project, its look, the clouds open in it. Empty for no such tab.
    pub fn kept(&mut self, id: u32) -> String {
        let Some(s) = self.session_of(id) else {
            return String::new();
        };
        let clouds: Vec<String> = s.scenes().map(|(_, scene)| scene.name.clone()).collect();
        let (project, look) = (s.project_json(), s.project_look());
        let Some(t) = self.tab_mut(id) else {
            return String::new();
        };
        t.kept_rev = t.read_rev;
        let clouds = if clouds.is_empty() { t.wanted.clone() } else { clouds };
        json!({ "alidian": "tab", "id": id, "name": t.name, "number": t.number, "file": t.file, "dirty": t.dirty(), "clouds": clouds, "look": look, "project": project }).to_string()
    }

    /// The order of the tabs and the one in front, as the browser keeps them.
    pub fn tabs_kept(&self) -> String {
        json!({ "order": self.tab_ids(), "front": self.front }).to_string()
    }

    /// Take up a tab kept on an earlier visit: into the one empty tab the
    /// page starts with, else as a tab behind. False when it cannot be read.
    pub fn tab_restore(&mut self, text: &str) -> bool {
        let Ok(kept) = serde_json::from_str::<Value>(text) else {
            return false;
        };
        let Some(project) = kept.get("project").and_then(Value::as_str) else {
            return false;
        };
        let wanted_id = kept.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
        let front = self.front;
        let into_first = self.tabs.len() == 1 && self.blank(front);
        let id = if into_first {
            self.front
        } else {
            match self.add() {
                Ok(id) => id,
                Err(_) => return false,
            }
        };
        let loaded = {
            let Some(s) = self.session_of_mut(id) else {
                return false;
            };
            let loaded = s.project_load(project, false);
            if loaded.is_ok() {
                if let Some(look) = kept.get("look") {
                    s.apply_project_look(look);
                }
            }
            loaded.map(|()| (s.state_rev(), hash(&s.project_json())))
        };
        let (rev, now) = match loaded {
            Ok(read) => read,
            Err(_) => {
                if !into_first {
                    self.remove(id);
                    self.closed.retain(|c| *c != id);
                }
                return false;
            }
        };
        // It keeps the id it was kept under, so the page's keeping stays in step.
        let id = match wanted_id.filter(|w| *w != id && self.tab(*w).is_none()) {
            Some(w) => {
                self.renumber(id, w);
                w
            }
            None => id,
        };
        self.next_id = self.next_id.max(id + 1);
        let dirty = kept.get("dirty").and_then(Value::as_bool).unwrap_or(false);
        if let Some(t) = self.tab_mut(id) {
            t.name = kept.get("name").and_then(Value::as_str).unwrap_or("").chars().take(NAME_MOST).collect();
            t.number = kept.get("number").and_then(Value::as_u64).map_or(t.number, |n| n.min(9999) as u32);
            t.file = kept.get("file").and_then(Value::as_str).map(str::to_string);
            t.wanted = kept.get("clouds").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).take(64).map(str::to_string).collect()).unwrap_or_default();
            t.now = now;
            t.saved = if dirty { !now } else { now };
            t.read_rev = rev;
            t.seen_rev = rev;
            t.kept_rev = rev;
        }
        true
    }

    /// Give a tab another id (one it was kept under).
    fn renumber(&mut self, from: u32, to: u32) {
        if let Some(t) = self.tab_mut(from) {
            t.id = to;
        }
        for (p, _) in &mut self.parked {
            if *p == from {
                *p = to;
            }
        }
        if self.at == from {
            self.at = to;
        }
        if self.front == from {
            self.front = to;
        }
    }

    /// The kept tabs are all taken up: put them in their order, the one that was in front in front.
    pub fn tabs_restored(&mut self, kept: &str) {
        let Ok(v) = serde_json::from_str::<Value>(kept) else {
            return;
        };
        let order: Vec<u32> = v.get("order").and_then(Value::as_array).map(|a| a.iter().filter_map(|n| n.as_u64().and_then(|n| u32::try_from(n).ok())).collect()).unwrap_or_default();
        self.tabs.sort_by_key(|t| order.iter().position(|id| *id == t.id).unwrap_or(usize::MAX));
        if let Some(front) = v.get("front").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
            let _ = self.bring(front);
        }
    }
}

impl Tab {
    fn new(id: u32, number: u32, blank: u64, rev: u64) -> Tab {
        Tab { id, name: String::new(), number, file: None, file_hash: 0, saved: blank, now: blank, read_rev: rev, seen_rev: rev, seen_at: 0.0, kept_rev: rev, wanted: Vec::new(), by: None, agent: None, agent_at: f64::NEG_INFINITY, behind_since: 0.0, asleep: false }
    }

    /// Whether the project has changes not saved to a file.
    fn dirty(&self) -> bool {
        self.now != self.saved
    }
}

impl Session {
    /// Whether a file is being read, or was: the Files panel has a card.
    pub(crate) fn has_jobs(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Something is running here that needs time and points: a file being read, an analysis, a recipe, parts on their way.
    pub(crate) fn busy_now(&self) -> bool {
        self.loading() > 0 || !self.analyses.running.is_empty() || self.agents.recipe_run.is_some() || self.jobs.iter().any(|j| j.state == crate::ui::JobState::Reading)
    }

    /// An agent's analysis or recipe is running here.
    pub(crate) fn agent_at_work(&self) -> bool {
        self.agents.queued_by.values().any(|(_, agent)| *agent) || self.agents.recipe_run.as_ref().is_some_and(|r| r.level.is_some())
    }

    /// A number that changes when the project or how it looks does: what the browser keeps of a tab.
    pub(crate) fn state_rev(&self) -> u64 {
        self.project_rev() ^ (u64::from(self.revision("look")) << 20) ^ (u64::from(self.revision("settings")) << 40) ^ (u64::from(self.revision("scene")) << 8)
    }

    /// How this project looks, which goes with its tab: the points' size and shape, the colour mode and ramp, the units.
    pub(crate) fn project_look(&self) -> Value {
        json!({ "point_px": self.point_px, "round_points": self.round_points, "adaptive": self.adaptive, "edl": self.edl, "ramp": self.ramp, "single": self.single, "units": self.units, "mode": self.mode.id(), "mode_auto": self.mode_auto })
    }

    /// Take up a look kept with a tab; what cannot be read stays as it is.
    pub(crate) fn apply_project_look(&mut self, look: &Value) {
        let mut settings = self.settings();
        let f = |k: &str| look.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
        if let Some(v) = f("point_px") {
            settings.point_px = v as f32;
        }
        if let Some(v) = look.get("round_points").and_then(Value::as_bool) {
            settings.round_points = v;
        }
        if let Some(v) = look.get("adaptive").and_then(Value::as_bool) {
            settings.adaptive = v;
        }
        if let Some(v) = f("edl") {
            settings.edl = v as f32;
        }
        if let Some(v) = look.get("ramp").and_then(Value::as_str) {
            settings.ramp = v.to_string();
        }
        if let Some(v) = look.get("single").cloned().and_then(|v| serde_json::from_value(v).ok()) {
            settings.single = v;
        }
        if let Some(v) = look.get("units").cloned().and_then(|v| serde_json::from_value(v).ok()) {
            settings.units = v;
        }
        self.apply_settings(settings);
        if let Some(mode) = look.get("mode").and_then(Value::as_str).and_then(crate::color::Mode::parse) {
            self.mode = mode;
            self.mode_auto = look.get("mode_auto").and_then(Value::as_bool).unwrap_or(true);
            self.touch("look");
        }
    }
}

#[cfg(test)]
mod tests;
