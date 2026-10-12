# Collapse a column to a vertical title strip

Research against `73258e33`, 2026-09-28. Initial implementation on
`feat/collapse-column`; the design exploration below predates that prototype.

The prototype adds `toggle-column-collapsed` for normal single-window columns,
with a fixed 32-logical-pixel strip. Column navigation selects the placeholder
without delivering keyboard input to its client; a click selects it the same
way, and the action or a double-click restores it. Explicit window activation
also restores it. Size actions on a collapsed column are ignored. Width/font/
colors are not yet configurable. See the key-binding documentation for supported transitions.

`toggle-window-collapsed` applies the same idea to one window within a column:
it becomes a 32-pixel title row spanning the column, and the column's other
windows take over its height. The column caches the row height in its per-tile
data and skips the window in size requests, so the client keeps its size. A
column always keeps one expanded window.

## Assessment

The action operates on a whole column, as clarified by the user. Feasible
without requesting smaller Wayland windows: keep its windows mapped with their
identities and normal logical sizes, replace the column's presentation with a
narrow strip, and give that strip a smaller footprint in the scrolling layout.
This is a moderate layout feature, rather than just a rendering effect or a
fundamental compositor rewrite.

The agreed first step supports only single-window columns. Multi-window
columns remain unsupported initially; eventual support collapses the entire
column as a unit, preserving membership.

Interpret “slice” here as a compositor-drawn title placeholder. If a literal
cropped sliver of live window content is wanted behind the title, that is a
separate rendering choice; it still must not determine the client size.

## Existing architecture and why it matters

- `src/layout/tile.rs`: `window_size()` reads the client's geometry;
  `tile_size()` and `tile_expected_or_current_size()` add decorations or
  fullscreen space. This already distinguishes client and layout geometry,
  but currently derives the latter from the former. A column-owned placeholder
  can preserve normal tile geometry internally; audit both actual and expected
  size consumers so the hidden tiles do not determine the collapsed footprint.
- `src/layout/scrolling.rs`: `Column::width()` uses the maximum cached tile
  width. `ColumnData` and `TileData` cache layout dimensions. Updating only
  rendering would leave the old empty space in the scrolling strip.
- `Column::update_tile_sizes_with_transaction()` combines client min/max
  constraints and column sizing, then calls `Tile::request_tile_size()`.
  That method subtracts borders and calls `LayoutElement::request_size()`.
  `src/window/mapped.rs` implements that by changing the pending xdg-toplevel
  size. A narrow column-width setting alone would therefore resize the app.
- The actual/expected-size distinction is important: clients acknowledge
  configures asynchronously and may not obey the requested size. Preserve
  those semantics instead of pretending the client's geometry became narrow.
- Tabbed columns already keep inactive windows mapped while omitting them
  from rendering and hit testing (`tiles_in_render_order()`). Hidden tabs
  still receive size requests; tabbing is a visibility precedent, not an
  existing solution for retaining size. Hidden tabs are excluded from shared
  resize transactions, which is useful precedent for collapsed windows too.
- `Tile::hit()` checks the client input region before tile activation. Merely
  changing the tile width could leave the hidden full-size window interactive.
  The collapsed column must bypass tile input and expose only its strip.
  `HitType::Activate` and the tab indicator provide compositor-input examples.
- `src/ui/window_picker.rs::generate_title_texture()` already uses
  Pango/Cairo to produce title textures. Reuse its approach, with a title
  access path for the generic `LayoutElement` and a column-owned title cache.
  `src/handlers/xdg_shell.rs::title_changed()` is an invalidation hook to audit.
- `src/niri.rs::send_frame_callbacks()` already distinguishes invisible
  surfaces, with a fallback timer elsewhere. Reuse and verify that behavior;
  hiding content does not mean the application or its GPU allocations stop.

## Wayland boundary

