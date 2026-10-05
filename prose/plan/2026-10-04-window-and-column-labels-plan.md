# Plan: labels on windows and columns

Status: **M1–M5 done** on `feat/labels` (2026-10-05). The kitty watcher goes in niro.
Written 2026-10-04 against `758168e8` (`piri-v26.04`). The user reviewed and
agreed to every decision and trade-off below on 2026-10-04. Implements
`prose/idea/2026-10-04-window-and-column-labels.md`; read that first for the
user-facing concept.

## Context for a fresh session

- **piri** is the user's soft fork of niri (scrollable-tiling Wayland
  compositor, Rust, built on Smithay). Branch `piri-v26.04` is regularly
  re-merged with upstream, so **prefer additive changes**: new modules, new
  fields, new match arms. The one deliberately invasive change is the inset
  refactor (step 1.1), which gets its own commit.
- Repo conventions: `AGENT.md` (architecture, "Implementing a New Action"
  checklist, build/test commands). MSRV 1.85. `cargo fmt` needs nightly.
- **Workflow:** create branch `feat/labels` from `piri-v26.04`. Commit as you
  go, in logical chunks (the steps below are the intended commits). The user
  pushes; don't offer to. When finished, the user merges with `--no-ff` into
  `piri-v26.04`, as was done for `feat/collapse-column`.
- **Line numbers here are anchors at `758168e8` and will drift.** Grep by the
  named symbol.
- The most recent related feature is column/window collapse
  (`src/layout/collapsed_column.rs`,
  `prose/idea/2026-09-28-minimize-to-title-strip.md`). It is a good model for
  how this fork adds layout presentation state, IPC actions and tests.

Commands:

```sh
cargo build
cargo clippy --all --all-targets
cargo test --all --exclude niri-visual-tests -- --nocapture
cargo test --all --exclude niri-visual-tests -- <test_name> --nocapture
RUN_SLOW_TESTS=1 PROPTEST_CASES=20000 cargo test --all --exclude niri-visual-tests --release layout
cargo build --package niri-visual-tests
cargo +nightly fmt --all
```

## Agreed decisions

| Question | Decision |
|---|---|
| Label vs. border | The border wraps window **and** labels: `border(labels(window))`. |
| Strip thickness | From config, not measured: `text-height` for an edge with any text label, otherwise `color-only-height`. |
| Fullscreen / maximized | Labels shown only in `SizingMode::Normal`, like the border. |
| Floating windows | Window labels as tiled. No column labels. The window's content stays in place when labels change; the tile grows outward. |
| Column label vs. focus ring | Column labels sit **outside** the tiles, like the tab indicator with `place-within-column`. The per-tile focus ring does not enclose them. This deviates from the idea's diagram, deliberately. |
| Lifetime | IPC labels belong to the window (or column), and survive moves and config reloads. Rule labels are recomputed with the rules. |
| Precedence | An IPC label overrides a rule label with the same key. Unsetting the IPC label makes the rule label visible again. |
| Text on left/right | Stacked graphemes (reuse `collapsed_column.rs`). Rotated text is a later option. |
| Block-out / screencasts | Ignored: labels draw the same for every render target. (Chosen as the simplest.) |
| Overview / screenshots | Labels are part of the tile, so they appear wherever the tile does. |
| Adding a label to a tiled window | The tile grows at once. The window is asked to shrink, and the column settles when the client commits. This matches today's border-width rule changes. (Rejected: deferring until the client acks, which would never show labels on an unresponsive client.) |
| Fixed-height windows | `WindowHeight::Fixed` is a *window* height, so it stays. The tile grows and auto-height siblings shrink. Column widths are tile widths, so left/right labels narrow the window. |
| Text rendering cost | Colours are solid-colour elements. Text is one cached texture per label at its natural width, cropped to its segment. No Pango re-render during resize animations. No ellipsis in v1. |
| Lone tile dragged out of a labelled column | Carry the column labels along in `RemovedTile` and reapply them to the new column. |

## Interfaces

### niri-ipc (`niri-ipc/src/lib.rs`)

```rust
/// Edge of a window or column that a label is drawn along.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub enum LabelSide { #[default] Top, Bottom, Left, Right }

/// A compositor-drawn identity marker on a window or column.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Label {
    pub key: String,
    pub side: LabelSide,
    /// RGBA bytes, like `PickWindowDecoration::color`.
    pub color: [u8; 4],
    pub text: Option<String>,
    /// Order along the edge, ascending; ties broken by key.
    pub priority: i32,
}

// Window: effective labels after precedence; #[serde(default)] for compatibility.
pub labels: Vec<Label>,
// Window (M3): labels of the containing column; empty for floating windows.
pub column_labels: Vec<Label>,
```

Actions (IPC-only; `#[knuffel(skip)]` mirrors in config, like
`SetWindowUrgent`):

```rust
/// Set or replace a label on a window.
SetWindowLabel {
    #[cfg_attr(feature = "clap", arg(long))] id: Option<u64>,   // None = focused
    #[cfg_attr(feature = "clap", arg(long))] key: String,
    #[cfg_attr(feature = "clap", arg(long, value_enum, default_value_t))] side: LabelSide,
    /// CSS colour, as in the config (e.g. "red", "#ff000080").
    #[cfg_attr(feature = "clap", arg(long))] color: String,
    #[cfg_attr(feature = "clap", arg(long, default_value_t = 0, allow_hyphen_values = true))] priority: i32,
    #[cfg_attr(feature = "clap", arg())] text: Option<String>,
},
UnsetWindowLabel {
    #[cfg_attr(feature = "clap", arg(long))] id: Option<u64>,
    #[cfg_attr(feature = "clap", arg(long))] key: String,
},
// M3: SetColumnLabel / UnsetColumnLabel, same fields; id = any window in the column.
```

CLI:

```
niri msg action set-window-label --id 42 --key ssh --side top --color red prod
niri msg action unset-window-label --id 42 --key ssh
```

`validate_action()` (`src/ipc/server.rs`) rejects a colour that
`niri_config::Color::from_str` cannot parse. So the conversion in
`From<niri_ipc::Action>` can parse and unwrap without failing.

### niri-config

- `niri-config/src/appearance.rs` (or a new `label.rs`, re-exported):
  `LabelSide` (`knuffel::DecodeScalar`, `From` to and from
  `niri_ipc::LabelSide`) and
  `Label { key: String, side: LabelSide, color: Color, text: Option<String>, priority: i32 }`.
  `Label` is the **runtime** type the compositor uses everywhere. The IPC
  `Label` is only the wire format.
