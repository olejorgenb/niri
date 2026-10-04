# Plan: labels on windows and columns

Status: **draft**, written 2026-10-04 against `fc2db966` (`piri-v26.04`).
Implements `prose/idea/2026-10-04-window-and-column-labels.md`. Line numbers are
anchors and will drift; grep by symbol.

Soft-fork posture as in `2026-06-14-window-picker-plan.md`: prefer additive
changes (new module, new fields, new match arms) over rewrites of upstream
functions. The one unavoidable invasive change is the tile inset model (M1.2).

## Decisions taken for this plan (recommended defaults, open to change)

| Question (from the idea) | Decision for v1 | Why |
|---|---|---|
| Label vs. border | The border wraps window **and** labels: `border(labels(window))`. | The label becomes part of the decorated window; the border keeps its uniform width and shader; focus ring unchanged. |
| Strip thickness | Configured, not measured: `label-height` (text) and `color-only-height` (colour-only). An edge is as thick as its thickest label. | Layout code must know tile insets without rendering text. |
| Fullscreen / maximized | Labels follow the border: shown only in `SizingMode::Normal`. | `effective_border_width()` already has that rule; fullscreen size must equal the output. Configurable later. |
| Floating windows | Same as tiled; no column labels. | Free once labels are tile insets. |
| Column label vs. focus ring | The column label sits **outside** the tiles, like the tab indicator with `place-within-column`. The per-tile focus ring does not enclose it. Deviates from the idea's diagram; agreed with the user. | Focus ring is per tile, not per column. Enclosing the column label would need a column-level focus ring. |
| Lifetime | IPC labels belong to the window (or column) and survive moves and config reloads; rule labels are recomputed with the rules. | As the idea presumes. |
| Text on left/right | Stacked graphemes first (reuse `collapsed_column.rs`), rotated as a later option. | Code exists. |
| Block-out | Ignored: labels are drawn the same for every render target, even where the window is blocked out. | Simplest, chosen by the user: no `should_block_out` check and no extra texture-cache key. Label text is set by the user's own tooling. |
| Overview / picker / screencast | Labels are part of the tile render, so they appear wherever tiles do. | No extra work; the picker shows thumbnails, not tiles. |

## Existing code this builds on

- **Tile insets** (`src/layout/tile.rs`): the border is the only decoration
  inside the tile, and it is symmetric. `tile_size()`,
  `tile_expected_or_current_size()`, `request_tile_size()`,
  `tile_{width,height}_for_window_{width,height}()` and the inverse,
  `min/max_size_nonfullscreen()` all add or remove `border.width() * 2`.
  `window_loc()` **centres** the window in the tile, which only works for
  symmetric insets. Outside `tile.rs`, sizing goes through the helper functions
  (`scrolling.rs`, `floating.rs`; ~20 call sites), plus
  `effective_border_width()` in `layout/mod.rs` (interactive move).
- **Rule → layout path**: `Mapped::recompute_window_rules()` then
  `Layout::update_window()` reaches `Tile::update_window()`/`update_config()`,
  which already re-derives border config and resizes. A label change uses the
  same path.
- **Column decoration precedent**: `TabIndicator` with `place_within_column`:
  `extra_size()` and `content_offset()` are folded into column width/height and
  tile origins (`scrolling.rs`, grep `extra_size(`).
- **Text rendering**: `src/layout/collapsed_column.rs` (`CollapsedStrip`):
  Pango/Cairo into a cached `TextureBuffer`, horizontal ellipsised or vertical
  stacked graphemes, keyed by text/size/scale/focus.
- **Window title access** for the generic layout: `LayoutElement::title()`
  (`src/layout/mod.rs`).
- **IPC window snapshot**: `make_ipc_window()` in `src/ipc/server.rs`; change
  detection emits `WindowOpenedOrChanged`.
- **Collapse**: `Column::collapsed`, `TileData::collapsed`, rendered via
  `CollapsedStrip` in `ScrollingSpace::render()`.

## Data model

