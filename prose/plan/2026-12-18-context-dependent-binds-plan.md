# Plan (draft): context-dependent binds

Request: `prose/request/2026-12-18-context-dependent-binds.md`.

**Draft status.** Second pass: the bind path was read end to end (no
prototype, no build). File and line references are from piri `c1a358df` and
will drift. Items under "Decisions to confirm" are recommendations, not
settled.

## Approach

Give `Bind` an optional context. Compute the focus context once per key
event. At the keyboard call site, filter and order the bind iterator by it,
so `find_configured_bind`, `make_binds_iter` and the pointer/scroll call
sites stay untouched.

## Findings that changed the plan

Read from the code; each one corrects the first draft or the request.

1. **Context must come from keyboard focus, not from layout state alone.**
   The layout's active tile stays the collapsed column while a launcher
   (layer-shell exclusive focus), the lock screen or the screenshot UI has the
   keyboard. A context read only from the layout would grab plain `Enter`
   there. Under the lock screen it is worse: the press is intercepted, then
   `do_action` drops it (`src/input/mod.rs:735`), so `Enter` never reaches the
   password prompt. Rule: the context set is empty unless
   `niri.keyboard_focus` is `KeyboardFocus::Layout` (`src/niri.rs:525`). That
   also covers the overview, MRU and picker, so no special cases for them.
2. **Key repeat does not re-evaluate anything.** `start_key_repeat`
   (`src/input/mod.rs:588`) clones the bind and re-runs `handle_bind` on a
   timer. `repeat` defaults to true, so a held `Enter` would toggle the
   column collapsed/restored at the repeat rate. The request's worry (repeats
   reaching the client) does not apply: the client never saw the press.
3. **A collapsed window already gets no keyboard focus**
   (`src/niri.rs:1184`): focus is `Layout { surface: None }`. So plain `Enter`
   reaches nobody on a strip, and no shortcuts inhibitor can be active there.
   The context is needed only to keep the bind off other windows.
4. **Config includes replace binds by key** (`niri-config/src/lib.rs:231`).
   Left as is, an included `Return when=...` would delete an earlier
   unconditional `Return` (and the reverse). Needs the same (key, context)
   identity as the duplicate check.
5. **Pointer and scroll binds don't fit.** Any wheel/touchpad-scroll bind
   makes its modifier set swallow all scroll events (`mods_with_wheel_binds`,
   `src/input/mod.rs:5287`, `:3419`), in or out of context. `make_binds_iter`
   has seven call sites, not three (`:541`, `:3086`, `:3454`, `:3541`,
   `:3686`, `:3716`). Restricting contexts to key binds avoids both.
6. **An empty enum can't be tested.** The first draft's step 1 added the
   mechanism with no contexts, so its tests had nothing to bind to. Step 1
   needs one real context.

## Decisions to confirm

- **Key binds only.** A context on a mouse/wheel/scroll trigger is a config
  error. Follows from finding 5. Lift later if a use shows up.
- **`floating` as the step 1 context.** Exists upstream, trivially derived
  (`floating_is_active`), and makes step 1 testable and upstreamable on its
  own.
- **Repeat stops when the context ends**, checked per repeat tick. Preferred
  over defaulting `repeat=false` for context binds (a default that depends on
  another property is surprising). `repeat=false` still works as usual.
- **`when="..."` single string enum.** Unchanged placeholder; one context per
  bind.
- **Precedence**: a matching context bind beats an unconditional bind on the
  same key; a non-matching one is invisible. Between two different contexts
  that both hold, config order wins (can't happen with the contexts planned
  here except `column-collapsed` + `window-collapsed`, see step 2).

## Step 1: mechanism + `floating` (one commit)

Config (`niri-config`):

- `binds.rs`: `BindContext` (closed enum, `Floating` only) and
  `context: Option<BindContext>` on `Bind`. Parse `when` next to `repeat` /
  `cooldown` (`~:954`).
- Errors: `when` on a non-keysym trigger; `when` together with
  `allow-when-locked` (never active when locked, per finding 1).
- Duplicate detection (`:886`): key `seen_keys` on (key, context).
- Include merge (`lib.rs:231`): compare (key, context).
- Add `context: None` to the `Bind { .. }` literals: 18 in `lib.rs` tests, 6
  in `src/input/mod.rs` tests, 3 in `src/input/mod.rs` (screenshot,
  hardcoded, overview), 3 in `src/ui/mru.rs`, the `From<MruBind>` in
  `recent_windows.rs`. Mechanical; no `Default`, to stay close to upstream's
  explicit literals.

Compositor (`src/input/mod.rs`):

- `State::bind_contexts()`: empty unless `keyboard_focus` is `Layout`; else
  asks the layout (step 1: floating active on the active workspace). A small
  bitset or `Option`-like set type next to `BindContext`.
- A free function `order_by_context(bindings, contexts)`: matching context
  binds, then binds with no context. Applied at the key call site only
  (`:541`), wrapping the `make_binds_iter` result before
  `should_intercept_key`. Other call sites can't match a context bind (key
  triggers only), so they need no change.
- `start_key_repeat`: for a bind with a context, the timer closure re-checks
  `bind_contexts()` each tick; if the context no longer holds it clears
  `bind_repeat_timer` and drops the timer.

Tests:

- Unit, modelled on `bindings_suppress_keys`: context bind intercepts only
  inside its context; forwards outside; unconditional bind on the same key
  applies outside and loses inside; release after a context-flipping press is
  suppressed.
- Config: same key under context + unconditional parses; true duplicate
  errors; `when` on a wheel trigger errors; include merge keeps both.
- Integration (`src/tests/`): context empty while a layer-shell surface has
  exclusive keyboard focus, and while locked.

## Step 2: collapse contexts (one commit, fork-only)

- `ColumnCollapsed` and `WindowCollapsed` variants.
- Layout query on the active workspace's active column: `col.collapsed` and
  `col.is_tile_collapsed(active_tile_idx)`. The existing
  `is_window_collapsed` (`scrolling.rs:2471`) merges the two, so it can't be
  reused as is. Both can hold at once (collapsed tile inside a collapsed
  column); config order then decides, which is acceptable.
- Empty when floating is active (collapse actions are no-ops there).
- Layout tests: context holds after `toggle-column-collapsed`, clears after
  restore, empty when floating.
- Integration test for the motivating case: `Enter` on a collapsed column
  restores it; the client receives neither press nor release; holding the key
  does not re-collapse.

## Step 3: polish (separate, optional)

- Hotkey overlay: skip context binds in `format_bind`
  (`src/ui/hotkey_overlay.rs:156`) so an action's key isn't mislabelled.
- Docs: `docs/wiki/Configuration:-Key-Bindings.md`; a `default-config.kdl`
  comment, no active default.
- Our own config: `Return when="column-collapsed"` and
  `Return when="window-collapsed"` restoring the collapse.

## Still to check while building

- `keyboard_focus` is refreshed once per event-loop iteration, so it can lag
  the layout by one dispatch. Confirm that is harmless here (collapse, then
  `Enter` in the same batch).
- After the restore, the client gets `wl_keyboard.enter` while `Enter` is
  still physically held. Same situation as any bind that moves focus; verify
  by hand that the client doesn't act on it.
- Removing an already-dropped timer token in `start_key_repeat` / the release
  path: hence clearing `bind_repeat_timer` in the closure above.

## Size and risk

Roughly 150-200 lines of non-test code, no layout or rendering changes.
Main risks: getting the focus rule wrong (finding 1) and the mechanical
`Bind` literal edits conflicting on rebase. Step 1 is generic and can go
upstream on its own.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly).
