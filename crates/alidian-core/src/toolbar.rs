//! The strip of tools along the edge of the view, described as data like the
//! panels: which glyph, what it is called, its keys, whether it is in hand,
//! and the command it runs.

use crate::command;
use crate::draw::tools::ToolKind;
use crate::glyph;
use crate::measure::Kind;
use crate::nav::Style;
use crate::panel::Run;
use crate::session::Session;
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Clone, Debug, Serialize)]
pub struct Tool {
    pub glyph: &'static str,
    /// The glyph's SVG path, so the page needs no glyphs of its own.
    pub d: &'static str,
    pub title: &'static str,
    pub keys: Vec<String>,
    pub pressed: bool,
    pub run: Run,
}

#[derive(Clone, Debug, Serialize)]
pub struct ToolGroup {
    pub label: &'static str,
    pub tools: Vec<Tool>,
}

impl Session {
    fn tool(&self, glyph: &'static str, id: &'static str, pressed: bool) -> Tool {
        Tool { glyph, d: glyph::path(glyph).unwrap_or(""), title: command::find(id).map_or(id, |s| s.title), keys: self.keymap.keys_of(id), pressed, run: Run { id, args: Value::Null, arg: None } }
    }

    /// The tools, in groups drawn apart.
    pub fn toolbar(&self) -> Vec<ToolGroup> {
        let style = |s: Style| self.style == s;
        let kind = |k: Kind| self.tool == Some(k);
        vec![
            ToolGroup { label: "Steering", tools: vec![self.tool("orbit", "nav.orbit", style(Style::Orbit)), self.tool("fly", "nav.fly", style(Style::Fly)), self.tool("map", "nav.topdown", style(Style::TopDown))] },
            ToolGroup {
                label: "Measure",
                tools: vec![
                    self.tool("select", "tool.select", self.tool.is_none() && self.drawing.tool.is_none()),
                    self.tool("point", "measure.point", kind(Kind::Point)),
                    self.tool("distance", "measure.distance", kind(Kind::Distance)),
                    self.tool("path", "measure.path", kind(Kind::Path)),
                    self.tool("area", "measure.area", kind(Kind::Area)),
                    self.tool("height", "measure.height", kind(Kind::Height)),
                    self.tool("angle", "measure.angle", kind(Kind::Angle)),
                    self.tool("slope", "measure.slope", kind(Kind::Slope)),
                ],
            },
            ToolGroup { label: "Draw", tools: ToolKind::DRAW.iter().map(|k| self.tool(k.glyph(), k.command(), self.drawing.tool == Some(*k))).collect() },
            ToolGroup { label: "Paint", tools: ToolKind::PAINT.iter().map(|k| self.tool(k.glyph(), k.command(), self.drawing.tool == Some(*k))).collect() },
            ToolGroup { label: "Clip", tools: vec![self.tool("box", "clip.box", false), self.tool("slice", "clip.slab", false), self.tool("levels", "clip.height", false)] },
            ToolGroup { label: "View", tools: vec![self.tool("fit", "view.fit", false), self.tool("grid", "view.grid", self.grid), self.tool("commands", "palette.open", self.palette.open)] },
        ]
    }

    pub(crate) fn toolbar_snapshot(&self) -> Value {
        serde_json::to_value(self.toolbar()).unwrap_or_else(|_| json!([]))
    }
}
