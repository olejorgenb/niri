# Plan: dynamic window rules

Status: **M1 and M3 done** on `feat/dynamic-window-rules` (see "M1 as
built" and "M3 as built" below), except M3 step 5, which waits for the user
to try it; M2 open. Written 2026-10-16 against `3e366c1b`
(`piri-v26.04`). Implements `prose/idea/2026-10-16-dynamic-window-rules.md`;
read that first for the concept and the decisions behind it.

## Context for a fresh session

- **piri** is the user's soft fork of niri. Read `prose/README-fork.md`
  ("Writing code here"): additive over refactoring, one call per fork touch
  inside upstream functions, no changes to widely used upstream signatures.
- Repo conventions: `AGENT.md` (architecture, "Implementing a New Action"
  checklist, build/test commands). MSRV 1.85. `cargo fmt` needs nightly.
- **Workflow:** create `feat/dynamic-window-rules` from `piri-v26.04`. Commit
  per step. The user pushes and merges with `--no-ff`. Check the current
  branch before every commit: the user switches branches in the shared
  checkout.
- `feat/open-floating-toggle` (`66fc7b8c`) is the superseded first attempt:
  one `Niri` flag OR-ed into the `compute_open_floating` call sites. Don't
  build on it. Its integration test (`src/tests/open_floating_toggle.rs`) is a
  usable template for the M1 tests.
- **Line numbers are anchors at `3e366c1b` and will drift.** Grep by symbol.

Commands:

```sh
cargo build
cargo clippy --all --all-targets
cargo test --all --exclude niri-visual-tests -- --nocapture
cargo test --all --exclude niri-visual-tests -- <test_name> --nocapture
RUN_SLOW_TESTS=1 PROPTEST_CASES=20000 cargo test --all --exclude niri-visual-tests --release layout
cargo +nightly fmt --all
```

## Agreed decisions (from the idea doc)

| Question | Decision |
|---|---|
| Primitive | Named window rules, set and unset over IPC. A match-less rule is a mode. |
| Lifetime | Persistent until unset or niri exits. No lease, no persistence across restarts. |
| Rule body | Window-rule KDL, parsed by niri-config. All properties and matchers work. |
| Precedence | config rule with `match`/`exclude` ▶ dynamic rule ▶ config rule without either ▶ app request / heuristics. |
| Timing | No snapshot. A dynamic change recomputes rules for all windows, like a config reload. |
| Tiled placement | One new property, `open-column "right"\|"left"\|"focused"`. Inside a column, the fork's existing `column-insertion-position "top"\|"bottom"` (default bottom) decides where; it has no effect for a new column. Agreed 2026-10-16; replaces the earlier `open-side`. |
| One-shot | Included. `--oneshot` removes the rule when the first window it matches is mapped. "Matched" means its matchers match. No timeout. Known v1 race: an already-starting window or a dialog can take a match-less one-shot. |
| Per-launch rules (pid, activation token) | Not planned for now. |
| `open-column "focused"` on a fullscreen column | If the focused column's active tile is fullscreen or maximized-to-edges (pending sizing mode not normal), fall back to a new column. In the spirit of the `Auto` path not stealing focus from a fullscreen window. Agreed 2026-10-16. |
| "Focused" in `open-column "focused"` | The column focused when the window *appears* (map), not when the rule was set. Arm, move focus, launch ⇒ the window joins the new focus. Agreed 2026-10-16. |
| Dialogs and one-shot rules | Up to the rule. New matcher `has-parent=true\|false` (an `xdg_toplevel` parent, which is what niri already treats as a dialog). Not named "dialog": Wayland has no window type, and niri doesn't implement xdg-dialog-v1. |

## Decisions made in this plan (agreed 2026-10-16)

| Question | Decision |
|---|---|
| IPC shape | Two `Action`s, `SetWindowRule { name, rule, oneshot }` and `UnsetWindowRule { name }`, so `niri msg action …` works and the hold-key daemon sends them over a kept-open socket. Listing is a `Request` (M2). |
| CLI arguments | Positional: `niri msg action set-window-rule hold-float 'open-floating true'`. |
| Bindable in config | No: `#[knuffel(skip)]`, like the label actions. A bind can `spawn` `niri msg`. Parsing a nested rule out of a bind argument at config load isn't worth it for v1. |
| Order among dynamic rules | Setting a name moves it to the end, so the most recently set dynamic rule wins among dynamic rules. |
| Unset of an unknown name | Succeeds (idempotent). Clients unset on startup to clean up after a crash. |
| No dynamic rules set | The effective rule list is the config list **unchanged**, so behaviour without dynamic rules is byte-for-byte upstream. The reordering in the precedence rule only happens while a dynamic rule exists. |
| Reordering wart (accepted, agreed 2026-10-16) | A global config rule written *after* a specific one, setting the same property, wins today but loses while any dynamic rule exists. Not expected to matter in practice; a docs note, and revisit if it bites. A proper fix would be specificity by how much of the window's identity a rule names (Notion's class/role/instance lookup in `ioncore.getwinprop`). |
| Invalid rule body | Rejected by `validate_action` with the parse error, so `niri msg` prints it and nothing changes. |

