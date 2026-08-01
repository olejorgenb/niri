# Plan: generic in-niri window picker (`PickWindows`)

Status: **implemented** (piri soft-fork feature), M1–M3. Pinned against niri
`5d71d965` (piri branch). See `## As built` at the end for deltas from this plan.

## Context for a fresh session

- **piri** is our soft-fork of [niri](https://github.com/niri-wm/niri) (a
  scrollable-tiling Wayland compositor in Rust). The fork lives on the `piri`
  branch and is **re-merged with upstream regularly**, so the guiding constraint
  throughout this plan is: **prefer additive changes** (new modules, enum
  variants, struct fields, match arms) over edits to existing functions, to keep
  merge conflicts minimal. See `## Soft-fork posture` below and the sibling
  `prose/doc/niri/limitations.md` for the broader fork context. Repo conventions
  (architecture, build/test) are in `AGENT.md` at the repo root.
- **Line numbers in this doc are anchors pinned to `5d71d965` and will drift.**
  Treat every `file:line` as "find this symbol near here" — **grep by the named
  symbol** (`pick_window`, `WindowMruUi`, `KeyboardFocus::Mru`, `close_mru`,
  `Request::PickWindow`, …) rather than trusting the number.
- **Build/test**: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
  `cargo clippy --all --all-targets`; `cargo fmt --all` (nightly). MSRV 1.85.
- **Reference round-trip to mirror**: the existing `niri msg pick-window`
  (interactive pick → prints the chosen window). Our M1 goal is the same shape
  for `niri msg pick-windows`. Study `Request::PickWindow` end-to-end first
  (`niri-ipc` type → `src/ipc/server.rs` handler → `src/ipc/client.rs` CLI →
  `src/input/pick_window_grab.rs`) — `PickWindows` is its multi-select
  generalization.
- **Window ids**: the IPC `u64` is a `MappedId`; resolve to/from windows the same
  way the `PickWindow` handler does (`MappedId::get()` ↔ `u64`).

## Goal

Give external tools an IPC primitive to pop up an interactive, in-compositor
window picker: "show a strip of live thumbnails for *these* windows, each
optionally labeled and color-tagged, let the user select in single or multi
mode, and return the chosen window id(s)." Pixels never leave niri — the caller
only learns which ids were picked.

This is deliberately the **non-security-sensitive** sibling of "export window
bitmaps to external tools." Here the compositor renders and the tool only
receives ids it could already enumerate via `Request::Windows`, so there is no
new capability surface. (Bitmap export is a separate, harder problem with a real
permission/portal design and is explicitly out of scope.)

## Locked decisions

- **Separate UI module** (`src/ui/window_picker.rs`), reusing helper
  functions/structures from `mru.rs` where sensible rather than extending it.
- **Horizontal strip** layout to start (alt-tab-like). Grid is a later option.
- **Explicit window ids** supplied by the caller (niri does no filtering policy).
- **Return in selection order.**
- New UI module depending on niri's render helpers is **acceptable** (accepted
  soft-fork upkeep cost).

## Why this is low-risk: it generalizes existing machinery

Two precedents already solve the hard parts; the feature is mostly parameterizing
them.

1. **Deferred-reply interactive picker over IPC** — `Request::PickWindow` /
   `PickColor`. The server handler (`src/ipc/server.rs:343`) creates an
   `async_channel`, `insert_idle`s to set up an input grab/UI and stash the
   sender (`niri.pick_window: Option<Sender<Option<MappedId>>>`,
   `src/niri.rs:397`), then `rx.recv().await`s and serializes the reply. Our
   picker is the same dance with the channel carrying `Option<Vec<MappedId>>`
   (`None` = cancelled, empty vec = confirmed-with-nothing).

2. **Live-thumbnail modal selection UI** — the MRU/alt-tab strip
   (`src/ui/mru.rs`): a horizontal strip of live window thumbnails with a
   selected index, per-window **title textures**, selection borders,
   `SolidColorBuffer` backdrops, and even a "scope panel" + `app_id_filter` /
   `match_filter` categorization concept. Keyboard is routed to it via an
   internal focus mode (`KeyboardFocus::Mru`, `src/niri.rs:524`), not a Smithay
   grab; confirm/cancel return a result (`close_mru` → `Option<Window>`,
   `src/niri.rs:6434`). The screenshot UI (`src/ui/screenshot_ui.rs`) is the
   second template for a full-screen modal that owns input and returns a value.

So none of the four requested capabilities (configurable window set, labels,
color strips, multi-select) need new rendering or input primitives.

## IPC surface (`niri-ipc/src/lib.rs`)

