# Idea: animation for a new window opening as a tab

Status: **idea, parked** (draft). Written 2026-11-15, against `bdcdc358`
(`piri-v26.04`). The user tried it and found the current look not worth fixing
right away. Only the tabbed case is in scope; a window stacked into a normal
column keeps the regular open animation.

## Problem

With `open-column "focused"` (dynamic window rules), a new window can join the
focused column. When that column is tabbed (e.g. the `rt` shell launcher runs
`set-column-display tabbed` first), the window becomes a new, active tab. It
animates in the same way as a window opening in a new column, which looks
wrong for what is really a tab switch.

## Current behaviour (from the code)

Everything starts on the frame the window maps (`add_window`, then
`start_open_animation_for_window`, `src/handlers/compositor.rs`):

```
old active tab  : alpha 1 ──────────────▶ 0     (window-movement spring, ~200 ms)
new tab         : scale 0.5 ▶ 1, alpha 0 ▶ 1    (window-open, 150 ms ease-out-expo)
                  same position, on top of the old tab; the focus ring zooms with it
tab indicator   : 1 tab ▶ 2 tabs appears instantly (hide-when-single-tab)
view / columns  : no movement (the column is already focused)
```

- The fade-out of the old tab comes from `ScrollingSpace::add_tile_to_column`
  (tabbed branch). It is drawn although it is no longer the active tab,
  because tiles with an alpha animation running are rendered anyway
  (`ScrollingSpace::render`).
- The zoom comes from `Tile::start_open_animation` (`OpenAnimation`,
  `src/layout/opening_window.rs`), which renders the whole tile, focus ring
  included, offscreen and scales it from the centre.
- Result: a small, half-transparent window grows out of the middle of the old
  one while the old one fades out; the wallpaper shows through briefly.

A manual tab switch (`focus-window-down` in a tabbed column) has no zoom, only
the alpha crossfade. That is the natural model for this case.

## Options

1. **Skip the open animation when the window joins a tabbed column** as its
   active tab, keeping the crossfade that `add_tile_to_column` already
   starts. The new tab would need a fade-in to match the old tab's fade-out.
   Not configurable.
2. **Make it configurable**, so it can also be turned off:
   - a new animation entry, e.g. `animations { window-open-as-tab { … } }`,
     taking `off`, a curve or spring, and maybe a `custom-shader` like
     `window-open`; or
   - a window-rule property choosing the open animation (more general, and
     could also serve `rt`-style one-shot rules).
3. **Turn it off only**: one flag (an animation entry with only `off`).

Option 1 is the smallest. Option 2 with a dedicated animation entry follows
how niri configures other animations.

## Rebase surface (rough)

The decision point is `Column::start_open_animation` in
`src/layout/scrolling.rs`, an upstream function in the fork's worst-ranked
file. Keep the fork's touch to one call there, with the logic in a fork
module (e.g. next to `src/layout/scrolling/open_column.rs`). A new animation
entry adds a field to `niri-config/src/animations.rs`: low cost.

## Related

- **Initial size.** The first configure of a joining window is sized as if
  for a new column (`default-column-width`), so it is resized right after it
  maps when the focused column has another width. That shows as a resize
  crossfade on top of the open animation. Tracked in
  `prose/plan/2026-10-16-dynamic-window-rules-plan.md` ("Not in M3"); worth
  doing regardless of this idea.
