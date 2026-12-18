# Request: binds that are only active in a given focus context

Status: **request / proposal** (general-purpose; upstreamable). Written against
piri `c1a358df`, 2026-12-18. Motivating case: expand a collapsed column or
window with plain `Enter`. See `## piri fork note`.

## Summary

Let a bind declare a **context** it applies in. Outside that context the bind
doesn't exist: the key is not intercepted and goes to the focused client.

```kdl
binds {
    // Only while the focused column is collapsed: Enter restores it.
    Return when="column-collapsed" { toggle-column-collapsed; }
    // Only while the focused window is collapsed to a title row.
    Return when="window-collapsed" { toggle-window-collapsed; }
}
```

The `when=` spelling is a placeholder; see "Open questions".

## Problem / motivation

`toggle-column-collapsed` and `toggle-window-collapsed` (see
`prose/idea/2026-09-28-minimize-to-title-strip.md`) leave a window that is
visible but takes no keyboard input: it is a placeholder, and focus on it is
not delivered to the client. The natural key to bring it back is plain `Enter`
(or `Space`): you navigated onto the strip, you press the obvious key.

Today that is impossible. Binds are a static table (`niri-config/src/binds.rs`,
`Bind`: `repeat`, `cooldown`, `allow-when-locked`, `allow-inhibiting`, none of
which depend on focus). A bind on plain `Enter` is grabbed for every window,
so no client ever sees `Enter` again. The only workaround is a modifier chord,
which is exactly what the plain key was meant to avoid.

The same shape comes up elsewhere (plain keys that act only on a window niri
itself owns, or only in a mode):

- collapsed strips: `Enter` restores, `Delete` closes;
- widget windows (`prose/idea/2026-09-25-widget-windows.md`) that take no
  input: plain keys could act on them without stealing keys from real clients;
- the overview, where some plain keys already mean something niri-specific.

## Why the existing knobs don't fit

- `allow-inhibiting` is the client's decision (a shortcuts inhibitor), not
  niri's knowledge about the focused tile.
- Hardcoding `Enter`-restores-collapsed would work for this one case but is not
  configurable, and doesn't help the other cases.
- A niri "mode" (submap, as in sway/Hyprland) is a heavier mechanism, needs
  explicit enter/exit, and the user would have to remember to leave it. Here
  the context is *derived* from focus and changes by itself.

## Where interception happens today

`src/input/mod.rs`:

- `should_intercept_key` (`:4636`) runs in the keyboard filter. It calls
  `find_bind` (`:4720`) over all `bindings`, applies the screenshot-UI and
  shortcuts-inhibit overrides, and returns `Intercept(Some(bind))` or
  `Forward`. It is a free function: everything it knows arrives as parameters
  (`screenshot_ui`, `is_inhibiting_shortcuts`, ...).
- `find_bind` matches key + modifiers only.
- Collapsed state is queryable: `Layout::is_window_collapsed`
  (`src/layout/mod.rs:2303`); the column equivalent exists on the column.

So the data needed is in the layout, and the one place that decides
intercept-or-forward is a single function that already takes ambient state as
parameters.

## Proposed design

### Config

`Bind` gets an optional `context` (default: none = always active, as today).
Parsed with the other bind properties (`binds.rs:~954`, where `repeat`,
`cooldown`, ... are read).

A bind with a context is active only while the context holds *for the focused
tile*. Initial contexts, matching what exists:

| Context | Holds when |
|---|---|
| `column-collapsed` | the active column is collapsed |
| `window-collapsed` | the focused window is collapsed to a title row |

Contexts are a closed enum; more can be added as features need them (e.g.
`floating`, `overview-open`, `tabbed`), not a general expression language.

### Matching

Compute the focus context once per key event into a small bitset and pass it to
`should_intercept_key` as one more parameter, next to `is_inhibiting_shortcuts`.
`find_bind` skips binds whose context is not in the set.

**Resolution rule:** among binds for the same key, a context-bound bind that
matches beats an unconditional one; a context-bound bind that does not match
is invisible, so the unconditional one (or no bind: forward to client) applies.
That lets `Return` be restored-on-collapsed while `Mod+Return` stays
`spawn "terminal"`, and lets a user shadow a global bind only in a context.

### Config validation

- Duplicate detection (key + modifiers) must include the context: the same key
  may appear once per distinct context, plus once unconditionally.
- Binds with a context are not allowed `allow-when-locked` (they act on layout
  state, so they're not spawn binds anyway).

### Hotkey overlay

Context binds should not clutter the always-on list. Either list them under
their context, or hide them unless the context holds. Not needed for a first
version; decide when implementing.

### Key release

`suppressed_keys` already makes the release of an intercepted press follow the
press, so a context flip between press and release (the action itself ends the
collapsed context!) is safe: the release is suppressed because the press was.
Needs a test: `Enter` press restores the column, the release must not reach the
now-uncollapsed client.

## Open questions

- **Property name and syntax**: `when="column-collapsed"` vs a flag per context
  (`when-column-collapsed=true`) vs a nested block. A string enum scales best;
  multiple contexts on one bind (AND) is probably not needed at first.
- **Repeat**: with `Enter` held, the first press restores the column and the
  repeats then land on the (now expanded) client as plain `Enter`, because the
  context no longer holds. Either suppress repeats of a key whose press was
  intercepted (already how `suppressed_keys` works for the release), or accept
  it. Check what the current code does for repeats of an intercepted key.
- **Scope of "focused"**: keyboard focus, which is the active tile of the active
  workspace. With a collapsed strip focused this is unambiguous.
- **Per-window-rule alternative**: contexts could instead be window-rule
  properties (`match is-collapsed=true`, cf.
  `prose/idea/2026-10-16-dynamic-window-rules.md`), with binds scoped to a
  rule. More general, much bigger. The closed-enum design above doesn't
  preclude migrating to it later.

## piri fork note

The collapsed contexts only exist in the fork, so the first user is
fork-specific, but the mechanism (a `context` on `Bind`, one extra parameter to
`should_intercept_key`, a filter in `find_bind`) is generic and small. Keep the
mechanism separate from the collapse contexts, so the mechanism can go upstream
with contexts that exist upstream (e.g. `floating`).

Tests: `find_bind`/`should_intercept_key` are plain functions, so unit-test
them directly: context bind intercepts only when the context holds; otherwise
forwards; unconditional bind on the same key still wins outside the context;
release after a context-flipping press is suppressed. Config tests for
duplicate-key-with-different-context parsing and the error for a true duplicate.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly).