```rust
// Request
PickWindows {
    /// Candidate windows, in the order to display them. Unknown ids are skipped.
    windows: Vec<u64>,
    /// Single- or multi-select.
    select_mode: PickSelectMode,            // Single | Multi
    /// Optional per-window decoration, keyed by window id.
    decorations: HashMap<u64, PickWindowDecoration>,  // { label: Option<String>, color: Option<[u8;4]> }
}

// Response
PickedWindows(Vec<u64>)   // selected ids, in selection order; empty if confirmed-empty
                          // cancellation surfaces as Reply::Err (mirroring PickWindow's error path)
```

CLI mirror in `src/cli.rs` (`Msg::PickWindows { ... }`) and `src/ipc/client.rs`
(`Msg::PickWindows => Request::PickWindows`, plus pretty-print of the result, by
analogy with the `PickWindow` arm at `src/ipc/client.rs:283`).

Notes:
- `--select-mode multi|single` maps to `PickSelectMode`.
- Color as RGBA `[u8;4]` keeps the wire dumb; the picker paints it as the bottom
  strip. Label is free text rendered with the same text-texture path the MRU
  uses for titles (`Thumbnail::title_texture`, `src/ui/mru.rs:325`).
- `decorations` is a side map so callers can pass only the windows they want to
  annotate.

## State & server plumbing

- `src/niri.rs`: add `pub pick_windows: Option<async_channel::Sender<Option<Vec<MappedId>>>>`
  next to `pick_window` (init `None` at `src/niri.rs:2619`). Add
  `pub window_picker_ui: WindowPickerUi` next to `window_mru_ui`
  (`src/niri.rs:394`), constructed at `src/niri.rs:2422`.
- `src/ipc/server.rs`: new `Request::PickWindows { .. }` arm modeled on
  `PickWindow` (`:343`): `async_channel::bounded(1)`, `insert_idle` to open the
  picker UI with the resolved window list + decorations + mode and stash `tx`,
  then `rx.recv().await`. On `Some(ids)` → `Response::PickedWindows(ids.map(get))`;
  on `None`/recv-error → `Reply::Err("window pick cancelled")`.
- `KeyboardFocus`: add `Picker` variant (`src/niri.rs:524`); mirror the `Mru`
  arms (`:673`, `:685`, `:1153`, `:4000`). `is_locked`/grab predicates that
  currently check `window_mru_ui.is_open()` (`src/niri.rs:3255`, `:3335`) also
  check the picker.

## New UI module: `src/ui/window_picker.rs`

Modeled on `mru.rs`, reusing where sensible:

- **Reuse directly**: `Thumbnail` rendering approach (live
  `LayoutElementRenderElement`, clipped surface, border), `TextureBuffer` title
  texture path, `SolidColorBuffer` for backdrop + the new bottom color strip,
  the render-element enum pattern (`ThumbnailRenderElement` /
  `WindowMruUiRenderElement`), animation helpers (`advance_animations`,
  `render_offset`). Where a helper in `mru.rs` is private but generic
  (thumbnail layout math, title texture), lift it into a shared spot (e.g.
  `src/ui/thumbnail.rs` or `render_helpers`) and have both call it — but only if
  cheap; otherwise copy, to keep merge isolation.
- **New**: an explicit ordered window list (not MRU order), a per-tile
  `label`/`color`, a multi-select `selected: Vec<MappedId>` (selection order),
  and a `mode: Single | Multi`.

Sketch:

```rust
pub struct WindowPicker {
    output: Option<Output>,
    items: Vec<PickerItem>,      // { window, decoration, thumbnail }
    cursor: usize,               // highlighted item
    selected: Vec<MappedId>,     // multi: toggled set in selection order
    mode: PickSelectMode,
}
pub struct WindowPickerUi { /* open/closed state, anim, render caches, like WindowMruUi */ }

impl WindowPickerUi {
    pub fn open(&mut self, output, items, mode, sender_token);
    pub fn is_open(&self) -> bool;
    pub fn move_left/right(&mut self);
    pub fn toggle_current(&mut self);          // multi
    pub fn confirm(&mut self) -> Vec<MappedId>; // single: [cursor]; multi: selected
    pub fn cancel(&mut self);                   // -> None down the channel
    pub fn render(&self, renderer, output) -> Vec<WindowPickerUiRenderElement>;
    pub fn advance_animations(&mut self, ...);
    pub fn are_animations_ongoing(&self) -> bool;
}
```

Rendering per tile (bottom strip): one extra `SolidColorRenderElement` sized to
the thumbnail width × strip-height at the tile's bottom, colored from
`decoration.color`; selection state shown by the existing border element plus a
checkmark/filled-strip treatment in multi mode.

## Input handling (`src/input/mod.rs`)