```rust
// niri-ipc
pub enum LabelSide { Top, Bottom, Left, Right }
pub struct Label {
    pub key: String,
    pub side: LabelSide,
    pub color: [u8; 4],          // RGBA, like PickWindows' colour strip
    pub text: Option<String>,
    pub priority: i32,           // order along the edge; ties broken by key
}
// Window gains: pub labels: Vec<Label>            (effective, after precedence)
//               pub column_labels: Vec<Label>      (empty for floating)
```

- `Mapped` stores IPC-set labels: `BTreeMap<String, Label>`.
- `ResolvedWindowRules` gains `labels: Vec<Label>` from rules.
- Effective window labels: rule labels, overridden by IPC labels with the same
  key. Exposed to the layout as `LayoutElement::labels() -> Vec<Label>` (or a
  cached slice), default empty so test elements need nothing.
- `Column` stores `labels: BTreeMap<String, Label>` (IPC only in v1).

## Geometry design

Worked out by reading every consumer of tile and window dimensions at
`fc2db966`. The aim: labels enter the layout through a small number of
choke points, so most size code stays untouched.

### Two families of inset consumers

1. **Live tiles**: everything that goes through `Tile`. The border inset
   appears only inside `tile.rs`: `tile_size()`,
   `tile_expected_or_current_size()`, `request_tile_size()`, the four
   `tile_*_for_window_*`/`window_*_for_tile_*` helpers,
   `min/max_size_nonfullscreen()`, and the two `tile_size_from` computations in
   `Tile::update_window()`. All ~20 callers in `scrolling.rs` and
   `floating.rs` use the helpers and never assume the inset is symmetric:
   widths use one helper and heights another.
2. **Config + rules, without a tile**: places that rebuild the border from
   `options.layout.border.merged_with(&rules.border)` and subtract
   `width * 2`:
   - `ScrollingSpace::new_window_toplevel_bounds()`, `new_window_size()`
     (first configure, before mapping);
   - `FloatingSpace::new_window_toplevel_bounds()`, `new_window_size()`;
   - `Workspace::resolve_scrolling_width()` (fixed width of a new column from
     the window size);
   - `ScrollingSpace::refresh()` and `FloatingSpace::refresh()`:
     `compute_toplevel_bounds()` for **mapped** windows. A tile exists here, but
     the code still uses config.

   Before mapping, only **rule** labels can exist: IPC needs a window id. So
   these sites need "insets from options + rules", and the `refresh()` ones can
   use the tile's insets instead.

### One function, two entry points

```rust
// src/layout/label.rs (new)
pub struct Insets { pub top: f64, pub right: f64, pub bottom: f64, pub left: f64 }
impl Insets {
    fn horizontal(&self) -> f64;   // left + right
    fn vertical(&self) -> f64;     // top + bottom
}

/// Border on all sides plus one label strip per edge that has labels.
/// Thicknesses rounded to physical pixels (`round_logical_in_physical_max1`).
pub fn normal_insets(options: &Options, border: &niri_config::Border,
                     labels: &[ResolvedLabel], scale: f64) -> Insets;
```

- **Normal vs. effective**, mirroring `border.width()` vs.
  `effective_border_width()`:
  - `Tile::normal_insets()`: insets as if in `SizingMode::Normal`. This is used
    where code says "can't use `effective_border_width()` because we might be
    fullscreen": `request_tile_size()`, `min/max_size_nonfullscreen()`, the
    four conversion helpers, and the `prev_sizing_mode.is_normal()` branches
    in `update_window()`.
  - `Tile::effective_insets()`: zero unless the sizing mode is normal. Used by
    `tile_size()` and `tile_expected_or_current_size()`.
- **Cached in `Tile`**, recomputed in `update_config()` and `update_window()`
  (the two places the border config is already re-derived).
  `Tile::verify_invariants()` asserts that the cache equals a fresh
  computation. Labels on `Mapped` only change through paths that end in
  `Layout::update_window()`, so the cache can't go stale.
