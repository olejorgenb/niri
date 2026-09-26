# Request: runtime struts, the building block for docks

Status: **request / proposal** (piece A upstreamable; see `## Pieces`).
Written against piri `dd1e5b9a`. Carried as a piri fork patch until
upstreamed; see `## piri fork note`.

## Summary

Add an IPC action that changes **struts at runtime**, per output and per
workspace, **on top of** the struts from the config:

```sh
niri msg action set-struts --workspace niro --left 400
niri msg action set-struts --output DP-1 --right 320
niri msg action set-struts --workspace niro --left 0   # dock hidden
```

A "dock" is then an ordinary floating window placed in the reserved strip,
plus a strut of the same width. The scrolling strip really gives up the space:
proportional columns shrink, `center-column` centers in what's left, and
nothing hides under the dock. niro (or any script) holds the pair together.

## Problem / motivation

A dock is a fixed area on the left or right edge of the display where windows
stay put: notes, a chat, a log tail, a file tree. It is visible next to
whatever the strip scrolls to. Wanted in two scopes:

- **per workspace**: auxiliary windows for one project (notes for this repo);
- **global** (per output): shown on every workspace (chat).

Today this is half possible. A floating window can sit at the edge (window
rules, `move-floating-window`), but the strip doesn't know it's there: tiled
windows scroll under it, and `center-column` or a 1.0-proportion column ignores
it. Floating is an overlay, and a dock should take its space instead.

Community tools (e.g. niri-sidebar) stop at the same point: floating windows
at the edge, with no reflow.

## What niri has today

- **Struts** (`layout { struts { left …; right …; } }`) shrink the scrolling
  layout's working area: `compute_working_area`
  (`src/layout/scrolling.rs:5625`). Negative struts are allowed.
- **Per-output and per-workspace layout overrides** already exist in config:
  `output "…" { layout { … } }` and `workspace "…" { layout { … } }`
  (`niri-config/src/workspace.rs:12`). Options merge in the order global,
  then output (`Monitor::update_layout_config`,
  `src/layout/monitor.rs:1213`), then workspace
  (`Workspace::update_layout_config`, `src/layout/workspace.rs:428`, which
  rebuilds options via `with_merged_layout`).
- These override paths **are already runtime paths**: config reload calls them
  (`src/niri.rs:1798`, `src/layout/mod.rs:2976`). Only an IPC entry point is
  missing.
- **Floating space ignores struts.** It gets the workspace's
  `working_area` (the layer-shell non-exclusive zone,
  `src/layout/workspace.rs:2092`), not the scrolling layout's strut-reduced
  one (`src/layout/workspace.rs:410`). So a floating window can already sit in
  the reserved strip, which is exactly what a dock needs.