The picker is keyboard-driven and modal (opened by IPC, not by a held modifier),
so it owns keys while open — same shape as the screenshot UI branches
(`screenshot_ui.is_open()` checks at `:919`, `:930`, etc.) and the MRU branch at
`:510`. Add an early branch: when `window_picker_ui.is_open()`, route input per
the interaction model above. Keybindings are **fixed for v1**
(arrows / `h` / `l` / `Home` / `End` / `Space` / `Enter` / `Esc`); honoring
config binds is a later option.

Closing (confirm or cancel) sends through the stashed sender and clears
`KeyboardFocus::Picker`, restoring previous focus exactly like `close_mru`.

### Interaction model (resolved)

Two distinct bits of state:

- **Cursor** — the single highlighted tile (keyboard focus), always exactly one,
  drawn with the focus-ring/border element.
- **Selection** — the set of tiles that will be returned. Single mode: implicit
  (whatever the cursor confirms). Multi mode: an independent toggled set, drawn
  with a distinct check/filled-strip treatment so "highlighted" reads
  differently from "chosen".

**Keyboard (both modes)**: `Left`/`Right` (and `h`/`l`) move the cursor (strip
auto-pans to keep it in view); `Home`/`End` jump to first/last; `Esc` cancels
(`None` down the channel, restore prior focus).

**Single mode**: `Enter`/`Space` confirm the cursor → returns `[cursor]`, closes.

**Multi mode**: `Space` toggles the cursor tile in/out of the selection (append
on, remove off; cursor stays put); `Enter` confirms → returns the toggled set
**in toggle order**, closes. Empty set is a valid `vec![]` result. **Commit is
keyboard-only by design** — no Done button or backdrop-commit affordance.

**Mouse (both modes)**: hover moves the cursor; scroll/drag pans the strip;
right-click or click outside any tile cancels.

**Mouse — single mode**: left-click a tile **confirms immediately** → returns
`[that]`, closes.

**Mouse — multi mode**: left-click a tile toggles it (same as `Space` on it) and
stays open; commit still requires `Enter`.

## Render & lifecycle integration (`src/niri.rs`)

Wire `window_picker_ui` everywhere `window_mru_ui` is wired:
- render pass (`:4299`),
- `advance_animations` (`:4072`),
- `are_animations_ongoing` (`:4616`),
- output-removed cancel (`:2982`),
- redraw/keyboard-focus predicates (`:3255`, `:3335`, `:1153`).

## File-by-file change list

| File | Change |
|---|---|
| `niri-ipc/src/lib.rs` | `Request::PickWindows`, `Response::PickedWindows`, `PickSelectMode`, `PickWindowDecoration` |
| `src/ipc/server.rs` | `PickWindows` handler (async_channel, insert_idle, await) |
| `src/ipc/client.rs` | CLI request mapping + result pretty-print |
| `src/cli.rs` | `Msg::PickWindows { select_mode, ids, ... }` subcommand |
| `src/niri.rs` | `pick_windows` sender, `window_picker_ui` field + ctor, `KeyboardFocus::Picker`, render/anim/predicate wiring |
| `src/ui/window_picker.rs` | **new** UI module |
| `src/ui/mod.rs` | `pub mod window_picker;` |
| `src/input/mod.rs` | modal key/pointer handling when picker open |
| (`src/ui/thumbnail.rs` or similar) | optional: lifted shared thumbnail/title helpers if extraction is cheap |

## Multi-select & return semantics

- `selected` is appended on toggle-on, removed on toggle-off → naturally
  selection order. Confirm returns it as-is.
- Single mode ignores `selected`; confirm returns `[items[cursor].id]`.
- Unknown/closed ids in the request are dropped at open time; if the list ends
  up empty, reply immediately with `Ok(PickedWindows(vec![]))` (nothing to pick).
- A window closing while the picker is open: drop it from `items`/`selected` and
  re-layout (hook into the existing window-closed path that already calls
  `cancel_mru` on output loss).

## Soft-fork posture

- Almost entirely additive: one new module, new enum variants, new struct
  fields, new match arms. The only edits to existing functions are the
  parallel-to-MRU wiring lines in `niri.rs`/`input/mod.rs`.
- The real upkeep cost is that `window_picker.rs` tracks niri's render-helper and
  thumbnail APIs, which upstream churns. Mitigation: keep the module thin and, if
  we lift shared helpers, lift them in a way that mirrors upstream names so
  re-syncs are mechanical.
- The IPC request/response is upstreamable as-is (a clean generalization of
  `PickWindow`); worth offering upstream to shrink the fork.

## Open questions

1. **Decoration ownership** — keep `color`/`label` fully caller-supplied (dumb
   compositor) — assumed yes.
