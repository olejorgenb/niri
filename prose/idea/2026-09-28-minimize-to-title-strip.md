# Minimize a window to a vertical title strip

Research against `73258e33`, 2026-09-28. Proposal, not implemented.

## Assessment

Feasible without requesting a smaller Wayland window. Keep the same mapped
window and identity, replace its compositor presentation with a narrow strip,
and give that strip a smaller footprint in the scrolling layout. The client
keeps its normal logical size. This is a moderate layout feature, rather than
just a rendering effect or a fundamental compositor rewrite.

Interpret “slice” here as a compositor-drawn title placeholder. If a literal
cropped sliver of live window content is wanted behind the title, that is a
separate rendering choice; it still must not determine the client size.

## Existing architecture and why it matters

- `src/layout/tile.rs`: `window_size()` reads the client's geometry;
  `tile_size()` and `tile_expected_or_current_size()` add decorations or
  fullscreen space. This already distinguishes client and layout geometry,
  but currently derives the latter from the former. Both actual and expected
  layout sizes would need a collapsed branch.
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
  The collapsed branch must bypass client input and expose only its strip.
  `HitType::Activate` and the tab indicator provide compositor-input examples.
- `src/ui/window_picker.rs::generate_title_texture()` already uses
  Pango/Cairo to produce title textures. Reuse its approach, with a title
  access path for the generic `LayoutElement` and a cache appropriate to tiles.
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
Start with a compositor action. Wiring application minimize buttons into it
and advertising the capability should be an explicit later choice.

## Proposed first implementation

1. Support normal tiled windows in single-window columns initially. Add
   collapsed presentation state to `Tile`, preserving the underlying window,
   normal column width/preset, and client sizing state. Keep presentation state
   separate from `SizingMode`, which controls actual fullscreen/maximized state.
2. Return a small configurable width for collapsed layout geometry. Keep the
   existing height for the initial version. Refresh both tile and column caches
   so neighboring columns, scrolling, centering, overview, and IPC agree.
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
   strip clickable to restore, consuming the click. Provide restoration by
   window ID so the last/all collapsed windows remain keyboard-accessible.
   Decide whether ordinary focus navigation skips strips or restores them;
   ensure MRU, picker, IPC focus, and activation requests follow a clear policy.
7. Add action/config/IPC plumbing through `niri-config/src/binds.rs`,
   `niri-ipc/src/lib.rs`, `src/input/mod.rs`, and layout/workspace dispatch.
   Expose collapsed state alongside the existing distinction between IPC
   `tile_size` and `window_size`. Keep the same window ID and title.

On restoration in an unchanged workspace, the client should need no resize.
After output/workspace geometry changes, decide whether restoration respects
the saved physical-looking width, the saved proportional width, or current
layout policy. A resize at restoration may then be appropriate.

## The central design decision: windows versus columns

In a stacked column, shrinking one tile cannot recover horizontal space while
another tile stays wide. The current column is as wide as its widest tile.

| Policy | Result and cost |
| --- | --- |
| Collapse an individual tile in place | Preserves membership; no horizontal saving unless every tile is narrow. |
| Extract it into a neighboring strip column | Delivers individual-window minimization; remaining stacked windows may resize, and restoring old membership/height needs bookkeeping and fallbacks. |
| Collapse the entire column | Fits the horizontal layout well; needs a title/selection policy for multiple windows and changes the action's meaning. |

For a later general window action, extraction is the closest match to the
requested behavior. There is precedent in `ScrollingSpace::set_fullscreen()`
and `set_maximized()`, which extract a window from a non-tabbed stack. A collapse
path must preserve client size through extraction rather than blindly calling
the existing resize-producing operations. Returning to the original stack
also needs a policy if that stack has since moved or disappeared.

Floating, tabbed, fullscreen, and maximized cases should have explicit policies
before broad support. Exiting fullscreen as part of minimization could violate
the no-resize requirement. Popups/grabs, transient dialogs, dragging, captures,
window closure while collapsed, and output removal also need lifecycle review.

## Verification before calling it complete

- Layout tests: neighboring columns move by the recovered width; current and
  expected caches agree; large client minimum widths do not widen the strip;
  repeated collapse/restore preserves normal width and window identity.
- Protocol tests using `src/tests/client.rs` and the fixtures illustrated in
  `src/tests/window_opening.rs`: compare configure sizes before/after collapse,
  subsequent refreshes, and restoration. Include an outstanding resize and an
  unresponsive client. Allow activation-only configures at the unchanged size.
- Input tests: the old client rectangle cannot receive pointer/touch input;
  restoring consumes the click; keyboard focus never goes to hidden content;
  all-collapsed workspaces can be restored without a mouse.
- Visual cases in `niri-visual-tests`: fractional scale, title updates, long
  titles, combining characters/emoji, overview, and decoration clipping.

No implementation or runtime validation was performed for this research note.
