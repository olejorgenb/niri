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

## Milestones

### M1: window labels via IPC, top and bottom

1. **IPC/config types and actions.** `niri-ipc`: `LabelSide`, `Label`,
   `Action::SetWindowLabel { id, key, side, color, text, priority }`,
   `Action::UnsetWindowLabel { id, key }`; `id: Option<u64>` with focused-window
   fallback like `SetWindowWidth`. Colour as a string on the CLI, parsed with
   `csscolorparser` in the compositor (already a `niri-config` dependency).
   `niri-config/src/binds.rs` mirror and `From` arm. `Window.labels`.
2. **Tile inset model** (the invasive step). Add a private
   `Insets { top, right, bottom, left }` and `Tile::decoration_insets()` =
   border on all sides + label strip per side (only in normal sizing mode).
   Rewrite the size helpers to use it; `window_loc()` offsets by
   `(left, top)` and centres only the leftover (fullscreen case). Keep
   `effective_border_width()` for its caller. Border render size becomes
   tile size minus border, not window size.
   Audit `Tile::update_window()`'s fullscreen-transition border adjustments
   (the `prev_sizing_mode.is_normal() && !self.border.is_off()` blocks) and the
   resize animation's `tile_size_from`.
3. **State and plumbing.** `Mapped::set_label/unset_label`; dispatch in
   `src/input/mod.rs` resolves the id, mutates, calls
   `layout.update_window()`, queues redraw. `Tile` caches the effective label
   list and recomputes insets on `update_window()`; an inset change requests a
   new size (animated through the existing resize animation); a colour/text
   change only redraws.
4. **Rendering.** New `src/layout/label.rs`: one `LabelStrip` per edge per
   tile, owning the meld algorithm (sort by priority/key; text segments take
   their measured text width, colour-only segments a fixed block, remainder
   shared out) and a texture cache (reuse/extract the Pango code from
   `collapsed_column.rs` into a shared helper). Draw inside the border, in
   `Tile::render_inner()`, clipped to the tile's rounded shape. Inactive
   transform: config `inactive-dim`/`inactive-desaturate` applied in Cairo;
   cache key includes `is_active`.
5. **Input.** Label area is inside `tile_size()` and outside the client input
   region, so `Tile::hit()` already returns `HitType::Activate`. Verify.
6. **IPC output.** `make_ipc_window()` fills `labels`; changes emit
   `WindowOpenedOrChanged`. `niri msg windows` prints them.
7. **Layout tests** (`src/layout/tests.rs`): `Op::SetWindowLabel`/`UnsetWindowLabel`
   for proptest; explicit tests that a label shrinks the window by the strip
   height and keeps the tile size; that colour/text changes send no configure;
   that fullscreen ignores labels; that min/max sizes include the strip.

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
2. `Column::labels`; a `ColumnLabels` decoration that contributes
   `extra_size()`/`content_offset()` like the in-column tab indicator, combined
   with it where both apply (grep every `tab_indicator.extra_size(` call site).
3. Rendering in `ScrollingSpace::render()` next to the tab indicator, hit test
   in `window_under()` returning the column's active window with
   `HitType::Activate`.
4. Labels move with the column (they live on it); moving a window out of the
   column leaves them. `Window.column_labels` in IPC.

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
