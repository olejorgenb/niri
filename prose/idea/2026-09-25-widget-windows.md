# Idea: widget windows as a first-class concept

Status: **idea / open exploration**. Not a design. Written 2026-09-25, against
piri `518aae62`, while filing the three requests below. Untreaded territory:
the point is to name the question before the rule list grows by accident.

## The pattern

niro puts small, non-content windows into the scrolling strip
(`niro-widget`, niro repo `widget/`):

- `sep`: a thin separator column, optionally with stacked-letter text;
- `label`: a one-line heading stacked inside a column;
- `bg --split`: the side pads of `niro zen`.

They are ordinary `xdg_toplevel`s, so niri treats them as content. Every
difference from content costs something. Some are window rules today, some
are requests, some are client-side hacks:

| Wanted | Today |
|---|---|
| no border / focus ring | `border { off; }`, `focus-ring { off; }` rules |
| don't steal focus on open | `open-focused false` |
| fixed width/height without floating | min == max size, plus `open-floating false` or a post-map lock hack (niro `widget/src/wayland.rs`) |
| open inside the focused column | ADHOC IPC consume (niro `widget/src/niri.rs`); request `prose/request/2026-09-25-open-window-into-focused-column.md` |
| stay visible when the column is tabbed | request `prose/request/2026-09-25-exclude-window-from-tabs.md` |
| not a focus stop | request `prose/request/2026-09-25-skip-window-in-focus-navigation.md` |
| probably: not in MRU, window lists, overview search, screencast pickers, `niri msg windows` consumers… | nothing yet (niro filters by app-id prefix) |

Each row is reasonable alone. Together they describe **a different kind of
thing**, expressed as a pile of per-window exceptions that every config must
repeat and that can drift apart.

## Directions, from least to most change

### 1. Keep adding orthogonal rules (status quo)

What the three requests do. Pros: small, independent, upstreamable patches;
each rule is useful beyond widgets. Cons: the config burden grows, and every
*new* niri feature (the next navigation action, the next list) has to remember
to check N flags.

### 2. An umbrella rule: `widget true`

One window rule that implies the bundle (no border/ring, `open-focused false`,
tiled-with-fixed-size, skip navigation, exclude from tabs, hide from lists),
with the individual rules still available to override. Cheap on top of 1.
niri code checks `is_widget()`-style predicates in the places that care. The
concept gets a name without a new mechanism.

### 3. A client-declared role (protocol)

Let the client say "I am a widget", the way layer-shell lets a bar say "I am a
panel". Could be a tiny piri protocol, or an xdg-toplevel tag/app-id
convention. Pros: no config per widget; the widget carries its own
semantics. Cons: a new protocol (upstream is cautious); anything can claim the
role. The same trust model as app-id matching, but without the user opting in.

### 4. niri-managed widgets (absorb `niro-widget` into niri)

Separators and labels become **layout objects, not windows**: niri draws them
(solid fill, text), config or IPC creates them (`niri msg action add-separator
--text work`), and the layout knows what they are. Closer to how the tab
indicator, borders and the overview backdrop are niri-drawn.

- Pros: no client process per separator; exact semantics everywhere (never
  focused, never listed, never tabbed); layout-aware for free (a column heading
  *is* part of the column); no map-time races.
- Cons: the layout assumes tiles are windows (`LayoutElement`, `Tile<W>`), so a
  non-window tile is a deep change; niri grows text rendering/styling config;
  persistence and IPC visibility (niro sections derive groups from separator
  windows, niro `prose/plan/2026-06-17-niro-sections.md`); much harder to
  upstream than 1–2.

A middle ground: **column decorations**. A column-level property (`niri msg
action set-column-label --id … "work"`) that niri renders in a strip above the
column, like the tab indicator. That covers `label` without non-window tiles,
and only `label`.

### How bars fit (dms/waybar)

Bars use **layer-shell**: output-anchored surfaces with exclusive zones,
outside the workspace layout, with their own `layer-rule`s. The widgets here
are the missing counterpart: surfaces anchored to *layout positions* (between
columns, inside a column) instead of to output edges. Direction 3 or 4 is
effectively "layer-shell, but for the scrolling strip."

## Questions to settle first

1. **Which set of differences is real?** Collect it from actual use (the table
   above is a first draft). If it stays at 3–4 rules, direction 1 is enough.
2. **Do widgets need to be windows?** If nothing needs client-side rendering
   beyond fill + text + image, direction 4 becomes plausible. The `bg --image`
   pads push the other way.
3. **Where do niro's group/section semantics live?** Separator windows are
   niro's current source of truth for sections; a niri-native separator needs
   IPC that exposes it.
4. **Upstream appetite.** 1 and 2 look upstreamable; 3 and 4 likely remain
   piri-only.

## Suggested path

Land the three rules (direction 1) as independent patches: they are useful
anyway and tell us what the concept needs. Then decide between 2 (cheap) and
4 (deep), based on how many exceptions have piled up and whether any of them
must be niri-native.