- Static struts are exactly what YaLTeR suggested for this in
  [discussion #149](https://github.com/niri-wm/niri/discussions/149) ("stick a
  column on the side then adjust the struts to shrink the working area").

What's missing: struts are **static**, set only through config, and a
per-workspace override applies **only to named workspaces declared in
config**. A dock that appears and disappears needs struts that change at
runtime.

## Pieces

Split so each piece stands alone, with the ones most likely to be accepted
upstream first.

### A. Runtime struts via IPC (this request; upstreamable)

```rust
Action::SetStruts {
    output: Option<String>,     // exactly one of output / workspace;
    workspace: Option<WorkspaceReferenceArg>, // neither ⇒ focused workspace
    left: Option<f64>, right: Option<f64>, top: Option<f64>, bottom: Option<f64>,
}
```

- **Additive, not overriding.** The runtime value is added to the struts from
  config (global, output, workspace), not substituted. A global dock on the
  output and a per-workspace dock on the same side then stack instead of one
  wiping out the other, and user-configured struts stay in effect. (Config
  struts *override* one another through `with_merged_layout`; the runtime
  layer sits on top of the merged result.)
- **Unset sides are left alone.** `--left 400` doesn't touch `right`. `0`
  removes the contribution.
- **Stored on the monitor/workspace**, not in the config: it survives config
  reload, and it works for unnamed workspaces. It moves with a workspace that
  moves to another output. Output-level runtime struts stay with the output.
- **Implementation**: a `runtime_struts: Struts` field next to
  `layout_config` on `Monitor` and `Workspace`; the options rebuild in
  `update_config` adds it to `options.layout.struts` after the merge. Monitor
  → workspace propagation is the same as for the config override.
- **IPC visibility**: expose the effective struts (or the resulting working
  area) on `Workspace` / `Output` in `niri msg workspaces` / `outputs`, so a
  dock manager can place windows without redoing niri's math.

### B. Per-workspace dock (niro; no niri change beyond A)

A floating window on the workspace plus `set-struts --workspace`. It follows
the workspace for free: floating windows already belong to a workspace. niro
places it (`move-floating-window`, `set-window-width/height --id`) in the strip
and toggles visibility by parking it (see niro's scratch-layer idea), zeroing
the strut when hidden.

### C. Global dock (needs pinned floating windows)

A window visible on every workspace of an output. This is what
[#932](https://github.com/niri-wm/niri/issues/932) "Pinned/sticky floating
windows" is designing upstream (YaLTeR, actively as of 2026-06). **Don't build
our own**: follow #932 and pair its result with output-level
`set-struts --output`. Until then, niro can fake it by moving the window along
on workspace switch (flickers on the switch animation) or restrict docks to B.

### D. Later / maybe: a window that owns its strut

A window rule (or protocol) where the window itself claims the space, like a
layer-shell exclusive zone but for a toplevel, so the strut follows its
visibility and size with no external manager. On #932 (2026-06-25) YaLTeR said
reflowing around a window "is out of scope" there and belongs in a separate
discussion. This crosses niri's design the most: **only with upstream buy-in,
and only after A–C show what's needed.**

## Behaviour

| Situation | Result |
|---|---|
| strut grows | scrolling working area shrinks; proportional columns resize, fixed-width ones don't; view offset recomputed as on output resize |
| strut shrinks to 0 | back to the config-derived working area |
| fullscreen / maximized-to-edges window | ignores struts as today |
| overview | as today for struts (check that runtime struts don't differ from config ones here) |
| workspace moved to another output | keeps its runtime struts; stops receiving the old output's |
| config reload | runtime struts preserved and re-added to the new config struts |
| floating windows | unaffected (floating space doesn't use struts) |

## Open questions

- **Animation.** A dock appearing should slide the strip over, not snap.
  Does `update_config` → `ScrollingSpace::update_config` animate a
  working-area change today? Output-resize behaviour is the reference; if it
  snaps, animating is a separate, later improvement.
- **Owner keys.** Should contributions be keyed (`--key niro-dock`) so two
  independent tools on the same side sum rather than overwrite? v1: a single
  slot per scope; add keys if a second client ever shows up.
- **Peek instead of 0.** niri-sidebar hides its stack by sliding it
  off-screen and leaving a thin "peek" visible. A hidden dock could do the
  same: shrink the strut to the peek width instead of 0, so the edge strip
  stays clickable and doesn't cover tiled windows. niri's off-screen minimum
  gets in the way: see `2026-09-26-floating-min-on-screen-rule.md`.
- **Relative values.** `--left 25%` would mirror proportional column widths.
  v1: logical pixels only, like config struts.
- **Naming.** `set-struts` matches the config key. Alternatives:
  `set-runtime-struts`, `reserve-space`.

## Relation to other work

- niro scratch-layer idea (parking workspace + end-of-strip parking): shares
  the show/hide mechanics that piece B uses for hiding a dock.
- `prose/idea/2026-09-25-widget-windows.md`: docks are another "window that
  isn't content"; if a `widget` umbrella rule appears, a dock window is a
  candidate member.
- Upstream: [#149](https://github.com/niri-wm/niri/discussions/149),
  [#1212](https://github.com/niri-wm/niri/discussions/1212) (pin column,
  "needs design"), [#932](https://github.com/niri-wm/niri/issues/932).

## piri fork note

Piece A is one IPC action, one field on `Monitor` and `Workspace`, one
addition in each options rebuild, and an IPC field for the effective struts.
It touches no layout algorithm, so it rebases easily and is a fair candidate
to propose upstream, framed as the runtime counterpart of existing config
struts rather than as "docks".

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly). Layout tests
in `src/layout/tests.rs`: runtime workspace strut shrinks a 1.0-proportion
column by its width; runtime output strut plus config strut add up; config
reload keeps the runtime strut; setting `0` restores the original working
area; a runtime strut on an unnamed workspace works.
