# Request: window-rule property to open a new window into the focused column

Status: **request / proposal** (general-purpose; upstreamable). Written against
piri `2952fd02`. Carried as a piri fork patch until upstreamed — see
`## piri fork note`.

## Summary

Add a **window-rule property** that makes a matched window open as a new tile
**inside the currently focused column** instead of as a new column next to it.

```kdl
window-rule {
    match app-id="^niro\\.widget\\.label"
    open-in-focused-column true
}
```

Today every non-floating window opens as its own column (`Auto`, or right of
its parent via `NextTo`). Putting a window into an existing column is only
possible after it is mapped, via `consume-or-expel-window-left` or similar.

## Problem / motivation

Some windows are only useful *inside* a column:

- **Column headings / labels.** `niro-widget label` (niro repo, `widget/`) is a
  one-line, fixed-height text strip meant to sit stacked in a column above or
  below the windows it names.
- **Companion windows.** A small log tail, a `watch` terminal, a scratch
  notes window you want stacked under the editor you spawned it from.

The current workaround (niro `widget/src/niri.rs`, marked `ADHOC`) is to let the
window open as a new column, then find its own niri window id by pid in
`niri msg --json windows` and run `niri msg action consume-or-expel-window-left
--id <id>`. That:

- **visibly jumps**: open animation as a column, then a move animation into the
  neighbour;
- **races**: the IPC lookup can run before niri has mapped the window (the
  widget polls), and if focus moves in between, "the column to its left" is no
  longer the column that was focused at launch;
- **needs client cooperation**: every such program has to carry niri-specific
  IPC code. A keybind `spawn` followed by a consume action has the same race,
  from the config side.

niri decides placement once, at map time, from resolved window rules. That is
the right place for this decision too.

## Why the existing knobs don't fit

The only "where to open" rules are `open-on-output`, `open-on-workspace`,
`open-maximized`, `open-maximized-to-edges`, `open-fullscreen`,
`open-floating`, `open-focused` (`niri-config/src/window_rule.rs:24`–`:36`).
None pick a column. `default-column-width` / `default-window-height` size the
new window; they don't place it.

## Proposed design

### Where placement is decided

1. **Initial configure** — `src/handlers/xdg_shell.rs:1115`–`:1164`: resolves
   `is_floating` (`compute_open_floating`) and the target workspace, then
   `ws.configure_new_window(..)` (`src/layout/workspace.rs:854`) picks the
   first size from `default-column-width` / `default-window-height`.
2. **Map** — `src/handlers/compositor.rs:204`: builds the `AddWindowTarget`
   (`NextTo(parent)` / `Workspace(id)` / `Output` / `Auto`) and calls
   `layout.add_window(..)`.
3. **Workspace** — `Workspace::add_tile` (`src/layout/workspace.rs:604`)
   dispatches on `WorkspaceAddWindowTarget` (`:185`: `Auto`, `NewColumnAt`,
   `NextTo`), ending in `ScrollingSpace::add_tile` (new column).

The building block already exists: `ScrollingSpace::add_tile_to_column`
(`src/layout/scrolling.rs:890`) inserts a tile into an existing column. It is
what consume/expel, interactive move and `move-window-to-*` use. It handles
tabbed columns and a wider-than-column tile.

### Change

- **Config**: `niri-config/src/window_rule.rs` — mirror `open_focused`:
  ```rust
  #[knuffel(child, unwrap(argument))]
  pub open_in_focused_column: Option<bool>,
  ```
- **Resolve**: `src/window/mod.rs` — field on `ResolvedWindowRules` (`:34`) and
  a merge arm beside `open_focused` (`:256`).
- **Layout target**: add `WorkspaceAddWindowTarget::IntoActiveColumn`. In
  `Workspace::add_tile`: if the scrolling space has columns, call
  `self.scrolling.add_tile_to_column(active_column_idx, None, tile, activate)`
  (bottom of the column); otherwise fall back to `Auto`.
