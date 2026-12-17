//! Where the panels sit around the view. The layout is a tree: a split has
//! two sides and a share of the space for the first; a leaf is a stack of
//! panels shown as tabs, or the view itself. There is always exactly one view.

use crate::session::Session;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Every panel there is.
pub const PANELS: [&str; 20] = ["tools", "measure", "look", "clip", "files", "keys", "settings", "frames", "draw", "history", "labels", "attributes", "validation", "photo", "tasks", "review", "metrics", "survey", "results", "agents"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    /// Side by side.
    Row,
    /// One above the other.
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
    /// Into the target's own stack of tabs.
    Tab,
}

impl Side {
    pub fn parse(text: &str) -> Option<Side> {
        Some(match text {
            "left" => Side::Left,
            "right" => Side::Right,
            "top" => Side::Top,
            "bottom" => Side::Bottom,
            "tab" => Side::Tab,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
            Side::Bottom => "bottom",
            Side::Tab => "tab",
        }
    }
}

/// Where a panel let go at (`x`, `y`) over a target `w` by `h` goes: into the
/// target's tabs when let go in the middle of a stack, otherwise beside the
/// target on its nearest edge. The view is never a stack.
pub fn drop_side(x: f32, y: f32, w: f32, h: f32, tabbable: bool) -> Side {
    let share = |at: f32, size: f32| if at.is_finite() && size.is_finite() && size > 0.0 { (at / size).clamp(0.0, 1.0) } else { 0.5 };
    let (u, v) = (share(x, w), share(y, h));
    let middle = 0.25..=0.75;
    if tabbable && middle.contains(&u) && middle.contains(&v) {
        return Side::Tab;
    }
    let edges = [(u, Side::Left), (1.0 - u, Side::Right), (v, Side::Top), (1.0 - v, Side::Bottom)];
    edges.into_iter().fold((f32::INFINITY, Side::Left), |best, (gap, side)| if gap < best.0 { (gap, side) } else { best }).1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "kind")]
pub enum Node {
    Split { dir: Dir, ratio: f32, a: Box<Node>, b: Box<Node> },
    Tabs { panels: Vec<String>, active: usize },
    View,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dock {
    pub root: Node,
}

fn tabs(panels: &[&str]) -> Box<Node> {
    Box::new(Node::Tabs { panels: panels.iter().map(|p| p.to_string()).collect(), active: 0 })
}

impl Default for Dock {
    /// The view controls over the files (with keys and settings behind them)
    /// on the left; look, measurements and clips down the right; the view in
    /// the middle.
    fn default() -> Dock {
        let left = Node::Split { dir: Dir::Column, ratio: 0.6, a: tabs(&["tools"]), b: tabs(&["files", "frames", "survey", "tasks", "metrics", "keys", "settings"]) };
        let lower = Node::Split { dir: Dir::Column, ratio: 0.55, a: tabs(&["measure", "draw", "attributes"]), b: tabs(&["clip", "history", "validation", "review", "agents"]) };
        let right = Node::Split { dir: Dir::Column, ratio: 0.48, a: tabs(&["look", "labels", "photo", "results"]), b: Box::new(lower) };
        let middle = Node::Split { dir: Dir::Row, ratio: 0.78, a: Box::new(Node::View), b: Box::new(right) };
        Dock { root: Node::Split { dir: Dir::Row, ratio: 0.16, a: Box::new(left), b: Box::new(middle) } }
    }
}

fn clamp(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(0.1, 0.9)
    } else {
        0.5
    }
}

impl Node {
    fn panels(&self, out: &mut Vec<String>) {
        match self {
            Node::View => {}
            Node::Tabs { panels, .. } => out.extend(panels.iter().cloned()),
            Node::Split { a, b, .. } => {
                a.panels(out);
                b.panels(out);
            }
        }
    }

    fn views(&self) -> usize {
        match self {
            Node::View => 1,
            Node::Tabs { .. } => 0,
            Node::Split { a, b, .. } => a.views() + b.views(),
        }
    }

    /// Take a panel out of whichever stack holds it.
    fn remove(&mut self, panel: &str) -> bool {
        match self {
            Node::View => false,
            Node::Tabs { panels, active } => {
                let before = panels.len();
                panels.retain(|p| p != panel);
                *active = (*active).min(panels.len().saturating_sub(1));
                panels.len() != before
            }
            Node::Split { a, b, .. } => a.remove(panel) || b.remove(panel),
        }
    }

