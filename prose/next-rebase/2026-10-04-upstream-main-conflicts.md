# Incoming conflicts from upstream `main`

Written 2026-10-04. Fork state: `piri-v26.04` at `14095504`, based on the
v26.04 stable release (merge base with upstream `8ed0da44`, 2026-04-25).
Upstream ref: `origin/main` at `ed22699d` (fetched 2026-10-01), 165 commits
past the merge base.

The fork stays on stable releases. The next stable release will most likely
contain these upstream changes, so expect what follows when moving to it.
Re-check against the actual release tag: later upstream commits can add
conflicts or remove these.

## Conflicts reported by `git merge-tree --write-tree HEAD origin/main`

| File | Where | Cause |
|---|---|---|
| `Cargo.toml` | dependencies | Smithay update upstream (`0dce5f12`). |
| `niri-config/src/lib.rs` | re-export list, tests | Fork's `ColumnInsertionPosition` vs. upstream's `OnXdgActivate`. |
| `src/input/mod.rs` | `on_pointer_button` (×2), `on_tablet_tool_tip`, test module | `do_action` merges cleanly. |
| `src/layout/scrolling.rs` | `active_window_visual_rectangle` | Fork's collapsed-tile size vs. upstream's rectangle built from `window_loc()` + `window_size()` (`0650e7b6`). |
| `src/layout/scrolling.rs` | `window_under` | Fork's collapsed-column hit block vs. upstream's `columns_with_render_positions()` loop (`6a9af890`). |
| `src/layout/scrolling.rs` | `Column::new` | Fork's `collapsed`/`collapsed_strip` fields vs. upstream's `move_x_animation`/`move_y_animation`. |
| `src/tests/mod.rs` | module list | Both sides add test modules. |

All conflicts in `scrolling.rs` come from the collapse feature
(`feat/collapse-column`).

## Breakage that merges cleanly

- **`ScrollingSpace::render`, collapsed column.** The fork's
  `if col.collapsed { let pos = view_off + col_off + col_render_off + col.tiles_origin(); … }`
  auto-merges into upstream's new loop, which no longer defines `view_off`,
  `col_off` or `col_render_off`. It won't compile. Fix: `col_pos + col.tiles_origin()`,
  using the position from `columns_with_render_positions()`.
- **`Column.move_animation`** became `move_x_animation`/`move_y_animation`
  upstream (`782f4590` and the workspace-move series). Any remaining fork use
  of `move_animation` needs renaming.
- **Rendering layers.** Upstream adds a `RenderLayer` parameter to render and
  `update_render_elements`, and skips columns with
  `layer.is_normal() == col.is_moving_between_workspaces()`. Fork drawing code
  inside the column loop (collapsed strips; column labels later) must stay
  inside that filter, so it moves with the column between workspaces.
  (Inferred from the diff, not tested.)

## Other upstream changes to keep in mind

- **MSRV** goes from 1.85 to 1.87 (`0dce5f12`). Update `AGENT.md`.
- **`remove_active_tile()` is removed**, the move-to-workspace actions are
  unified, and `add_column(.., anim)` changes signature (`dc97847d`,
  `d6d80054`, `b537dda4`). Fork code that builds or consumes `RemovedTile`, or
  calls `add_column`, needs re-checking.
- **`ColumnId`** (`361a91a7`): columns gain a stable id, not yet exposed over
  IPC. Useful for column-addressed fork actions.
- **`geometry_corner_radius`** honours `clip_to_geometry` in windowed
  fullscreen (`464d45da`).
- **Additive, low risk:** new window-rule fields (`on_xdg_activate`,
  `pinch_sensitivity`), new niri-ipc actions and cast kinds.

## Effect on work in progress

`prose/plan/2026-10-04-window-and-column-labels-plan.md`:

- **M1/M2 (window labels):** little rebase risk. Upstream does not touch the
  `tile.rs` size helpers, `window_loc()`, the pre-map size sites,
  `Column::extra_size`/`tiles_origin`/`width`/`update_tile_sizes_with_transaction`,
  `resolve_scrolling_width` or `src/window/mapped.rs`.
  `active_window_visual_rectangle()` becomes another user of `window_loc()`,
  and gets the label-aware position for free.
- **M3 (column labels):** will conflict like the collapse feature does. Its
  drawing and hit testing go in the same loops in `render()`/`window_under()`.
  Keep those additions small and grouped next to the collapse blocks, so
  both are re-resolved together. Lone-tile label carrying via `RemovedTile`
  needs re-checking after the move-to-workspace rewrite.