- **Pre-map sites** call `normal_insets(options, &border, &rules.labels, scale)`
  and replace `border.width * 2.` with `horizontal()`/`vertical()`. These sites
  currently use the **unrounded** config border width while tiles round it.
  Labels should follow the tile (rounded), so this is a small, deliberate fix.
- The `refresh()` bound sites use `tile.normal_insets()`.

### Window position inside the tile

`window_loc()` currently centres: `(tile - window) / 2`. With asymmetric
insets, use

```
loc = (animated_tile - animated_window) / 2
    + ((left - right) / 2, (top - bottom) / 2) * (1 - expanded_progress)
```

- Steady normal state: tile = window + insets, so loc = (left, top).
- Fullscreen/maximized: insets are zero, giving pure centring (unchanged).
- During the (un)fullscreen animation, the asymmetry term fades with
  `expanded_progress`, as the border does visually.
- Rounded to physical pixels as before.

Every other consumer of the window's place in the tile goes through
`window_loc()`/`buf_loc()`, so no other changes are needed: pointer input
(`HitType::Input { win_pos }`), popup placement (`render_popups`), the three
`popup_target_rect()`s, interactive-move grab offset (`layout/mod.rs`, grep
`pointer_offset_within_window`), and IPC `window_offset_in_tile`.

### Decorations that come for free

- **Border**: `update_render_elements()` already derives the border's inner
  size from the tile size (`animated_tile_size - 2 * border`), not from the
  window. With labels inside the border, the border wraps window and labels
  with no change.
- **Focus ring, shadow, fullscreen backdrop, open animation, close snapshot,
  tab indicator (`TabInfo`)** all use `animated_tile_size()`. Labels are
  included.
- **Hit testing**: `is_in_activation_region()` is the tile rectangle, so label
  areas return `HitType::Activate`.
- **Resize animation**: `tile_size_from` is computed from the snapshot window
  size plus the *current* `normal_insets()`. Insets change at the moment a
  label is set, before the client's commit, so the "from" tile size equals what
  was on screen. Window and tile interpolate together.

### What happens when a label is added (tiled)

`set-window-label` → `Mapped` labels change → `Layout::update_window()` →
`ScrollingSpace::update_window()` → `Column::update_window()` →
`Tile::update_window()` recomputes insets → `TileData::update()` →
`Column::update_tile_sizes(false)` asks for a smaller window → the client
commits → resize.

Between the action and the client's commit, the tile is larger by the strip
thickness. Tiles below move down, then back. A border-width rule change does
the same today.

**Rejected alternative:** defer the new insets until the client acknowledges
the matching configure (as `sizing_mode` does). That breaks with unresponsive
clients (the label would never appear), with floating windows (no configure),
and with colour/text-only edits. Revisit only if the jump is noticeable in
practice.

Fixed heights: `WindowHeight::Fixed` is a **window** height, so a fixed-height
window (for example, sized to 30 terminal lines) keeps its content height. Its
tile grows, and auto-height siblings shrink. Column widths are **tile**
widths, so a left/right label narrows the window.

### Floating

`FloatingSpace::update_window()` does not resize: the window keeps its size and
the tile grows outward. **Decision:** keep the window's content in place by
moving `logical_pos` by the change in `window_loc()` when insets change.
Otherwise a shell hook that toggles a top label would make the window jump up
and down. This also applies to border-width rule changes, a minor change from
upstream behaviour.

### Strip thickness

- An edge's thickness is 0 with no labels; `label-height` if any label on it
  has text; otherwise `color-only-height`. Rounded with
  `round_logical_in_physical_max1`.
- So turning a colour-only label into a text label can resize the window, if
  no other label on that edge has text. Changing colour, or text to other
  text, never does.
- Corners: `top`/`bottom` strips span the full inner width. `left`/`right`
  strips fill the space between them.
- Config changes to `label-height`/`color-only-height` join the "border
  changed → `update_sizes`" check in `Column::update_config()`.

### Column labels (M3)

