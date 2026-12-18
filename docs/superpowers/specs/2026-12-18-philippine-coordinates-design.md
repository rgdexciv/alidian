# Philippine coordinate systems — design

Date: 2026-12-18. Owner's words: "Philippine civil engineers can work in their
own coordinate systems." The owner listed the systems, the PRS92 datum shift
from EPSG, EGM2008 heights from a small grid, a command that converts the open
cloud and the drawing, a project setting naming the system, labelled DXF and
LAS exports, and tests against EPSG worked examples and NAMRIA control points
("millimetre agreement for the projections and centimetre for the datum
shift"). "Decide the details yourself."

## Why

Alidian works in whatever numbers the cloud's file holds and never says what
they mean. A Philippine survey is delivered in PRS92 / PTM (one of five zones)
with heights above mean sea level, a drone or a UP DREAM product often in
WGS 84 / UTM 51N with ellipsoidal heights. An engineer must bring both into
one system, and a DXF or LAS handed on must say which one it is in.

## Goals

- Eight horizontal systems: WGS 84 and PRS92 (latitude and longitude), WGS 84
  / UTM 51N, and PRS92 / PTM zones 1 to 5. Two kinds of height: ellipsoidal,
  or EGM2008 heights (orthometric, close to mean sea level).
- The PRS92 ↔ WGS 84 datum shift exactly as EPSG defines it (EPSG:15708).
- A project names its system. Clouds and the drawing are converted between
  systems with one command; clouds opened later follow the project.
- LAS and DXF exports say which system they are in.
- Every number checked against published values: EPSG Guidance Note 7-2
  worked examples, and NAMRIA control points published with both PRS92 and
  WGS 84 coordinates.

## Non-goals

- Reading a LAS file's own coordinate records to set the project's system
  (a later build; for now `crs.set` says it).
- A cloud in latitude and longitude. Degrees are not metres: the view, the
  DTM cells and every distance would be wrong. Geographic systems are for
  single points (`crs.point`) only.
- NAMRIA's own geoid (PGM2016), tide-gauge MSL, ITRF/PRS92 updates, grid
  datum shifts, other countries, survey feet.
- Undoing a conversion step by step: a converted project is converted back.

## Systems

x is east (easting, or longitude in degrees), y is north (northing, or
latitude), z is up, everywhere in Alidian, including geographic points.

| System | EPSG | Kind | Datum and ellipsoid | Projection |
|---|---|---|---|---|
| WGS 84 | 4326 | geographic | WGS 84: a 6378137, 1/f 298.257223563 | — |
| WGS 84 / UTM zone 51N | 32651 | projected | WGS 84 | TM: origin 0° N 123° E, k 0.9996, FE 500000, FN 0 |
| PRS92 | 4683 | geographic | PRS92: Clarke 1866, a 6378206.4, 1/f 294.978698213898 | — |
| PRS92 / Philippines zone 1 | 3121 | projected | PRS92 | TM: origin 0° N 117° E, k 0.99995, FE 500000, FN 0 |
| PRS92 / Philippines zone 2 | 3122 | projected | PRS92 | same, 119° E |
| PRS92 / Philippines zone 3 | 3123 | projected | PRS92 | same, 121° E |
| PRS92 / Philippines zone 4 | 3124 | projected | PRS92 | same, 123° E |
| PRS92 / Philippines zone 5 | 3125 | projected | PRS92 | same, 125° E |

Heights: ellipsoidal (above the system's own ellipsoid), or EGM2008 height
(EPSG:3855).

All parameters were read from the EPSG records (epsg.io, EPSG dataset), not
recalled.

## The datum shift

EPSG:15708 "PRS92 to WGS 84 (1)", method Coordinate Frame rotation
(EPSG:9607), accuracy 0.05 m, area 3° to 22.18° N, 116.04° to 129.95° E:

| tX | tY | tZ | rX | rY | rZ | dS |
|---|---|---|---|---|---|---|
| −127.62 m | −67.24 m | −47.04 m | +3.068″ | −4.903″ | −1.578″ | −1.06 ppm |

Applied as Guidance Note 7-2 §4.2.3 does: latitude, longitude and height on
Clarke 1866 to geocentric X, Y, Z (EPSG:9602), the Coordinate Frame formula,
geocentric to geographic on WGS 84.

WGS 84 to PRS92 uses the exact reverse (VS = R⁻¹ (VT − T) / (1 + dS)), not
EPSG's documented reverse (the same formula with every sign changed). The
sign-change reverse misses the way back by 4.5 mm in the Philippines, so a
project converted to UTM and back would move every point 4.5 mm. The exact
reverse brings it back to the micrometre. The two differ by less than 6 mm,
far inside the transformation's 5 cm accuracy. (Found by the tests: the first
version used the sign change and missed NAMRIA's PTM coordinates by 4.6 mm,
because a PRS92 to PTM conversion went through WGS 84 and back. Systems on
the same datum now convert directly, without the datum shift.)

Heights: EPSG gives this transformation in the 2D domain, where the height
that comes out is dropped. Alidian keeps it, so an ellipsoidal height on
Clarke 1866 becomes one on WGS 84 (NAMRIA's certificate for NGW-50: 15.386 m
PRS92, 74.422 m WGS 84). EGM2008 heights do not depend on the datum and pass
through unchanged.

## The projection

Transverse Mercator, EPSG:9807, with EPSG's JHS formulas (Guidance Note 7-2
§3.2.3.1): the series to n⁴ forward, the reverse with Q iterated to 1e-12.
EPSG recommends them over the USGS formulas; within 4° of the central
meridian the two agree to a millimetre.

