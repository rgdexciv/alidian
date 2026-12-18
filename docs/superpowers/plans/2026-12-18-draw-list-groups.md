# Draw list grouped by label — implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every drawn object and every validation finding can be reached from its panel: the Draw list is grouped by label in folds with "Show more", and Validation's "and N more" becomes a button.

**Architecture:** The engine describes a new `Fold` widget and holds which groups are open and how many rows each lists; three view-only commands change that state. The page gets one renderer case. Nothing is saved in the project.

**Tech stack:** Rust (`alidian-core`, built to WASM in Kali WSL through `scripts/win.sh`), Next.js page (`apps/web`), Playwright on Edge.

**Spec:** `docs/superpowers/specs/2026-12-18-draw-list-groups-design.md`

## Global constraints

- Rows a group lists at first, and that "Show more" adds: **50**.
- A drawing of **20** objects or fewer starts with every group open; a larger one with every group closed.
- Validation lists **100** findings per rule, and "Show more" adds 100.
- Groups follow the label list's order; "No label" is last and also holds objects whose label is not in the list.
- The new commands are `Effect::View` and `listed: false`.
- Wording of errors follows the code's: "There is no such label.", "This needs a \"rule\"."
- No find box, no scrolling to the selection, History and key frames untouched.
- Commits carry no co-author line. Engine tests run with `scripts/win.sh cargo test -p alidian-core`.

## Review focus

1. A label deleted from the list while its objects exist: they are listed under "No label", and their old fold state does nothing.
2. `draw.list_more` called again and again (an agent): the rows never pass the group's count.
3. `draw.list_fold` with a label that is not in the list: refused, nothing stored.
4. The header of a group opened by the selection is clicked: it closes, and stays closed until another object is selected.
5. A label with no objects: no fold for it; a drawing with no objects: no list at all.

---

### Task 1: the `Fold` widget and the grouped Draw list (engine)

**Files:**
- Modify: `crates/alidian-core/src/panel.rs` (the `Widget` enum)
- Modify: `crates/alidian-core/src/draw/panels.rs` (the list, its state, its commands)
- Modify: `crates/alidian-core/src/draw/session.rs` (`Drawing.listing`, two arms in `draw_command`)
- Modify: `crates/alidian-core/src/command.rs`, `crates/alidian-core/src/command_docs.rs`
- Test: `crates/alidian-core/tests/draw_list.rs` (new)

**Interfaces — produces:**
- `Widget::Fold { label: String, count: usize, note: String, open: bool, rgb: Option<[u8; 3]>, run: Run, items: Vec<Widget> }`, serialised with `"w": "fold"`; `rgb` left out when `None`.
- `pub struct Listing` in `draw/panels.rs` (`Default`, `Debug`): `folds: BTreeMap<String, bool>`, `rows: BTreeMap<String, usize>`, `closed_over: Option<ObjectId>`. A group's key is its label id, `""` for "No label". Held as `Drawing.listing`.
- `pub(crate) const ROWS: usize = 50; const OPEN_UP_TO: usize = 20;`
- Commands: `draw.list_fold { label?: text, open?: bool }` (open left out flips what is shown), `draw.list_more { label?: text }`. `label` left out or empty is the "No label" group.
- The Draw panel ends with `heading("Drawn (N)")` then one `Fold` per group.

**Rules the tests pin:**
- Open = the person's choice for the key, else `objects.len() <= OPEN_UP_TO`. With exactly one object selected its group is open unless `closed_over` is that object.
- Closing a group removes its entry in `rows`; closing it while it holds the one selected object sets `closed_over` to it; opening clears `closed_over`.
- An open group lists `rows` objects (50 at first) as today's buttons; the one selected object beyond them is one more row; then `Show 50 more` (or `Show N more` when fewer are left).
- `note` is `"N selected"` when the group holds selected objects, else empty. `rgb` is the label's colour, `None` for "No label".

- [ ] **Step 1: write `tests/draw_list.rs`** with these tests, objects brought in with `project_load` as `annotate_validation.rs` does:
  - `the_list_is_grouped_in_the_label_lists_order_with_no_label_last`
  - `a_drawing_of_twenty_starts_open_and_of_twenty_one_closed`
  - `a_group_opens_and_closes_and_the_choice_is_kept`
  - `an_open_group_lists_fifty_then_show_more_adds_fifty_and_closing_resets`
  - `show_more_never_passes_the_groups_count`
  - `one_selected_object_opens_its_group_and_is_listed_beyond_the_rows`
  - `closing_over_the_selected_object_holds_until_another_is_selected`
  - `several_selected_open_nothing_and_the_titles_count_them`
  - `a_label_gone_from_the_list_leaves_its_objects_under_no_label`
  - `a_fold_for_a_label_not_in_the_list_is_refused`
  - `nothing_drawn_shows_no_list`
- [ ] **Step 2:** `scripts/win.sh cargo test -p alidian-core --test draw_list` fails to compile or fails.
- [ ] **Step 3:** implement the widget, `Listing`, the list builder and the two commands; add the specs, the docs rows and the ids to `VIEWS`.
- [ ] **Step 4:** the same command passes; `--test command_docs --test draw_tools --test panel` still pass.
- [ ] **Step 5:** commit.

### Task 2: Validation's "Show more" (engine)

**Files:**
- Modify: `crates/alidian-core/src/annotate/session.rs` (`Labels.findings_shown: BTreeMap<Rule, usize>`, the panel, one arm in `label_command`)
- Modify: `crates/alidian-core/src/command.rs`, `crates/alidian-core/src/command_docs.rs`
- Test: `crates/alidian-core/tests/annotate_validation.rs`

**Interfaces — produces:** `validation.more { rule }` (rule as `validation.rule` takes it), `Effect::View`; `const FINDINGS: usize = 100`.

- [ ] **Step 1:** test `findings_past_a_hundred_are_reached_with_show_more`: 130 car boxes 20 m long; the panel lists 100 and a button `Show 30 more`; pressing it lists 130 and no button. A second test: `validation.more` without a rule is refused.
- [ ] **Step 2:** run, see it fail. **Step 3:** implement. **Step 4:** `--test annotate_validation --test command_docs` pass. **Step 5:** commit.

### Task 3: the page draws a fold

**Files:**
- Modify: `apps/web/src/components/Widgets.tsx` (`Widget` gains `count`, `note`, `open`; one `case "fold"`)
- Test: `apps/web/tests/draw-list.spec.ts` (new)

**Look:** a full-width row 28 px high: a caret that turns when open, a dot in the label's colour (a hollow ring for "No label"), the name, then the note and the count dimmed at the right. `aria-expanded` on the button, `data-testid="fold"` and `data-open` on the section. The rows sit under it, indented, as wrapping chips.

- [ ] **Step 1:** Playwright test: open a project of 60 labelled boxes and 3 lines; the Draw panel shows closed folds with counts; opening "Car" lists 50 and `Show 10 more`; pressing it lists 60; closing hides them; `draw.select` of the last car opens the group with that car pressed.
- [ ] **Step 2:** `scripts/win.sh wasm --dev`, run the test, see it fail on the missing fold. **Step 3:** implement. **Step 4:** the test passes; `npm --prefix apps/web run typecheck` passes.
- [ ] **Step 5:** `scripts/win.sh wasm` (release), commit engine build and page together.

### Task 4: whole-suite check and release

- [ ] `scripts/win.sh cargo test -p alidian-core` passes whole.
- [ ] `draw.spec.ts`, `annotate.spec.ts`, `commands.spec.ts`, `dock.spec.ts` pass.
- [ ] The spec's status line says approved; push to `main`; the Vercel deployment is ready.