## Interfaces

### niri-ipc (`niri-ipc/src/lib.rs`)

```rust
/// Set a dynamic window rule, replacing any rule with the same name.
SetWindowRule {
    /// Name of the rule. Setting the same name again replaces it.
    #[cfg_attr(feature = "clap", arg())]
    name: String,
    /// Body of the rule, as inside a `window-rule { }` config section.
    #[cfg_attr(feature = "clap", arg())]
    rule: String,
    /// Remove the rule when the first window it matches is mapped.
    #[cfg_attr(feature = "clap", arg(long))]
    #[serde(default)]
    oneshot: bool,
},
/// Remove a dynamic window rule. Does nothing if no rule has this name.
UnsetWindowRule {
    #[cfg_attr(feature = "clap", arg())]
    name: String,
},
```

M2 adds `Request::WindowRules` returning `Response::WindowRules(Vec<DynamicWindowRule>)`
with `DynamicWindowRule { name: String, rule: String, oneshot: bool }` (the
body as given),
and `Event::WindowRulesChanged { rules: Vec<DynamicWindowRule> }`.

### niri-config

- `binds.rs`: `#[knuffel(skip)] SetWindowRule { name: String, rule: WindowRule, oneshot: bool }`
  and `#[knuffel(skip)] UnsetWindowRule(String)`, with `From<niri_ipc::Action>`
  arms. The `From` conversion parses the body and falls back to
  `WindowRule::default()` on error, the same pattern as the label colour:
  `validate_action` has already rejected bad input.
- `window_rule.rs`: `pub fn parse_window_rule_body(body: &str) -> Result<WindowRule, miette::Report>`.
  Wrap the body as `window-rule {\n<body>\n}`, decode it with knuffel into a
  small wrapper with `#[knuffel(children(name = "window-rule"))] rules: Vec<WindowRule>`,
  and require exactly one rule. That rejects a body that closes the brace and
  adds more nodes: other node names fail to decode, extra `window-rule` nodes
  fail the count. Check whether `WindowRule`'s decode needs parse context
  (`parse_with_context` in `lib.rs`); if a field does, set the same context.

### Compositor

- `src/niri.rs`, on `Niri` (fork fields, next to other fork fields):
  - `dynamic_window_rules: Vec<DynamicRule>`, with
    `DynamicRule { name: String, rule: WindowRule, oneshot: bool }` defined in
    the new module
  - `effective_window_rules: Rc<[WindowRule]>`, the list the compositor
    resolves against. An `Rc` so call sites can clone it cheaply before
    borrowing `self` mutably.
- New module `src/window/dynamic_rules.rs` *(fork code lives here)*:
  - `fn build_effective_rules(config: &[WindowRule], dynamic: &[DynamicRule]) -> Rc<[WindowRule]>`:
    if `dynamic` is empty, the config list as is. Otherwise: config rules with
    no `matches` and no `excludes`, then the dynamic rules in order, then the
    remaining config rules, each group in config order.
  - `impl Niri { fn set_dynamic_window_rule(..), fn unset_dynamic_window_rule(..), fn rebuild_effective_window_rules(&mut self) }`.
    Set/unset rebuild and then call the existing
    `Niri::recompute_window_rules()`.
- **The four read sites** switch from `config.window_rules` to
  `effective_window_rules`, one line each:
  - `send_initial_configure` (`src/handlers/xdg_shell.rs:1051`)
  - `update_window_rules` (`src/handlers/xdg_shell.rs:1383`)
  - `Niri::refresh_window_rules` (`src/niri.rs:4100`)
  - `Niri::recompute_window_rules` (`src/niri.rs:6404`)
- **Config reload:** in the reload path where `window_rules_changed` is set
  (`src/niri.rs:1553`), call `rebuild_effective_window_rules()` before the
  existing `recompute_window_rules()` (`:1674`). Also build it once in
  `Niri::new`.