## Heights: the EGM2008 grid

H = h(WGS 84) − N(φ, λ in WGS 84), N from EGM2008.

- `crates/alidian-core/src/crs/egm2008_ph.bin`, embedded with
  `include_bytes!`: 4° to 21° N, 116° to 127° E, every 2.5′ (409 rows south to
  north of 265 values west to east), each a little-endian u16 counting 2 mm
  steps above 8 m (N runs 8.108 to 75.273 m there). 216,770 bytes.
- Made by `scripts/geoid-grid.sh` from NGA's 2.5′ EGM2008 grid as PROJ serves
  it (`us_nga_egm08_25.tif`), read exactly at its nodes; rounding is at most
  1 mm. EGM2008 is published by the US National Geospatial-Intelligence Agency
  for free use.
- Bilinear between the four nodes around a place. Outside the grid, a
  conversion that needs N is refused.
- EGM2008 heights are close to mean sea level but not every survey's MSL.
  UP DREAM's MSL elevations at NGW-50, NW-100 and NW-130 (Negros, 2014) are
  within 2 cm of EGM2008 heights; the 2007 CALA road study's orthometric
  height at MMA-56 (Cavite) is 2.54 m below its EGM2008 height. The panel
  says to check heights against a local benchmark.

## Converting a point

source → geodetic on the source datum → (PRS92 only) geocentric, Coordinate
Frame, geodetic on WGS 84 → the target datum the same way back → target.

A source with EGM2008 heights needs its ellipsoidal height first, which needs
its WGS 84 place: the height is found by three rounds of h = H + N, each
moving the WGS 84 place by far less than a millimetre.

Refusals: a PRS92 place outside the transformation's area; an EGM2008 height
outside the grid; a projected place more than 20° from the central meridian.

## Code

`crates/alidian-core/src/crs/`, pure Rust, no new dependency:

- `mod.rs`: `Horizontal` (the seven, by EPSG code), `Vertical` (Ellipsoidal,
  Egm2008), `Crs { horizontal, vertical }` (saved as
  `{"horizontal": 3123, "vertical": 3855}`, vertical null for ellipsoidal),
  names, `convert(point, from, to)`, `wkt(crs)`.
- `ellipsoid.rs`: the two ellipsoids, geographic ↔ geocentric (EPSG:9602).
- `tm.rs`: Transverse Mercator (EPSG:9807, JHS).
- `helmert.rs`: Coordinate Frame rotation (EPSG:1032 / 9607).
- `geoid.rs`: the grid and its interpolation.

## The project's system

- The project file gains `"crs": {"system": {...}, "files": {"<cloud name>":
  {...}}}`. `system` is the project's system; `files` says which system each
  cloud's file is in, by the cloud's name. No `crs` key: no system, as today.
- A project's system is projected (UTM 51N or a PTM zone), with either kind of
  height.
- When a cloud opens in a project with a system: its file's system is the one
  recorded under its name, or else the project's (then recorded). If it
  differs from the project's, the cloud is converted at once, in its worker,
  as a move is.

## Commands

