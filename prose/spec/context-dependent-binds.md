# Spec: context-dependent binds (`when`)

Describes the feature as built. User-facing documentation is the "Binds for a
Specific Context" section of `docs/wiki/Configuration:-Key-Bindings.md`; this
file adds the rules, the reasons and what was left out.

Commits: "Add when property to limit key binds to a context" (mechanism and
`floating`, nothing fork-specific, can be proposed upstream) and "Add
column-collapsed and window-collapsed bind contexts" (fork only).

## Behaviour

A key bind can carry `when="<context>"`. It is active only while the context
holds. Otherwise it does not exist: the key goes to the focused client, or to
a bind on the same key without `when`.

```kdl
binds {
    Mod+F                 { maximize-column; }
    Mod+F when="floating" { toggle-window-floating; }

    Return when="column-collapsed" { toggle-column-collapsed; }
    Return when="window-collapsed" { toggle-window-collapsed; }
}
```

### Contexts

| Context | Holds when | Where |
|---|---|---|
| `floating` | the active workspace has a floating window focused | upstreamable |
| `column-collapsed` | the active column is collapsed into a strip | fork |
| `window-collapsed` | the active window is collapsed into a title row | fork |

Contexts are a closed enum (`BindContext` in `niri-config/src/binds.rs`), one
per bind. There is no expression language.

### Rules

1. **Contexts hold only while the layout has the keyboard focus**
   (`KeyboardFocus::Layout`). None hold while a layer-shell surface, the lock
   screen, the screenshot UI, the overview, the MRU or the window picker has
   it. Reason: the layout's active window does not change while those are up,
   so a context read from the layout alone would take their keys. Under the
   lock screen the key would be intercepted and then dropped, so a plain
   `Return` bind would block unlocking.
2. **Precedence.** On the same key, a bind whose context holds beats a bind
   without `when`, regardless of config order. A bind whose context does not
   hold is invisible. If two contexts hold at once (a collapsed window inside
   a collapsed column), config order decides.
3. **Identity is (key, context).** The same key may be bound once per context
   and once without. This applies to duplicate detection and to a later
   `binds` section (an include) replacing earlier binds.
4. **Key binds only.** `when` on a mouse, wheel or touchpad-scroll trigger is
   a config error. Reason: a scroll bind makes its modifier set swallow all
   scroll events, in or out of context.
5. **No repeat.** `when` forces `repeat` off; `repeat=true` with `when` is a
   config error. Reason: key repeat re-runs the bind without rechecking the
   context, so a held `Return` would toggle a collapse at the repeat rate.
6. **No `allow-when-locked`** together with `when`: a config error, since no
   context holds while locked (rule 1).
7. **Not in the hotkey overlay.** Binds with `when` are never shown as the key
   for an action, and the MRU does not derive its own binds from them.
8. **Release follows press.** A press intercepted by a context bind has its
   release suppressed even if the action ended the context.

Shortcut inhibitors and `allow-inhibiting` apply to context binds as to any
other bind. They cannot be active in the collapsed contexts, because a
collapsed window gets no keyboard focus; that is also why plain keys can be
bound there without taking them from a client.

## Design

- `Niri::bind_contexts()` computes the set of holding contexts, once per key
  event.
- `order_by_context()` in `src/input/mod.rs` filters and orders the bind
  iterator at the keyboard call site only. `find_configured_bind`,
  `make_binds_iter` and the pointer and scroll paths are unchanged; they
  cannot match a context bind, which is always a key bind.
- The collapsed contexts read `Workspace::is_active_column_collapsed()` and
  `is_active_window_collapsed()`, which are false while floating is active.
- Keyboard focus is refreshed once per event-loop iteration and can lag the
  layout by one dispatch. Harmless in both directions.

Rebase surface: one field on `Bind` plus `context: None` in about 30 existing
`Bind { .. }` literals (config tests, `src/input/mod.rs`, `src/ui/mru.rs`).
Those literals are where conflicts will come from.

## Tests

- Config (`niri-config/src/lib.rs`): `parse_bind_context`,
  `parse_bind_collapsed_contexts`, `parse_bind_context_errors`,
  `merge_binds_with_context`.
- Bind lookup (`src/input/mod.rs`): `bindings_with_context`.
- Layout queries: `active_column_collapsed_query`,
  `active_window_collapsed_query`.
- Headless compositor (`src/tests/`): `bind_contexts.rs`,
  `collapsed_column_bind_context`. These assert on `bind_contexts()`; the
  fixture cannot inject key presses.
- Checked by hand in a nested session on 2026-12-18: `Return` restores a
  collapsed column and a collapsed window without reaching the client; a held
  `Return` restores once; `Return` is untouched in a normal window, a
  launcher, the lock screen and the overview; `Mod+F` differs between tiled
  and floating.

## Left out

Not built; each is additive if wanted later.

- **Repeat for context binds.** Needs a per-tick context check in
  `start_key_repeat`. The cost today: a floating-only nudge bind
  (`move-floating-window`) is one step per tap.
- **Pointer and scroll binds with a context.** Needs the precomputed
  modifier sets (`mods_with_binds`) to become context-aware first.
- **More contexts**, e.g. `tabbed`, or contexts for niri's own UIs
  (`overview`), which would need rule 1 reworked.
- **Several contexts on one bind**, or negation.
- **Listing context binds in the hotkey overlay** under their context.
- **Binds scoped by window rule** (`match is-collapsed=true`, cf.
  `prose/idea/2026-10-16-dynamic-window-rules.md`): more general, much
  bigger. The closed enum does not preclude it.
- **Key injection in the test fixture**, so that the end-to-end cases above
  become automated tests. `on_keyboard` is generic over the input backend, so
  a fake backend in the fixture would do.

Seen while testing, unrelated to this feature: a nested niri ignores focus
loss of its window (`WinitEvent::Focus` in `src/backend/winit.rs`), so a
modifier held while the host moves focus away stays pressed and breaks every
bind until that key is tapped again.