    /// Fold away stacks left empty: a split with an empty side becomes its
    /// other side.
    fn collapse(self) -> Node {
        match self {
            Node::Split { dir, ratio, a, b } => {
                let (a, b) = (a.collapse(), b.collapse());
                let empty = |n: &Node| matches!(n, Node::Tabs { panels, .. } if panels.is_empty());
                if empty(&a) {
                    b
                } else if empty(&b) {
                    a
                } else {
                    Node::Split { dir, ratio: clamp(ratio), a: Box::new(a), b: Box::new(b) }
                }
            }
            other => other,
        }
    }

    /// The leaf that is the view (for target "view") or holds a panel.
    fn leaf_mut(&mut self, target: &str) -> Option<&mut Node> {
        match self {
            Node::View => (target == "view").then_some(self),
            Node::Tabs { panels, .. } => panels.iter().any(|p| p == target).then_some(self),
            Node::Split { a, b, .. } => match a.leaf_mut(target) {
                Some(found) => Some(found),
                None => b.leaf_mut(target),
            },
        }
    }

    fn split_mut(&mut self, path: &[u8]) -> Option<&mut Node> {
        match (path.split_first(), self) {
            (None, node @ Node::Split { .. }) => Some(node),
            (Some((step, rest)), Node::Split { a, b, .. }) => if *step == 0 { a } else { b }.split_mut(rest),
            _ => None,
        }
    }

    /// Keep only panels that exist, each once; fix what is out of range.
    fn tidy(self, seen: &mut Vec<String>) -> Node {
        match self {
            Node::View => Node::View,
            Node::Tabs { panels, active } => {
                let mut kept = Vec::new();
                for panel in panels {
                    if PANELS.contains(&panel.as_str()) && !seen.contains(&panel) {
                        seen.push(panel.clone());
                        kept.push(panel);
                    }
                }
                let active = active.min(kept.len().saturating_sub(1));
                Node::Tabs { panels: kept, active }
            }
            Node::Split { dir, ratio, a, b } => {
                let a = a.tidy(seen);
                Node::Split { dir, ratio: clamp(ratio), a: Box::new(a), b: Box::new(b.tidy(seen)) }
            }
        }
    }
}

impl Dock {
    /// The panels that are open, in layout order.
    pub fn panels(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.root.panels(&mut out);
        out
    }

    fn settle(&mut self) {
        self.root = std::mem::replace(&mut self.root, Node::View).collapse();
    }

    /// Put a panel beside `target` (a panel, or "view") or into its tabs.
    pub fn move_panel(&mut self, panel: &str, target: &str, side: Side) -> Result<(), String> {
        if !self.panels().iter().any(|p| p == panel) {
            return Err(format!("There is no open panel \"{panel}\"."));
        }
        if target != "view" && !self.panels().iter().any(|p| p == target) {
            return Err(format!("There is no open panel \"{target}\"."));
        }
        if target == "view" && side == Side::Tab {
            return Err("A panel cannot be a tab of the view. Put it beside the view.".into());
        }
        if panel == target {
            return Ok(());
        }
        self.root.remove(panel);
        let leaf = self.root.leaf_mut(target).ok_or_else(|| format!("There is no open panel \"{target}\"."))?;
        if side == Side::Tab {
            if let Node::Tabs { panels, active } = leaf {
                panels.push(panel.to_string());
                *active = panels.len() - 1;
            }
        } else {
            let fresh = Box::new(Node::Tabs { panels: vec![panel.to_string()], active: 0 });
            let old = Box::new(std::mem::replace(leaf, Node::View));
            let dir = if matches!(side, Side::Left | Side::Right) { Dir::Row } else { Dir::Column };
            // Beside the view a panel takes a fifth; beside a panel, half.
            let share = if target == "view" { 0.2 } else { 0.5 };
            *leaf = if matches!(side, Side::Left | Side::Top) { Node::Split { dir, ratio: share, a: fresh, b: old } } else { Node::Split { dir, ratio: 1.0 - share, a: old, b: fresh } };
        }
        self.settle();
        Ok(())
    }

    /// Set the share of a split. `path` walks from the root: 0 for the first
    /// side, 1 for the second.
    pub fn resize(&mut self, path: &[u8], ratio: f32) -> Result<(), String> {
        match self.root.split_mut(path) {
            Some(Node::Split { ratio: r, .. }) => {
                *r = clamp(ratio);
                Ok(())
            }
            _ => Err("There is no divider there.".into()),
        }
    }