- Window rules (`window_rule.rs`), M2:

  ```kdl
  window-rule {
      match app-id="kitty" title="^prod"
      label "env" { side "top"; color "#c03030"; text "PROD"; priority 0; }
  }
  ```

  `#[knuffel(children(name = "label"))] pub labels: Vec<Label>` (key as the
  node argument; `side` defaults to top, `priority` to 0).
- Layout section (`layout.rs`), in M1, following the
  `TabIndicator`/`TabIndicatorPart` pattern (`Layout` + `LayoutPart` merge):

  ```kdl
  layout {
      labels {
          text-height 20
          color-only-height 4
          font "sans 11"
          inactive-dim 0.25          // 0..1, darken towards black
          inactive-desaturate 0.4    // 0..1
          // M2: vertical-text "stacked"   // or "rotated"
          // M4: replace-tab-indicator
      }
  }
  ```

- `binds.rs`: `#[knuffel(skip)] SetWindowLabel { id: Option<u64>, label: Label }`,
  `#[knuffel(skip)] UnsetWindowLabel { id: Option<u64>, key: String }`, plus
  `From` arms.

### Compositor

- `ResolvedWindowRules.labels: Vec<Label>` (M2). When resolving, later
  matching rules replace earlier ones with the same key.
- `Mapped` (`src/window/mapped.rs`): `ipc_labels: BTreeMap<String, Label>` and
  `labels: Vec<Label>` (effective: rule labels overridden by IPC labels,
  sorted by `(side, priority, key)`). Recompute the effective list in
  `set_ipc_label()`, `unset_ipc_label()` and `recompute_window_rules()`.
  `recompute_window_rules()` must report `true` when labels changed.
- `LayoutElement::labels(&self) -> &[Label] { &[] }`, a default method in
  `src/layout/mod.rs`. `Mapped` overrides it. The layout test window
  (`TestWindow` in `src/layout/tests.rs`) gets a `RefCell<Vec<Label>>`
  setter.
- New module `src/layout/label.rs`: `Insets`, `normal_insets()`, strip layout
  and melding, `LabelStrips` render state and cache.

## Geometry design

From reading every consumer of tile and window dimensions. Labels enter
the layout through a few choke points, so most size code stays untouched.

### Two families of inset consumers

1. **Live tiles**: everything that goes through `Tile`. The border inset
   appears only inside `tile.rs`: `tile_size()`,
   `tile_expected_or_current_size()`, `request_tile_size()`, the four
   `tile_*_for_window_*`/`window_*_for_tile_*` helpers,
   `min/max_size_nonfullscreen()`, and the two `tile_size_from` computations in
   `Tile::update_window()`. All ~20 callers in `scrolling.rs` and
   `floating.rs` use the helpers and never assume symmetry: widths use one
   helper and heights another.
2. **Config + rules, without a tile**: sites that rebuild the border from
   `options.layout.border.merged_with(&rules.border)` and use `width * 2`:
   - `ScrollingSpace::new_window_toplevel_bounds()`, `new_window_size()`
     (first configure, before mapping);
   - `FloatingSpace::new_window_toplevel_bounds()`, `new_window_size()`;
   - `Workspace::resolve_scrolling_width()` (fixed column width from the
     window size);
   - `ScrollingSpace::refresh()` and `FloatingSpace::refresh()`:
     `compute_toplevel_bounds()` for **mapped** windows. A tile exists there,
     but the code still uses config.

   Before mapping, only **rule** labels can exist, because IPC needs a window
   id. So these sites use "insets from options + rules", and the `refresh()`
   ones switch to the tile's insets.

### One function, two entry points

```rust
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Insets { pub top: f64, pub right: f64, pub bottom: f64, pub left: f64 }
impl Insets {
    pub fn horizontal(&self) -> f64 { self.left + self.right }
    pub fn vertical(&self) -> f64 { self.top + self.bottom }
}

/// Border on all sides plus one label strip per edge that has labels.
/// Strip thickness is rounded with `round_logical_in_physical_max1(scale, _)`;
/// the border width passed in is already rounded the same way.
pub fn normal_insets(labels_config: &niri_config::Labels, border: &niri_config::Border,
                     labels: &[Label], scale: f64) -> Insets;
```

- **Normal vs. effective**, mirroring `border.width()` vs.
  `effective_border_width()`:
  - `Tile::normal_insets()`: as if `SizingMode::Normal`. Used where the code
    says it "can't go through `effective_border_width()` because we might be
    fullscreen": `request_tile_size()`, `min/max_size_nonfullscreen()`, the
    four conversion helpers, and the `prev_sizing_mode.is_normal()` branches
    in `update_window()`.
  - `Tile::effective_insets()`: zero unless the sizing mode is normal. Used by
    `tile_size()` and `tile_expected_or_current_size()`.
  - Keep `effective_border_width()`. Its one external caller (insert-hint
    corner radius in `layout/mod.rs`) is about corner radius, not size.
- **Cached in `Tile`** (`insets: Insets`), recomputed in `update_config()` and
  `update_window()`, right after the border config is re-derived. Recompute
  in `Tile::new()` too. `Tile::verify_invariants()` asserts that the cache
  equals a fresh computation.
- In `min_size_nonfullscreen()`, keep the `max(1.)` clamp before adding insets
  whenever the insets are non-zero (today: whenever the border is on).
- **Pre-map sites** call `normal_insets(.., &rules.labels /* M1: &[] */, scale)`
  and replace `border.width * 2.` with `horizontal()`/`vertical()`. Today
  these use the *unrounded* config border width while tiles round it. Using
  the rounded value is a small, deliberate fix: it only differs at fractional
  scales.
- The `refresh()` bound sites use `tile.normal_insets()`.

### Window position inside the tile

`window_loc()` currently centres: `(tile - window) / 2`. Replace it with

```
loc = (animated_tile - animated_window) / 2
    + ((left - right) / 2, (top - bottom) / 2) * (1 - expanded_progress)
```

using `normal_insets()` for left/right/top/bottom, then round to physical
pixels as now.

- Steady normal state: tile = window + insets, so loc = (left, top).
- Fullscreen/maximized: pure centring, as before.
- During (un)fullscreen animations, the asymmetry fades with
  `expanded_progress`.

Every other consumer of the window's place in the tile goes through
`window_loc()`/`buf_loc()`, so none of them change: pointer input
(`HitType::Input { win_pos }`), popups (`render_popups`), the three
`popup_target_rect()`s, the interactive-move grab offset (`layout/mod.rs`,
grep `pointer_offset_within_window`), and IPC `window_offset_in_tile`.

