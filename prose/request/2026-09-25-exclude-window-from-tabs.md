# Request: window-rule property to keep a window out of a column's tabs

Status: **request / proposal** (general-purpose; upstreamable). Written against
piri `a2a1dea7`. Carried as a piri fork patch until upstreamed; see
`## piri fork note`.

## Summary

Add a **window-rule property** that keeps a matched window **visible and
stacked** when its column switches to tabbed display. Only the other windows
become tabs.

```kdl
window-rule {
    match app-id="^niro\\.widget\\.label"
    exclude-from-tabs true
}
```

```
normal column          tabbed today            with exclude-from-tabs
+-----------+          +-----------+           +-----------+
| label     |          | ▮ ▯ ▯     | tabs      | label     |  stays
+-----------+          |           |           +-----------+
| editor    |    ->    | label     |           | ▮ ▯       |  tabs: editor, term
+-----------+          | (or any   |           | editor    |
| term      |          |  one tab) |           |           |
+-----------+          +-----------+           +-----------+
```

## Problem / motivation

`niro-widget label` (niro repo, `widget/`) is a fixed-height, one-line text
strip meant to sit stacked in a column as its heading. Tabbing the column makes
the label one of the tabs. It then covers the whole column when active, and is
hidden when any other tab is active. That is the opposite of what a heading is
for.

More generally, some tiles are **furniture**, not content: headings, status
strips, thin separators. They belong to the column's layout but not to the set
of windows you switch between.

### Related: focus-skip

The same windows also shouldn't take focus during normal navigation. Today a
separator column (`niro-widget sep`) is a focus stop: `focus-column-right`
lands on it and the user has to step past it. That is requested separately in
`2026-09-25-skip-window-in-focus-navigation.md`. The broader "widget window"
question behind both is in `prose/idea/2026-09-25-widget-windows.md`.

This request is deliberately **orthogonal** to focus-skip: separate rules,
each useful alone. A label stacked above a tab group usually wants both.
See `## Relation to focus-skip`.

## Why the existing knobs don't fit

- `default-column-display` (`niri-config`, resolved at `src/window/mod.rs:224`)
  picks a column's initial display mode. It says nothing about individual
  tiles.
- Keeping the label out of the column (its own column above? niri has no rows)
  loses the point: it names *this* column.

## How tabbed display works today

All in `src/layout/scrolling.rs` (`Column`):

- **Sizing** (`update_tile_sizes_with_transaction`, `:4549`): in tabbed mode
  (`:4683`) **every tile gets the same height**: that of the one fixed-height
  tile, else the full `max_tile_height`, raised to the largest min height.
- **Positions** (`tile_offsets_iter`, `:5325`): tabbed tiles all share one
  origin (`origin.y` is not advanced, `:5364`). `tiles_origin` (`:5300`) shifts
  that origin by the tab indicator (`content_offset(self.tiles.len(), ..)`).
- **Visibility** (`tiles_in_render_order`, `:5403`): only the active tile is
  visible (`rest_visible = !Tabbed`, `:5413`).
- **Indicator** (`src/layout/tab_indicator.rs`): `update_render_elements`
  (`:158`), `hit` (`:272`) and `extra_size` (`:311`) all take `tab_count`, which
  is the column's full tile count.
- **Switching modes** (`set_column_display`, `:5242`) animates the shift
  between the normal and tabbed origins.
- **Focus** (`focus_up` / `focus_down`, `:1611`, into `Column`) walks
  `active_tile_idx` over all tiles, tabbed or not.

Per-window rules are reachable here as `tile.window().rules()`
(`LayoutElement::rules`, `src/layout/mod.rs:321`; used e.g. at `:3820`).

## Proposed design

### Model

In a tabbed column, split the tiles by the rule into:

- **exempt tiles**: laid out as in a normal column, at their own heights;
- the **tab group**: every other tile, stacked as tabs in the space that is
  left, with the tab indicator attached to the group, not to the column top.

Where exempt tiles go: **before** the group if they come before every tabbed
tile in column order, **after** it otherwise. So a label consumed to the top
stays a header, one at the bottom stays a footer. An exempt tile in the middle
of the order goes to the footer (tabs are one group; no splitting it). In
normal display the rule has no effect.

If *every* tile is exempt (or none is), the column behaves exactly as today.

### Change points

- **Config / resolve**: `exclude_from_tabs: Option<bool>` on `WindowRule`
  (`niri-config/src/window_rule.rs`) and `ResolvedWindowRules`
  (`src/window/mod.rs:34`), with a merge arm, mirroring the other `Option<bool>`
  rules.
- **Sizing** (`:4683`): compute the shared tabbed height over the tab group
  only, from `max_tile_height` minus the exempt tiles' heights and gaps. Exempt
  tiles take the normal-mode path (fixed/auto/preset). Practically they are
  fixed-height (labels lock their height), so "auto" exempt tiles can simply
  get their min height in tabbed mode.
- **Positions** (`tile_offsets_iter`): advance `origin.y` past header tiles,
  place the group (plus indicator offset) once, then advance for footer tiles.
  This moves the indicator offset from `tiles_origin` into the walk.
- **Visibility** (`tiles_in_render_order`): exempt tiles are always visible.
- **Indicator**: pass the group's size (`tab_count` = non-exempt tiles), and map
  indicator indices ↔ tile indices in `hit` and in the active-tab highlight.
- **Mode switch animation** (`set_column_display`): the "only a vertical shift"
  shortcut still holds per tile, but the shift now differs for header, group,
  and footer tiles.
- **Focus**: unchanged by this rule. Moving focus up/down still visits exempt
  tiles; skipping them is focus-skip's job.

### Semantics & edge cases

- **Active tile is exempt** (e.g. the user focused the label): the tab group
  shows its last-active tab. This needs a "last active tab" index alongside
  `active_tile_idx`, or the group shows its first tab. Leaning towards
  remembering it.
- **Fullscreen / maximized column**: follow today's tabbed behaviour for the
  group; exempt tiles are hidden like any non-fullscreen tile.
- **Rule changes at runtime** (title-matched rules): recompute on the next
  `update_tile_sizes`, like any rule-driven size change.

## Relation to focus-skip

The two properties are separate on purpose:

| | `exclude-from-tabs` | `skip-navigation` |
|---|---|---|
| label in a column | yes | yes |
| `sep` column | n/a (own column) | yes |
| status strip you sometimes click | yes | no |

One umbrella property (e.g. `furniture true`) can be sugar for both later.
Designing them separately first keeps each patch small and each rule's meaning
exact.

## Naming

- `exclude-from-tabs true` (recommended): says what it does.
- `tab-exempt true`, `pin-in-tabbed-column true`: alternatives.

## Rejected alternatives

- **Column header slot** (a column property naming one window as its header):
  more rigid (one header, no footer), new IPC/actions to set it, and the
  window-rule form already covers the label case via the app-id.
- **Rendering the label as a column decoration** (like the tab indicator)
  instead of a window: the label would have to be niri-side text, losing
  client rendering and the shared widget code.

## piri fork note

Mostly local to `Column` in `scrolling.rs` plus `tab_indicator.rs` index
mapping; config/resolve is the usual additive pattern. Larger than the
`open-in-focused-column` request (sizing, offsets and animation all change), so
worth prototyping with the header-only case first (exempt tiles only before the
group) and adding footers after.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly). Layout tests
in `src/layout/tests.rs`: tabbed column with an exempt header ⇒ header visible
at its fixed height, tabs fill the rest, indicator count excludes it; every
tile exempt ⇒ same as normal display.
