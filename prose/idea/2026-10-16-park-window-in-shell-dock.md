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

### b. Real Wayland DnD to layer surfaces

When an interactive move enters a layer-shell surface, niri starts a
`wl_data_device` drag with a private mime type such as
`application/x-niri-window-id`. The bar accepts it with its toolkit's normal
drop handling (Quickshell `DropArea`), with hover feedback and hit testing
for free. On drop the bar calls `niri msg action park-window --id …` (or
niri parks the window when the offer is accepted).

Elegant for the shell, but niri has to splice a compositor-owned move grab
and a data-device drag together, with a compositor-originated drag source.
Much more work and fiddly to get right (cancel, leave the bar again
mid-drag, keyboard modifiers).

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
3. Add drag integration, starting with IPC drop zones (2a); consider real DnD
   (2b) only if keeping zones in sync turns out to be painful.

## Related

- `prose/idea/2026-09-28-minimize-to-title-strip.md`: hidden-but-alive
  invariants.
- `prose/request/2026-09-26-floating-min-on-screen-rule.md`: off-screen
  parking.
- `prose/request/2026-09-26-runtime-struts-for-docks.md`: a different "dock"
  (an edge strip of visible windows), not this one.
- `prose/idea/2026-10-15-window-properties.md`: the shell could store
  per-window dock metadata (slot, order) as properties.