### Decorations that come for free

- **Border**: `update_render_elements()` sizes the border from the tile
  (`animated_tile_size - 2 * border`), not the window, so it wraps window and
  labels unchanged.
- **Focus ring, shadow, fullscreen backdrop, open animation, close snapshot,
  `TabInfo`** all use `animated_tile_size()`.
- **Hit testing**: `is_in_activation_region()` is the tile rectangle, so
  labels return `HitType::Activate`.
- **Resize animation**: `tile_size_from` = snapshot window size + *current*
  `normal_insets()`. Insets change when the label is set, before the client
  commits, so the "from" size equals what was on screen.

### What happens when a label is set (tiled)

`Mapped` labels change → `Layout::update_window(&window, None)` →
`ScrollingSpace::update_window()` → `Column::update_window()` →
`Tile::update_window()` recomputes insets → `TileData::update()` →
`Column::update_tile_sizes(false)` requests the new window size → the client
commits → resize. Neighbouring columns move through the existing
`offset != 0.` logic in `ScrollingSpace::update_window()`.

### Floating

`FloatingSpace::update_window()` never resizes, so the tile grows outward. To
keep the content still, compare `window_loc()` before and after
`tile.update_window()` and move `data.logical_pos` by the difference (next to
the existing resize-edge adjustment). This also applies to border-width rule
changes, a minor and acceptable change from upstream behaviour.

### Strip thickness and shape

- An edge's thickness is 0 with no labels, `text-height` if any label on it
  has text, and `color-only-height` otherwise.
- So giving a colour-only label text can resize the window, if no other label
  on that edge has text. Changing colour, or one text to another, never does.
- `top`/`bottom` strips span the full inner width (inside the border).
  `left`/`right` strips fill the space between them.
- In `Column::update_config()`, a change to `layout.labels` heights joins the
  "border changed → `update_sizes = true`" check.

### Column labels (M3)

`Column::extra_size()` is the column's "space for column decorations" hook
(currently the tab indicator, in tabbed mode). Column labels add to it, so these
follow automatically: `resolve_column_width()`, `resolve_preset_*()`, the
width computations at `extra_size().w` call sites, `max_tile_height` in
`update_tile_sizes_with_transaction()`, the `refresh()` bounds, and
`Column::verify_invariants()`.

`tiles_origin()` adds the column-label content offset, for normal sizing only,
before the tab indicator's. Tile offsets, rendering, hit testing and
`tab_indicator_area()` all start from it, and the tab indicator lands between
the column label and the tiles.

Manual changes:

- `update_tile_sizes_with_transaction()`: non-tabbed `height_left =
  working_size.h - gaps_left` never subtracted `extra_size.h` (tab extra only
  applies when tabbed). Subtract the column-label height.
- `Column::width()` adds the tab indicator width directly; add the
  column-label width (normal sizing only).
- Insert hint: grep `Adjust for place-within-column tab indicator`.
- `extra_size()` returns zero while `collapsed`. `width()` already returns
  `COLLAPSED_WIDTH`, and otherwise the collapsed strip would shift down.
- Fullscreen/maximized: `tiles_origin()` returns early and `width()` checks
  `is_normal()`, so the labels are hidden.
- `new_window_toplevel_bounds()`/`new_window_size()` concern new columns, which
  have no labels, so they don't change.
- Lifetime: columns move between workspaces and monitors as whole values
  (`remove_active_column()`/`add_column()`), so their labels go with them. A
  lone tile dragged out (`RemovedTile`) carries them. Grep `RemovedTile {` for
  construction and destructuring sites.

### Rendering

- Strips are drawn in `Tile::render_inner()`. Elements pushed first draw on top,
  and the window is pushed before the border, so push the strips after the
  window and before the border.
- Inner edge: extend each strip under the window by the window's corner radius
  (`geometry_corner_radius()`), so rounded window corners show label colour,
  not a gap. Translucent windows will show that overlap; accepted.
- Draw while `expanded_progress < 1`, like `visual_border_width()`.
- Segments are computed at render time from `animated_tile_size()`. Sort by
  `(priority, key)`. Text labels take their measured text width plus padding,
  colour-only labels a fixed block (`color-only-height * 4`). The remainder is
  shared out equally. If even the minimums don't fit, shrink proportionally.
- Colours use `SolidColorRenderElement` (existing `TileRenderElement::SolidColor`).
  Text uses `TextureBuffer` via Pango/Cairo, as in `collapsed_column.rs`. Move
  its shared bits (font setup, grapheme filtering) into a helper both use.
  Add a `TileRenderElement` variant for the text
  (`PrimaryGpuTextureRenderElement`). Get the `GlesRenderer` with
  `ctx.as_gles()`, as the resize path does.
- Text colour: black or white by the label colour's luminance.
- Active state: store `is_active` from `Tile::update_render_elements()`. For
  inactive windows, transform colours with `inactive-desaturate`, then
  `inactive-dim`. The text cache key is `(text, thickness, scale, is_active)`.
- Cached state lives on the tile (`LabelStrips`, `RefCell` caches like
  `CollapsedStrip`).

## Implementation steps

Each numbered step is one commit, unless it says otherwise. Run clippy and the
test suite before each commit.

### M1: window labels via IPC — done

**As built** (2026-10-05, commits `bdc3f541`..`60c38957` on `feat/labels`),
deviations from the steps below:

- `normal_insets(config, border_width, labels, scale)` takes the border
  width already rounded, with 0 meaning off, instead of `&Border`.
  `label::border_width()` does that for the pre-map sites, and
  `strip_insets()` gives the strips alone (used for rendering).
- `min/max_size_nonfullscreen()` and `request_tile_size()` keep their
  1 px clamps when the border is on *or* the insets are non-zero
  (`Tile::has_normal_decorations()`), so a border that is on with zero width
  behaves exactly as before.
- Floating anchoring compares the tile's left/top **normal insets** before
  and after `tile.update_window()` (normal sizing mode only), not
  `window_loc()`. That is the same in steady state but doesn't pick up
  resize-animation state.
- A label with empty text counts as colour-only.
- The IPC→config `From` conversion uses `Color::from_str(..).unwrap_or_default()`
  rather than `unwrap()`, so a conversion that skipped `validate_action()`
  cannot panic.
- `Mapped::recompute_window_rules()` doesn't touch labels yet: there are no
  rule labels until M2. The effective list is
  `label::effective_labels(&[], &ipc_labels)`.
- `Column::update_config()` relayouts on a change of `text-height` or
  `color-only-height` only, not of font or colours.
