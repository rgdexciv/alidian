//! Labels in the session: the label list, the label each kind of drawing
//! is given, the commands that change them, and the Labels panel.

use super::{parse_colour, AttrKind, AttrSpec, Geometry, LabelClass, LineStyle, Taxonomy};
use crate::draw::tools::ToolKind;
use crate::draw::{Link, Object, ObjectId, Shape};
use crate::panel::{button, group, heading, labelled, option, row, run, text, unless, with, Widget};
use crate::session::Session;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The label list and which label each kind of drawing gets.
#[derive(Clone, Debug)]
pub struct Labels {
    pub taxonomy: Taxonomy,
    /// The label new drawings of each geometry are given.
    pub picked: BTreeMap<Geometry, String>,
    /// The label whose details the Labels panel shows.
    pub editing: Option<String>,
    /// A link of this kind waits for a click on the object to link to.
    pub linking: Option<String>,
    /// Which validation rules are on, and their thresholds.
    pub rules: super::validate::RuleSettings,
    /// A painting stroke under way.
    pub stroke: Option<super::paint::Stroke>,
    /// The brush's reach, in pixels.
    pub brush_px: f32,
    /// Which points a stroke may take.
    pub ground_mode: super::GroundMode,
    /// The camera whose photos the Photo panel shows.
    pub photo_camera: usize,
    /// A place in the cloud marked in the photos and the view.
    pub marked: Option<glam::DVec3>,
    /// A follow under way.
    pub follow: Option<super::Follow>,
    /// What the proposer suggested, waiting to be accepted or rejected.
    pub proposals: Vec<super::prelabel::Proposal>,
    /// What label exports write for each label.
    pub template: super::ExportTemplate,
    /// How many findings of a rule the Validation panel lists, once more
    /// were asked for. The person's view, not part of the project.
    pub findings_shown: BTreeMap<super::validate::Rule, usize>,
}

/// The Validation panel lists this many findings of a rule at first, and
/// "Show more" adds as many.
const FINDINGS: usize = 100;

impl Default for Labels {
    fn default() -> Labels {
        Labels { taxonomy: Taxonomy::driving(), picked: BTreeMap::new(), editing: None, linking: None, rules: super::validate::RuleSettings::default(), stroke: None, brush_px: 16.0, ground_mode: super::GroundMode::Any, photo_camera: 0, marked: None, follow: None, proposals: Vec::new(), template: super::ExportTemplate::default(), findings_shown: BTreeMap::new() }
    }
}

/// What a drawing tool draws, as a label geometry.
pub fn geometry_of_tool(kind: ToolKind) -> Option<Geometry> {
    match kind {
        ToolKind::Polyline | ToolKind::Arc | ToolKind::Spline => Some(Geometry::Line),
        ToolKind::Polygon => Some(Geometry::Polygon),
        ToolKind::Cuboid => Some(Geometry::Box),
        ToolKind::Edit | ToolKind::Cut => None,
        ToolKind::Brush | ToolKind::Lasso | ToolKind::Rect => Some(Geometry::Points),
    }
}

pub fn geometry_of_shape(shape: &Shape) -> Geometry {
    match shape {
        Shape::Polyline { .. } => Geometry::Line,
        Shape::Polygon { .. } => Geometry::Polygon,
        Shape::Cuboid { .. } => Geometry::Box,
    }
}

/// The form's defaults for fields an object has no value for yet.
pub fn fill_defaults(attrs: &mut BTreeMap<String, Value>, specs: &[AttrSpec]) {
    for spec in specs {
        if let Some(default) = &spec.default {
            attrs.entry(spec.key.clone()).or_insert_with(|| default.clone());
        }
    }
}

/// Colours given to labels made here, in turn.
const NEW_COLOURS: [[u8; 3]; 6] = [[214, 92, 97], [88, 166, 255], [255, 196, 87], [126, 210, 160], [196, 140, 255], [255, 140, 196]];

fn geometry_named(name: &str) -> Option<Geometry> {
    serde_json::from_value(Value::String(name.to_string())).ok()
}

impl Session {
    /// The label list and the labels picked for drawing.
    pub fn label_list(&self) -> &Labels {
        &self.labels
    }

    /// The label an object has, if it is in the list.
    pub(crate) fn class_of(&self, o: &Object) -> Option<&LabelClass> {
        o.label.as_deref().and_then(|id| self.labels.taxonomy.find(id))
    }

    /// The label new drawings from this tool get, with its form's defaults.
    pub(crate) fn picked_for(&self, kind: ToolKind) -> Option<&LabelClass> {
        let id = self.labels.picked.get(&geometry_of_tool(kind)?)?;
        self.labels.taxonomy.find(id)
    }

    fn count_labelled(&self, id: &str) -> usize {
        self.drawing.objects.iter().filter(|o| o.label.as_deref() == Some(id)).count()
    }

    /// How many points are painted with a label.
    pub(crate) fn count_painted(&self, id: &str) -> usize {
        let painted = self.drawing.objects.painted();
        let Some(code) = painted.codes.iter().position(|c| c == id).and_then(|p| u8::try_from(p + 1).ok()) else {
            return 0;
        };
        painted.scans.values().map(|list| list.iter().filter(|c| **c == code).count()).sum()
    }

