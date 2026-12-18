# Plan: context-dependent binds

Request: `prose/request/2026-12-18-context-dependent-binds.md`. Where the two
differ (repeat, scope of "focused", where the filter lives), this plan wins.

**Status: implemented** as "Add when property to limit key binds to a
context" (step 1) and "Add column-collapsed and window-collapsed bind
contexts" (step 2). Tests pass, and it was tried by hand in a nested
session. File and line references are from piri `c1a358df`.

## What gets built

A bind can carry `when="<context>"`. It is active only while that context
holds for the keyboard focus; otherwise it does not exist and the key goes to
the client (or to an unconditional bind on the same key).

```kdl
binds {
    Mod+F                 { maximize-column; }
    Mod+F when="floating" { toggle-window-floating; }

    // Fork only (step 2):
    Return when="column-collapsed" { toggle-column-collapsed; }
    Return when="window-collapsed" { toggle-window-collapsed; }
}
```

Two steps: step 1 is the mechanism with the `floating` context, with nothing
fork-specific in it, so it can be proposed upstream as is. Step 2 adds the
fork's collapse contexts on top.

## Settled decisions

- **Spelling**: `when="..."`, a single string enum, one context per bind.
- **Key binds only.** `when` on a mouse, wheel or touchpad-scroll trigger is
  a config error. (A scroll bind makes its modifier set swallow all scroll
  events, in or out of context: `mods_with_binds`, `src/input/mod.rs:5287`.)
- **Context binds never repeat.** `when` forces `repeat` to false; explicit
  `repeat=true` with `when` is a config error. (`start_key_repeat`,
  `src/input/mod.rs:588`, re-runs the bind without re-checking anything, so a
  held `Enter` would toggle the collapse at the repeat rate.) Known cost: a
  floating-only nudge bind is tap-only. Allowing repeat later is additive.
- **`when` with `allow-when-locked` is a config error**: a context never
  holds while locked.
- **Precedence**: a context bind whose context holds beats an unconditional
  bind on the same key. One whose context does not hold is invisible. If two
  contexts hold at once, config order decides.
- **Contexts hold only while the layout has keyboard focus**, i.e.
  `niri.keyboard_focus` is `KeyboardFocus::Layout { .. }` (`src/niri.rs:525`).
  The layout's active tile stays put while a launcher, the lock screen, the
  screenshot UI, the overview, the MRU or the picker has the keyboard; a
  context read from the layout alone would steal their keys. Under the lock
  screen the key would be intercepted and then dropped
  (`src/input/mod.rs:735`), locking the user out.
- **Bind identity is (key, context)**, in both the duplicate check and the
  include merge.

## Step 1: mechanism + `floating` (upstreamable)

One commit, or two if the docs are easier to review apart.

### Config (`niri-config`)

- `binds.rs`: `BindContext`, a closed enum deriving `knuffel::DecodeScalar`
  (kebab-case values), with the single variant `Floating`. Add
  `context: Option<BindContext>` to `Bind` (`:27`).
- Parse `when` in the property loop (`:960`). After the loop:
  - trigger is not `Trigger::Keysym(_)` and `when` is set: error;
  - `allow-when-locked` and `when` both set: error;
  - `repeat=true` given explicitly and `when` set: error;
  - `when` set: `repeat = false`.
  Emit the errors on the `when` property node, as the `allow-when-locked`
  error does (`:1017`).
- Duplicate detection (`:886`): key `seen_keys` on `(Key, Option<BindContext>)`.
- Include merge (`lib.rs:231`): `new.key == bind.key && new.context ==
  bind.context`.
- Add `context: None` to the existing `Bind { .. }` literals: the dummy and
  result in `binds.rs`, the tests in `lib.rs` (18), `From<MruBind>` in
  `recent_windows.rs`. Explicit fields, no `Default`, to match upstream.

### Compositor

- `Niri::bind_contexts(&self) -> Vec<BindContext>` (`src/niri.rs`): empty
  unless `keyboard_focus` is `Layout { .. }`; then `[Floating]` if
  `layout.active_workspace()` has `floating_is_active()`
  (`workspace.rs:2048`). An empty `Vec` does not allocate.
- `order_by_context(bindings, contexts)` (`src/input/mod.rs`, next to
  `make_binds_iter`, `:5374`): a free function returning
  `impl Iterator<Item = &Bind> + Clone` that yields the binds whose context
  is in `contexts`, then the binds with no context.
