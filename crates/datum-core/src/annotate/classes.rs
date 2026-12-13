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
    let mut out = Vec::with_capacity(len);
    for &(n, c) in runs {
        out.resize(out.len() + n as usize, c);
    }
    Ok(out)
}