| Command | Does |
|---|---|
| `crs.set {"horizontal": 3123, "vertical": 3855}` | Says what system the coordinates are in, moving nothing. `vertical` 0 or left out: ellipsoidal. `horizontal` 0: no system. Refused while a cloud is shown converted from another system. |
| `crs.convert {"horizontal": 32651, "vertical": 3855}` | Converts every open cloud (in its worker), the drawing, measurements, clip boxes and control points to the system, then makes it the project's. Results found before go stale. The drawing's undo history is cleared (its steps were in the old system); converting back is the way back. Refused without a system, when nothing changes, while a recording with frames is open, while a conversion runs, or when anything lies outside the area. |
| `crs.point {"point": [x, y, z], "from": 4683, "to": 3123, ...}` | Converts one point and says the result. `from_vertical`, `to_vertical` as above; left out, `to` is the project's system. |
| `crs.choose {"horizontal": …, "vertical": …}` | The panel's picks (system and heights) before Set or Convert; takes the EPSG number or the option's text. |

Boxes (drawn and clip): the middle is converted; the heading turns by the
change in grid north there; length and width scale by the change in scale
factor there; height stays.

The cloud's conversion is `Job::Convert { from, to }`, run by the worker like
`Job::Move`: `register::MovedSource` takes a `Motion` (an affine move, or a
conversion) instead of a matrix, for clouds in memory and in storage files.
Every point that cannot be converted fails the job (none is dropped quietly);
the session checks the cloud's bounds first so this does not happen.

The view's origin moves with the conversion, so converted clouds and the
drawing stay near it (a far shift in f32 would round to centimetres).

## Panel

Survey panel, a "Coordinate system" block: the project's system (or "None
set"), a Select of the six projected systems and one of the heights, then
**Set** (label only) and **Convert**, a field to convert a typed point
("lat, lon, h" for a geographic system, accepting d°m′s″), and the note on
EGM2008 and MSL.

## Exports

- LAS: when the project has a system, the file's own coordinate records are
  replaced by one OGC WKT record (user "LASF_Projection", record 2112, global
  encoding WKT bit), WKT 1 as PROJ writes it for the EPSG code, a COMPD_CS
  with EGM2008 height when the heights are EGM2008. Without a system, the
  file's records pass through as today.
- DXF: `999` comment lines before the ENTITIES section naming the system and
  the heights (readers skip comments; the R12 layout without HEADER stays, as
  ruled on 2026-12-16).
- GeoJSON: its "alidian" note names the system (no `crs` member, as ruled).

## Calls made while building

- A cloud's conversion makes no entry in Results: a project whose clouds are
  converted each time it opens would pile one up per visit. It says so in the
  status line instead, and grids too large to keep are made again after it.
- `crs.choose` and `crs.point` change nothing in the project: they are view
  commands, not logged as steps.
- A conversion's per-point failure ends the worker's job rather than leaving
  points out; the session checks the cloud's eight corners first, so it does
  not happen in practice.
- `crs.set` is refused while a cloud is shown converted from another system:
  relabelling then would make the record of its file's system wrong.
- The DXF keeps its R12 layout without HEADER; the `999` comments come first
  only when the project has a system, so drawings without one export exactly
  as before.

## Tests

- Guidance Note 7-2: the Transverse Mercator example (OSGB 1936 / British
  National Grid, forward and reverse, its intermediate values); the
  geographic/geocentric example; the Coordinate Frame example (WGS 72 to
  WGS 84). Two printed results do not follow from the guide's own inputs:
  the TM example's E 577274.99 and N 69740.50 (its intermediates and PROJ
  give 577274.984 and 69740.492), and the Coordinate Frame example's
  X 3657660.78 (the formula on the printed inputs gives .774). The tests hold
  the intermediates exactly and those finals within a centimetre.
- NAMRIA control points, published with PRS92 geographic, PTM grid, WGS 84
  geographic and heights: MMA-56, CVT-12, CVT-15, BM CV-7, BM CV-9 (PTM zone
  3, JICA CALA East-West National Road feasibility study, 2007) and NGW-50
  (UP DREAM Danao River report, 2017, which labels the grid "PTM Zone 5"
  though its numbers are zone 4's, where 123.35° E lies). NGW-50, NW-100 and
  NW-130 in UTM 51N from the same report. Projections to 1 mm (all met);
  the datum shift to 5 cm, EPSG's stated accuracy (largest miss 1.21 cm).
- PROJ 9.8 (cs2cs, run once, values written into the test) at points spread
  over every zone: projections to 1 mm, datum shift to 1 mm, geoid to 1 mm.
- Round trips through every pair of systems to 1 mm.
- The session: set, convert (drawing, boxes, measurements, control points,
  the cloud through `MovedSource`), a cloud opened later following the
  project, the project file round trip, refusals.
- Exports: the LAS WKT record and bit, the DXF comments.
