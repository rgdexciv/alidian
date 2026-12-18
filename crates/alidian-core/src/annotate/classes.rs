//! Classes painted on points, kept by each point's place in its scan (its
//! original index) and stored in the project file as runs.

/// The classes as runs: how many points in a row, and their class.
pub fn encode(classes: &[u8]) -> Vec<(u32, u8)> {
    let mut out: Vec<(u32, u8)> = Vec::new();
    for &c in classes {
        match out.last_mut() {
            Some((n, last)) if *last == c && *n < u32::MAX => *n += 1,
            _ => out.push((1, c)),
        }
    }
    out
}

/// The classes back from their runs, for a scan of `len` points. Runs that
/// do not add up to the scan are refused.
pub fn decode(runs: &[(u32, u8)], len: usize) -> Result<Vec<u8>, String> {
    let total: u64 = runs.iter().map(|&(n, _)| u64::from(n)).sum();
    if total != len as u64 {
        return Err(format!("The painted classes cover {total} points, but the scan has {len}."));
    }
    let mut out = Vec::new();
    // Asked for, not demanded: a scan too big for the page is refused, not fatal.
    out.try_reserve_exact(len).map_err(|_| format!("{len} painted points need more memory than this page has."))?;
    for &(n, c) in runs {
        out.resize(out.len() + n as usize, c);
    }
    Ok(out)
}

use std::collections::BTreeMap;

/// Classes painted on the points of each scan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointClasses {
    /// The label each code stands for: code n is `codes[n - 1]`; 0 is none.
    pub codes: Vec<String>,
    /// Per scan, by its key: a code for each point, in the scan's own order.
    pub scans: BTreeMap<String, Vec<u8>>,
    /// Counts changes, so what shows them knows to look again.
    pub rev: u64,
}

impl PointClasses {
    /// The code for a label, given one on first use. `None` when all 255 are taken.
    pub fn code_of(&mut self, label: &str) -> Option<u8> {
        if let Some(at) = self.codes.iter().position(|c| c == label) {
            return u8::try_from(at + 1).ok();
        }
        if self.codes.len() >= 255 {
            return None;
        }
        self.codes.push(label.to_string());
        u8::try_from(self.codes.len()).ok()
    }

    pub fn label_of(&self, code: u8) -> Option<&str> {
        self.codes.get(usize::from(code).checked_sub(1)?).map(String::as_str)
    }

    /// The code of one point; 0 when it has none.
    pub fn get(&self, scan: &str, index: u32) -> u8 {
        self.scans.get(scan).and_then(|v| v.get(index as usize)).copied().unwrap_or(0)
    }

    /// Give points a code. Returns each point that changed with the code it
    /// had, for undoing. Points beyond the scan's `total` are left out.
    pub fn set(&mut self, scan: &str, total: usize, indices: &[u32], code: u8) -> Vec<(u32, u8)> {
        let list = self.scans.entry(scan.to_string()).or_insert_with(|| vec![0; total]);
        if list.len() < total {
            list.resize(total, 0);
        }
        let mut before = Vec::new();
        for &i in indices {
            if let Some(slot) = list.get_mut(i as usize) {
                if *slot != code {
                    before.push((i, *slot));
                    *slot = code;
                }
            }
        }
        if !before.is_empty() {
            self.rev += 1;
        }
        before
    }

    /// Give each point its own code. Returns each point that changed with the
    /// code it had. Points beyond the scan's `total` are left out.
    pub fn set_each(&mut self, scan: &str, total: usize, codes: &[(u32, u8)]) -> Vec<(u32, u8)> {
        let list = self.scans.entry(scan.to_string()).or_insert_with(|| vec![0; total]);
        if list.len() < total {
            list.resize(total, 0);
        }
        let mut before = Vec::new();
        for &(i, code) in codes {
            if let Some(slot) = list.get_mut(i as usize) {
                if *slot != code {
                    before.push((i, *slot));
                    *slot = code;
                }
            }
        }
        if !before.is_empty() {
            self.rev += 1;
        }
        before
    }

    /// Put points back to the codes they had.
    pub fn restore(&mut self, scan: &str, before: &[(u32, u8)]) {
        if let Some(list) = self.scans.get_mut(scan) {
            for &(i, code) in before {
                if let Some(slot) = list.get_mut(i as usize) {
                    *slot = code;
                }
            }
            self.rev += 1;
        }
    }
}