    pub(crate) fn label_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let text_arg = |name: &str| args.get(name).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let result = if let Some(n) = id.strip_prefix("label.key_").and_then(|n| n.parse::<usize>().ok()) {
            self.label_key(n)
        } else {
            match id {
                "label.pick" => self.label_pick(text_arg("id"), text_arg("geometry")),
                "label.assign" => self.label_assign(text_arg("id")),
                "label.edit" => match text_arg("id") {
                    Some(c) if self.labels.taxonomy.find(&c).is_some() => {
                        self.labels.editing = Some(c);
                        Ok(())
                    }
                    _ => Err("There is no such label.".into()),
                },
                "label.class_add" => self.label_add(text_arg("geometry")),
                "label.class_set" => match (text_arg("id"), text_arg("field")) {
                    (Some(c), Some(field)) => self.label_set(&c, &field, args.get("value").unwrap_or(&Value::Null)),
                    _ => Err("This needs the \"id\" of a label and the \"field\" to change.".into()),
                },
                "label.class_delete" => match text_arg("id") {
                    Some(c) => self.label_delete(&c),
                    None => Err("This needs the \"id\" of a label.".into()),
                },
                "attr.set" => match text_arg("key") {
                    Some(key) => self.attr_set(&key, args.get("value").unwrap_or(&Value::Null)),
                    None => Err("This needs the \"key\" of a field.".into()),
                },
                "attr.spec_add" => self.spec_add(text_arg("kind")),
                "photo.camera" => match args.get("index").and_then(Value::as_u64) {
                    Some(i) if self.recording.as_ref().is_some_and(|r| (i as usize) < r.cameras.len()) => {
                        self.labels.photo_camera = i as usize;
                        Ok(())
                    }
                    _ => Err("There is no such camera.".into()),
                },
                "photo.click" => match (args.get("u").and_then(Value::as_f64), args.get("v").and_then(Value::as_f64)) {
                    (Some(u), Some(v)) if u.is_finite() && v.is_finite() => self.photo_click(u, v),
                    _ => Err("This needs the pixel \"u\" and \"v\" clicked.".into()),
                },
                "photo.unmark" => {
                    self.labels.marked = None;
                    Ok(())
                }
                "seg.radius" => match args.get("px").and_then(Value::as_f64).filter(|v| v.is_finite()) {
                    Some(px) => {
                        self.labels.brush_px = (px as f32).clamp(2.0, 200.0);
                        Ok(())
                    }
                    None => Err("This needs a number called \"px\".".into()),
                },
                "seg.ground" => match args.get("mode").cloned().map(serde_json::from_value::<super::GroundMode>) {
                    Some(Ok(mode)) => {
                        self.labels.ground_mode = mode;
                        Ok(())
                    }
                    _ => Err("This needs a \"mode\": any, only or skip.".into()),
                },
                "validation.rule" => {
                    let rule: Option<super::validate::Rule> = args.get("rule").and_then(|r| serde_json::from_value(r.clone()).ok());
                    match (rule, args.get("on").and_then(Value::as_bool)) {
                        (Some(rule), Some(on)) => {
                            self.labels.rules.off.retain(|r| *r != rule);
                            if !on {
                                self.labels.rules.off.push(rule);
                            }
                            self.labels.rules = self.labels.rules.clone().sanitized();
                            Ok(())
                        }
                        _ => Err("This needs a \"rule\" and \"on\".".into()),
                    }
                }
                "validation.setting" => {
                    let v = args.get("value").and_then(Value::as_f64).filter(|v| v.is_finite());
                    let r = &mut self.labels.rules;
                    match (text_arg("name").as_deref(), v) {
                        (Some("z_spike_m"), Some(v)) => r.z_spike_m = v,
                        (Some("duplicate_mm"), Some(v)) => r.duplicate_mm = v,
                        (Some("track_gap_frames"), Some(v)) => r.track_gap_frames = v.max(1.0) as usize,
                        _ => return Some(Err("This needs a setting \"name\" and a number \"value\".".into())),
                    }
                    self.labels.rules = self.labels.rules.clone().sanitized();
                    Ok(())
                }
                "validation.go" => match text_arg("object") {
                    Some(object) => self.validation_go(ObjectId(object), args.get("frame").and_then(Value::as_u64).map(|f| f as usize)),
                    None => Err("This needs the \"object\" to go to.".into()),
                },
                "link.start" => match text_arg("kind") {
                    Some(kind) => self.link_start(kind),
                    None => Err("This needs the \"kind\" of link.".into()),
                },
                "link.stop" => {
                    self.labels.linking = None;
                    Ok(())
                }
                "link.add" => match (text_arg("kind"), text_arg("to")) {
                    (Some(kind), Some(to)) => self.link_add(&kind, ObjectId(to)),
                    _ => Err("This needs the \"kind\" of link and the \"to\" object.".into()),
                },
                "link.remove" => match (text_arg("kind"), text_arg("to")) {
                    (Some(kind), Some(to)) => self.link_remove(&kind, &ObjectId(to)),
                    _ => Err("This needs the \"kind\" of link and the \"to\" object.".into()),
                },
                "attr.spec_set" => match (text_arg("key"), text_arg("field")) {
                    (Some(key), Some(field)) => self.spec_set(&key, &field, args.get("value").unwrap_or(&Value::Null)),
                    _ => Err("This needs the \"key\" of a field and the \"field\" to change.".into()),
                },
                "attr.spec_delete" => match text_arg("key") {
                    Some(key) => self.spec_delete(&key),
                    None => Err("This needs the \"key\" of a field.".into()),
                },
                _ => return None,
            }
        };
        if result.is_ok() {
            self.touch_all(&["labels", "draw"]);
        }
        Some(result)
    }

    /// 0 to 9 with a drawing tool in hand: 0 draws without a label, 1 to 9
    /// pick that tool's labels in list order.
    fn label_key(&mut self, n: usize) -> Result<(), String> {
        let geometry = self.drawing.tool.and_then(geometry_of_tool).ok_or("Pick a drawing tool first: 1 to 9 then pick its labels.")?;
        if n == 0 {
            self.labels.picked.remove(&geometry);
            self.say("Drawing without a label.");
            return Ok(());
        }
        let class = self.labels.taxonomy.classes.iter().filter(|c| c.geometry == geometry).nth(n - 1).ok_or_else(|| format!("There is no label {n} for {}.", geometry.title().to_lowercase()))?;
        let (id, name) = (class.id.clone(), class.name.clone());
        self.labels.picked.insert(geometry, id.clone());
        self.labels.editing = Some(id);
        self.say(&format!("Drawing {name}."));
        Ok(())
    }

    fn label_pick(&mut self, id: Option<String>, geometry: Option<String>) -> Result<(), String> {
        match id {
            Some(id) => {
                let class = self.labels.taxonomy.find(&id).ok_or("There is no such label.")?;
                let geometry = class.geometry;
                self.labels.picked.insert(geometry, id.clone());
                self.labels.editing = Some(id);
                Ok(())
            }
            None => {
                let g = geometry.as_deref().and_then(geometry_named).ok_or("This needs the \"id\" of a label, or a \"geometry\" to draw without one.")?;
                self.labels.picked.remove(&g);
                Ok(())
            }
        }
    }

    /// Give the selected objects a label (or none), with its form's defaults, as one step.
    fn label_assign(&mut self, id: Option<String>) -> Result<(), String> {
        let chosen: Vec<Object> = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id)).cloned().collect();
        if chosen.is_empty() {
            return Err("Select the objects to label first.".into());
        }
        let class = match &id {
            Some(id) => Some(self.labels.taxonomy.find(id).ok_or("There is no such label.")?.clone()),
            None => None,
        };
        if let Some(c) = &class {
            if let Some(o) = chosen.iter().find(|o| geometry_of_shape(&o.shape) != c.geometry) {
                return Err(format!("{} is a {} label; {} is not a {}.", c.name, singular(c.geometry), o.name, singular(c.geometry)));
            }
        }
        let changes: Vec<(ObjectId, Option<Object>)> = chosen
            .into_iter()
            .map(|mut o| {
                o.label = id.clone();
                if let Some(c) = &class {
                    fill_defaults(&mut o.attrs, &c.attrs);
                }
                (o.id.clone(), Some(o))
            })
            .collect();
        let step = class.as_ref().map_or_else(|| "Remove label".to_string(), |c| format!("Label as {}", c.name));
        self.step(&step, changes)?;
        Ok(())
    }

    fn label_add(&mut self, geometry: Option<String>) -> Result<(), String> {
        let g = match geometry {
            Some(name) => geometry_named(&name).ok_or("A label is a line, polygon, box or points.")?,
            None => Geometry::Box,
        };
        let t = &mut self.labels.taxonomy;
        if t.classes.len() >= super::MOST_CLASSES {
            return Err(format!("A label list holds at most {} labels.", super::MOST_CLASSES));
        }
        let n = t.classes.len() + 1;
        // Ids from this session's own random part, so labels made in two
        // packages at once never share one.
        let id = format!("label_{}", self.drawing.ids.next().0);
        let color = NEW_COLOURS[n % NEW_COLOURS.len()];
        t.classes.push(LabelClass { id: id.clone(), name: format!("New label {n}"), color, style: LineStyle::Solid, geometry: g, attrs: Vec::new(), links: Vec::new(), size: None });
        self.labels.editing = Some(id);
        Ok(())
    }

    fn label_set(&mut self, id: &str, field: &str, value: &Value) -> Result<(), String> {
        let used = self.count_labelled(id);
        let painted = self.count_painted(id);
        let mut list = self.labels.taxonomy.clone();
        let class = list.classes.iter_mut().find(|c| c.id == id).ok_or("There is no such label.")?;
        match field {
            "name" => class.name = value.as_str().map(str::trim).unwrap_or("").chars().take(80).collect(),
            "color" => {
                class.color = match value {
                    Value::String(hex) => parse_colour(hex),
                    Value::Array(rgb) if rgb.len() == 3 => {
                        let c: Vec<u8> = rgb.iter().filter_map(|v| v.as_u64().filter(|v| *v <= 255).map(|v| v as u8)).collect();
                        <[u8; 3]>::try_from(c).ok()
                    }
                    _ => None,
                }
                .ok_or("A colour is written like #4f9dde.")?
            }
            "style" => class.style = serde_json::from_value(value.clone()).map_err(|_| "A line is solid or dashed.")?,
            "geometry" => {
                let g = value.as_str().and_then(geometry_named).ok_or("A label is a line, polygon, box or points.")?;
                if g != class.geometry && used > 0 {
                    return Err(format!("{used} objects are labelled {}; their label keeps its geometry.", class.name));
                }
                if g != class.geometry && painted > 0 {
                    return Err(format!("{painted} points are painted {}; the label keeps its geometry.", class.name));
                }
                class.geometry = g;
            }
            "size" if value.is_null() => class.size = None,
            _ => {
                let (axis, end) = field.strip_prefix("size_").and_then(|f| f.split_once('_')).ok_or_else(|| format!("A label has no field \"{field}\"."))?;
                let k = ["length", "width", "height"].iter().position(|a| *a == axis).ok_or_else(|| format!("A label has no field \"{field}\"."))?;
                let e = ["min", "max"].iter().position(|x| *x == end).ok_or_else(|| format!("A label has no field \"{field}\"."))?;
                let v = value.as_f64().filter(|v| v.is_finite() && *v >= 0.0).ok_or("A size is a number of metres.")?;
                let size = class.size.get_or_insert([[0.0, 100.0]; 3]);
                size[k][e] = v;
            }
        }
        list.check()?;
        let renamed = field == "name";
        self.labels.taxonomy = list;
        if renamed {
            self.touch("panels");
        }
        Ok(())
    }

    fn label_delete(&mut self, id: &str) -> Result<(), String> {
        let class = self.labels.taxonomy.find(id).ok_or("There is no such label.")?;
        let used = self.count_labelled(id);
        if used > 0 {
            let (s, them) = if used == 1 { ("", "it") } else { ("s", "them") };
            return Err(format!("{used} object{s} labelled {}; relabel or delete {them} first.", class.name));
        }
        let painted = self.count_painted(id);
        if painted > 0 {
            return Err(format!("{painted} points are painted {}; clear them first.", class.name));
        }
        if let Some(other) = self.labels.taxonomy.classes.iter().find(|c| c.links.iter().any(|r| r.to.iter().any(|t| t == id))) {
            return Err(format!("{}'s links point to it; change them first.", other.name));
        }
        self.labels.taxonomy.classes.retain(|c| c.id != id);
        self.labels.picked.retain(|_, c| c != id);
        if self.labels.editing.as_deref() == Some(id) {
            self.labels.editing = None;
        }
        Ok(())
    }

    /// A label list from a file in place of this one, refused when objects
    /// use labels it lacks.
    pub fn labels_load(&mut self, text: &str) -> Result<(), String> {
        let list = Taxonomy::from_json(text)?;
        let mut used: BTreeSet<&str> = self.drawing.objects.iter().filter_map(|o| o.label.as_deref()).collect();
        used.extend(self.drawing.objects.painted().codes.iter().map(String::as_str).filter(|id| self.count_painted(id) > 0));
        let missing: Vec<&str> = used.into_iter().filter(|id| list.find(id).is_none()).collect();
        if !missing.is_empty() {
            return Err(format!("This list has no {} that objects here use; it was not opened.", missing.iter().take(3).copied().collect::<Vec<_>>().join(", ")));
        }
        self.labels.picked.retain(|g, id| list.find(id).is_some_and(|c| c.geometry == *g));
        self.labels.editing = None;
        self.labels.taxonomy = list;
        self.touch_all(&["labels", "draw"]);
        self.say("Opened the label list.");
        Ok(())
    }

    /// The one selected object, for linking from.
    fn link_source(&self) -> Result<Object, String> {
        let mut chosen = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id));
        match (chosen.next(), chosen.next()) {
            (Some(o), None) => Ok(o.clone()),
            _ => Err("Select one object to link from.".into()),
        }
    }

    fn link_start(&mut self, kind: String) -> Result<(), String> {
        let source = self.link_source()?;
        let class = self.class_of(&source).ok_or_else(|| format!("{} has no label, so no links.", source.name))?;
        if !class.links.iter().any(|r| r.kind == kind) {
            return Err(format!("A {} has no {kind} links.", class.name));
        }
        self.say(&format!("Click the {kind} to link {} to. Escape stops.", source.name));
        self.labels.linking = Some(kind);
        Ok(())
    }

    /// A click while a link waits: the object under the pointer is linked to.
    pub(crate) fn link_click(&mut self, target: Option<ObjectId>) {
        let Some(kind) = self.labels.linking.take() else {
            return;
        };
        match target {
            Some(to) => {
                if let Err(message) = self.link_add(&kind, to) {
                    self.say(&message);
                }
            }
            None => {
                self.labels.linking = Some(kind);
                self.say("No object there: click one, or press Escape to stop linking.");
            }
        }
        self.touch_all(&["labels", "draw"]);
    }

    /// Link the selected object to another, as its label's rules allow, as one step.
    fn link_add(&mut self, kind: &str, to: ObjectId) -> Result<(), String> {
        let mut source = self.link_source()?;
        let class = self.class_of(&source).ok_or_else(|| format!("{} has no label, so no links.", source.name))?;
        let rule = class.links.iter().find(|r| r.kind == kind).ok_or_else(|| format!("A {} has no {kind} links.", class.name))?;
        if to == source.id {
            return Err("An object cannot link to itself.".into());
        }
        let target = self.drawing.objects.get(&to).ok_or("There is no such object.")?;
        if !target.label.as_ref().is_some_and(|l| rule.to.contains(l)) {
            let allowed: Vec<&str> = rule.to.iter().filter_map(|id| self.labels.taxonomy.find(id)).map(|c| c.name.as_str()).collect();
            return Err(format!("A {} links its {kind} to a {}; {} is not one.", class.name, allowed.join(" or "), target.name));
        }
        if source.links.iter().any(|l| l.kind == kind && l.to == to) {
            return Err(format!("{} is already linked to {}.", source.name, target.name));
        }
        if let Some(max) = rule.max {
            if source.links.iter().filter(|l| l.kind == kind).count() >= max {
                return Err(format!("A {} has at most {max} {kind} links.", class.name));
            }
        }
        source.links.push(Link { kind: kind.to_string(), to });
        self.step(&format!("Link {kind}"), vec![(source.id.clone(), Some(source))])?;
        Ok(())
    }

    fn link_remove(&mut self, kind: &str, to: &ObjectId) -> Result<(), String> {
        let mut source = self.link_source()?;
        let before = source.links.len();
        source.links.retain(|l| !(l.kind == kind && &l.to == to));
        if source.links.len() == before {
            return Err("There is no such link.".into());
        }
        self.step("Remove link", vec![(source.id.clone(), Some(source))])?;
        Ok(())
    }

    /// Changes taking out links to objects that go, or pointing them at
    /// another (`to`), added to a step that removes those objects.
    pub(crate) fn mend_links(&self, changes: &mut Vec<(ObjectId, Option<Object>)>, to: Option<&ObjectId>) {
        let gone: BTreeSet<ObjectId> = changes.iter().filter(|(_, o)| o.is_none()).map(|(id, _)| id.clone()).collect();
        if gone.is_empty() {
            return;
        }
        let mend = |o: &mut Object| {
            let mut links: Vec<Link> = Vec::with_capacity(o.links.len());
            for mut l in o.links.drain(..) {
                if gone.contains(&l.to) {
                    match to {
                        Some(keep) if keep != &o.id => l.to = keep.clone(),
                        _ => continue,
                    }
                }
                if !links.contains(&l) {
                    links.push(l);
                }
            }
            o.links = links;
        };
        let touched: BTreeSet<ObjectId> = changes.iter().map(|(id, _)| id.clone()).collect();
        for (_, o) in changes.iter_mut() {
            if let Some(o) = o {
                mend(o);
            }
        }
        for o in self.drawing.objects.iter().filter(|o| !touched.contains(&o.id) && o.links.iter().any(|l| gone.contains(&l.to))) {
            let mut o = o.clone();
            mend(&mut o);
            changes.push((o.id.clone(), Some(o)));
        }
    }

    /// The frame per-frame fields are filled in for: the current one, in a recording.
    fn form_frame(&self) -> Option<usize> {
        self.recording.as_ref().map(|r| r.current)
    }

    /// An object's value for a field, on the current frame for per-frame fields.
    fn attr_value(&self, o: &Object, spec: &AttrSpec) -> Option<Value> {
        let own = o.attrs.get(&spec.key).cloned();
        match (spec.per_frame, self.form_frame()) {
            (true, Some(f)) => o.frame_attrs.get(&f).and_then(|m| m.get(&spec.key)).cloned().or(own),
            _ => own,
        }
    }

    /// Set a field on every selected object, checked against its form, as one step.
    fn attr_set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        let chosen: Vec<Object> = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id)).cloned().collect();
        if chosen.is_empty() {
            return Err("Select the objects to fill in first.".into());
        }
        let frame = self.form_frame();
        let mut field = String::new();
        let mut changes = Vec::with_capacity(chosen.len());
        for mut o in chosen {
            let class = self.class_of(&o).ok_or_else(|| format!("{} has no label, so no form to fill in.", o.name))?;
            let spec = class.attrs.iter().find(|a| a.key == key).ok_or_else(|| format!("The {} form has no field \"{key}\".", class.name))?;
            let v = spec.check(value)?;
            if field.is_empty() {
                field = spec.name.clone();
            }
            match (spec.per_frame, frame) {
                (true, Some(f)) => {
                    let values = o.frame_attrs.entry(f).or_default();
                    if v.is_null() {
                        values.remove(key);
                    } else {
                        values.insert(key.to_string(), v);
                    }
                    if values.is_empty() {
                        o.frame_attrs.remove(&f);
                    }
                }
                _ => {
                    if v.is_null() {
                        o.attrs.remove(key);
                    } else {
                        o.attrs.insert(key.to_string(), v);
                    }
                }
            }
            changes.push((o.id.clone(), Some(o)));
        }
        self.step(&format!("Set {field}"), changes)?;
        Ok(())
    }

    /// The label whose form is being edited.
    fn editing_mut(list: &mut Taxonomy, editing: &Option<String>) -> Result<usize, String> {
        let id = editing.as_deref().ok_or("Pick a label in the Labels panel to edit its form.")?;
        list.classes.iter().position(|c| c.id == id).ok_or_else(|| "That label is no longer in the list.".to_string())
    }

    fn spec_add(&mut self, kind: Option<String>) -> Result<(), String> {
        let mut list = self.labels.taxonomy.clone();
        let at = Self::editing_mut(&mut list, &self.labels.editing)?;
        let class = &mut list.classes[at];
        let n = (1..).find(|n| !class.attrs.iter().any(|a| a.key == format!("field_{n}"))).unwrap_or(1);
        let kind = match kind.as_deref().unwrap_or("text") {
            "choice" => AttrKind::Choice { options: vec!["Yes".into(), "No".into()] },
            "number" => AttrKind::Number { min: None, max: None, unit: String::new() },
            "flag" => AttrKind::Flag,
            "text" => AttrKind::Text,
            other => return Err(format!("A field is a choice, number, text or flag, not \"{other}\".")),
        };
        class.attrs.push(AttrSpec { key: format!("field_{n}"), name: format!("Field {n}"), kind, required: false, default: None, per_frame: false });
        list.check()?;
        self.labels.taxonomy = list;
        Ok(())
    }

    fn spec_set(&mut self, key: &str, field: &str, value: &Value) -> Result<(), String> {
        let mut list = self.labels.taxonomy.clone();
        let at = Self::editing_mut(&mut list, &self.labels.editing)?;
        let spec = list.classes[at].attrs.iter_mut().find(|a| a.key == key).ok_or("That field is not in the form.")?;
        let flag = || value.as_bool().ok_or("This is yes or no.");
        let number = || -> Result<Option<f64>, String> {
            match value {
                Value::Null => Ok(None),
                v => v.as_f64().filter(|v| v.is_finite()).map(Some).ok_or_else(|| "This is a number.".to_string()),
            }
        };
        match field {
            "name" => {
                let name: String = value.as_str().map(str::trim).unwrap_or("").chars().take(80).collect();
                if name.is_empty() {
                    return Err("A field needs a name.".into());
                }
                spec.name = name;
            }
            "required" => spec.required = flag()?,
            "per_frame" => spec.per_frame = flag()?,
            "default" => spec.default = Some(spec.check(value)?).filter(|v| !v.is_null()),
            "options" => {
                let AttrKind::Choice { options } = &mut spec.kind else {
                    return Err("Only a choice has options.".into());
                };
                let given: Vec<String> = match value {
                    Value::String(text) => text.split(',').map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect(),
                    Value::Array(items) => items.iter().filter_map(|o| o.as_str().map(|o| o.trim().to_string())).filter(|o| !o.is_empty()).collect(),
                    _ => Vec::new(),
                };
                if given.is_empty() {
                    return Err("A choice needs something to choose, written with commas between.".into());
                }
                *options = given;
            }
            "min" | "max" | "unit" => {
                let AttrKind::Number { min, max, unit } = &mut spec.kind else {
                    return Err("Only a number has a least, a most and a unit.".into());
                };
                match field {
                    "min" => *min = number()?,
                    "max" => *max = number()?,
                    _ => *unit = value.as_str().map(str::trim).unwrap_or("").chars().take(16).collect(),
                }
            }
            other => return Err(format!("A field has no \"{other}\".")),
        }
        // A default that no longer fits the field is dropped.
        if let Some(d) = spec.default.clone() {
            if spec.check(&d).is_err() {
                spec.default = None;
            }
        }
        list.check()?;
        self.labels.taxonomy = list;
        Ok(())
    }

    /// Take a field out of the form. Values objects have for it stay with them.
    fn spec_delete(&mut self, key: &str) -> Result<(), String> {
        let mut list = self.labels.taxonomy.clone();
        let at = Self::editing_mut(&mut list, &self.labels.editing)?;
        let before = list.classes[at].attrs.len();
        list.classes[at].attrs.retain(|a| a.key != key);
        if list.classes[at].attrs.len() == before {
            return Err("That field is not in the form.".into());
        }
        self.labels.taxonomy = list;
        Ok(())
    }

    /// The form of the selection: one widget per field, required ones
    /// marked, values that differ across the selection shown as several.
    pub(crate) fn attributes_panel(&self) -> Vec<Widget> {
        let chosen: Vec<&Object> = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id)).collect();
        let Some(first) = chosen.first() else {
            return vec![text("Select a labelled object to fill in its form.", "dim")];
        };
        let labels: BTreeSet<Option<&str>> = chosen.iter().map(|o| o.label.as_deref()).collect();
        if labels.len() > 1 {
            return vec![text("The selection has different labels: select one kind to fill in its form.", "dim")];
        }
        let Some(class) = self.class_of(first) else {
            return vec![text("Give the selection a label (Labels panel) to fill in its form.", "dim")];
        };
        let who = if chosen.len() == 1 { first.name.clone() } else { format!("{} {}s", chosen.len(), class.name.to_lowercase()) };
        let mut out = vec![heading(&who)];
        let frame = self.form_frame();
        for spec in &class.attrs {
            let values: Vec<Option<Value>> = chosen.iter().map(|o| self.attr_value(o, spec)).collect();
            let mixed = values.iter().any(|v| *v != values[0]);
            let common = if mixed { None } else { values[0].clone() };
            let mut label = spec.name.clone();
            if let AttrKind::Number { unit, .. } = &spec.kind {
                if !unit.is_empty() {
                    label = format!("{label} ({unit})");
                }
            }
            if spec.required {
                label.push_str(" *");
            }
            if spec.per_frame && frame.is_some() {
                label.push_str(" (this frame)");
            }
            let set = with("attr.set", json!({ "key": spec.key }), "value");
            out.push(labelled(match &spec.kind {
                AttrKind::Choice { options } => {
                    let value = common.as_ref().and_then(Value::as_str).unwrap_or("").to_string();
                    let mut shown = Vec::with_capacity(options.len() + 1);
                    if mixed {
                        shown.push("(several)".to_string());
                    } else if value.is_empty() {
                        shown.push("\u{2014}".to_string());
                    }
                    shown.extend(options.iter().cloned());
                    Widget::Select { label, value, options: shown, run: set }
                }
                AttrKind::Number { .. } => Widget::Number { label: if mixed { format!("{label} (several)") } else { label }, value: common.as_ref().and_then(Value::as_f64).unwrap_or(0.0), run: set },
                AttrKind::Text => Widget::Field { label, value: common.as_ref().and_then(Value::as_str).unwrap_or("").to_string(), placeholder: if mixed { "(several)".into() } else { String::new() }, live: false, run: set },
                AttrKind::Flag => {
                    let on = common.as_ref().and_then(Value::as_bool).unwrap_or(false);
                    Widget::Check { label: if mixed { format!("{label} (several)") } else { label }, on, run: run("attr.set", json!({ "key": spec.key, "value": !on })) }
                }
            }));
        }
        if class.attrs.is_empty() {
            out.push(text(format!("The {} form has no fields; add them in the Labels panel.", class.name), "dim"));
        }
        if let ([one], false) = (&chosen[..], class.links.is_empty()) {
            for rule in &class.links {
                let mine: Vec<&Link> = one.links.iter().filter(|l| l.kind == rule.kind).collect();
                let count = match rule.max {
                    Some(m) => format!("{} of {m}", mine.len()),
                    None => mine.len().to_string(),
                };
                let mut items = Vec::new();
                for l in &mine {
                    let name = self.drawing.objects.get(&l.to).map_or_else(|| "a deleted object".to_string(), |o| o.name.clone());
                    items.push(row(&name, vec![button("Select", &format!("Select {name}"), run("draw.select", json!({ "id": l.to.0 }))), button("Remove", &format!("Remove the {} link to {name}", rule.kind), run("link.remove", json!({ "kind": rule.kind, "to": l.to.0 })))]));
                }
                if rule.max.is_none_or(|m| mine.len() < m) {
                    items.push(button("Link to\u{2026}", &format!("Then click the {} to link to", rule.kind), run("link.start", json!({ "kind": rule.kind }))));
                }
                let mut title = rule.kind.clone();
                if let Some(first) = title.get(..1) {
                    title = format!("{}{}", first.to_uppercase(), title.get(1..).unwrap_or(""));
                }
                out.push(group(format!("{title} ({count})"), items));
            }
            if let Some(kind) = &self.labels.linking {
                out.push(Widget::Text { text: format!("Click the {kind} to link to. Escape stops."), tone: "plain", testid: "link-hint" });
            }
        }
        let kept: BTreeMap<&String, &Value> = chosen.iter().flat_map(|o| o.attrs.iter()).filter(|(k, _)| !class.attrs.iter().any(|a| &&a.key == k)).collect();
        if !kept.is_empty() {
            let rows = kept.into_iter().map(|(k, v)| [k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_string)]).collect();
            out.push(group("Kept from an earlier form", vec![Widget::Pairs { rows }]));
        }
        out
    }

    /// Every finding of the rules that are on.
    pub fn findings(&self) -> Vec<super::validate::Finding> {
        super::validate::validate(&self.drawing.objects, &self.labels.taxonomy, &self.labels.rules)
    }

    /// Take the user to a finding: its frame, its object selected, the view on it.
    pub(crate) fn validation_go(&mut self, id: ObjectId, frame: Option<usize>) -> Result<(), String> {
        let o = self.drawing.objects.get(&id).cloned().ok_or("That object is no longer there.")?;
        // A followed box is shown on a frame it is on: this one when it is
        // there, else its first key frame.
        let tracked = o.track.as_ref().and_then(|t| {
            let current = self.recording.as_ref()?.current;
            if t.at(current).is_some() {
                None
            } else {
                t.keys.keys().next().copied()
            }
        });
        if let Some(f) = frame.or(o.frame).or(tracked) {
            if self.recording.is_some() {
                self.frame_go(f);
            }
        }
        let now = crate::draw::Object { shape: self.shape_now(&o).into_owned(), ..o.clone() };
        self.drawing.selected = [id].into();
        self.drawing.vertices.clear();
        let mut to = self.camera.clone();
        to.target = self.to_local(super::validate::middle(&now).to_array());
        to.dist = (super::validate::reach(&now) * 2.0).max(8.0) as f32;
        self.go(to);
        Ok(())
    }

    /// List the next findings of a rule, never more than there are.
    pub(crate) fn findings_more(&mut self, args: &Value) -> Result<(), String> {
        let rule: super::validate::Rule = args.get("rule").and_then(|r| serde_json::from_value(r.clone()).ok()).ok_or("This needs a \"rule\".")?;
        let count = self.findings().iter().filter(|f| f.rule == rule).count();
        let shown = self.labels.findings_shown.get(&rule).copied().unwrap_or(FINDINGS);
        self.labels.findings_shown.insert(rule, (shown + FINDINGS).min(count.max(FINDINGS)));
        Ok(())
    }

    pub(crate) fn validation_snapshot(&self) -> Value {
        let all = self.findings();
        json!({ "count": all.len(), "findings": all, "settings": self.labels.rules })
    }

    pub(crate) fn validation_title(&self) -> String {
        format!("Validation ({})", self.findings().len())
    }

    pub(crate) fn validation_panel(&self) -> Vec<Widget> {
        use super::validate::Rule;
        let all = self.findings();
        let mut out = Vec::new();
        if self.drawing.objects.is_empty() {
            out.push(text("Nothing to check yet: draw and label some objects.", "dim"));
        } else if all.is_empty() {
            out.push(text("No findings: every rule that is on holds.", "dim"));
        }
        for rule in Rule::ALL {
            let mine: Vec<_> = all.iter().filter(|f| f.rule == rule).collect();
            if mine.is_empty() {
                continue;
            }
            let shown = self.labels.findings_shown.get(&rule).copied().unwrap_or(FINDINGS).min(mine.len());
            let mut items: Vec<Widget> = mine.iter().take(shown).map(|f| Widget::Button { label: f.message.clone(), title: String::new(), pressed: None, disabled: false, primary: false, run: run("validation.go", json!({ "object": f.object, "frame": f.frame })) }).collect();
            let left = mine.len() - shown;
            if left > 0 {
                let next = left.min(FINDINGS);
                items.push(button(&format!("Show {next} more"), &format!("List the next {next} findings of {}: {shown} of {} are listed", rule.title(), mine.len()), run("validation.more", json!({ "rule": rule }))));
            }
            out.push(group(format!("{} ({})", rule.title(), mine.len()), items));
        }
        let r = &self.labels.rules;
        let mut rules: Vec<Widget> = Rule::ALL.iter().map(|rule| Widget::Check { label: rule.title().into(), on: r.is_on(*rule), run: run("validation.rule", json!({ "rule": rule, "on": !r.is_on(*rule) })) }).collect();
        rules.push(labelled(Widget::Number { label: "Spike height (m)".into(), value: r.z_spike_m, run: with("validation.setting", json!({ "name": "z_spike_m" }), "value") }));
        rules.push(labelled(Widget::Number { label: "Repeated within (mm)".into(), value: r.duplicate_mm, run: with("validation.setting", json!({ "name": "duplicate_mm" }), "value") }));
        rules.push(labelled(Widget::Number { label: "Key frames at most (apart)".into(), value: r.track_gap_frames as f64, run: with("validation.setting", json!({ "name": "track_gap_frames" }), "value") }));
        out.push(group("Rules", rules));
        out
    }

    pub(crate) fn labels_snapshot(&self) -> Value {
        let picked: BTreeMap<String, &String> = self.labels.picked.iter().map(|(g, id)| (serde_json::to_value(g).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(), id)).collect();
        json!({ "classes": self.labels.taxonomy.classes, "picked": picked, "editing": self.labels.editing, "proposals": self.proposals_snapshot() })
    }

    pub(crate) fn labels_panel(&self) -> Vec<Widget> {
        let l = &self.labels;
        let mut out = Vec::new();
        if let Some(g) = self.drawing.tool.and_then(geometry_of_tool) {
            let now = l.picked.get(&g).and_then(|id| l.taxonomy.find(id)).map_or("no label".to_string(), |c| c.name.clone());
            out.push(Widget::Text { text: format!("New {} get {now}. 1 to 9 pick another, 0 none.", g.title().to_lowercase()), tone: "plain", testid: "labels-hint" });
        }
        if self.drawing.tool.is_some_and(ToolKind::paints) {
            let mode = |m: super::GroundMode, label: &str, title: &str| option(label, title, l.ground_mode == m, run("seg.ground", json!({ "mode": m })));
            out.push(Widget::Choice { label: "Paint".into(), columns: 3, options: vec![mode(super::GroundMode::Any, "Any point", "Paint every point the stroke takes"), mode(super::GroundMode::Only, "Ground only", "Paint only points on the ground"), mode(super::GroundMode::Skip, "Above ground", "Paint only points standing on the ground")] });
            out.push(row("Brush", vec![Widget::Slider { label: "Brush size".into(), value: f64::from(l.brush_px), min: 2.0, max: 120.0, step: 1.0, shown: format!("{} px", l.brush_px), run: with("seg.radius", json!({}), "px") }]));
        }
        for g in [Geometry::Box, Geometry::Line, Geometry::Polygon, Geometry::Points] {
            let picked = l.picked.get(&g);
            let mut options = vec![option("No label", "Draw without a label", picked.is_none(), run("label.pick", json!({ "geometry": g })))];
            for (n, c) in l.taxonomy.classes.iter().filter(|c| c.geometry == g).enumerate() {
                let used = self.count_labelled(&c.id);
                let key = if n < 9 { format!(", key {}", n + 1) } else { String::new() };
                options.push(option(&c.name, &format!("{used} drawn{key}"), picked == Some(&c.id), run("label.pick", json!({ "id": c.id }))));
            }
            out.push(Widget::Choice { label: g.title().into(), columns: 2, options });
        }
        let geometries: BTreeSet<Geometry> = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id)).map(|o| geometry_of_shape(&o.shape)).collect();
        if let (1, Some(g)) = (geometries.len(), geometries.iter().next()) {
            if let Some(c) = l.picked.get(g).and_then(|id| l.taxonomy.find(id)) {
                out.push(button(&format!("Label the selection as {}", c.name), "Give the selected objects this label", run("label.assign", json!({ "id": c.id }))));
            }
        }
        if let Some(c) = l.editing.as_deref().and_then(|id| l.taxonomy.find(id)) {
            let at = |field: &str| json!({ "id": c.id, "field": field });
            let mut items = vec![
                labelled(Widget::Field { label: "Label name".into(), value: c.name.clone(), placeholder: String::new(), live: false, run: with("label.class_set", at("name"), "value") }),
                labelled(Widget::Color { label: "Label colour".into(), rgb: c.color, run: with("label.class_set", at("color"), "value") }),
                labelled(Widget::Select { label: "Line".into(), value: if c.style == LineStyle::Dashed { "dashed" } else { "solid" }.into(), options: vec!["solid".into(), "dashed".into()], run: with("label.class_set", at("style"), "value") }),
            ];
            if c.geometry == Geometry::Box {
                let size = c.size.unwrap_or([[0.0, 100.0]; 3]);
                for (k, axis) in ["length", "width", "height"].iter().enumerate() {
                    for (e, end) in ["min", "max"].iter().enumerate() {
                        items.push(labelled(Widget::Number { label: format!("{} {} (m)", if e == 0 { "Least" } else { "Most" }, axis), value: size[k][e], run: with("label.class_set", at(&format!("size_{axis}_{end}")), "value") }));
                    }
                }
            }
            let used = self.count_labelled(&c.id);
            items.push(unless(button("Delete label", &format!("Delete {} from the list", c.name), run("label.class_delete", json!({ "id": c.id }))), used > 0));
            for spec in &c.attrs {
                let at = |field: &str| json!({ "key": spec.key, "field": field });
                let mut form = vec![
                    labelled(Widget::Field { label: "Field name".into(), value: spec.name.clone(), placeholder: String::new(), live: false, run: with("attr.spec_set", at("name"), "value") }),
                    Widget::Check { label: "Required".into(), on: spec.required, run: run("attr.spec_set", json!({ "key": spec.key, "field": "required", "value": !spec.required })) },
                    Widget::Check { label: "Per frame".into(), on: spec.per_frame, run: run("attr.spec_set", json!({ "key": spec.key, "field": "per_frame", "value": !spec.per_frame })) },
                ];
                match &spec.kind {
                    AttrKind::Choice { options } => form.push(Widget::Field { label: "Choices".into(), value: options.join(", "), placeholder: "One, two, three".into(), live: false, run: with("attr.spec_set", at("options"), "value") }),
                    AttrKind::Number { min, max, unit } => {
                        form.push(labelled(Widget::Number { label: "Least".into(), value: min.unwrap_or(0.0), run: with("attr.spec_set", at("min"), "value") }));
                        form.push(labelled(Widget::Number { label: "Most".into(), value: max.unwrap_or(0.0), run: with("attr.spec_set", at("max"), "value") }));
                        form.push(Widget::Field { label: "Unit".into(), value: unit.clone(), placeholder: "m/s".into(), live: false, run: with("attr.spec_set", at("unit"), "value") });
                    }
                    AttrKind::Text | AttrKind::Flag => {}
                }
                form.push(button("Delete field", &format!("Take {} out of the form; values already given stay", spec.name), run("attr.spec_delete", json!({ "key": spec.key }))));
                items.push(group(format!("Field: {}", spec.name), form));
            }
            items.push(row(
                "Add a field",
                vec![
                    button("Choice", "Add a field with set choices", run("attr.spec_add", json!({ "kind": "choice" }))),
                    button("Number", "Add a number field", run("attr.spec_add", json!({ "kind": "number" }))),
                    button("Text", "Add a text field", run("attr.spec_add", json!({ "kind": "text" }))),
                    button("Yes or no", "Add a yes-or-no field", run("attr.spec_add", json!({ "kind": "flag" }))),
                ],
            ));
            out.push(group(format!("{} ({used} drawn)", c.name), items));
        }
        out.extend(self.proposals_panel());
        out.push(group(
            "Label list",
            vec![
                button("New label", "Add a label to the list", run("label.class_add", json!({ "geometry": l.editing.as_deref().and_then(|id| l.taxonomy.find(id)).map_or(Geometry::Box, |c| c.geometry) }))),
                crate::panel::action("Save label list", "labels-export", Value::Null, false),
                crate::panel::action("Open label list", "labels-import", Value::Null, false),
            ],
        ));
        if l.taxonomy.classes.is_empty() {
            out.push(text("The list is empty: add a label, or open a list.", "dim"));
        }
        // The label lists of the other projects open, to take up here.
        if !self.other_tabs.is_empty() {
            out.push(heading("From another project"));
            for (id, name) in &self.other_tabs {
                out.push(row(
                    name,
                    vec![
                        button("Add missing", &format!("Add the labels of {name} that this list does not have"), run("labels.copy_from", json!({ "id": id, "mode": "add" }))),
                        button("Use its list", &format!("Use the label list of {name} here instead"), run("labels.copy_from", json!({ "id": id, "mode": "replace" }))),
                    ],
                ));
            }
        }
        out
    }

    /// Take up another project's labels: `replace` uses its list instead
    /// (refused when a label that objects here use would go, as opening a
    /// list is); else only the labels this list lacks are added, by id and
    /// by name. Says what was done; how many were added.
    pub(crate) fn labels_take(&mut self, classes: Vec<super::LabelClass>, replace: bool, from: &str) -> Result<usize, String> {
        if replace {
            let text = serde_json::to_string(&json!({ "classes": classes })).map_err(|e| e.to_string())?;
            self.labels_load(&text)?;
            self.say(&format!("Using the label list of {from}."));
            return Ok(classes.len());
        }
        let have = &self.labels.taxonomy.classes;
        let new: Vec<super::LabelClass> = classes.into_iter().filter(|c| !have.iter().any(|h| h.id == c.id || h.name.eq_ignore_ascii_case(&c.name))).collect();
        if new.is_empty() {
            self.say(&format!("This list has every label of {from} already."));
            return Ok(0);
        }
        if have.len() + new.len() > super::MOST_CLASSES {
            return Err(format!("A list holds {} labels at most: {} more would pass it.", super::MOST_CLASSES, new.len()));
        }
        let mut list = self.labels.taxonomy.classes.clone();
        list.extend(new.iter().cloned());
        let text = serde_json::to_string(&json!({ "classes": list })).map_err(|e| e.to_string())?;
        // Checked as a whole list is (names, colours, forms), then put in place.
        let checked = super::Taxonomy::from_json(&text)?;
        self.labels.taxonomy = checked;
        self.touch_all(&["labels", "draw"]);
        let n = new.len();
        self.say(&format!("Added {n} label{} from {from}.", if n == 1 { "" } else { "s" }));
        Ok(n)
    }
}

fn singular(g: Geometry) -> &'static str {
    match g {
        Geometry::Line => "line",
        Geometry::Polygon => "polygon",
        Geometry::Box => "box",
        Geometry::Points => "points",
    }
}
