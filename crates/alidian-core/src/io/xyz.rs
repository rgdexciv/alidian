//! Text point files: XYZ, TXT, CSV, PTS. One point per line, columns split
//! by spaces, tabs, commas or semicolons, with or without a header row.

use super::rows::{Row, RowReader, RowVals, Rows, Shape, CLASS, INTENSITY, R};
use super::{Buffered, IoError, PointSource, ReadSeek, TextLayout, COLUMN_ROLES};

/// Lines looked at to work out the layout.
const LEAD_LINES: usize = 64;
const NO_SLOT: u8 = 8;

/// Which column holds what, counting from zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct XyzColumns {
    pub x: usize,
    pub y: usize,
    pub z: usize,
    pub intensity: Option<usize>,
    pub rgb: Option<[usize; 3]>,
    pub class: Option<usize>,
}

impl XyzColumns {
    /// Columns from what each one holds (see `COLUMN_ROLES`). x, y and z
    /// must each be held by exactly one column; red, green and blue go
    /// together.
    pub fn from_roles(roles: &[String]) -> Result<XyzColumns, String> {
        if let Some(odd) = roles.iter().find(|r| !COLUMN_ROLES.contains(&r.as_str())) {
            return Err(format!("\"{odd}\" is not something a column can hold."));
        }
        let one = |role: &str| -> Result<Option<usize>, String> {
            let mut at = roles.iter().enumerate().filter(|(_, r)| r.as_str() == role).map(|(i, _)| i);
            match (at.next(), at.next()) {
                (first, None) => Ok(first),
                _ => Err(format!("Only one column can hold {role}; it is chosen twice.")),
            }
        };
        let need = |role: &str| one(role)?.ok_or_else(|| format!("A column must hold {role}."));
        let rgb = match (one("red")?, one("green")?, one("blue")?) {
            (Some(r), Some(g), Some(b)) => Some([r, g, b]),
            (None, None, None) => None,
            _ => return Err("Colour needs columns for red, green and blue together.".into()),
        };
        Ok(XyzColumns { x: need("x")?, y: need("y")?, z: need("z")?, intensity: one("intensity")?, rgb, class: one("class")? })
    }

    /// What each of `width` columns holds under this layout.
    pub fn roles(&self, width: usize) -> Vec<String> {
        let mut out = vec!["skip".to_string(); width];
        let mut set = |at: usize, role: &str| {
            if at >= out.len() {
                out.resize(at + 1, "skip".to_string());
            }
            out[at] = role.to_string();
        };
        set(self.x, "x");
        set(self.y, "y");
        set(self.z, "z");
        if let Some(i) = self.intensity {
            set(i, "intensity");
        }
        if let Some([r, g, b]) = self.rgb {
            set(r, "red");
            set(g, "green");
            set(b, "blue");
        }
        if let Some(c) = self.class {
            set(c, "class");
        }
        out
    }

    /// The usual meaning of a row with `n` columns and no header.
    fn by_count(n: usize) -> Option<XyzColumns> {
        let base = XyzColumns { x: 0, y: 1, z: 2, ..XyzColumns::default() };
        Some(match n {
            0..=2 => return None,
            3 => base,
            4 | 5 => XyzColumns { intensity: Some(3), ..base },
            6 => XyzColumns { rgb: Some([3, 4, 5]), ..base },
            _ => XyzColumns { intensity: Some(3), rgb: Some([4, 5, 6]), ..base },
        })
    }

    fn by_names(names: &[String]) -> Option<XyzColumns> {
        let find = |wanted: &[&str]| names.iter().position(|n| wanted.contains(&n.as_str()));
        let rgb = match (find(&["r", "red"]), find(&["g", "green"]), find(&["b", "blue"])) {
            (Some(r), Some(g), Some(b)) => Some([r, g, b]),
            _ => None,
        };
        Some(XyzColumns {
            x: find(&["x", "easting", "e"])?,
            y: find(&["y", "northing", "n"])?,
            z: find(&["z", "elevation", "height", "h"])?,
            intensity: find(&["intensity", "i", "reflectance"]),
            rgb,
            class: find(&["class", "classification", "label"]),
        })
    }

    fn col_slot(&self) -> Vec<u8> {
        let mut pairs = vec![(self.x, 0u8), (self.y, 1), (self.z, 2)];
        if let Some(i) = self.intensity {
            pairs.push((i, INTENSITY as u8));
        }
        if let Some(rgb) = self.rgb {
            pairs.extend(rgb.iter().enumerate().map(|(k, &c)| (c, (R + k) as u8)));
        }
        if let Some(c) = self.class {
            pairs.push((c, CLASS as u8));
        }
        let width = pairs.iter().map(|p| p.0).max().unwrap_or(0).min(4095) + 1;
        let mut out = vec![NO_SLOT; width];
        for (col, slot) in pairs {
            if let Some(cell) = out.get_mut(col) {
                *cell = slot;
            }
        }
        out
    }
}

fn tokens<'a>(text: &'a str, delimiter: Option<char>) -> Box<dyn Iterator<Item = &'a str> + 'a> {
    match delimiter {
        Some(d) => Box::new(text.split(d).map(|t| t.trim().trim_matches('"'))),
        None => Box::new(text.split_ascii_whitespace()),
    }
}

fn is_comment(line: &[u8]) -> bool {
    line.starts_with(b"#") || line.starts_with(b"//")
}