- Layout tests: `TestWindow` became `TestWindow(Rc<Inner>, Vec<Label>)`,
  because `labels()` returns a slice; labels change on the layout's copy
  through `with_windows_mut()`, like the compositor. The proptest ops also
  take a key (`0..=2`), and `arbitrary_layout_part()` randomises the two
  strip heights.
- Rendering: each segment is a persistent `SolidColorBuffer` or (for a
  segment with a rounded outer corner) a `BorderRenderElement` updated in
  place, so unchanged strips cause no damage. The outer corners of the end
  segments follow the window's corner radius, otherwise the strip's square
  corners poke over the border's rounded inner corners (the plan didn't
  cover this). Text is a transparent texture over the segment colour,
  centred in its segment, and cropped from the right when it doesn't fit.
  The cache key is `(text, font, thickness, scale, dark_text)` rather than
  `is_active`. Without a size in `font`, the text is 0.6 × the strip height.
- Rendering was checked by rendering a headless EGL frame to PNG (scratch
  test, not committed): melded top labels, colour-only bottom label,
  inactive dimming, and seamless rounded corners at border width 4 and
  radius 12. The visual test case also has a rounded window.
- `niri msg windows` prints `    <key>: <side>, #rrggbbaa[, priority N][, "text"]`
  under `  Labels:`.
- The action docs went into a new "Window Labels" section of `IPC.md`, since
  IPC.md has no action list.


**1.1 Inset refactor, no behaviour change.**
`src/layout/label.rs` with `Insets` and `normal_insets()` (labels argument
always empty for now, and no config section yet: pass a thickness of 0).
Cached `Tile::insets`, `normal_insets()`/`effective_insets()`. Rewrite the
`tile.rs` size helpers, the two `tile_size_from` computations and
`window_loc()`. Route the config+rules sites and the `refresh()` bound sites.
*Done when:* the full test suite (including
`RUN_SLOW_TESTS=1 ... --release layout`) passes, and no snapshot changes.
The fractional-scale rounding fix might change a snapshot; if so, explain
it in the commit message.

**1.2 Types, config section, IPC actions.**
niri-ipc `LabelSide`, `Label`, `Window.labels` (filled with `vec![]` for now),
`SetWindowLabel`/`UnsetWindowLabel`. niri-config `LabelSide`, `Label`, the
`labels {}` layout section with defaults, `binds.rs` mirrors and `From` arms.
`validate_action()` colour check. Update `niri-config` parse tests or
snapshots that enumerate the layout config.
*Done when:* `niri msg action set-window-label --help` shows the interface,
and the config tests pass.

**1.3 State and layout plumbing.**
`Mapped` IPC labels plus effective list; `LayoutElement::labels()`.
`normal_insets()` now uses labels and the config. `do_action` arms in
`src/input/mod.rs`: resolve the id (or the focused window), find the `Mapped`
through `self.niri.layout.with_windows_mut()` (this also covers a window
mid-interactive-move, unlike `SetWindowUrgent`'s `workspaces_mut()` lookup),
mutate it, then `self.niri.layout.update_window(&window, None)` and
`queue_redraw_all()`. Floating content anchoring.
Layout tests in a new `src/layout/tests/labels.rs`:
- a top label on an auto-height tiled window: same tile size, window height
  minus thickness, `window_loc() == (border, border + thickness)`;
- a fixed-height window keeps its window height, and its tile grows;
- colour or text edits on an edge that already has text send no new size;
- colour-only → text changes the size by `text-height - color-only-height`;
- fullscreen: tile is the view size, labels give no inset. Unfullscreen
  restores them;
- min/max size includes the strip;
- floating: `window_loc` + tile position is unchanged when a top label is added;
- label + border at fractional scale (1.25): the tile size invariant holds.
Add `Op::SetWindowLabel { id, side, text: bool }` and `Op::UnsetWindowLabel`
to the proptest `Op` enum in `src/layout/tests.rs`.

**1.4 Rendering.**
Strip rendering as specified above, top and bottom only (left/right ignored at
render time; insets already handle all four). Add a visual case modelled on
the collapse one (commit `82cdb251`: `niri-visual-tests/src/cases/layout.rs`,
`main.rs`, `test_window.rs`; the test window needs a labels setter): one
window with two melded top labels, one colour-only bottom label, and a border.

**1.5 IPC output.**
`make_ipc_window()` fills `labels`. The change detection in
`src/ipc/server.rs` compares fields explicitly (grep
`ipc_win.title != role.title`), so add `|| ipc_win.labels != labels`.
`niri msg windows` prints the labels (`src/ipc/client.rs`, near
`window_offset_in_tile`). Integration test in `src/tests/` (fixture-based,
see `collapsed_column.rs`): set a label over the action path and check the
configure size the client receives.

**1.6 Docs.** `docs/wiki/IPC.md` (the actions),
`docs/wiki/Configuration:-Layout.md` (the `labels {}` section). Mark M1 done in this plan, with a short "As built"
note on any deviation.

### Lessons from M1 (read before M2/M3)

**Where the M2/M3 hooks are.** The M1 code leaves explicit `&[]`
placeholders and `unreachable!()` arms where M2 plugs in:

- Rule labels: `Mapped::recompute_labels()` calls
  `label::effective_labels(&[], &self.ipc_labels)`; pass the rule labels and
  call it from `recompute_window_rules()` too (and make that return `true`
  when labels changed). `new_window_insets()` in `scrolling.rs` and
  `floating.rs` pass `&[]` to `normal_insets()`; pass `&rules.labels`.
  `Workspace::resolve_scrolling_width()` already uses `window.labels()`.
  The layout `TestWindow::replace_labels()` also calls
  `effective_labels(&[], ..)`.
- Left/right drawing: `LabelStrips::render()` loops over `[Top, Bottom]`
  only, and `layout_segments()` has `unreachable!()` arms for `Left`/`Right`.
  Vertical strips must fit *between* the top and bottom strips (y from
  `border + strips.top` to `h - border - strips.bottom`), so only round a
  vertical strip's outer corner when there is no horizontal strip at that
  corner; likewise a horizontal strip's corner radius is right as is (it
  owns the corner). Extend vertical strips under the window by the
  left/right corner radii, as `layout_segments()` does for top/bottom
  (`strip_y` is the offset of the visible part within the extended rect;
  vertical strips need the x equivalent). Segment lengths along a vertical
  strip use the *strip* height, not `tile_size.h`.