`Column::extra_size()` is the column's single "space for column decorations"
hook. It currently returns the tab indicator's space in tabbed mode. Column
labels add to it, so these update automatically:

- `resolve_column_width()`, `resolve_preset_width/height()`, the
  expand-to-available-width and consume/expel width computations (grep
  `extra_size().w`), the max tile height in `update_tile_sizes`, and toplevel
  bounds in `refresh()`;
- `tiles_origin()` adds the column label's `content_offset`, for normal sizing
  only, next to the tab indicator's. Tile offsets, rendering, hit testing and
  `tab_indicator_area()` all start from `tiles_origin()`, and the tab indicator
  lands between the column label and the tiles.

Places that need a manual change:

- `update_tile_sizes_with_transaction()`: in **non-tabbed** mode,
  `height_left = working_size.h - gaps_left` does not subtract `extra_size.h`
  (it never had to). Subtract the column-label part.
- `Column::width()` adds the tab indicator's width directly. Add the column
  label's width.
- The insert hint (grep `Adjust for place-within-column tab indicator`).
- `Column::verify_invariants()` already includes `extra_size()` in its height
  check.
- A collapsed column has no column-label space: `width()` already returns
  `COLLAPSED_WIDTH`. `extra_size()` must return zero when `collapsed`, or the
  strip shifts down.
- Fullscreen/maximized: `tiles_origin()` returns early and `width()` checks
  `is_normal()`, so labels are hidden, consistent with window labels.

Lifetime: columns move between workspaces and monitors as whole `Column`
values (`remove_active_column()`/`add_column()`), so their labels move with
them. **Gap:** an interactive move drags a *tile*. Dragging out the only tile
of a labelled column destroys the column and its labels. Fix: carry the column
labels in `RemovedTile` when the tile was alone, and reapply them when it
lands as a new column.

### Rendering, as it affects cost

- **Colours** use `SolidColorRenderElement` per segment, which is cheap to
  resize every frame.
- **Text** uses one cached texture per label at its natural width, keyed by
  (text, thickness, scale, active). It is cropped to its segment rather than
  re-rendered, so a resize animation does not re-render Pango every frame.
  (`CollapsedStrip` keys on size, which would re-render each frame.) No
  ellipsis in v1.
- **Melding** happens at render time: sort by (priority, key), give text
  labels their measured width and colour-only labels a fixed block, then share
  out the rest. Nothing in layout depends on it.
- **Order**: elements pushed first are drawn on top, and the window is pushed
  before the border. Push the strips after the window and before the border.
  Extend each strip under the window by the window's corner radius on its
  inner edge, so the window's rounded corners show label colour instead of a
  gap. Caveat: translucent windows show that overlap.
- **Visibility**: draw while `expanded_progress < 1`, like
  `visual_border_width()`.

## Milestones

### M1: window labels via IPC, top and bottom

1. **IPC/config types and actions.** `niri-ipc`: `LabelSide`, `Label`,
   `Action::SetWindowLabel { id, key, side, color, text, priority }`,
   `Action::UnsetWindowLabel { id, key }`; `id: Option<u64>` with focused-window
   fallback like `SetWindowWidth`. Colour as a string on the CLI, parsed with
   `csscolorparser` in the compositor (already a `niri-config` dependency).
   `niri-config/src/binds.rs` mirror and `From` arm. `Window.labels`.
2. **Inset refactor with no behaviour change** (own commit). Introduce
   `Insets`, `normal_insets()` and the cached `Tile` insets with labels always
   empty. Route the tile helpers, `window_loc()` and the config+rules sites
   through it (see "Geometry design"). The whole existing test suite,
   including the proptest layout ops, must pass unchanged: this commit is the
   upstream-merge risk, kept separate from feature code.
3. **State and plumbing.** `Mapped` stores IPC labels and the effective list;
   `LayoutElement::labels()`. Dispatch in `src/input/mod.rs` resolves the id,
   mutates, calls `layout.update_window()`, queues redraw. Floating anchoring
   of the window content.
