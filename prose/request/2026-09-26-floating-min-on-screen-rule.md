# Request: window rule for how much of a floating window must stay on screen

Status: **request / proposal** (small; upstreamable). Written against piri
`4dbeb7bf`. Carried as a piri fork patch until upstreamed.

## Summary

Add a **window-rule property** that overrides niri's minimum visible part of
a floating window pushed off-screen:

```kdl
window-rule {
    match app-id="^niro\\.scratch$"
    min-on-screen 6
}
```

Unset keeps today's behaviour.

## Problem / motivation

Two niro features hide floating windows by sliding them against an output
edge, leaving a thin visible **sliver**:

- the scratch layer's **tucked** windows (niro
  `prose/plan/2026-09-26-scratch.md`): the sliver shows that the workspace has
  scratch windows and can be clicked to focus one;
- a hidden **dock** that peeks out (`2026-09-26-runtime-struts-for-docks.md`),
  the way niri-sidebar's `peek` does.

niri won't let the sliver be thinner than `clamp(size / 4, 10, 75)` logical
px, so any window wider than 300 px keeps at least 75 px on screen. That's a
wide strip covering the tiled windows under it, and several tucked windows
show several of them. niri-sidebar's 10 px `peek` default is silently 75 px in
practice for the same reason.

## What niri does today

`src/layout/floating.rs:136`, `Data::recompute_logical_pos`:

```rust
// Make sure the window doesn't go too much off-screen. Numbers taken from Mutter.
let min_on_screen_hor = f64::clamp(self.size.w / 4., 10., 75.);
let min_on_screen_ver = f64::clamp(self.size.h / 4., 10., 75.);
```

The clamp applies to the cached `logical_pos` only. The stored `pos` (a
fraction of the working area) keeps what was requested, so the window
returns to the requested position if the working area grows.

The Mutter rule is a sensible default: it stops a window from being dragged
out of reach by accident. It's the wrong rule for windows that are placed
off-screen **on purpose**, by a script, as a visible handle.

## Proposed design

- `min_on_screen: Option<FloatOrInt<0, 65535>>` on `WindowRule` and
  `ResolvedWindowRules`, merged like the other scalar rules. One value, used
  for both axes, in logical px.
- `Data` caches the resolved value next to `size`. `Data::update(tile)`
  reads it from `tile.window().rules()` and recomputes when either the size or
  the value changed (today it returns early on an unchanged size; that check
  grows to cover both).
- In `recompute_logical_pos`: `min_on_screen = rule.unwrap_or(clamp(size / 4,
  10, 75))`, still capped at the window's own size.
- Interactive moves use the same clamp, so a user dragging a matched window
  can also push it that far. That's consistent, and only affects windows the
  user opted in.

## Open questions

- **Allow 0?** A window entirely off-screen is effectively minimized and has
  no handle left to click. That's exactly the "lost window" problem upstream
  objects to (#3982), but it's opt-in per rule. Leaning: allow 0 (the user
  asked for it), and document it.
- **Per axis?** `min-on-screen-horizontal` / `-vertical`, for a sliver that
  stays tall. One value covers the use cases so far.
- **Adopted windows.** niro can make any window a scratch window, and a rule
  can't match niro's registry. Options: a global default (e.g. in
  `layout {}`), or a piri IPC to set a per-window override at runtime. Not
  needed for the scratch terminal (fixed app-id); decide when adopted windows
  need thin slivers too.

## piri fork note

Additive config plus a few lines in `floating.rs`. Small, testable, and
upstreamable on its own; the motivation that sells it upstream is "scripts
that place windows off-screen on purpose", not niro.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly). Layout test
in `src/layout/tests.rs`: a 400 px floating window moved to `x = working
width` keeps 75 px visible without the rule and 6 px with `min-on-screen 6`;
`verify_invariants` passes after a rule change.