- **Visible M1 artefact that 2.2 must fix.** Horizontal strips span the full
  inner width *and* extend under the window by the corner radius. With a
  left/right label (space reserved, not drawn in M1) and a rounded window,
  that extension shows in the side gutter: the top strip's colour runs
  `radius` px below the strip, the bottom one starts `radius` px above it,
  so the window looks like it cuts into the strips (seen in the nested
  test: foot, radius 10, left label). Fix by drawing vertical strips *on
  top of* that zone (push them before the horizontal strips; they start at
  `border + strips.top`, which is inside the extension), or by limiting the
  extension to the window's x-span `[insets.left, w - insets.right]`
  (needs the extension as a separate square element per segment, while the
  rounded outer corners stay on an element tall enough for the radius).
  Check with a rounded window that has labels on three edges.
- `strip_insets()` gives each edge's thickness and is what rendering uses;
  `normal_insets()` = border + strips.
- M3 column labels can reuse `LabelStrips` and `StripsParams`: nothing in
  them is tile-specific except the names (`tile_size` is just the rect the
  strips are drawn inside, `border_width` the inset from it).

**Rendering mechanics.**

- `Tile::render_inner()` pushes the strips right after the window and before
  the fullscreen backdrop and border (first pushed = on top). Text elements
  are pushed before their segment's colour element.
- Each segment keeps a persistent `SolidColorBuffer` and
  `BorderRenderElement` (`update()` is a no-op when params are equal), so
  idle frames don't damage. `render()` runs several times per frame
  (snapshots, offscreen for open/alpha animations); that's fine because all
  passes use the same params, and the text cache drops entries unused in the
  last pass.
- `has_border_shader` false (no shader) falls back to square
  `SolidColorRenderElement`s.

**Known visual limitation (accepted for now).** Clients that draw their own
title bar with rounded corners (alacritty, GTK) but have no
`geometry-corner-radius` rule show the border-background colour (not the
label colour) in their transparent corners just inside the strip, because
the strip only extends under the window by the *known* radius. Upstream has
the same artefact with borders. If it bothers in practice: extend the strip
by a fixed minimum under the window, but only when
`draw-border-with-background` is in effect (then the area is already painted
behind the window, so translucent windows don't get worse).

**Floating.** A full-height floating window that gains a bottom label grows
past the output edge (the tile grows outward, nothing re-clamps). Observed in
the nested test, acceptable.

**Testing techniques that worked.**

- *Headless pixel check, no display needed.* Software EGL works in the
  sandbox. A throwaway test in `src/tests/` (registered in `mod.rs`, removed
  before committing): `Fixture::with_config(Config::parse_mem(kdl))`,
  `f.niri_state().backend.headless().add_renderer()`, add an output, create
  windows (for an opaque client, attach
  `window.spbm.create_u32_rgba_buffer(r, g, b, a, &window.qh, ())` instead
  of `attach_new_buffer()`, which is transparent), set labels with
  `f.niri_state().do_action(Action::SetWindowLabel { .. }, false)`, ack the
  configures, `niri_complete_animations()`, then inside
  `state.backend.with_primary_renderer(|r| ..)`: `niri.update_render_elements(Some(&output))`,
  `niri.render_to_vec(ctx, &output, false)` and
  `render_helpers::render_to_vec(..., Fourcc::Abgr8888, elements.iter().rev())`,
  then `utils::write_png_rgba8()`. Put `hotkey-overlay { skip-at-startup; }`
  in the config or the overlay covers everything. Zoom crops with
  `magick in.png -crop WxH+X+Y +repage -scale 800% out.png` (no PIL).
- *Nested session.* The user starts
  `./target/debug/niri -c <kdl>` (`target` is a symlink to the build dir);
  find its socket as the second `$XDG_RUNTIME_DIR/niri.wayland-*.sock` and
  drive it with `NIRI_SOCKET=... ./target/debug/niri msg ...`. The sandbox
  blocks the socket (`Operation not permitted`), so those commands need the
  sandbox disabled. `niri msg action screenshot-screen --path <abs path>`
  writes a PNG you can read; `niri msg --json windows` gives
  `tile_pos_in_workspace_view` + `window_offset_in_tile` for position checks.
  `move-floating-window -x 0` sets x to 0 (absolute); use `-x +0`/omit.
- *Clients:* foot snaps its size to whole cells, so its window size rarely
  equals the configure size; use alacritty when checking exact inset
  arithmetic. foot with `geometry-corner-radius` is good for corner checks.
- Fixture tests: only `ack_last_and_commit()` when a new configure arrived,
  otherwise the client acks a stale serial (`wrong configure serial`).
- Layout tests: `TestWindow` is `TestWindow(Rc<Inner>, Vec<Label>)`; change
  labels through `layout.with_windows_mut()` then
  `layout.update_window(&id, None)`. Proptest `Op`s are derived, so new ops
  (e.g. `SetColumnLabel`) join the random runs automatically; give them small
  key ranges. `RUN_SLOW_TESTS=1 PROPTEST_CASES=20000 ... --release layout`
  takes about 25 s.

**Small gotchas.** `src/ipc/server.rs` needs `use crate::layout::LayoutElement as _;`
to call `labels()` on `Mapped`. Config parse snapshot: the `parse` test in
`niri-config/src/lib.rs` has an inline snapshot of the whole layout; extend
both the KDL input and the snapshot by hand. `docs/wiki` KDL blocks are
parse-tested (`cargo test -p niri-config --test wiki-parses`).

### M2: rules and vertical edges — done

**As built** (2026-10-05, commit `bfdae20d` and the two after it, on `feat/labels`),
deviations from the steps below and things M3 should know:

- `niri_config::Label` derives `knuffel::Decode` directly (key as the node
  argument, `color` a required child), so the rule type and the runtime
  type stay one type.
- `Mapped::recompute_labels()` runs in `Mapped::new()` and whenever
  `recompute_window_rules()` sees changed rules. That function already
  returns `true` for any rules change, and `ResolvedWindowRules` includes
  the labels, so no extra flag was needed.
- The "first configure accounts for rule labels" test went into
  `src/tests/labels.rs` (`rule_labels_follow_title`), not
  `window_opening.rs`, to keep the fork's tests additive. It also covers IPC
  override and unset, and a title change dropping the rule label. Note that
  the configure *bounds* follow the tile's current insets (the `refresh()`
  sites), so they change with IPC labels too.
- **Corner clipping changed.** Instead of giving the end segments their own
  corner radius, every segment that overlaps a rounded corner of the area
  inside the border (`touches_rounded_corner()`) uses a
  `BorderRenderElement` whose `geometry` is that whole inner rect, offset
  relative to the element, with the window's corner radius. The shader
  allows geometry outside the element, so a left strip that starts below a
  top strip thinner than the radius still follows the border's inner arc
  exactly. Other segments stay `SolidColorBuffer`s.