4. **Rendering.** `src/layout/label.rs`: strips per edge, render-time melding,
   solid-colour segments plus cached natural-width text textures (Pango code
   shared with `collapsed_column.rs`). Pushed between window and border.
   Inactive transform on the colours; text keeps contrast.
5. **Input.** Label area is inside `tile_size()` and outside the client input
   region, so `Tile::hit()` already returns `HitType::Activate`. Verify.
6. **IPC output.** `make_ipc_window()` fills `labels`; changes emit
   `WindowOpenedOrChanged`. `niri msg windows` prints them.
7. **Layout tests** (`src/layout/tests.rs`): `Op::SetWindowLabel`/`UnsetWindowLabel`
   for proptest (the test window's `labels()` gets a setter); explicit tests
   that a top label shrinks an auto-height window by the strip thickness and
   keeps the tile size; that a fixed-height window keeps its window height;
   that colour/text changes send no configure; that fullscreen ignores labels
   and that unfullscreening restores them; that min/max sizes include the
   strip; that `window_loc()` is `(left, top)`; that a floating window's
   content does not move; that the first configure of a window with a rule
   label already accounts for it (M2).

### M2: rules and vertical edges

1. `niri-config/src/window_rule.rs`: repeated `label "key" { side; color; text; priority; }`
   children; merged into `ResolvedWindowRules.labels` (later rules override
   earlier ones by key). Title-matched rules give the title fallback with text.
2. Layout-wide config section `labels { label-height; color-only-height; font;
   inactive-dim; vertical-text "stacked"|"rotated"; }` in `niri-config/src/layout.rs`.
3. `left`/`right` edges: stacked (existing code), then rotated (Cairo rotate).
4. Wiki: `Configuration:-Window-Rules.md`, `IPC.md`.

### M3: column labels

1. Actions `SetColumnLabel`/`UnsetColumnLabel` (id = any window in the column).
2. `Column::labels`, folded into `Column::extra_size()` and `tiles_origin()`
   plus the manual sites listed under "Column labels (M3)" in the geometry
   design.
3. Rendering in `ScrollingSpace::render()` next to the tab indicator, hit test
   in `window_under()` returning the column's active window with
   `HitType::Activate`.
4. Labels move with the column (they live on it); moving a window out of a
   multi-window column leaves them; carry them in `RemovedTile` for a lone
   tile. `Window.column_labels` in IPC.

### M4: tabbed columns

1. In tabbed display, render each tile's labels for the chosen side as one
   melded strip, one segment per tab; suppress `TabIndicator` for that column
   (config switch `labels { replace-tab-indicator; }`).
2. Segment hit test switches tab (reuse the `is_tab_indicator` hit path).
3. Open question resolved here: per tab segment, show all of that window's
   labels melded, or the first one.

### M5: integration

1. Collapsed strip and collapsed row (`CollapsedStrip`) use the window's (or
   column's) first label colour as background.
2. kitty watcher (`on_set_user_var` → `niri msg action set-window-label`) in
   `scripts/` or the niro repo. Window mapping by focus correlation as
   described in the idea; not a niri change.

## Risks

- **Inset rewrite vs. upstream merges**: `tile.rs` sizing helpers are touched
  by upstream occasionally. Keep the change inside the helpers so call sites
  stay unchanged.
- **Corner radius**: the border shader rounds the window's corners; with a top
  strip the rounded shape should apply to strip+window, not the window alone.
  Check `geometry_corner_radius()` users and the clip shader.
- **Resize races**: adding a label while a resize is in flight. The existing
  expected/current size distinction should cover it; add a test with an
  outstanding configure (`src/tests/window_opening.rs` fixtures).
- **Damage**: cache textures per strip and only rebuild on text/colour/size/
  scale/focus change, as `CollapsedStrip` does.

## Open after this plan

- Click on a label beyond tab switching (drag like a title bar?).
- Column labels from rules (columns have no rules; derive from a window?).
- Whether IPC exposes the strip geometry (`WindowLayout`).
