# Watch mode — plan

Design: `docs/superpowers/specs/2026-12-18-watch-mode-design.md`.
Rule for this project: build each task, test it, commit and push, go on.

1. **Notes and scopes.** The drawing history keeps a journal. A new
   `alidian-core::show` module reads it at the end of each agent scope (call,
   analysis result, recipe step, opening) and drops what the user did.
   Settings `watch` and `follow`; commands `agents.watch`, `agents.follow`,
   `agents.locate`; the panel's toggles; steps keep where they worked.
   Tests: what is noted, who it is noted for, nothing for the user, nothing
   while hidden or off.
2. **Overlay effects and following.** Trace, grow, pulse, ghost and ring
   geometry; real objects hidden while they draw in; effect timing; the
   view follows in a 650 ms glide and pauses when the user takes the view;
   the pointer and its tip. Tests: hidden then shown, follow pans and pauses,
   the backlog never passes 1.5 s, reduced motion.
3. **Point effects and the surface.** The point shader's front (all points
   in a box, painted points, or classes by mask), the painted-point bit, the
   surface rise. Tests: the frame values over time, the bit set only on
   painted points.
4. **An agent's view stays its own.** Looks settle the view and are drawn
   clean; pointer actions after following act on the camera the agent saw.
   Tests: the same click makes the same object with Watch on and off.
5. **The page.** `show_hud`, `show_text`, `show_rev`, `frame_clean` in the
   bindings; `Watch.tsx` draws the pointers and the caption; the Link widget;
   captures drawn clean. Browser test of a whole agent journey.
6. **Docs and close.** `docs/mcp.md`, the rulings document, full Rust and
   browser runs, the engine and the program built, pushed.