- **Gutter artefact fix:** vertical strips are pushed before (drawn on top
  of) the horizontal ones. Consequence: the transparent wedge of a rounded
  window corner where a top and a left strip meet shows the *left* strip's
  colour. Accepted; making the horizontal strip own the wedge would need a
  second element per vertical segment.
- `SegmentLayout` is now `{ strip, rect }`: the visible strip (text goes
  there) and the element rect (strip extended under the window). M3 can
  reuse `layout_segments()` as is.
- Text orientations: `Horizontal`, `Stacked`, `RotatedLeft` (reads bottom
  to top, letter tops facing left), `RotatedRight` (top to bottom, tops
  facing right): tops face out of the window on both sides. Text that
  doesn't fit is cropped at the end of the reading direction, which for
  `RotatedLeft` is the top of its texture. Stacked rows use a uniform
  pitch (line height of the whole text), at most 500 graphemes; spaces
  give empty rows.
- `vertical-text` doesn't affect sizes, so `Column::update_config()`
  ignores it; the next frame re-renders the text.
- Checked with the headless PNG scratch test (now with all four edges, a
  rounded window and both `vertical-text` modes) and unit tests on
  `layout_segments()`/`touches_rounded_corner()`. Then checked in a nested
  session, see below.

**Lessons from M2 (nested session, 2026-10-05).** Everything behaved; no
bugs found. Checked: labels on all four edges of a rounded foot window,
live switch to `vertical-text "rotated"` by editing the config, rule labels
appearing and disappearing with the title, stacking with an unlabelled
window, `set-window-height` (window height fixed, tile grows), tabbed
display (switching, adding a label to the active tab, untabbing),
fullscreen and `maximize-window-to-edges` (labels hidden, restored after),
`maximize-column` (labels stay), floating (content stays still when a top
label is added), floating ▶ tiled, `move-column-left`.

- **User expectation for M4:** in tabbed mode the user expected the labels
  of *all* tabs, including hidden ones, to be visible. Today only the active
  tab's own labels show. This is exactly M4; the "all labels or first
  only" question is still open and goes to the user before starting M4.
- *Driving the nested session:*
  - The config passed with `-c` is live-reloaded, so editing
    `scratchpad/nested.kdl` is the quickest way to test config options and
    window rules.
  - `foot -T <title>` is overwritten by the shell prompt. For a
    title-matching rule, spawn
    `niri msg action spawn -- foot sh -c 'printf "\033]0;prod-x\007"; sleep 4; printf "\033]0;dev\007"; sleep 100000'`,
    which also tests a title change.
  - `screenshot-screen --path` needs an absolute path; write into the
    scratchpad, not `$PWD/..`.
  - A small `niri msg --json windows | python3 -c ...` printer of
    `id, pos_in_scrolling_layout, tile_size, window_size,
    window_offset_in_tile` made every check a one-liner. Sizes: foot snaps
    the window to whole text rows, so its tile can be a few px off the
    request (in tabbed mode two tabs differed by 8 px); alacritty is exact
    (it showed the strip arithmetic precisely, e.g. 1318 ▶ 1298 for a new
    20 px strip).
  - `focus-window --id N; consume-or-expel-window-left` in one command
    sequence didn't always consume; check positions afterwards.
- *Headless scratch test:* KDL rejected an inline
  `layout { labels { .. } }` appended on one line ("expected `;`"); splice
  options into the existing `layout` block instead. The scratch test now
  takes `VTEXT` and `SCRATCH_PNG` env vars and renders three windows
  (all four edges, rounded; stacked left labels; long cropped labels).


**2.1** Window-rule `label` children, `ResolvedWindowRules.labels`, merge by
key. Pass `&rules.labels` at the pre-map sites (this is where "first configure
already accounts for rule labels" becomes testable; add that test in
`src/tests/window_opening.rs`). Title-matching rules re-resolve on title
change already (`recompute_window_rules_if_needed`), so verify a title change
updates the label.
**2.2** `left`/`right` rendering with stacked text; `vertical-text` config
with `rotated` (Cairo rotation).
**2.3** Docs: `Configuration:-Window-Rules.md`.

### M3: column labels — done

**As built** (2026-10-05, commits `64e75169`, `2e1082a9`, `0fbbaf8b` and the
docs commit after them, on `feat/labels`), deviations and things M4 should know:

- `Column` has `ipc_labels: BTreeMap` plus the effective `labels: Vec`
  (`effective_labels(&[], ..)`; columns have no rules). `label_insets()` gives
  the strip thicknesses (zero while collapsed), `extra_size()` adds them, and
  `tiles_origin()` adds `(left, top)` before the tab indicator's offset.
  `width()` adds them in normal sizing mode. `update_tile_sizes_with_transaction()`
  now subtracts `extra_size.h` from `height_left` unconditionally (in tabbed
  mode every height is already fixed, so it only matters for normal columns).
- Changing labels goes through `Layout::update_column_labels(window, f)` ▶
  `Workspace` ▶ `ScrollingSpace` ▶ `Column::update_labels()`, which animates
  the tiles from the old origin and requests new sizes. `ScrollingSpace`
  moves the other columns when the column width changes (fixed-width columns
  with a left/right label) and re-fits the view for the active column. The
  floating space is simply not searched, so floating windows are ignored.
- **No gap** between a column strip and the tiles: the strip touches the
  tile's outer border edge. Strips are square (`border_width` 0, radius 0 in
  `StripsParams`); `LabelStrips` was reused unchanged.
- `Column::label_area()` is the rect the strips surround, including them:
  `tiles_origin` minus the tab offset and the top/left strips; size from the
  *animated* tile sizes and render offsets (normal) or `tab_indicator_area()`
  (tabbed), plus the tab indicator extra size and the strips. It's `None`
  while collapsed, fullscreen or maximized. Drawn in `ScrollingSpace::render()`
  right after the tab indicator (`ScrollingSpaceRenderElement::Label`), with
  `Column::is_active` stored by `update_render_elements()` for dimming.
- Hit testing: inside `label_area()` but outside its inner rect ▶ the
  column's active window, `Activate { is_tab_indicator: false }`.
- **Carrying labels (3.3) deviates:** instead of a `RemovedTile` field, the
  labels ride on `Tile::column_labels`. `remove_tile_by_idx()` sets it when
  the column goes away with its only tile; `Column::new_with_tile()` takes it;
  `Column::add_tile_at()` and `FloatingSpace::add_tile_at()` clear it. That
  covers interactive moves, workspace/monitor moves and swaps without touching
  the ~15 `add_tile()` call sites. `Column::verify_invariants()` asserts that
  tiles inside a column carry nothing, and that the effective labels are
  current.
