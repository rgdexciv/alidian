# Draw panel: the list of drawn objects, grouped by label — design

Date: 2026-12-18. Status: approved by the owner on 2026-12-18 ("build it"), and built.

## Why

The Draw panel lists the first 200 drawn objects and then says "and 182
more" as plain text. Nothing can be clicked to see the rest, so in a file
with many objects most of them cannot be reached from the list. The owner
found this on the Golden Gate file (382 objects: the first 200 were all
vehicles, so the list looked as if only cars had been drawn). The Validation
panel has the same dead end at 100 findings per rule.

## What the owner chose

Categories with "Show more": the list is grouped by label, each group shows
its count and opens or closes on a click, and a big group shows its first 50
with a "Show 50 more" button. A find box was offered and not chosen.

```
Drawn (382)

> Tower (1)
> Main cable (4)
v Suspender rope (59)
    Suspender W-01   Suspender W-02
    ...              Suspender W-50
    [ Show 9 more ]
> Truck (19)
> Car (215)
```

## Goals

1. Every drawn object can be reached from the Draw panel, however many
   there are.
2. The list shows at a glance what kinds of object are in the drawing and
   how many of each.
3. The panel stays light: it never sends thousands of rows unless the person
   asks for them group by group.
4. Every finding can be reached from the Validation panel.

## Not in this change

- A find box.
- Scrolling the panel to the selected object.
- The History panel's 200 steps and the Frames panel's 200 key frames.
- Keeping which groups are open in the project file or the browser.

## It would be a failure if

- A small drawing (a few lines, no labels) took more clicks than today.
- Clicking an object in the view left it hidden in a closed group.
- Selecting everything in a large drawing made the panel list every object.

## Approaches

1. **A new "fold" widget (chosen).** The engine describes a fold: a title, a
   count, whether it is open, the command that opens or closes it, and its
   rows. The page draws it as a disclosure (a caret, `aria-expanded`). Which
   groups are open and how many rows each shows is held by the engine, like
   the Keys panel's filter text, so the page and agents read the same list.
   Cost: one new widget kind in the engine and one case in the page's
   renderer.
2. **Existing widgets only.** A pressed button as the header, a group under
   it. No page change, but the header looks like any other chip and screen
   readers are not told it opens anything.
3. **Grouping in the page.** The engine sends every object and the page
   folds them. It breaks the rule that the page holds no logic of its own,
   and sends every object each time the panel changes, which is what the cap
   was there to prevent.

The owner speaks about outcomes, so the way of building it is the builder's
call: approach 1.

## How it behaves

**Groups.** One group per label that has objects, in the order of the label
list (the same order as the Labels panel). Objects with no label, or whose
label is no longer in the list, go in a last group, "No label". Inside a
group the objects keep the order they were made in. The heading stays
"Drawn (382)".

**Open and closed.** A click on a group's title opens or closes it, and that
choice is kept for the rest of the session. A group the person has not
touched starts open when the drawing holds 20 objects or fewer, and closed
when it holds more. So a small drawing reads as it does today, with
headings, and a large one opens as a short list of kinds.

**Show more.** An open group lists its first 50 objects. When it has more,
a button under them shows the next 50 ("Show 50 more", or "Show 9 more"
when fewer are left). Closing a group puts it back to 50.

**The selection.** When exactly one object is selected, its group is shown
open whatever was chosen for it, and the object is listed pressed in. If it
lies beyond the rows shown, it is listed as one more row after them, so it
is always in sight without listing everything before it. With several
objects selected nothing is opened; each group's title says how many of its
objects are selected ("Car (215), 3 selected").

**Validation.** Each rule lists its first 100 findings; "and N more" becomes
a button, "Show 100 more", per rule.

## How it is built

- Engine, `panel.rs`: a `Fold` widget (title, count, open, run, items).
- Engine, session: for the Draw list, which labels the person opened or
  closed and how many rows each shows; for Validation, how many findings
  each rule shows. Not saved in the project.
- Engine, commands: `draw.list_fold` (a label, open or closed),
  `draw.list_more` (a label), `validation.more` (a rule). They change only
  what the panels show, like `keys.filter`, and are not listed among the
  commands a person binds keys to.
- Engine, `draw/panels.rs` and `annotate/session.rs`: build the lists as
  above. `LISTED` stays for the History panel.
- Page, `Widgets.tsx`: one case that draws a fold.
- Agents: nothing changes for them. The "draw" topic already lists every
  object; the "panels" topic now shows the folds.

## Tests

- Engine: groups follow the label list's order with the right counts; "No
  label" comes last; the 20-object rule; a fold opens, closes and is
  remembered; "Show more" adds 50 and closing resets it; one selected object
  opens its group and is listed when beyond the rows shown; several selected
  open nothing; Validation's "Show more".
- Page (Playwright): open a group, show more, close it; click an object in
  the view and see it pressed in its group.

## Left to the builder

The fold's exact look (caret, spacing), the wording of the buttons' hover
text, and the names of the session fields.