    pub fn close(&mut self, panel: &str) {
        self.root.remove(panel);
        self.settle();
    }

    /// Show a panel that was closed: as a tab of the first stack, or beside
    /// the view when there is no stack.
    pub fn open(&mut self, panel: &str) {
        if self.panels().iter().any(|p| p == panel) {
            return;
        }
        fn first_tabs(node: &mut Node) -> Option<&mut Node> {
            match node {
                Node::Tabs { .. } => Some(node),
                Node::View => None,
                Node::Split { a, b, .. } => match first_tabs(a) {
                    Some(found) => Some(found),
                    None => first_tabs(b),
                },
            }
        }
        match first_tabs(&mut self.root) {
            Some(Node::Tabs { panels, active }) => {
                panels.push(panel.to_string());
                *active = panels.len() - 1;
            }
            _ => {
                let old = Box::new(std::mem::replace(&mut self.root, Node::View));
                self.root = Node::Split { dir: Dir::Row, ratio: 0.2, a: Box::new(Node::Tabs { panels: vec![panel.to_string()], active: 0 }), b: old };
            }
        }
    }

    /// Open a panel if it is closed, and bring it to the front.
    pub fn show(&mut self, panel: &str) {
        self.open(panel);
        self.activate(panel);
    }

    /// Bring a panel's tab to the front.
    pub fn activate(&mut self, panel: &str) {
        if let Some(Node::Tabs { panels, active }) = self.root.leaf_mut(panel) {
            *active = panels.iter().position(|p| p == panel).unwrap_or(*active);
        }
    }

    /// A layout read back from storage, made safe to use: unknown and
    /// repeated panels dropped, shares put in range, and the default if it
    /// does not hold exactly one view.
    pub fn sanitized(self) -> Dock {
        if self.root.views() != 1 {
            return Dock::default();
        }
        Dock { root: self.root.tidy(&mut Vec::new()).collapse() }
    }
}

impl Session {
    /// Run a layout command. `None` when `id` is not one.
    pub(crate) fn layout_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let text = |name: &str| args.get(name).and_then(Value::as_str).map(str::trim).ok_or_else(|| format!("This needs some text called \"{name}\"."));
        let panel = || text("panel").and_then(|p| if PANELS.contains(&p) { Ok(p) } else { Err(format!("There is no panel \"{p}\".")) });
        let result = match id {
            "layout.move" => (|| {
                let side = Side::parse(text("side")?).ok_or("A panel goes to the left, right, top or bottom of its target, or becomes a tab of it.")?;
                self.dock.move_panel(panel()?, text("target")?, side)
            })(),
            "layout.resize" => (|| {
                let path: Vec<u8> = args.get("path").cloned().and_then(|v| serde_json::from_value(v).ok()).ok_or("This needs \"path\": a list of 0s and 1s.")?;
                let ratio = args.get("ratio").and_then(Value::as_f64).ok_or("This needs a number called \"ratio\".")?;
                self.dock.resize(&path, ratio as f32)
            })(),
            "layout.close" => panel().map(|p| self.dock.close(p)),
            "layout.open" => panel().map(|p| self.dock.open(p)),
            "layout.activate" => panel().map(|p| self.dock.activate(p)),
            _ if id.strip_prefix("layout.show_").is_some_and(|p| PANELS.contains(&p)) => {
                self.dock.show(&id["layout.show_".len()..]);
                Ok(())
            }
            "layout.reset" => {
                self.dock = Dock::default();
                Ok(())
            }
            "layout.save" => text("name").and_then(|name| {
                if name.is_empty() {
                    return Err("A layout needs a name.".into());
                }
                self.docks.insert(name.to_string(), self.dock.clone());
                Ok(())
            }),
            "layout.load" => text("name").and_then(|name| {
                self.dock = self.docks.get(name).cloned().ok_or_else(|| format!("There is no saved layout \"{name}\"."))?;
                Ok(())
            }),
            "layout.delete" => text("name").map(|name| {
                self.docks.remove(name);
            }),
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["layout", "settings"]);
        }
        Some(result)
    }

    pub(crate) fn layout_snapshot(&self) -> Value {
        json!({ "dock": self.dock, "open": self.dock.panels(), "panels": PANELS, "saved": self.docks.keys().collect::<Vec<_>>() })
    }
}