- **One-shot consumption:** `Niri::consume_oneshot_window_rules(&mut self, window: &Mapped)`
  in the new module removes every one-shot rule whose matchers match the
  window, then rebuilds and recomputes if anything was removed. Called with
  one line in the map path of `src/handlers/compositor.rs`, right after
  `layout.add_window(..)`. Matching needs `window_matches`
  (`src/window/mod.rs:404`, private): make it `pub(crate)` and copy the ~10
  lines of match/exclude/`at-startup` logic from
  `ResolvedWindowRules::compute` into a `rule_matches` helper, labelled as a
  copy of that loop.
- `src/input/mod.rs`: two dispatch arms calling the `Niri` methods.
- `src/ipc/server.rs`: `validate_action` arm that runs
  `parse_window_rule_body` and returns the miette report as a string, plus
  a non-empty name check.

## Implementation steps

### M1: dynamic rules over IPC

1. **niri-config: rule-body parser** and unit tests: a valid body, matchers,
   an unknown property (error), a body that closes the brace and opens
   `binds { }` (error), an extra `window-rule` (error).
2. **IPC and config actions**: `niri-ipc` variants, config variants and `From`
   arms, `validate_action`.
3. **Storage and effective list**: `src/window/dynamic_rules.rs`, `Niri`
   fields, `Niri::new`, the config-reload hook. Unit tests for
   `build_effective_rules`: empty dynamic ⇒ identical list; ordering of global,
   dynamic and specific; `exclude`-only counts as specific.
4. **Read sites and dispatch**: the four one-line switches, the
   `input/mod.rs` arms.
5. **Integration tests**, `src/tests/dynamic_window_rules.rs` (Fixture +
   `do_action`, like `open_floating_toggle.rs`):
   - set `open-floating true` ⇒ a new window floats; unset ⇒ the next tiles;
   - a config rule `match app-id="keep-tiled"` with `open-floating false`
     beats the dynamic rule (needs an app-id setter on the test client; add
     one beside `set_title` in `src/tests/client.rs` if missing);
   - a global config `window-rule { open-floating false; }` loses to the
     dynamic rule;
   - a placement-only dynamic rule keeps global house style: a global config
     `geometry-corner-radius` still applies to a window opened under a
     dynamic `open-floating true` (merging is per property);
   - setting the same name twice replaces; unsetting an unknown name is fine;
   - a live property (`opacity 0.5`) applies to an already mapped window and
     goes away on unset;
   - config reload keeps the dynamic rules.
6. **One-shot**: the consumption hook and `rule_matches`, with tests:
   - a match-less one-shot `open-floating true`: the first window floats and
     the rule is gone; the second window tiles;
   - a one-shot with `match app-id="x"`: a window with another app-id tiles
     and leaves the rule armed; the `x` window floats and uses it up;
   - a one-shot overridden by a specific config rule is still used up.
   Document that a one-shot rule only makes sense for `open-*` properties:
   its other properties apply until the window maps, then vanish with it.
7. **`has-parent` matcher**: an ordinary matcher, usable in config rules too.
   - `niri-config/src/window_rule.rs`: `#[knuffel(property)] pub has_parent: Option<bool>`
     on `Match`, appended after `at_startup` to keep the diff at the end of
     the struct.
   - `window_matches` (`src/window/mod.rs`): one arm comparing
     `window.toplevel().parent().is_some()`, modelled on `is_urgent`.
   - `parent_changed` (`src/handlers/xdg_shell.rs:918`): call
     `self.update_window_rules(&toplevel)` first, as `title_changed` does, so
     the matcher follows a parent set after creation.
   - Tests (the test client already has `set_parent`, `src/tests/client.rs:368`):
     a config rule with `has-parent=true` applies to a child window and not
     its parent; a match-less one-shot with `has-parent=false` is
     not used up by a dialog.
8. **Docs**: a "Dynamic window rules" section in
   `docs/wiki/Configuration:-Window-Rules.md` (precedence, timing,
   hold-key example) and the actions in the IPC docs. State:
   - the reordering wart (above);
   - `open-column "focused"` (M3) means focused when the window *appears*,
     not when the rule was set;
   - a rule mixing destination and placement is read at two moments:
     `open-on-*` at the initial configure, floating and placement at map;
   - rule names are one shared namespace; use `<client>-<purpose>`.

M1 alone delivers hold-to-float, click-to-arm one-shot placement, and every
existing `open-*` property as a mode.

#### M1 as built (2026-10-17)

