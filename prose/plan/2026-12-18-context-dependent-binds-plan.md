# Plan (draft): context-dependent binds

Request: `prose/request/2026-12-18-context-dependent-binds.md`.

**Draft status.** Based on a shallow read of the bind path (no prototype, no
build). File and line references are from piri `c1a358df` and will drift.
Every decision below is a starting point, not settled. Revisit freely,
especially naming, precedence and the hotkey overlay.

## Approach

Give `Bind` an optional context. Compute the focus context once per input
event. Filter and order the bind list by it in `make_binds_iter`, so
`find_configured_bind` (about 20 call sites) stays untouched.

## Step 1: mechanism (one commit)

- `niri-config/src/binds.rs`: add `BindContext` (closed enum) and
  `context: Option<BindContext>` on `Bind`. Parse the property next to
  `repeat` / `cooldown` (`~:954`). Placeholder spelling: `when="..."`.
- Duplicate detection (`~:886`): key the `seen_keys` map on (key, context).
  Same key under different contexts is fine; a true duplicate still errors.
- Add `context: None` to the existing `Bind { .. }` literals (config tests,
  `src/input/mod.rs`, `recent_windows.rs`). A `Default` or constructor may
  avoid most of the edits.
- `src/input/mod.rs`: `make_binds_iter` (`:5374`) takes the current context
  set. It yields matching context binds first, then unconditional binds, so a
  context bind beats an unconditional one on the same key.
- Pass the context from the three callers (keys `:541`, pointer `:3086`,
  wheel `:3454`). Context is empty while the MRU UI or overview is open.
- Unit tests, modelled on `bindings_suppress_keys`: context bind intercepts
  only inside its context; forwards outside; unconditional bind on the same
  key still applies outside; release after a context-flipping press is
  suppressed. Config tests for the duplicate rules.

## Step 2: collapse contexts (one commit)

- `column-collapsed` and `window-collapsed` contexts.
- `Layout::focus_context()` (`src/layout/mod.rs`) reading the active
  workspace's active column: `col.collapsed` and
  `col.is_tile_collapsed(active_tile_idx)`. The existing
  `is_window_collapsed` (`scrolling.rs:2471`) merges the two, so it can't be
  reused as is.
- Empty context when floating is active (collapse actions are no-ops there).
- Layout tests: context holds after `toggle-column-collapsed`, clears after
  restore, empty when floating.

## Step 3: polish (separate, optional)

- Hotkey overlay: skip context binds in `format_bind`
  (`src/ui/hotkey_overlay.rs:156`) so an action's key isn't mislabelled.
- Docs: wiki/config docs for the new property; a `default-config.kdl`
  comment, no active default.
- Our own config: `Return when="column-collapsed"` and
  `Return when="window-collapsed"` restoring the collapse.

## To check before or while building

- Key repeat: does the repeat timer re-evaluate the context per repeat? If
  not, a held `Enter` could repeat the restore.
- Keyboard focus on a collapsed strip: if niri already withholds it from the
  client, plain `Enter` reaches nobody there. The context is still needed to
  keep the bind off other windows.
- Whether `when=` as a string enum is the right shape, versus per-context
  flags or window-rule-scoped binds (see the request's open questions).

## Size and risk

Roughly 100-150 lines of non-test code, no layout or rendering changes.
Main risks: the mechanical `Bind` literal edits, and hotkey overlay
mislabelling. Mechanism (step 1) is generic and can go upstream on its own.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly).
