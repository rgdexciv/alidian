//! The coordinate system a LAS file states in its own records: OGC WKT
//! (user "LASF_Projection", record 2112) or the GeoTIFF key directory
//! (record 34735). Read to be said and offered, never acted on alone. See
//! docs/superpowers/specs/2026-12-19-las-coordinate-records-design.md.

use super::{Horizontal, Vertical};
use crate::io::Vlr;

/// What a file says about its heights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heights {
    /// Heights of a kind Alidian converts.
    Said(Vertical),
    /// The file does not say.
    NotSaid,
    /// Heights Alidian does not convert, as the file names them.
    Other(String),
}

/// What a file says about its coordinate system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stated {
    /// No record says.
    Nothing,
    /// A system Alidian does not know, as the file names it.
    Unknown(String),
    /// A system Alidian knows.
    Known(Horizontal, Heights),
}

impl Heights {
    pub fn vertical(&self) -> Option<Vertical> {
        match self {
            Heights::Said(v) => Some(*v),
            Heights::NotSaid | Heights::Other(_) => None,
        }
    }
}

impl Stated {
    /// As a sentence's object: "WGS 84 / UTM zone 51N (EPSG:32651), EGM2008 heights (EPSG:3855)".
    pub fn describe(&self) -> String {
        match self {
            Stated::Nothing => "no coordinate system".into(),
            Stated::Unknown(what) => what.clone(),
            Stated::Known(h, heights) => {
                let heights = match heights {
                    Heights::Said(Vertical::Egm2008) => "EGM2008 heights (EPSG:3855)".to_string(),
                    Heights::Said(Vertical::Ellipsoidal) => "ellipsoidal heights".to_string(),
                    Heights::NotSaid => "heights not stated".to_string(),
                    Heights::Other(what) => format!("{what} (Alidian does not convert these)"),
                };
                format!("{}, {heights}", h.label())
            }
        }
    }
}

/// What the records say: the WKT when there is one (LAS 1.4 makes it the
/// authority), else the GeoTIFF keys.
pub fn stated(records: &[Vlr]) -> Stated {
    let ours = |r: &&Vlr| r.user == "LASF_Projection";
    let keys = records.iter().filter(ours).find(|r| r.record == 34735);
    if let Some(wkt) = records.iter().filter(ours).find(|r| r.record == 2112) {
        let text = String::from_utf8_lossy(wkt.data.split(|b| *b == 0).next().unwrap_or_default()).into_owned();
        match parse(&text) {
            Some(node) => return from_wkt(&node),
            None if keys.is_none() => return Stated::Unknown("a coordinate system record Alidian could not read".into()),
            None => {}
        }
    }
    keys.map_or(Stated::Nothing, |k| from_keys(&k.data))
}

// --- WKT ---------------------------------------------------------------------

const PROJECTED: [&str; 3] = ["PROJCS", "PROJCRS", "PROJECTEDCRS"];
const GEOGRAPHIC: [&str; 6] = ["GEOGCS", "GEOGCRS", "GEOGRAPHICCRS", "GEODCRS", "GEODETICCRS", "BASEGEOGCRS"];
const VERTICAL: [&str; 4] = ["VERT_CS", "VERTCS", "VERTCRS", "VERTICALCRS"];
const COMPOUND: [&str; 2] = ["COMPD_CS", "COMPOUNDCRS"];

#[derive(Debug)]
enum Item {
    Node(Node),
    Text(String),
    Word(String),
}

#[derive(Debug)]
struct Node {
    key: String,
    items: Vec<Item>,
}

impl Node {
    fn is(&self, keys: &[&str]) -> bool {
        keys.iter().any(|k| self.key.eq_ignore_ascii_case(k))
    }

    fn children(&self) -> impl Iterator<Item = &Node> {
        self.items.iter().filter_map(|i| match i {
            Item::Node(n) => Some(n),
            _ => None,
        })
    }

    fn child(&self, keys: &[&str]) -> Option<&Node> {
        self.children().find(|n| n.is(keys))
    }