- IPC: `Window.column_labels` (`#[serde(default)]`), filled through
  `Layout::column_labels(window)` (linear search per window, fine for IPC
  refresh); `niri msg windows` prints `  Column labels:`.
- Tests: `src/layout/tests/labels.rs` (shift, bottom, proportional vs. fixed
  width, tab indicator, collapse, fullscreen, floating, hit test, carrying) and
  `src/tests/labels.rs::set_column_label_shrinks_configure_size`. Layout-test
  windows open with the width they pick, so their columns are *fixed* width;
  use `Op::SetColumnWidth(SizeChange::SetProportion(50.))` to test the
  proportional case. IPC `tile_pos_in_workspace_view` is `None` for tiled
  windows; use `tiles_with_render_positions()` for positions.
- Rendering checked with a headless PNG scratch test
  (`scratchpad/column_label_scratch.rs`, same harness as M2's: four columns,
  window plus column label, left/right, a stacked column with all four edges,
  a tabbed column with the tab indicator inside the column label).

**Lessons from M3 (nested session, 2026-10-05).** Checked: top/left/right/
bottom column labels, dimming of unfocused columns, stacking into a labelled
column (the joining window's carried labels drop), tabbed, fullscreen (hidden,
restored), `move-window-to-workspace-down` carrying a lone column's labels.

- **Bug found and fixed (`e5729737`):** with the default tab indicator
  (*not* `place-within-column`), the indicator is drawn outside the tiles at
  `gap`, which is exactly where a left/right column label is, so it overlapped
  the strip. `tab_indicator_area()` now grows by the label insets in that
  case (the old body is `tabbed_tiles_area()`, which `label_area()` uses). The
  headless scratch only tested `place-within-column`; **M4 must test both tab
  indicator modes.** The user said slightly wonky tab indicator + label
  combinations are acceptable, since M4 replaces the indicator anyway.
- Fullscreening the second window of a *normal* (non-tabbed) column expels it
  into its own column (upstream behaviour), so it leaves the column labels
  behind; to see labels hidden in fullscreen, use a lone or tabbed column.
- Column labels on fixed-width test windows: foot/alacritty in the nested
  session opened with proportional widths (config `default-column-width`),
  so left/right labels narrowed them; layout-test windows are fixed width.


**3.1** `Column.labels: BTreeMap<String, Label>`; `SetColumnLabel` and
`UnsetColumnLabel` (IPC and config mirrors, dispatched through
`Layout`/`Workspace`/`ScrollingSpace` as with other id-taking column actions;
floating windows are ignored). Geometry per "Column labels (M3)" above.
Layout tests: column width/height bookkeeping, `tiles_origin` shift, tabbed
plus column label, collapse with column label, fullscreen hides them, and the
proptest ops.
**3.2** Rendering in `ScrollingSpace::render()` (next to the tab indicator)
and hit testing in `window_under()` (the column's active window,
`HitType::Activate { is_tab_indicator: false }`).
**3.3** `RemovedTile` carries the labels of a lone tile's column; reapply them
on insertion as a new column. `Window.column_labels` in IPC.

### M4: tabbed columns — done

**As built** (2026-10-05, commits `8f8b6f54` and `4011b72e` on `feat/labels`):

- Config `layout { labels { replace-tab-indicator } }` (`Labels::replace_tab_indicator`).
- The tab strip's side is the tab indicator's `position`
  (`Column::tab_label_side()`, `Some` whenever the column is tabbed and the
  option is on). **The tiles leave their labels on that side to the strip:**
  `Tile::tab_label_side` (set through `Column::sync_tab_label_side()` in
  `add_tile_at()`, `set_column_display()` and `update_config()`; cleared in
  `remove_tile_by_idx()` and `FloatingSpace::add_tile_at()`) zeroes that
  strip in `normal_insets()` and skips it when rendering (`StripsParams::skip_side`).
  So the strip takes the tile strips' space instead of adding to it, and
  windows don't get smaller than with labels on the tiles. `verify_invariants()`
  checks that every tile's side matches its column's.
- Thickness: `label::tab_strip_thickness()` over all tabs (text anywhere ▶
  `text-height`, else `color-only-height`); zero ▶ no strip, and the tab
  indicator shows as before. `Column::tab_extra()` returns the strip's
  (offset, size), or the tab indicator's when there is no strip, and replaces
  every `tab_indicator.extra_size()`/`content_offset()` call in `Column`.
  The strip is always inside the column, in both tab indicator modes, and
  ignores `off` and `hide-when-single-tab` (hiding it would hide labels).
- Segments: `label::tab_rects()` splits the strip into **equal** tabs with
  `gaps-between-tabs` between them, independent of text, so hit testing
  needs no renderer. Inside a tab the labels meld with the usual
  min-plus-equal-share split (`split_lengths()`, factored out of
  `layout_segments()`). A tab without labels on the side gets its
  `TabInfo` colour, halved in unfocused columns, like the tab indicator.
  Segments are square and touch the tiles (no gap), like column labels.
- Dimming (`tab_dim_level()`): the shown tab of the focused column is
  undimmed; other tabs, and the shown tab of an unfocused column, get the
  inactive transform once; hidden tabs of unfocused columns twice, so the
  shown tab stays recognisable.
- Order from outside in: column labels, tab strip, tiles
  (`Column::tab_strip_area()` hangs off `tabbed_tiles_area()`; `label_area()`
  includes the strip through `tab_extra()`).
- New windows opening into a new tabbed column with a rule label on the tab
  side: `new_column_tab_extra()` returns zero, since the tile's insets already
  hold the strip.
- Hit testing: a segment ▶ `Activate { is_tab_indicator: true }` for that tab;
  the tab indicator hit path is skipped while the strip shows.
- Tests: `src/layout/tests/labels.rs` (`tab_strip_*`, untabbing, expelling,
  clicking) and unit tests for `tab_rects()`/`tab_strip_thickness()`.
  Rendering checked with a headless scratch test
  (`scratchpad/tab_strip_scratch.rs`, env `TABPOS`, `PWC` for
  `place-within-column`): top and left, both tab indicator modes, a
  column label outside the strip, an unlabelled tab, an unfocused column, and
  a column with labels only on the other side keeping its tab indicator.
- Known, accepted: switching a column to tabbed moves the tab-side labels from
  the tiles to the strip at once, so tiles jump by the strip until the
  client commits its new size.

