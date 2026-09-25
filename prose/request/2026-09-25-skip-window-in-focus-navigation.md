# Request: window-rule property to skip a window in focus navigation

Status: **request / proposal** (general-purpose; upstreamable). Written against
piri `518aae62`. Carried as a piri fork patch until upstreamed; see
`## piri fork note`. Companion to
`2026-09-25-exclude-window-from-tabs.md`; the broader question behind both is
in `prose/idea/2026-09-25-widget-windows.md`.

## Summary

Add a **window-rule property** that makes directional/relative focus actions
**step over** matched windows, as if they weren't focus stops:

```kdl
window-rule {
    match app-id="^niro\\.widget\\.(sep|label|bg)"
    skip-navigation true
}
```

The window still works when targeted **explicitly**: a click, `focus-window
--id`, xdg-activation, the window picker.

## Problem / motivation

niro puts non-content windows into the scrolling strip:

- `niro-widget sep`: thin separator columns between groups of windows;
- `niro-widget label`: a heading stacked inside a column;
- `niro-widget bg --split`: the side pads of `niro zen`.

Each of them is a focus stop. `focus-column-right` from the last window of one
group lands on the separator, and the user presses it again to "move past it".
In a column with a label, `focus-window-up` from the top window lands on the
label. Closing the window next to a separator can leave the separator focused.
The zen plan (niro `prose/plan/2026-06-20-niro-zen.md:54`) already names this
as the missing piece: "a focus-skip window rule so pads can't be Tab'd into".

Nobody wants keyboard focus on these windows: they have no input handling. The
extra stop is pure friction, and the more of them there are, the worse it gets.

## Why the existing knobs don't fit

- `open-focused false` (`niri-config/src/window_rule.rs:36`) only covers the
  moment of opening.
- Floating the widgets removes them from the strip, which is the whole point of
  a separator.
- Layer-shell (what bars like waybar/dms use) lives outside the scrolling
  layout: it can't sit between two columns or inside one.

## How focus moves today

In `src/layout/scrolling.rs`:

- **Columns**: `focus_left` / `focus_right` (`:1566`, `:1574`) step
  `active_column_idx` by one; `focus_column_first/last` (`:1583`, `:1587`) jump
  to the ends; `focus_column(index)` (`:1595`) is by index.
- **Tiles in a column**: `Column::focus_up/down/top/bottom` (`:4865`–`:4877`)
  step `active_tile_idx`; `focus_window_in_column(index)` (`:1603`) is by index.
  The `*_or_left/right` and `*_or_workspace_*` combinations (`:1627`–`:1660`)
  are built on these and fall through when the step reports `false`.
- **After removal**: `remove_tile_by_idx` / column removal (`:1052`,
  `:1215`–`:1240`) activates the neighbour (or the previous column, via
  `activate_prev_column_on_removal`).
- **MRU**: `focus-window-previous` (`src/input/mod.rs:906`) picks the window
  with the latest focus timestamp.
- **Pointer**: `handle_focus_follows_mouse` (`src/niri.rs:6260`) and clicks.

## Proposed design

### Config / resolve

`skip_navigation: Option<bool>` on `WindowRule` and `ResolvedWindowRules`
(`src/window/mod.rs:34`) with a merge arm, like the other `Option<bool>`
rules. Read in the layout via `tile.window().rules()`
(`LayoutElement::rules`, `src/layout/mod.rs:321`).

A **column** is skipped when *all* its tiles are skipped (a `sep` column). A
column with a label plus real windows is a normal stop; inside it, the label
tile is skipped.

### Behaviour

| Action | With skipped windows |
|---|---|
| `focus-column-left/right` | nearest non-skipped column in that direction; none ⇒ return `false` as at the edge today (so `*-or-monitor` / `*-or-workspace` fall through) |
| `focus-column-first/last` | first/last non-skipped column |
| `focus-window-up/down`, `focus-window-top/bottom` | nearest/first/last non-skipped tile; none ⇒ `false` (so `focus-window-or-workspace-*` falls through) |
| `focus-column <N>`, `focus-window-in-column <N>` | **unchanged**: explicit index |
| active column/tile removed | prefer the nearest non-skipped neighbour in the direction niri would pick today; if only skipped ones remain, pick as today |
| `focus-window-previous` (MRU) | ignore skipped windows as candidates |
| click, `focus-window --id`, activation, window picker | **unchanged**: explicit target |
| focus-follows-mouse | skip: hovering a separator on the way to a window shouldn't move focus to it (open question, see below) |

Moving **windows/columns** (`move-column-*`, `consume-or-expel-*`) is **not**
affected: moving a window past a separator is how you regroup. Skipping there
would make separators impossible to cross.

### Edge cases

- **Everything skipped** (a workspace with only a separator): directional
  actions do nothing; the separator stays focused if it was.
- **A skipped window is focused** (clicked, or just opened with
  `open-focused true`): navigating away works normally; you just can't navigate
  back onto it.
- **View scrolling**: `focus-column-right` over a separator scrolls straight to
  the target column; the separator scrolls into view with it, as today.

## Open questions

- **Focus-follows-mouse**: skipping it is what the widgets want. Is a rule named
  "navigation" the right place for pointer behaviour, or should it be a
  separate `skip-focus-follows-mouse`? Leaning towards including it: nobody
  wants these windows focused by accident.
- **Should skipped windows accept focus at all?** A stronger `focusable false`
  would also refuse clicks. The widgets would be fine with that, but a clicked
  status strip might not be. Keep this rule about navigation only.

## Naming

- `skip-navigation true` (recommended): short, and says which focus changes it
  affects.
- Alternatives: `focus-skip true`, `skip-in-focus-navigation true`. X11's
  `_NET_WM_STATE_SKIP_TASKBAR` / `SKIP_PAGER` are the prior art for "exists but
  isn't a stop".

## Relation to other requests

- `2026-09-25-exclude-window-from-tabs.md`: orthogonal. A label usually wants
  both, a `sep` column only this one.
- `2026-09-25-open-window-into-focused-column.md`: how a label gets into its
  column in the first place.
- All three are pieces of a possible "widget window" concept; see
  `prose/idea/2026-09-25-widget-windows.md`.

## piri fork note

Additive config/resolve; the behaviour change is a handful of index searches in
`scrolling.rs` (column/tile steps, first/last, the removal refocus) plus one
`filter` in the MRU action. Small, testable, upstreamable on its own.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly). Layout tests
in `src/layout/tests.rs`: `[A][sep][B]` with focus on A ⇒ `focus-column-right`
lands on B; `[A][sep]` ⇒ `focus-column-right` returns false; closing A in
`[A][sep][B]` focuses B; `focus-column 2` still focuses the separator.