2. **Output** — show on the focused output only (v1) vs. caller-specified.
   Assume focused output.
3. **Empty-request behavior** — immediate empty reply vs. error. Assume empty
   `Ok`.
4. **Keybindings** — **resolved**: fixed for v1
   (arrows/`h`/`l`/`Home`/`End`/`Space`/`Enter`/`Esc`); honoring config binds is
   a later option.
5. **Title source** — caller `label` overrides, else fall back to the window
   title (reusing MRU title path).
6. **Mouse-only multi commit** — **resolved**: not provided; finishing a
   multi-select requires `Enter` (keyboard).
7. **Single-mode click** — **resolved**: left-click confirms immediately.

## Phasing

- **M1**: IPC types + server plumbing + minimal module that renders the strip
  (no labels/colors) with single-select confirm/cancel. Proves the round-trip.
- **M2**: multi-select + selection-order return + bottom color strip + labels.
- **M3**: pointer interaction, animations polish, window-closed-during-pick
  handling.

## As built

M1–M3 shipped as planned; everything above is kept as the historical plan. This
section records where reality diverged. **Where the two disagree, this section
wins** — in particular the keybinding lists in `## Input handling` and
`### Interaction model (resolved)` are stale.

Landed in `a388cae8` (IPC), `d93190c0` (UI module), `faadf63c` (scale control),
`5d346c7e` (Tab binds), then the search work in `9b7f4d0a`, `c0ab3c9b`,
`45bd4c36`, `a542e779`.

### Matched the plan

The IPC shape, the deferred-reply dance, `KeyboardFocus::Picker`, the
cursor-vs-selection split, selection-order return, empty-request handling, and
the full mouse model (hover moves the cursor; left-click confirms in single mode
and toggles in multi; click outside cancels) all landed as written.

### Diverged

- **Live title search**, not in the plan at all. Typing filters the strip;
  whitespace-separated terms match order-insensitively against the label (else
  the window title, snapshotted at open time), case-insensitively. Filtered-out
  items keep their index in `items` and are skipped when laying out, so ids, the
  multi-mode selection and caller order survive an edit to the query. The cursor
  snaps to the nearest surviving match rather than jumping to the front. The
  query renders as a centered line at the top with a steady caret; nothing is
  drawn for an empty query.
- **Keybindings**, reshaped by the search field. Superseding open question 4:
  `Left`/`Right` and `Tab`/`Shift+Tab` move the cursor, `Home`/`End` jump to
  first/last, `Enter` (and `KP_Enter`) confirms, `Esc` cancels. `h`/`l` are
  **gone** — they can't coexist with typing. `Space` types a space, so
  **`Ctrl+Space`** took over its old job (toggle in multi, confirm in single).
  `BackSpace`, `Ctrl+BackSpace`, `Ctrl+W` and `Ctrl+U` edit the query. Binds are
  still fixed, not config-driven.
- **Key handling lives in `src/ui/window_picker.rs`**, not `src/input/mod.rs` as
  the file-by-file table says. `input` keeps only the intercept branch that
  forwards to `window_picker::handle_key(&mut State, ..)`. This was done for the
  soft-fork posture: it took the fork's footprint in `input/mod.rs` — one of the
  files upstream churns most — *below* where it started, 39 lines out for 3 in.
- **The picker owns its own key repeat.** It intercepts keys before they can
  become binds, so `bind_repeat_timer` never saw them and nothing repeated,
  arrows included. `start_key_repeat`'s timing is duplicated rather than
  generalized, deliberately: generalizing meant editing upstream's repeat path
  and the `Niri` field behind it. Cost on shared files is one field
  (`window_picker_repeat_timer`), one line in `close_window_picker`, and one in
  the picker's release branch. Cancellation needs both hooks — a window vanishing
  can cancel the pick while a key is still held, and that release then takes the
  normal path rather than the picker's.
- **IPC gained `scale`** (`faadf63c`): thumbnail size as a fraction of each
  window's real size, `None` or `<= 0` meaning the default heuristic. Always
  clamped to stay within the output.

### Not done

- **No shared thumbnail/title helper was lifted.** The optional
  `src/ui/thumbnail.rs` extraction was declined; `window_picker.rs` carries its
  own copies. Copying kept merge isolation, which is what the plan said to prefer
  when extraction isn't cheap.
- **No reusable text-input component.** The edit model and keysym dispatch are a
  marked section at the end of `window_picker.rs` rather than their own module.
  Deferred until a second consumer exists to define the API — notably whether it
  needs a movable caret, which the picker structurally can't expose since it
  binds `Left`/`Right`/`Home`/`End` to strip navigation.
- **Config-driven binds** remain a later option, as originally scoped.