    fn name(&self) -> Option<&str> {
        self.items.iter().find_map(|i| match i {
            Item::Text(t) => Some(t.as_str()),
            _ => None,
        })
    }

    fn value(&self, at: usize) -> Option<&str> {
        match self.items.get(at)? {
            Item::Text(t) | Item::Word(t) => Some(t.trim()),
            Item::Node(_) => None,
        }
    }

    /// The node's own EPSG code: its last `AUTHORITY` or `ID`.
    fn code(&self) -> Option<u32> {
        self.children().filter(|n| n.is(&["AUTHORITY", "ID"])).filter(|n| n.value(0).is_some_and(|a| a.eq_ignore_ascii_case("EPSG"))).filter_map(|n| n.value(1)?.parse().ok()).last()
    }

    /// The factor of the node's own length unit, when it states one.
    fn unit(&self) -> Option<f64> {
        self.child(&["UNIT", "LENGTHUNIT"])?.value(1)?.parse().ok()
    }
}

fn parse(text: &str) -> Option<Node> {
    let mut p = Parser { s: text.as_bytes(), at: 0 };
    p.skip();
    let key = p.word();
    p.skip();
    let node = p.body(key, 0)?;
    p.skip();
    (p.at == p.s.len()).then_some(node)
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }

    fn skip(&mut self) {
        while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
            self.at += 1;
        }
    }

    fn word(&mut self) -> String {
        let start = self.at;
        while self.peek().is_some_and(|b| !matches!(b, b'[' | b']' | b'(' | b')' | b',' | b'"') && !b.is_ascii_whitespace()) {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.at]).into_owned()
    }

    fn text(&mut self) -> Option<String> {
        self.at += 1;
        let mut out = Vec::new();
        loop {
            match self.peek()? {
                b'"' if self.s.get(self.at + 1) == Some(&b'"') => {
                    out.push(b'"');
                    self.at += 2;
                }
                b'"' => {
                    self.at += 1;
                    return Some(String::from_utf8_lossy(&out).into_owned());
                }
                b => {
                    out.push(b);
                    self.at += 1;
                }
            }
        }
    }

    /// A node's bracketed items, the keyword read already.
    fn body(&mut self, key: String, depth: usize) -> Option<Node> {
        if key.is_empty() || depth > 64 || !matches!(self.peek()?, b'[' | b'(') {
            return None;
        }
        self.at += 1;
        let mut items = Vec::new();
        loop {
            self.skip();
            match self.peek()? {
                b']' | b')' => {
                    self.at += 1;
                    return Some(Node { key, items });
                }
                b'"' => items.push(Item::Text(self.text()?)),
                _ => {
                    let word = self.word();
                    self.skip();
                    if matches!(self.peek()?, b'[' | b'(') {
                        items.push(Item::Node(self.body(word, depth + 1)?));
                    } else if word.is_empty() {
                        return None;
                    } else {
                        items.push(Item::Word(word));
                    }
                }
            }
            self.skip();
            if self.peek()? == b',' {
                self.at += 1;
            }
        }
    }
}

fn squeezed(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase()
}

/// A system's name as PROJ, GDAL or Esri write it, for WKT with no codes.
fn horizontal_named(name: &str) -> Option<Horizontal> {
    let n = squeezed(name);
    const ROMAN: [&str; 5] = ["i", "ii", "iii", "iv", "v"];
    Horizontal::ALL.into_iter().find(|h| squeezed(&h.name()) == n).or(match n.as_str() {
        "wgs1984utmzone51n" => Some(Horizontal::Utm51N),
        "gcswgs1984" | "wgs1984" => Some(Horizontal::Wgs84),
        "gcsprs1992" | "prs1992" => Some(Horizontal::Prs92),
        _ => ROMAN.iter().position(|r| n == format!("prs1992philippineszone{r}")).map(|i| Horizontal::Ptm(i as u8 + 1)),
    })
}