Where the code differs from the interfaces above:

- **One `Niri` field**, `dynamic_window_rules: DynamicWindowRules`
  (`src/window/dynamic_rules.rs`), holding the dynamic rules and the effective
  list as a plain `Vec`. Read sites call `.effective()`, which returns
  `&[WindowRule]`: borrowing one `Niri` field while mutating `layout` or
  `unmapped_windows` is fine, so no `Rc` was needed.
- **`window_matches` stays private.** `dynamic_rules` is a child module of
  `src/window/`, so it can call it.
- **`has-parent` reads `role.parent`**, not `toplevel().parent()`. The
  latter takes the surface state lock that `ResolvedWindowRules::compute`
  already holds, and deadlocks. Same trap for any future matcher: read from
  the `role` argument.
- **The config `Action` boxes the rule** (`rule: Box<WindowRule>`); unboxed,
  clippy's `large_enum_variant` fires (over 1 KB).
- `parse_window_rule_body` returns `Result<WindowRule, String>` with the
  miette diagnostic rendered without colour, because the niri crate has no
  direct `miette` dependency.
- Tests: `src/tests/dynamic_window_rules.rs` has a `map_window(f, client, app_id, parent)`
  helper; parent and child must come from the same client.

### M2: listing and event

1. `Request::WindowRules` / `Response::WindowRules`, and `niri msg
   window-rules` output (human-readable and `--json`).
2. `Event::WindowRulesChanged`, sent on set/unset. Adding it to
   `EventStreamState` (`niri-ipc/src/state.rs:34`) touches an upstream struct;
   do it as a new field and `EventStreamStatePart`, following `ConfigState`.
3. Tests: listing after set/unset; event-stream test if the existing tests
   have a pattern for it.

M2 is what a bar needs to show the active modes. It can wait until a bar
wants it.

### M3: tiled placement (`open-column`)

1. **Config**: `open_column: Option<OpenColumn>` (`Right`, `Left`, `Focused`)
   on `WindowRule` (`niri-config/src/window_rule.rs`), parsed like
   `column_insertion_position`; resolved field and merge arm in
   `ResolvedWindowRules` (`src/window/mod.rs`).
2. **Layout**: no signature changes. In `Workspace::add_tile`'s `Auto` arm
   (`src/layout/workspace.rs:615`), in the non-floating branch, one call into
   a fork method that reads `tile.window().rules()` (already on
   `LayoutElement`) and picks:
   - `left` ⇒ `scrolling.add_tile(Some(active_column_idx), ..)`;
   - `right`, or unset ⇒ today's `add_tile(None, ..)`;
   - `focused` ⇒ `add_tile_to_column(active, idx, ..)`, with `idx` from
     `rules().column_insertion_position.unwrap_or(Bottom)`: `Some(0)` for
     top, `None` (append) for bottom. Same resolution as
     `move-window-to-column-*` (`src/layout/scrolling.rs:2007`), minus the
     inferred per-tile preference, which a new window doesn't have.
   - empty scrolling space ⇒ today's path;
   - `focused`, but the active tile of the focused column is fullscreen or
     maximized-to-edges ⇒ today's path (new column). `Workspace` already has
     `is_active_pending_fullscreen()`; check whether it covers
     maximized-to-edges too, or check the tile's pending sizing mode.
   `open-maximized` is ignored when joining a column. `NewColumnAt` and
   `NextTo` (dialogs) are untouched. `open-on-workspace` reaches the `Auto`
   arm through `MonitorAddWindowTarget::Workspace { column_idx: None }`
   (`src/layout/monitor.rs:495`), so placement works there too.
   Put the fork method where `collapsed_column.rs` puts its `ScrollingSpace`
   helpers, so it can reach the private column state.
3. **Tests**: layout tests in `src/layout/tests.rs` for each combination and
   the empty-workspace, floating and fullscreen-column cases, plus `focused` with
   `column-insertion-position "top"` (normal and tabbed); add `open_column`
   to the test window's rules in the proptest generator, next to
   `column_insertion_position` (`src/layout/tests.rs:410`), so fuzzing covers
   it; one integration test with a dynamic `open-column "focused"` rule.
4. **Docs**: `open-column` in `Configuration:-Window-Rules.md`; in the
   `column-insertion-position` section, replace "does not affect where new
   windows open" with how it applies to `open-column "focused"`.
5. **Request doc**: mark
   `prose/request/2026-09-25-open-window-into-focused-column.md` as done by
   this, and drop the niro `ADHOC` column join once the user has tried it.

