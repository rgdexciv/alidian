//! Datum's own glyphs: line drawings on a 16 by 16 square, as SVG path data
//! drawn with a round pen about 1.3 units wide and no fill. Only absolute
//! commands (M, L, A, Z) are used, so every number is a place on the square
//! or an arc's radius and flags.

/// Every glyph by name, with its path.
pub const GLYPHS: [(&str, &str); 18] = [
    ("select", "M4.5 2.5 L4.5 12.5 L7 10.2 L8.7 13.8 L10.4 13 L8.7 9.5 L12 9.5 Z"),
    ("orbit", "M13.5 8 A5.5 5.5 0 1 1 11.9 4.1 M12.2 1.8 L12.2 4.4 L9.6 4.4 M8 7.2 A0.8 0.8 0 1 1 8 8.8 A0.8 0.8 0 1 1 8 7.2"),
    ("fly", "M2 7.5 L14 2 L9.5 14 L7.5 9 Z M7.5 9 L14 2"),
    ("map", "M8 1.8 L8 14.2 M1.8 8 L14.2 8 M6.3 3.5 L8 1.8 L9.7 3.5 M6.3 12.5 L8 14.2 L9.7 12.5 M3.5 6.3 L1.8 8 L3.5 9.7 M12.5 6.3 L14.2 8 L12.5 9.7"),
    ("point", "M8 1.5 L8 5 M8 11 L8 14.5 M1.5 8 L5 8 M11 8 L14.5 8 M8 6.5 A1.5 1.5 0 1 1 8 9.5 A1.5 1.5 0 1 1 8 6.5"),
    ("distance", "M2.5 5 L2.5 11 M13.5 5 L13.5 11 M2.5 8 L13.5 8"),
    ("path", "M2 12.5 L5.5 5.5 L10 10 L14 3.5"),
    ("area", "M3 4.5 L11 2.5 L13.5 9.5 L7 13.5 L2.5 10 Z"),
    ("height", "M8 2.5 L8 13.5 M5 2.5 L11 2.5 M5 13.5 L11 13.5"),
    ("angle", "M2.5 13 L13.5 13 M2.5 13 L11 3.5 M7 13 A4.5 4.5 0 0 0 5.5 9.6"),
    ("slope", "M2 12.5 L14 12.5 L14 5 Z M6 12.5 A4 4 0 0 0 5.4 10.4"),
    ("box", "M8 1.8 L13.5 4.8 L13.5 11.2 L8 14.2 L2.5 11.2 L2.5 4.8 Z M2.5 4.8 L8 7.8 L13.5 4.8 M8 7.8 L8 14.2"),
    ("slice", "M2 6 L9 3.5 L14 5.5 L7 8 Z M2 10.5 L9 8 L14 10 L7 12.5 Z"),
    ("levels", "M2 4.5 L14 4.5 M2 11.5 L14 11.5 M8 6.5 L8 9.5 M6.8 7.6 L8 6.4 L9.2 7.6 M6.8 8.4 L8 9.6 L9.2 8.4"),
    ("fit", "M2.5 6 L2.5 2.5 L6 2.5 M10 2.5 L13.5 2.5 L13.5 6 M13.5 10 L13.5 13.5 L10 13.5 M6 13.5 L2.5 13.5 L2.5 10"),
    ("picture", "M2 5 L5 5 L6.2 3.2 L9.8 3.2 L11 5 L14 5 L14 13 L2 13 Z M8 6.6 A2.4 2.4 0 1 1 8 11.4 A2.4 2.4 0 1 1 8 6.6"),
    ("commands", "M3 4.5 L13 4.5 M3 8 L13 8 M3 11.5 L9 11.5"),
    ("grid", "M2.5 2.5 L13.5 2.5 L13.5 13.5 L2.5 13.5 Z M6.2 2.5 L6.2 13.5 M9.8 2.5 L9.8 13.5 M2.5 6.2 L13.5 6.2 M2.5 9.8 L13.5 9.8"),
];

/// The path of a glyph.
pub fn path(name: &str) -> Option<&'static str> {
    GLYPHS.iter().find(|(n, _)| *n == name).map(|(_, d)| *d)
}