struct XyzRows {
    r: Buffered,
    data_at: u64,
    delimiter: Option<char>,
    /// Numbers are written with a decimal comma ("1,5").
    decimal_comma: bool,
    col_slot: Vec<u8>,
    columns: XyzColumns,
    line: Vec<u8>,
    fixed: String,
    layout: TextLayout,
}

pub fn open(reader: Box<dyn ReadSeek>, columns: Option<XyzColumns>) -> Result<Box<dyn PointSource>, IoError> {
    let mut r = Buffered::new(reader)?;
    if r.len()? == 0 {
        return Err(IoError::Format("The file is empty.".into()));
    }

    // Collect the first lines that have something on them, with where each starts.
    let mut line = Vec::new();
    let mut lead: Vec<(u64, String)> = Vec::new();
    let mut scanned = 0;
    while lead.len() < LEAD_LINES && scanned < LEAD_LINES * 16 {
        let at = r.position();
        if !r.line(&mut line)? {
            break;
        }
        scanned += 1;
        let trimmed = line.trim_ascii();
        if trimmed.is_empty() || is_comment(trimmed) {
            continue;
        }
        lead.push((at, String::from_utf8_lossy(trimmed).into_owned()));
    }
    let end_of_lead = r.position();
    if lead.is_empty() {
        return Err(IoError::Format("No rows of numbers were found in this file.".into()));
    }

    let delimiter = [',', ';', '\t']
        .into_iter()
        .map(|d| (lead.iter().map(|(_, l)| l.matches(d).count()).sum::<usize>(), d))
        .filter(|(n, _)| *n >= lead.len())
        .max_by_key(|(n, _)| *n)
        .map(|(_, d)| d);
    // "1,5;2,5;3,5": semicolons between numbers written with decimal commas.
    let decimal_comma = delimiter == Some(';') && lead.iter().any(|(_, l)| l.contains(','));

    let first: Vec<&str> = tokens(&lead[0].1, delimiter).collect();
    let numeric = |t: &str| t.replace(',', ".").parse::<f64>().is_ok();
    let has_header = first.first().is_some_and(|t| !numeric(t));
    // A PTS file starts with a line holding only the number of points.
    let has_count_line = !has_header && first.len() == 1 && lead.len() > 1 && tokens(&lead[1].1, delimiter).count() >= 3;
    let skip = usize::from(has_header || has_count_line);
    let data_at = lead.get(skip).map_or(end_of_lead, |(at, _)| *at);

    let named = if has_header {
        let names: Vec<String> = first.iter().map(|t| t.to_ascii_lowercase()).collect();
        XyzColumns::by_names(&names)
    } else {
        None
    };
    let columns = match columns.or(named) {
        Some(c) => c,
        None => {
            // The most common row width among the first lines.
            let widths: Vec<usize> = lead[skip..].iter().map(|(_, l)| tokens(l, delimiter).count()).collect();
            let common = widths.iter().copied().max_by_key(|w| (widths.iter().filter(|x| *x == w).count(), *w)).unwrap_or(0);
            XyzColumns::by_count(common).ok_or_else(|| IoError::Format("The rows in this file do not have x, y and z.".into()))?
        }
    };

    let sample: Vec<String> = lead.get(skip).map(|(_, l)| tokens(l, delimiter).map(str::to_string).collect()).unwrap_or_default();
    let width = sample.len().max(if has_header { first.len() } else { 0 });
    let names: Vec<String> = (0..width).map(|i| if has_header { first.get(i).map_or_else(|| format!("Column {}", i + 1), |t| t.to_string()) } else { format!("Column {}", i + 1) }).collect();
    let layout = TextLayout { roles: columns.roles(width), names, sample };
    let mut rows = XyzRows { r, data_at, delimiter, decimal_comma, col_slot: columns.col_slot(), columns, line: Vec::new(), fixed: String::new(), layout };
    rows.rewind()?;
    Ok(Box::new(Rows::open(rows, Vec::new())?))
}

impl RowReader for XyzRows {
    fn layout(&self) -> Option<TextLayout> {
        Some(self.layout.clone())
    }

    fn shape(&self) -> Shape {
        Shape {
            rgb: self.columns.rgb.is_some(),
            intensity: self.columns.intensity.is_some(),
            class: self.columns.class.is_some(),
            rgb_float: false,
            intensity_float: false,
            count: None,
        }
    }

    fn next_row(&mut self, vals: &mut RowVals) -> Result<Row, IoError> {
        loop {
            if !self.r.line(&mut self.line)? {
                return Ok(Row::End);
            }
            let trimmed = self.line.trim_ascii();
            if !trimmed.is_empty() && !is_comment(trimmed) {
                break;
            }
        }
        let Ok(text) = std::str::from_utf8(&self.line) else {
            return Ok(Row::Skip);
        };
        *vals = [0.0; 8];
        let mut have = 0u8;
        for (col, token) in tokens(text, self.delimiter).enumerate() {
            let Some(&slot) = self.col_slot.get(col) else {
                break;
            };
            if slot == NO_SLOT {
                continue;
            }
            let parsed = if self.decimal_comma && token.contains(',') {
                self.fixed.clear();
                self.fixed.extend(token.chars().map(|c| if c == ',' { '.' } else { c }));
                self.fixed.parse::<f64>()
            } else {
                token.parse::<f64>()
            };
            if let Ok(v) = parsed {
                vals[usize::from(slot)] = v;
                have |= 1 << slot;
            }
        }
        Ok(if have & 7 == 7 { Row::Point } else { Row::Skip })
    }

    fn rewind(&mut self) -> Result<(), IoError> {
        self.r.seek(self.data_at)
    }
}
