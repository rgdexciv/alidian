# Reading a LAS file's coordinate system

Date: 2026-12-19. Follows `2026-12-18-philippine-coordinates-design.md`.

## Why

When a cloud opens and nobody has said which system its file is in, Alidian
assumes the file is already in the project's system
(`crs/session.rs`, `crs_cloud_opened`: `files.entry(name).or_insert(system)`).
A UTM 51N drone file opened into a PTM zone 3 project then lands about 200 km
away, with no warning. Many LAS files say their system in their own records
(GeoTIFF keys or WKT). The cloud's worker already reads those records, but only
to copy them into LAS exports. The project never sees them.

## Goals

- Read the system a LAS/LAZ file states, and say it when the cloud opens.
- Never guess silently: a file whose system differs from the project's, or
  that states none, is named in the status line.
- One click to act on what the file says: Set (project has no system) or
  Convert (file differs from the project).
- A way to say one file's system after it is open, for files that state
  nothing or state it wrongly.

## Non-goals

- Records in E57, PLY or text files (text files have none; E57 and PLY are
  rare in Philippine survey delivery).
- Systems outside the nine Alidian knows (they are reported by code, not
  converted).
- Feet. A file whose vertical units are not metres is reported as unknown.

## Anti-goals

- Anything that moves or relabels data without a click. A wrong record in a
  re-exported file must not silently shift a survey.

## Approaches

1. **Skip it.** No work. The silent guess stays.
2. **Read it and say it (picked).** Read the record, say what it names,
   pre-select it or offer Convert, and change nothing until the user clicks.
   About an hour or two with tests.
3. **Fully automatic.** Adopt or convert on open. Fastest for the user when
   records are right. A wrong record moves the data before anyone notices,
   and undoing it means converting the whole cloud back.

Approach 2 was picked because it removes the silent guess at little cost and
cannot make a wrong record worse than it is today. Approach 3 was turned down
for the anti-goal above.

## Design

**Reading (alidian-core, `crs/records.rs`).**
`fn stated(records: &[Vlr]) -> Stated`, where
`Stated = Known(Crs) | Unknown(String) | Nothing`.

- WKT (`LASF_Projection` 2112) is read first, as the LAS 1.4 rules make it the
  authority when present. Take the EPSG code of the top `PROJCS`/`GEOGCS`
  node and of the `VERT_CS` node, from `AUTHORITY["EPSG","n"]` (WKT1) or
  `ID["EPSG",n]` (WKT2).
- Otherwise use the GeoTIFF key directory (`LASF_Projection` 34735):
  `ProjectedCSTypeGeoKey` 3072, else `GeographicTypeGeoKey` 2048; plus
  `VerticalCSTypeGeoKey` 4096 and `VerticalUnitsGeoKey` 4099.
- Horizontal: `Horizontal::from_epsg`. User-defined (32767) or a code Alidian
  does not know gives `Unknown("EPSG:n")` or
  `Unknown("a system the file defines itself")`.
- Heights: 3855 gives EGM2008. No vertical code means the file does not say;
  the heights part is then reported as "not stated". It is not assumed.

**Plumbing.** The worker's `ready` message carries the file's records (the
importer already holds them). `Engine.job_ready` passes them to the session,
which keeps `stated: BTreeMap<String, Stated>` per open file in `CrsState`.

**On open (`crs_cloud_opened`).**

| Project | File states | What happens |
|---|---|---|
| no system | a known system | The Survey panel's pickers are set to it. Status: "site.las says it is in WGS 84 / UTM zone 51N (EPSG:32651). Press Set to use it." Nothing is set. |
| a system | the same system | Recorded as the file's system. Status confirms it matches. |
| a system | a different known system | Nothing is moved and nothing is recorded. Status names both systems. The panel shows "site.las says WGS 84 / UTM zone 51N" with a Convert button. |
| a system | nothing, or unknown | Taken to be in the project's system, as today. Status says so: "site.las names no coordinate system: it is taken to be in PRS92 / Philippines zone 3." |

**New command `crs.file`** `{name, horizontal, vertical}`: "this open cloud's
file is in X". It records the file's system and, if X differs from the
project's, queues the same worker conversion as `crs_cloud_opened`. The
Convert button runs it with the file's stated system. It is also the manual
path for files that state nothing or state it wrongly. A row in the Survey
panel lists each open cloud with its file's system.

**Agents.** There is no `crs` topic (corrected while building). Agents see
what each file states, and what it was taken to be, in the Survey panel (the
`panels` topic) and the status line.

**Settled while building.** `crs.set` makes every open cloud meet the new
system as if it had just opened, so a file stating another system stays
unsettled instead of being relabelled. `crs.convert` is refused while any
open cloud is unsettled. Esri WKT with no EPSG codes is read by its system
names (`WGS_1984_UTM_Zone_51N`, `PRS_1992_Philippines_Zone_III`).

**Exports.** Unchanged: a project with a system labels LAS exports with it; a
project without one copies the file's own records.

## Tests

- Rust: for every system Alidian knows, `stated(crs.las_records()) == Known(crs)`.
  GeoKey directories built by hand (projected, geographic, user-defined, feet
  vertical units). PROJ-written WKT for 32651 + 3855 and for 3123. WKT2 `ID`.
  No records gives `Nothing`.
- Session: each of the four rows above, and `crs.file` converting a cloud.
- Playwright: open a LAS carrying UTM 51N records into a PTM 3 project, see the
  warning, click Convert, check the cloud's bounds.

## Left to the builder

The panel wording and layout, the WKT parser's shape, and how a
`crs.file` on a cloud that is mid-conversion is refused.