**Nested session (2026-10-05), no bugs found.** Checked with two foot and
one alacritty window in one tabbed column: the default (left, outside) tab
indicator stays while only top labels exist; left labels on two tabs bring
the strip (rotated text, unlabelled alacritty tab in the active border
colour, column narrows the tiles, window offsets stay at the border);
`focus-window` switches which segment is bright; unsetting the last left
labels brings the tab indicator back; untab gives the labels back to the
tiles and retab takes them again; live config edits to `position "top"`
and toggling `replace-tab-indicator` off and on move the top labels between
tiles and strip with the window size unchanged. The user confirmed that
clicking a segment switches tabs.

Original outline:

In tabbed display with `replace-tab-indicator`, render each tab's window
labels for the tab-indicator side as one melded strip, one segment per tab.
Suppress `TabIndicator` rendering and its `extra_size()` for that column.
Clicking a segment switches tab (reuse the `is_tab_indicator` hit path).
**Decided 2026-10-05:** a tab segment shows *all* of its window's labels for
that side, melded. The user isn't fully sure about this long term (see the
tab-indicator text idea under "Open, not blocking"), so keep the choice easy
to change.

### M5: integration (done)

**Starting notes (written after M4, 2026-10-05):**

- Collapsed strips: `src/layout/collapsed_column.rs`. `CollapsedStrip::render()`
  paints a Cairo surface with a hard-coded background
  (`cr.set_source_rgb(0.12, 0.14, 0.18)` in `render_strip()`) and white text;
  the cache key is `(title, size, scale, focused)`, so a background colour
  must join it. Callers in `ScrollingSpace::render()`: `col.collapsed_strip.render(..)`
  (collapsed column, `col.tiles[0]`) and `tile.collapsed_row.render(..)`
  (collapsed window in a column).
- **Design (user direction 2026-10-05; details are proposed defaults the
  user hasn't objected to yet):** not one background colour, but a band per
  label, so no label is lost:
  - collapsed column (vertical strip): horizontal bands across the strip,
    stacked at the **bottom**; collapsed row: vertical bands side by side at
    the **right** end (user: align them to the end, so the title keeps its
    place). **No text** in either.
  - All labels: for a column, the column labels first, then the window's;
    each group in effective order (side, priority, key).
  - Bands 6 px thick, no gaps, at the end of the strip. The title starts
    where it does today; its room shrinks by the bands, so a long title is
    ellipsized (row) or gets fewer rows (column) before them.
  - Dim like unfocused labels (`transform_color()`, make it `pub(super)`);
    the focus outline stays. No labels: the strip looks as today.
  - Bands can be solid-colour elements pushed on top of the cached strip
    texture, so colour changes don't re-render text. The title's room
    depends on the total band length, which must join the texture cache key.
- kitty watcher: **decided 2026-10-05: not in this repo.** It goes in niro
  (the user may move it to their personal config later). niri changes must
  stay terminal-agnostic: generic capabilities that make a bridge like the
  kitty watcher possible, never kitty-specific code. The watcher works with
  today's IPC (focus correlation to map a kitty OS window to a niri window
  id), so M5 in this repo is the collapsed-strip colour only. A generic
  enabler for an *exact* window mapping (for example exposing a
  client-provided tag in IPC, cf. `prose/idea/2026-09-25-widget-windows.md`
  direction 3) is a separate idea, listed under "Open, not blocking".

- `CollapsedStrip` (collapsed column and row) shows one band per label (see
  the starting notes above). **Done.**

**As built:**

- `CollapsedStrip::render()` takes the band colors (already dimmed) and a
  `push` callback; it pushes one `SolidColorRenderElement` per band, then the
  cached title texture (`CollapsedStripRenderElement`, which replaced
  `PrimaryGpuTextureRenderElement` in `ScrollingSpaceRenderElement`).
  `band_rects()` lays the bands out: 6 px each, inset 2 px from the strip
  edges so the focus outline stays visible, ending 2 px before the end;
  they shrink evenly to fit a short strip. The title's room is the strip
  minus 2 × 8 px padding minus the bands' length, which joined the cache key.
- Callers in `ScrollingSpace::render()`: a collapsed column passes
  `col.labels` then its window's labels, dimmed by `col.is_active`; a
  collapsed row passes its window's labels, dimmed by the new
  `Tile::is_active()`. `label::transform_color()` is now `pub(super)`.
- Tests: `bands_sit_at_the_end_of_the_strip`,
  `bands_shrink_to_fit_a_short_strip` (`collapsed_column.rs`). Headless PNG
  checked: bands at the bottom of a collapsed column and the right end of a
  focused and an unfocused collapsed row; a strip without labels unchanged.
- Nested session (2026-10-05): a collapsed column with a column label and two
  window labels shows three dimmed bands at the bottom; a focused collapsed
  row shows bright bands at the right end inside the focus outline. Setting,
  recoloring and unsetting labels over IPC update the bands live.
- kitty watcher (`on_set_user_var` ▶ `niri msg action set-window-label`):
  in niro, not here (see the starting notes above).

## Risks

- **Upstream merges**: step 1.1 rewrites `tile.rs` size helpers. Keeping it a
  pure refactor commit makes conflicts easy to re-derive. The fork stays on
  stable releases. Upstream `main` doesn't touch the plan's sizing code but
  rewrites the column render/hit loops that M3 extends: see
  `prose/next-rebase/2026-10-04-upstream-main-conflicts.md`.
- **Proptest invariants**: `Column::verify_invariants()` checks that requested
  tile heights fit the working area. Label insets go through the same helpers,
  so they should hold; if a case fails, suspect a site still using raw border
  width.
- **Corner shapes**: the border shader uses the window radius expanded by the
  border width. With a strip under the window, verify visually that the
  border's inner corners meet the strip without gaps (visual test from 1.4).

## Open, not blocking

- Click on a label beyond tab switching (for example, drag like a title bar).
- Column labels from rules (columns have no rules).
- Exposing strip geometry in IPC `WindowLayout`.
- Text in tab indicators (user idea, 2026-10-05): tab segments that carry
  text could take over the role labels play in collapsed/tabbed columns.
  Might change M4's "all labels per tab" later: the per-tab label choice is
  the `on_side` filter in `LabelStrips::render_tabs()`.
- A generic, terminal-agnostic way for a client to identify its niri window
  exactly (e.g. a client-provided tag shown in IPC), so bridges like the
  kitty watcher (in niro) don't need focus correlation.
- Tab strip segments are equal length; long text crops. Sizing tabs by their
  content would need text measurement in hit testing (cache rects from the
  last render).