Not in M3: configuring the first buffer with the joined column's width (the
request's "nice to have"). Without it, a joining window gets one extra
configure after mapping.

#### M3 as built (2026-10-17)

Where the code differs from the steps above:

- **The fork method lives in `src/layout/scrolling/open_column.rs`**, a child
  module of `scrolling` (one `mod open_column;` line in `scrolling.rs`), so it
  can reach `columns` and `active_column_idx`. `collapsed_column.rs` turned
  out to hold no `ScrollingSpace` methods; as a sibling module it can't see
  the private fields.
- `ScrollingSpace::add_tile_by_open_column(tile, activate, width, is_full_width)`
  replaces the `add_tile(None, ..)` call in `Workspace::add_tile`'s `Auto`
  arm: one changed line rather than an added one.
- **Window-side fallback, too.** The focused column's pending sizing mode
  covers both fullscreen and maximized-to-edges, as planned. In addition, a
  window that is itself pending fullscreen or maximized-to-edges
  (`open-fullscreen`, `open-maximized-to-edges`) opens in a new column:
  `Column::add_tile_at` clears the column's fullscreen and maximized state, so
  joining would silently drop the request. `TestWindowParams` can't start a
  window pending fullscreen, so only the column-side fallback has a layout
  test.
- Tests: `src/layout/tests/open_column.rs`, `open_column` in
  `arbitrary_rules()`, and
  `open_column_focused_joins_column_focused_at_map` in
  `src/tests/dynamic_window_rules.rs`.

### M4: hold-key client (outside niri)

A small daemon that keeps one IPC connection, sends `SetWindowRule` on key
press and `UnsetWindowRule` on release, and unsets its names at startup. It
reads the key from evdev or gets it from a key remapper. Lives in
`scripts/` or in niro, not in niri. Only a sketch here; it needs nothing more
from niri than M1.

## Rebase surface

| File | Touch | Cost |
|---|---|---|
| `src/window/dynamic_rules.rs`, `src/tests/dynamic_window_rules.rs` | new | free |
| `niri-ipc/src/lib.rs` | two `Action` variants (M1); a request, response, event and type (M2) | low |
| `niri-config/src/binds.rs` | two variants, two `From` arms | low |
| `niri-config/src/window_rule.rs` | parse helper and `has_parent` on `Match` (M1); `open_column` and its enum (M3) | low |
| `src/handlers/xdg_shell.rs` | two one-line read-site switches; one call in `parent_changed` | low |
| `src/handlers/compositor.rs` | one call after `add_window` (one-shot) | low |
| `src/window/mod.rs` | module declaration and a `has-parent` arm (M1); resolved fields and merge arms (M3) | low |
| `src/niri.rs` | two fields and initialisers, two read-site switches, one reload call | low–medium (hot file) |
| `src/input/mod.rs`, `src/ipc/server.rs` | dispatch and validate arms | low |
| `niri-ipc/src/state.rs` | new state part (M2) | medium (upstream struct) |
| `src/layout/workspace.rs` | one call in `add_tile`'s `Auto` arm (M3) | medium (layout is reworked upstream) |
| `src/layout/scrolling.rs` | one `mod open_column;` line (M3) | low |
| `src/layout/scrolling/open_column.rs`, `src/layout/tests/open_column.rs` | new (M3) | free |

## Risks

- **`WindowRule` decode needing context.** If some field needs parse context,
  the body parser has to set it up like `Config::parse` does. Found in step 1.
- **Borrowing in the read sites.** Holding `effective_window_rules` while
  mutating `self.niri.layout`; cloning the `Rc` at the top of each function
  avoids it.
- **Recompute cost per toggle.** One rule recompute over all windows per
  press and per release, as a config reload does. Fine for normal window
  counts; measure with tracy if a held key ever feels slow.
- **Upstream adds runtime rules or placement properties.** Check at each
  catch-up (semantic review, point 3 in `README-fork.md`).

## Open, not blocking

- Whether the hold-key daemon goes in `scripts/` or niro.
- A per-rule `force=true` to override specific config rules, if ever needed.
- **Deferred, not v1:** a per-window side table filled at initial configure.
  It would serve two fixes, built together if either problem shows up in
  practice:
  - the configure-time snapshot (idea doc, "Timing"), for the quick-tap
    resize;
  - one-shot *claiming*: the first window to get its initial configure after
    the rule was set claims it, instead of the first matching window to map.
    That stops a window launched *before* the click (a slow app still
    rendering) from taking the rule.
