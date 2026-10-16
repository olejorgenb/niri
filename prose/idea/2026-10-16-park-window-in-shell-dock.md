# Idea: park a window in a shell dock by dragging it there

Status: **idea / open exploration**. Written 2026-10-16, against `7832424d`
(`piri-v26.04`). Names the feature and the two problems under it. No design
yet.

## The wish

Drag a floating window onto a dock-like widget in the desktop shell (e.g. a
slot in the dms top bar) and drop it: the window **parks** there. It leaves
the workspace and shows up in the dock as an icon (maybe a thumbnail). Clicking
the icon brings the window back where it was. Roughly a macOS/Windows minimize
target, but opt-in, by drag, and owned by the shell.

## Two separate problems

1. **Hiding.** niri has no state where a window exists but is not in the
   layout. Every mapped toplevel is a tile or a floating window on some
   workspace. This is the fundamental limitation, and it is not specific to
   docks.
2. **Shell ↔ drag integration.** While niri runs an interactive move, the
   pointer is grabbed by the compositor. The bar (a layer-shell surface) sees
   no pointer events, so it cannot highlight itself as a drop target or learn
   that something was dropped on it.

Either can be solved without the other: a `park-window` keybinding needs only
(1); a drop zone that does something other than park needs only (2).

## 1. Hiding: options, from least to most change

### a. Park on a parking workspace (no niri change)

Move the window to a dedicated, otherwise-unused workspace (niro's
scratch-layer idea). Works today. Downsides: the workspace appears in
workspace lists and the overview, "where it was" must be remembered
externally, and floating position is lost unless recorded.

### b. Park off-screen (small niri change)

Slide the floating window past the output edge. Blocked by niri's minimum
on-screen amount; see `prose/request/2026-09-26-floating-min-on-screen-rule.md`
("Allow 0?" is exactly this case). Remains in the layout, so focus
navigation, MRU and the overview still find it.

### c. A real parked/minimized state in niri

The window leaves the layout but stays mapped: no tile, not rendered, no
input, no focus, keeps its client size. `prose/idea/2026-09-28-minimize-to-title-strip.md`
already worked out most of the "hidden but alive" invariants (no resize
request, frame callbacks for invisible surfaces, the `suspended` state as a
hint, input suppression). The difference here: no strip in the layout at
all, so the window needs a home outside workspaces (a per-output or global
parked list) plus a remembered restore target (workspace, floating rect or
column position).

Hooks that already exist and are currently no-ops:

- wlr-foreign-toplevel `SetMinimized` / `UnsetMinimized` are ignored
  (`src/protocols/foreign_toplevel.rs:589`).
- xdg-shell `set_minimized` has no handler; niri doesn't advertise the
  capability.

If parking is implemented as **minimize**, both hooks light up. Shell
taskbars that speak wlr-foreign-toplevel (dms's running-apps widget is worth
checking) would then minimize/restore with no new IPC, and clicking a parked
window's icon is just `unset_minimized` or `activate`. That makes (c) the
most interesting direction: the dock widget becomes "a taskbar filtered to
minimized windows".

Upstream position: niri deliberately has no minimize. (a)/(b) stay inside the
existing model; (c) is likely piri-only unless upstream discussion changes.
Collect the relevant upstream issue/discussion links before designing.

## 2. Drag integration: options

### a. IPC drop zones

The shell registers a rectangle on an output:

```sh
niri msg action set-drop-zone --output DP-1 --id dms-dock --x … --y … --width … --height …
```

niri then:

- emits `InteractiveMoveStarted { window_id }` / `…Ended` events, and
  `DropZoneHover { zone, window_id, entered }` while the cursor crosses a
  zone, so the bar can highlight itself;
- on release inside a zone, parks the window (or just emits
  `WindowDropped { zone, window_id }` and does not place it, letting the
  shell decide).

Simple, explicit, no Wayland protocol work. Downside: the shell must keep
the rectangle in sync with its own layout (bar resize, scale, hidden bar).

### b. Real Wayland DnD to layer surfaces (preferred)

**Preferred direction**, decided 2026-10-16, provided the feasibility checks
below hold. If it turns out very hard (against Smithay or niri's grab
handling), fall back to (a).

When an interactive move enters a layer-shell surface, niri starts a
`wl_data_device` drag with a private mime type such as
`application/x-niri-window-id`. The bar accepts it with its toolkit's normal
drop handling (Quickshell `DropArea`), with hover feedback and hit testing
for free. On drop the bar calls `niri msg action park-window --id …` (or
niri parks the window when the offer is accepted).

Why preferred: the shell side is ordinary toolkit code, with no geometry to
keep in sync and no niri-specific event subscription. Any client could become
a drop target, not just the bar (e.g. a "send window to…" widget).

What is standard and what isn't:

- **Standard:** the mechanism. `wl_data_device_manager` / `wl_data_source` /
  `wl_data_offer` / `wl_data_device` are core `wayland.xml`, the same as for
  dragging a file between apps. Targets get `enter` / `motion` / `leave` /
  `drop`, see the offered mime types and accept one. Layer-shell surfaces are
  ordinary drop targets.
- **Not standard:** the *compositor* starting the drag (the protocol has
  clients call `wl_data_device.start_drag`), doing so in the middle of its
  own move grab, and the payload (`application/x-niri-window-id` is a
  niri ↔ shell convention).

Feasibility notes (Smithay `ff5fa7df`, the rev in `Cargo.lock`):

- **Compositor-owned source: supported.** `smithay::input::dnd` is generic
  over a `Source` trait (`metadata`, `send`, `drop_performed`, `cancel`,
  `finished`), and `DndFocus for WlSurface` accepts any `Source`. Smithay's
  XWayland bridge (`src/xwayland/xwm/dnd.rs`) is the existing non-client
  source. niri would implement a `WindowDragSource` that offers the mime type
  and writes the window id on `send`.
- **Starting the grab: supported.** niri already does it for client drags in
  `WaylandDndGrabHandler::dnd_requested` (`src/handlers/mod.rs:317`) via
  `DnDGrab::new_pointer` / `new_touch` with the current grab start data, and
  handles the result in `DndGrabHandler::dropped` / `cancelled`.
- **The hard part is niri-side: handing over between grabs.** The interactive
  move is its own pointer grab (`src/layout/mod.rs`, `InteractiveMoveState`).
  Options:
  - *Switch grabs at the bar edge:* end the move, start a `DnDGrab`. But
    `DnDGrab` runs until button release and has no "left the targets, go back
    to moving" path, so the window would stay frozen if the cursor leaves the
    bar again. Probably not acceptable.
  - *Wrapping grab (chosen, 2026-10-16):* a niri grab that keeps driving the
    interactive move and additionally sends DnD `enter`/`motion`/`leave` to
    whatever layer surface is under the cursor, using Smithay's `DndFocus`
    methods directly instead of `DnDGrab`. More code, but the window keeps
    following the cursor the whole time and the drop can fall back to a
    normal move end.
  - *Drag everything:* start the DnD as soon as a window is dragged (only
    for floating windows, or behind a modifier). Simplest, but every window
    drag then shows up as a DnD to all clients under the cursor.
- **Drag icon.** Either keep rendering the moving window (wrapping grab) or
  use a scaled snapshot as the DnD icon; `dnd_icon` is a `WlSurface` today,
  so a compositor-rendered icon needs a separate render path.
- **Unknown:** whether Quickshell's `DropArea` accepts an arbitrary mime type
  from a non-client source without trouble. Test with a minimal bar widget
  before building much.

### c. No drag

`park-window` / `unpark-window` actions plus minimize via foreign-toplevel.
Not the wish, but it delivers the parking itself and is a prerequisite for
both (a) and (b).

## Open questions

- **What does the dock show?** App icon from app-id is free. A live thumbnail
  needs toplevel capture (ext-image-copy-capture with a toplevel source);
  check what niri supports.
- **Restore target.** Back to the exact floating rect/workspace, or to the
  current workspace? Tiled windows: re-insert into the old column, or float
  them on restore?
- **Tiled windows.** The wish says floating. Dragging a tiled window already
  pops it out of its column during interactive move, so parking it is the
  same once (1c) has a restore policy.
- **Visibility elsewhere.** Parked windows in `niri msg windows` (with a
  `parked`/`minimized` flag), MRU, window picker, overview: shown, hidden or
  marked?
- **Activation.** Does `focus-window --id` or xdg-activation of a parked
  window unpark it? (Probably yes; same policy question as collapsed columns.)

## Suggested path

1. Implement a parked/minimized state (1c) with `park-window` /
   `unpark-window` actions and an IPC flag; wire wlr-foreign-toplevel
   minimize to it.
2. Try the dms side with only that: a dock widget listing parked windows,
   click to restore.
3. Spike real DnD (2b): a `WindowDragSource` plus the wrapping grab, and a
   minimal Quickshell `DropArea` that prints the window id it receives. If
   the grab handover or the shell side turns out very hard, fall back to IPC
   drop zones (2a).

## Related

- `prose/idea/2026-09-28-minimize-to-title-strip.md`: hidden-but-alive
  invariants.
- `prose/request/2026-09-26-floating-min-on-screen-rule.md`: off-screen
  parking.
- `prose/request/2026-09-26-runtime-struts-for-docks.md`: a different "dock"
  (an edge strip of visible windows), not this one.
- `prose/idea/2026-10-15-window-properties.md`: the shell could store
  per-window dock metadata (slot, order) as properties.