- **Plumbing**: get the flag from `compositor.rs:204` down to the workspace.
  `Layout::add_window` already takes seven arguments, so either extend
  `AddWindowTarget` (a column hint that composes with `Workspace` / `Output` /
  `Auto`, the way `MonitorAddWindowTarget::Workspace` already carries
  `column_idx`, `src/layout/monitor.rs:493`) or pass one more flag. Prefer the
  target, since it is placement data.
- **Initial configure** (nice to have): when the rule is set and the target
  workspace has an active column, configure with **that column's width**
  instead of `default-column-width`, so the first buffer is already the right
  width. Without this the window gets one extra configure after mapping. That
  is correct, just not as smooth.

### Semantics & edge cases

- **"Focused column"** = the active column of the workspace the window maps on
  (so it composes with `open-on-workspace` / `open-on-output`), resolved **at
  map time**, not at initial configure.
- **Empty workspace** (no columns) → behave as today (new column).
- **Opens floating** (`open-floating true`, or the automatic fixed-size/dialog
  heuristic) → the rule does nothing; floating placement is unchanged. Users who
  want a fixed-height window tiled add `open-floating false`, as today.
- **Has a parent** (dialog) → `NextTo(parent)` keeps precedence. Open question:
  should the rule instead mean "into the parent's column"? Leaning no for v1.
- **Focus** follows the existing `activate` logic (`open-focused` etc.). When
  the window is activated, it becomes the column's active tile.
- **Fullscreen / maximized-to-edges** openings: into the column like any other
  tile; the layout already handles a fullscreen tile in a multi-tile column.

## Naming / extensions

- `open-in-focused-column true` (recommended): reads like the other `open-*`
  booleans.
- Position within the column is the obvious follow-up. Bottom matches
  consume-left and is the v1 default. A heading wants the top, a companion wants
  "below the focused tile". Could become `open-in-focused-column "top"` /
  `"bottom"` / `"below-focused"` later without breaking the boolean form, or a
  separate `open-in-column-position`. Out of scope for v1.

## Rejected alternatives

- **Client-side IPC consume after map** (the current niro workaround): visible
  jump, races, niri-specific code in every client. See motivation.
- **One-shot IPC "next window goes into column X"**: stateful and still racy
  (which window is "next"?). A rule matches the actual window.

## Superseded design: see dynamic window rules

`prose/idea/2026-10-16-dynamic-window-rules.md` generalizes this request: the
rule here becomes `open-column "focused"` (with the fork's
`column-insertion-position` for top or bottom),
and runtime modes become window rules set over IPC. The rest of this document
remains the motivation and the code map.

## Related: runtime "open floating" mode

Branch `feat/open-floating-toggle` (`66fc7b8c`, not merged) is the same kind of
change: a `toggle-open-floating` action that makes every new window open
floating until toggled off. It is a `Niri` flag OR-ed into each
`compute_open_floating` call site, the same decision point as step 1 and 2
above.

Vanilla niri can already do that without fork code. Put
`include optional=true "float-all.kdl"` last in the config, with a match-less
`window-rule { open-floating true; }` in that file, and rename the file to
toggle it. Since 26.04, a missing optional include is still watched, so the
config reloads when the file appears. The same trick would give a runtime
"open in focused column" mode for free once this rule exists. Unlike the
rejected one-shot IPC, it is a mode, so there is no "which window is next"
race.

## piri fork note

Additive: one config field, one resolved field + merge arm, one
`WorkspaceAddWindowTarget` variant and its `add_tile` arm, plus the target
plumbing from `compositor.rs`. The initial-configure width tweak is separable.
Once this lands, drop the `ADHOC` column join in niro `widget/src/niri.rs`
(`join_left_column`) and have the label rely on this rule instead.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly). Layout tests in
`src/layout/tests.rs` can cover: rule set + non-empty workspace ⇒ tile appended
to the active column; empty workspace ⇒ new column; floating ⇒ unaffected.
