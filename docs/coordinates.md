# Coordinate systems

Alidian knows the systems Philippine surveys are delivered in, and converts
clouds, drawings and single points between them.

| System | EPSG | Use |
|---|---|---|
| PRS92 / Philippines zone 1 to 5 (PTM) | 3121 to 3125 | Projects, clouds, drawings |
| WGS 84 / UTM zone 51N | 32651 | Projects, clouds, drawings |
| PRS92 (latitude, longitude) | 4683 | Single points |
| WGS 84 (latitude, longitude) | 4326 | Single points |

PTM zones are 2° wide around central meridians 117°, 119°, 121°, 123° and
125° E: zone 1 is west of 118° E, zone 3 roughly 120° to 122° E (western
Luzon, Mindoro), zone 5 east of about 124° E (EPSG's areas of use).

Heights are either **ellipsoidal** (what a GNSS receiver gives) or **EGM2008**
(orthometric, close to mean sea level).

## In the app

Survey panel → Processing → **Coordinate system**:

1. Pick the system and the heights the coordinates are in, and press **Set**.
   Nothing moves: this only says what the numbers mean.
2. To work in another system, pick it and press **Convert**. Every open cloud,
   the drawing, measurements, clip boxes and control points are converted.
   Clouds opened later in this project are converted as they open.
3. **Convert a point** takes a typed point, its system first:
   `PRS92: 14 22 28.61221, 121 00 55.86565, 15.386` (latitude, longitude,
   ellipsoidal height; degrees, minutes, seconds or decimal degrees) or
   `PTM 3: 501673.684, 1589616.030, 63.047` (easting, northing, elevation).
   The answer is in the project's system, or WGS 84 without one.

Agents use `crs.set`, `crs.convert` and `crs.point` (see `alidian_commands`).

Exports say the system: a LAS file carries an OGC WKT record (the file's own
coordinate records are replaced), a DXF has comment lines at the top, a
GeoJSON names it in its `alidian` note.

## What to know

- **PRS92 ↔ WGS 84** uses EPSG:15708 (seven parameters from NAMRIA's 1992
  GPS campaign), good to about **5 cm**. Checked against NAMRIA control points,
  it misses by at most 1.2 cm.
- **EGM2008 heights are not every survey's MSL.** UP DREAM's MSL elevations in
  Negros agree with EGM2008 to 2 cm; a 2007 road survey in Cavite is 2.5 m
  lower. Check heights against a local benchmark before relying on them.
- The EGM2008 grid Alidian carries covers 4° to 21° N, 116° to 127° E; heights
  outside it cannot be converted.
- Converting clears the drawing's undo history: its steps were in the old
  system. Convert back to go back; a round trip returns every point to within
  a millimetre (the tests check every pair of systems).
- Results found before a conversion (DTMs, sections, inspections) are marked
  stale: run them again.
- A converted cloud is not written back to its file. Export it as LAS to keep
  it in the new system.

How it was built and tested:
[`superpowers/specs/2026-12-18-philippine-coordinates-design.md`](superpowers/specs/2026-12-18-philippine-coordinates-design.md).