The [xdg-shell protocol source](https://raw.githubusercontent.com/wayland-mirror/wayland-protocols/main/stable/xdg-shell/xdg-shell.xml)
separates client window geometry, compositor configure events, and a client's
`set_minimized` request. That request does not prescribe a visual presentation
and can be ignored. The newer `suspended` state is a repaint hint, not a resize
mechanism. A compositor-owned placeholder therefore needs no new protocol.

The practical invariant should be: **collapsing does not request a different
client size, and later layout updates do not substitute strip dimensions for
client dimensions**. Activation changes can still send configures with the
existing size. Already-issued resize requests can still complete, and clients
can commit new geometry themselves; this is not a guarantee that every buffer
or geometry value can be frozen. Output scale changes can also change pixel
buffer sizes independently of logical size.

This checkout advertises fullscreen and maximize capabilities in `src/niri.rs`,
and has no explicit `minimize_request` implementation in its xdg-shell handler.
Start with a compositor column action. A client minimize request concerns one
window; mapping that to a whole-column collapse would need an explicit policy
before wiring application minimize buttons into it or advertising support.

## Proposed first implementation

1. Support normal single-window columns initially, with stacked and tabbed
   columns unsupported in the first version. Add collapsed presentation state
   to `Column`, preserving its windows, active tile, display mode, normal
   width/preset, and client sizing state. Keep presentation state
   separate from `SizingMode`, which controls actual fullscreen/maximized state.
2. Return a small configurable width for collapsed layout geometry. Keep the
   existing height for the initial version. Update column caches and audit
   tile-size consumers so neighboring columns, scrolling, centering, overview,
   and IPC agree on the placeholder geometry while normal tile sizes are retained.
3. Bypass normal client sizing and min/max constraints for the placeholder.
   Retain the normal client request while collapsed; audit output/configuration
   updates, bounds, moves, and transactions as well as the action itself.
   The strip must respond immediately even when the client is unresponsive.
4. Render only the strip and title, including the appropriate focus/urgency
   decoration. Suppress client surfaces, popups, shadows, blur, and input.
   Begin without a collapse animation; existing resize animations depend on
   client size changes and should not be reused blindly.
5. Draw upright stacked grapheme clusters, one per row, rather than rotating
   the whole title or splitting UTF-8 into bytes/individual code points.
   Normalize control characters, constrain title length, and ellipsize within
   available height. Cache by title, scale, style, and available dimensions.
6. Move keyboard focus to another expanded window when collapsing. Make the
   strip clickable to restore the column, consuming the click. Provide an
   explicit keyboard/IPC restoration path so the last/all collapsed columns
   remain accessible. A window ID could identify its containing column.
   Decide whether ordinary focus navigation skips strips or restores them;
   ensure MRU, picker, IPC focus, and activation requests follow a clear policy.
7. Add action/config/IPC plumbing through `niri-config/src/binds.rs`,
   `niri-ipc/src/lib.rs`, `src/input/mod.rs`, and layout/workspace dispatch.
   Expose column collapse state and placeholder geometry in IPC; define their
   relationship to existing per-window `tile_size` and `window_size` fields.
   Keep the same window IDs and titles. Prefer a column-oriented action name,
   such as `toggle-column-collapsed` (provisional).

On restoration in an unchanged workspace, the client should need no resize.
After output/workspace geometry changes, decide whether restoration respects
the saved physical-looking width, the saved proportional width, or current
layout policy. A resize at restoration may then be appropriate.

## Extending to multi-window columns

Collapsing the whole column fits the horizontal layout: its normal width is
the maximum tile width, but its collapsed width belongs to the placeholder.
There is no need to extract windows or remember an old column for reinsertion.
Restoration preserves membership, active tile, display mode, and normal sizing.

Later multi-window support needs a title policy (for example, the active
window's title and a window count), suppression of every member's client size
requests and input, and a policy for membership changes while collapsed.
For the initial version, attempts to collapse unsupported columns must leave
them unchanged. Operations that would add a second window to an already
collapsed column also need a guard or explicit restoration before insertion.

Floating windows are outside the column action's scope. Tabbed, fullscreen,
and maximized cases need explicit policies before broad support. Exiting
fullscreen as part of minimization could violate
the no-resize requirement. Popups/grabs, transient dialogs, dragging, captures,
window closure while collapsed, and output removal also need lifecycle review.

## Verification before calling it complete

- Layout tests: neighboring columns move by the recovered width; current and
  expected caches agree; large client minimum widths do not widen the strip;
  repeated collapse/restore preserves normal width and window identity.
- Scope tests: stacked/tabbed collapse attempts leave the layout unchanged;
  adding or moving a window into a collapsed column cannot bypass the initial
  single-window restriction.
- Protocol tests using `src/tests/client.rs` and the fixtures illustrated in
  `src/tests/window_opening.rs`: compare configure sizes before/after collapse,
  subsequent refreshes, and restoration. Include an outstanding resize and an
  unresponsive client. Allow activation-only configures at the unchanged size.
- Input tests: the old client rectangle cannot receive pointer/touch input;
  restoring consumes the click; keyboard focus never goes to hidden content;
  all-collapsed workspaces can be restored without a mouse.
- Visual cases in `niri-visual-tests`: fractional scale, title updates, long
  titles, combining characters/emoji, overview, and decoration clipping.

The original research involved no runtime validation. The subsequent prototype
includes layout and Wayland configure/focus tests and a visual test case.