fn horizontal_of(node: &Node) -> Result<Horizontal, String> {
    let name = node.name().unwrap_or("a system with no name").to_string();
    if node.is(&PROJECTED) {
        if let Some(f) = node.unit().filter(|f| (f - 1.0).abs() > 1e-9) {
            return Err(format!("{name}, in units of {f} m"));
        }
    }
    match node.code() {
        Some(code) => Horizontal::from_epsg(code).ok_or(format!("{name} (EPSG:{code})")),
        None => horizontal_named(&name).ok_or(name),
    }
}

fn vertical_of(node: &Node) -> Heights {
    if node.unit().is_some_and(|f| (f - 1.0).abs() > 1e-9) {
        return Heights::Other("heights not in metres".into());
    }
    match node.code() {
        Some(3855) => Heights::Said(Vertical::Egm2008),
        Some(code) => Heights::Other(format!("heights in EPSG:{code}")),
        None => {
            let name = node.name().unwrap_or_default();
            if squeezed(name).contains("egm2008") {
                Heights::Said(Vertical::Egm2008)
            } else {
                Heights::Other(format!("heights in {name}"))
            }
        }
    }
}

fn from_wkt(node: &Node) -> Stated {
    let horizontal_keys: Vec<&str> = PROJECTED.iter().chain(GEOGRAPHIC.iter()).copied().collect();
    let (horizontal, vertical) = if node.is(&COMPOUND) {
        (node.child(&horizontal_keys), node.child(&VERTICAL))
    } else if node.is(&horizontal_keys) {
        (Some(node), None)
    } else {
        (None, None)
    };
    let Some(horizontal) = horizontal else {
        return Stated::Unknown(node.name().map_or_else(|| format!("a {} record", node.key), str::to_string));
    };
    match horizontal_of(horizontal) {
        Ok(h) => Stated::Known(h, vertical.map_or(Heights::NotSaid, vertical_of)),
        Err(what) => Stated::Unknown(what),
    }
}

// --- GeoTIFF keys ------------------------------------------------------------

const PROJECTED_KEY: u16 = 3072;
const GEOGRAPHIC_KEY: u16 = 2048;
const MODEL_KEY: u16 = 1024;
const VERTICAL_KEY: u16 = 4096;
const VERTICAL_UNITS_KEY: u16 = 4099;
const USER_DEFINED: u16 = 32767;
const METRE: u16 = 9001;

fn from_keys(data: &[u8]) -> Stated {
    let words: Vec<u16> = data.as_chunks::<2>().0.iter().map(|w| u16::from_le_bytes(*w)).collect();
    if words.len() < 4 || words[0] != 1 {
        return Stated::Nothing;
    }
    let count = usize::from(words[3]);
    if words.len() < 4 + 4 * count {
        return Stated::Nothing;
    }
    // Only values held in the directory itself (location 0) are codes.
    let key = |id: u16| words[4..4 + 4 * count].as_chunks::<4>().0.iter().find(|e| e[0] == id && e[1] == 0).map(|e| e[3]);
    let code = key(PROJECTED_KEY).or_else(|| key(GEOGRAPHIC_KEY));
    let horizontal = match code {
        Some(USER_DEFINED) => return Stated::Unknown("a system the file defines itself".into()),
        Some(code) => match Horizontal::from_epsg(u32::from(code)) {
            Some(h) => h,
            None => return Stated::Unknown(format!("EPSG:{code}")),
        },
        None if key(MODEL_KEY).is_some() => return Stated::Unknown("a system the file defines itself".into()),
        None => return Stated::Nothing,
    };
    let heights = match (key(VERTICAL_UNITS_KEY), key(VERTICAL_KEY)) {
        (Some(units), _) if units != METRE => Heights::Other("heights not in metres".into()),
        (_, Some(3855)) => Heights::Said(Vertical::Egm2008),
        (_, Some(USER_DEFINED)) => Heights::Other("heights the file defines itself".into()),
        (_, Some(0) | None) => Heights::NotSaid,
        (_, Some(code)) => Heights::Other(format!("heights in EPSG:{code}")),
    };
    Stated::Known(horizontal, heights)
}