- Keyboard call site (`:541`): compute `bind_contexts()` before
  `make_binds_iter` (which borrows `window_mru_ui` mutably), wrap its result
  in `order_by_context`, pass that to `should_intercept_key`.
  `should_intercept_key`, `find_bind`, `find_configured_bind`,
  `make_binds_iter` and the five pointer/scroll call sites are not changed:
  they can only match non-key triggers, which never carry a context.
- `context: None` on the remaining literals: screenshot UI (`:4678`),
  hardcoded (`:4743`), wheel (`:3440` area), overview (`:4983`), three in
  `src/ui/mru.rs`, six in the `src/input/mod.rs` tests.
- Hotkey overlay: `format_bind` (`src/ui/hotkey_overlay.rs:156`) skips binds
  with a context, so an action is not labelled with a key that only works in
  one context.

### Docs

- `docs/wiki/Configuration:-Key-Bindings.md`: a section for `when`, the
  `floating` context, the precedence rule, and the three restrictions (key
  binds only, no repeat, no `allow-when-locked`).

### Tests

- Unit (`src/input/mod.rs`, modelled on `bindings_suppress_keys`, `:5402`),
  driving `should_intercept_key` over `order_by_context`:
  - context bind intercepts with its context in the set, forwards without;
  - with an unconditional bind on the same key: the context bind wins inside
    the context, the unconditional one applies outside;
  - press with the context held, release with it gone: the release is still
    intercepted (`suppressed_keys`).
- Config (`niri-config`): same key with and without `when` parses to two
  binds; same key twice with the same `when` errors; `when` on a wheel
  trigger errors; `when` with `repeat=true` errors; `when` with
  `allow-when-locked=true` errors; `when` alone gives `repeat == false`; an
  include with `Mod+F when="floating"` keeps the earlier plain `Mod+F`.
- Integration (`src/tests/`), asserting on `niri.bind_contexts()` since the
  fixture has no key injection: `[Floating]` with a floating window focused;
  empty with a tiled window focused; empty while a layer-shell surface with
  exclusive keyboard interactivity is mapped over a focused floating window.
  (The lock screen takes the same `keyboard_focus` branch; no separate test
  unless the fixture can lock.)

## Step 2: collapse contexts (fork only, one commit)

- `BindContext::ColumnCollapsed` and `BindContext::WindowCollapsed`.
- `ScrollingSpace::active_column_collapsed()` and
  `active_window_collapsed()`: `col.collapsed` and
  `col.is_tile_collapsed(col.active_tile_idx)` for the active column, false
  with no columns. The existing `is_window_collapsed` (`scrolling.rs:2471`)
  merges the two and takes a window id, so it is not reused.
- `Workspace` forwards both, returning false when floating is active;
  `Niri::bind_contexts()` pushes the matching variants. Both can hold at once
  (collapsed tile in a collapsed column); config order then decides.
- A collapsed window already gets no keyboard focus (`src/niri.rs:1184`,
  focus is `Layout { surface: None }`), so plain keys bound here are taken
  from nobody, and no shortcuts inhibitor can be active.
- Docs: the two contexts in the fork's collapse section of the key-bindings
  wiki page, with the `Return` example.
- Tests:
  - layout (`src/layout/tests/collapsed_column.rs`, `collapsed_window.rs`):
    each query is true after its toggle, false after restore, false when
    floating is active;
  - integration (`src/tests/collapsed_column.rs`): `bind_contexts()` contains
    `ColumnCollapsed` after `toggle_column_collapsed()` and not after the
    restore;
  - config: `Return when="column-collapsed"` and
    `Return when="window-collapsed"` parse side by side.

## Checked, no action needed

- `keyboard_focus` is refreshed once per event-loop iteration
  (`src/niri.rs:817`), so it can lag by one dispatch. Either direction is
  harmless: a stale non-layout focus only makes the context empty, and a
  stale layout focus behaves like any existing bind pressed in that window.
- The client never sees a press that a context bind intercepted, so it does
  not repeat it either.

## Verify by hand after step 2

- `Enter` on a collapsed column restores it; the restored client does not
  receive an `Enter`. Holding the key does not re-collapse.
- With a collapsed column active, `Enter` in a launcher and at the lock
  screen prompt works normally.

## Size and risk

Roughly 100-150 lines of non-test code across both steps, no layout or
rendering changes. Main risk: the mechanical `Bind` literal edits conflicting
on rebase.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly).
