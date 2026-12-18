# Reading a LAS file's coordinate system: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Say which coordinate system a LAS/LAZ file states when it opens, offer one click to Set or Convert, and never act on it silently.

**Architecture:** A pure reader in alidian-core (`crs/records.rs`) turns the `LASF_Projection` records the worker already keeps into a `Stated` value. The page hands the records to the session before the cloud opens; `crs_cloud_opened` compares what the file states with the project and says so. A new `crs.file` command records one cloud's system and converts it through the existing worker conversion.

**Tech Stack:** Rust (alidian-core, alidian-wasm via wasm-pack), TypeScript (Next.js page, worker), Playwright.

**Spec:** `docs/superpowers/specs/2026-12-19-las-coordinate-records-design.md`

## Global Constraints

- Rust builds and tests only in Kali WSL: `bash scripts/win.sh cargo ...`; script files, not inline shell with `$variables`.
- C: is low on space: check `df -h /c` before WSL builds.
- Commit and push each task; `git pull --rebase` before each push; no Co-Authored-By line.
- Nothing moves or is relabelled without a click (the spec's anti-goal).
- Systems: the nine `Crs` values Alidian knows; heights EGM2008 (3855) or ellipsoidal.

## Review Focus

- ESRI-style WKT with no `AUTHORITY` (names like `WGS_1984_UTM_Zone_51N`, `PRS_1992_Philippines_Zone_III`): read by name. Test in Task 1.
- A file stating latitude and longitude (4326, 4683): a project is in metres, so it is reported, not pre-selected. Test in Task 2.
- A compound system whose heights are not EGM2008 (EGM96 5773, feet): horizontal still read, heights reported as not known. Test in Task 1.
- `crs.convert` while a cloud's stated system is unresolved: refused, naming the cloud. Test in Task 2.
- A corrupt or truncated key directory: `Nothing`, no panic. Test in Task 1.

---

### Task 1: Read the records

**Files:**
- Create: `crates/alidian-core/src/crs/records.rs`
- Modify: `crates/alidian-core/src/crs/mod.rs` (add `pub mod records;`)
- Test: `crates/alidian-core/tests/crs_records.rs`

**Interfaces:**
- Produces:
  - `pub enum Heights { Said(Vertical), NotSaid, Other(String) }`
  - `pub enum Stated { Nothing, Unknown(String), Known(Horizontal, Heights) }` (Clone, Debug, PartialEq)
  - `pub fn stated(records: &[crate::io::Vlr]) -> Stated`
  - `impl Stated { pub fn describe(&self) -> String }`: "WGS 84 / UTM zone 51N (EPSG:32651), EGM2008 heights (EPSG:3855)", "…, heights not stated", "…, heights in EPSG:5773, which Alidian does not convert".

Rules: WKT (record 2112, text to the first zero byte) wins over the GeoTIFF key directory (record 34735). WKT: the top node, or for `COMPD_CS`/`COMPOUNDCRS` its horizontal and vertical children; code from `AUTHORITY["EPSG","n"]` or `ID["EPSG",n]`; without a code, the node's name normalised (lowercase, letters and digits only) matched against each `Horizontal::name()` and the ESRI names `WGS_1984_UTM_Zone_51N`, `GCS_WGS_1984`, `GCS_PRS_1992`, `PRS_1992_Philippines_Zone_I`…`_V`; a direct `UNIT` factor other than 1 makes it `Unknown`. Key directory: u16 little-endian, header of four, entries of four, inline values only (location 0); 3072 then 2048; 32767 gives `Unknown("a system the file defines itself")`; 4096 = 3855 gives `Said(Egm2008)`, another code `Other("EPSG:n")`; 4099 other than 9001 gives `Other("heights not in metres")`.

- [ ] **Step 1: Write the failing tests** in `tests/crs_records.rs`: `every_system_reads_back_from_its_own_export` (for each of the 8 `Horizontal::ALL` × 2 verticals: `stated(&crs.las_records()) == Known(h, Said(v))`; ellipsoidal reads as `NotSaid` because the WKT has no `VERT_CS`, so assert `NotSaid` for ellipsoidal), `proj_wkt_for_utm_with_egm2008`, `esri_wkt_without_codes`, `wkt2_ids`, `geokeys_projected_with_vertical`, `geokeys_geographic`, `geokeys_user_defined`, `geokeys_feet_heights`, `egm96_heights_are_other`, `no_records_is_nothing`, `truncated_keys_is_nothing`.
- [ ] **Step 2: Run** `bash scripts/win.sh cargo test -p alidian-core --test crs_records`: fails to compile (no module).
- [ ] **Step 3: Implement** `records.rs` as above.
- [ ] **Step 4: Run** the same command: all pass.
- [ ] **Step 5: Commit and push.**

### Task 2: The session says it, and `crs.file`

**Files:**
- Modify: `crates/alidian-core/src/crs/session.rs`, `crates/alidian-core/src/command.rs`, `crates/alidian-core/src/command_docs.rs`
- Test: `crates/alidian-core/tests/crs_session.rs`

**Interfaces:**
- Consumes: `records::{stated, Stated, Heights}`.
- Produces:
  - `CrsState.stated: BTreeMap<String, Stated>`
  - `pub fn Session::crs_file_records(&mut self, name: &str, records: &[Vlr])`: stores `stated(records)` under the cloud's name; called before `scene_open`.
  - Command `crs.file {name: string, horizontal: u32, vertical?: u32}`.

Behaviour of `crs_cloud_opened` (the spec's table). With a system and an entry in `files`, the recorded system wins, as now. Without an entry: same system, so record and say it matches; a different known system, so record nothing and say both ("Nothing was moved. Convert it from the Survey panel if the file is right."); `Nothing`/`Unknown`, so record the project's and say "names no coordinate system" / "says it is in …, which Alidian does not know" plus "it is taken to be in …". Without a system: a known projected system sets `pick` (heights from the file, else the pick's) and says "Press Set to use it"; geographic or unknown is only said.

`crs.file`: needs a project system; the cloud must be open; refused while it converts; refused when `files` holds a system other than the project's ("was converted from … already: close it and open it again"). Records the system; when it differs from the project's, queues `Job::Convert` exactly as `crs_cloud_opened` does (the conversion part moves into a shared `fn crs_convert_cloud(&mut self, scene, name, file, system)`).

A cloud open with no `files` entry while the project has a system is unresolved: `crs.convert` refuses ("site.las says it is in …: say which system it is in (crs.file) first."). Panel: under the system line, each unresolved cloud gets a warn line and two buttons, "Convert from <file's system>" (`crs.file` with the stated system; heights the file's, else the project's, said in the title) and "It is in <project's system>" (`crs.file` with the project's). Every other open cloud gets a dim line "<name>: file in <system>".

- [ ] **Step 1: Write the failing tests:** `a_file_that_states_the_project_system_is_recorded`, `a_file_that_states_another_system_is_not_moved_until_asked` (project UTM via `crs.set`; records for PTM3; open; no analyses queued; message names both; `crs.convert` refused; panel has "Convert from"; `crs.file` with 3123/3855 queues a conversion; finish; origin near the converted site), `it_is_in_the_project_system_dismisses_the_warning`, `a_file_stating_a_system_sets_the_pick_when_the_project_has_none`, `a_file_stating_latitude_and_longitude_is_only_said`, `crs_file_refusals` (no system; cloud not open; converted already).
- [ ] **Step 2: Run** `bash scripts/win.sh cargo test -p alidian-core --test crs_session`: fails.
- [ ] **Step 3: Implement** as above; command spec "Say which system one open cloud's file is in" (Survey); docs entry with `name`, `horizontal`, `vertical`.
- [ ] **Step 4: Run** `crs_session`, `crs`, `crs_records` and the command docs test: all pass.
- [ ] **Step 5: Commit and push.**

### Task 3: The page hands the records over

**Files:**
- Modify: `crates/alidian-wasm/src/importer.rs` (`pub fn crs_records(&self) -> String`, JSON of the kept records), `crates/alidian-wasm/src/lib.rs` (`pub fn crs_file_records(&mut self, name: &str, records: &str)`; bad JSON counts as no records), `apps/web/src/engine/import.worker.ts` (`ready` gains `crs: string`), `apps/web/src/engine/bridge.ts` (call `engine.crs_file_records(file.name, message.crs)` just before `job_ready`), `apps/web/tests/files.ts` (`lasHills` can carry a WKT record)
- Test: `apps/web/tests/coordinates.spec.ts`

- [ ] **Step 1: Write the failing Playwright test** `a LAS that says UTM 51N, opened into a PTM zone 3 project, is converted only when asked`: Set PTM 3 first, open a UTM-labelled LAS, status names both systems, the cloud's bounds are unchanged, click "Convert from", wait for "is converted", check minX moved by about the expected amount.
- [ ] **Step 2: Rebuild the WASM** (release) and run the spec: fails before the bridge change.
- [ ] **Step 3: Implement** the plumbing.
- [ ] **Step 4: Run** `coordinates.spec.ts`, `export.spec.ts`, `process.spec.ts` and `tsc`: all pass.
- [ ] **Step 5: Commit and push** (the built wasm is committed).

### Task 4: Words

**Files:** `docs/coordinates.md` (what a file's record does on open, `crs.file`), the spec (agents read this from the Survey panel and the status line: there is no `crs` topic).

- [ ] **Step 1:** Write both. **Step 2:** Commit and push; check the Vercel deploy.
