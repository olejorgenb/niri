# Idea: window properties

Status: **idea**. Written 2026-10-15, against `ac0889d6` (`piri-v26.04`).
Describes the feature and the decisions it needs. How to implement it is left
to a plan.

This is rung 3 of the attribution ladder in niro's
`prose/spec/project.md` §5 ("compositor-side per-window annotation"), there
called *tags*. It is renamed **properties** here: the values are key=value,
not set membership, and "tag" invites confusion with xdg-toplevel-tag, which
that sketch deliberately rejects.

## Problem

Programs and tools know facts about windows that the compositor doesn't, and
there is nowhere to put them:

- **What a window shows.** The motivating case: which agent session
  (claude, codex, pi) runs in a kitty window, so niro's history can answer
  "how much time did I spend in each session". agent-status knows the session
  and its window; niro knows the focus intervals; nothing joins them live.
- **What a window belongs to.** Project membership (niro `project.md`) is
  derived from workspace names today. Sticky ownership (rung 1) needs a
  per-window fact that survives moving the window.
- **Exact window identity for bridges.** The kitty label watcher (niro)
  maps a kitty OS window to a niri window by pid and focus correlation
  (labels plan, "Open, not blocking").

Today's substitutes, and why they fall short:

- **Each tool keeps its own store** keyed by niri window id (agent-status
  event logs, a planned `window_project` table). Every consumer has to know
  every store, join on ids that are only unique within one niri instance,
  and reconstruct timelines from different clocks.
- **Labels with text.** Visible by design; using them as data puts noise on
  screen. Labels stay the *drawn* primitive.
- **Titles.** Rewritten constantly by shells and apps. Rejected as a data
  channel (too hacky).

What is wanted: **a small, generic key=value store on each window, held by
the compositor, set over IPC, and visible in IPC and the event stream.** niri
never interprets the values.

## The concept

A window has a map of **properties**: `key ▶ value`, both strings.

```
niri msg action set-window-property --id 42 agent-status.session 0b1c…
niri msg action unset-window-property --id 42 agent-status.session
niri msg windows
    …
    Properties:
      agent-status.session: 0b1c…
      project: niro
```

- **Not drawn.** Nothing on screen changes. (Showing a property is a job for
  window rules setting labels; see later milestones.)
- **Opaque.** niri stores and reports. It never parses a value or acts on a
  key, so the feature stays terminal- and tool-agnostic.
- **Keys are namespaced by convention**, dotted, owned by whoever sets them:
  `agent-status.session`, `kitty.tab`, `project`. Undotted keys are for the
  user and for shared, documented facts like `project`.

### Why the event stream matters most

niro's history daemon stores every event verbatim (`raw_event`), and
`WindowOpenedOrChanged` already carries the whole window. With properties in
the `Window` struct, **every property change is recorded with a timestamp, at
no extra cost.** "Window 42 had `agent-status.session=X` from t1 to t2"
becomes a query, and joining it with focus intervals is an overlap. No new
ingest, no clock skew, no second store.

## Semantics (proposed)

| Question | Proposal | Why |
|---|---|---|
| Value type | String only | CLI stays simple; regex matching in rules is natural; a writer that wants structure can store JSON. |
| Set | `SetWindowProperty { id, key, value }` | Mirrors `SetWindowLabel`. |
| Unset | `UnsetWindowProperty { id, key }` | Mirrors `UnsetWindowLabel`. Unsetting an absent key is not an error. |
| `id` omitted | The focused window, like labels | CLI parity. Programs should always pass an id; say so in the docs. |
| Lifetime | Dies with the window | Like IPC labels. A niri restart closes every window anyway. |
| Survives | Moves between workspaces/monitors, floating ▶ tiled, config reloads | It belongs to the window, not to a position. |
| No-op set (same value) | No event | Change detection compares the map. |
| Event | Reuse `WindowOpenedOrChanged` | Additive; existing consumers ignore the new field (`#[serde(default)]`). A dedicated event would be cheaper but adds a variant every client must learn. |
| IPC shape | `Window.properties: BTreeMap<String, String>` | Sorted, so the output is stable and change detection is a plain `!=`. |
| Limits | key ≤ 128 bytes, non-empty; value ≤ 4 KiB; ≤ 64 properties per window. Rejected in `validate_action()` | Every change re-sends the whole window to every event-stream client, so keep it small. The numbers are guesses. |
| Who may write | Anyone who can reach the socket | Same trust as every other IPC action. |

## Writers and addressing (context, outside niri)

niri's part is only the store. A property is useful only if a writer can name
the right window, and that problem lives outside niri:

- **The launcher knows the window.** `agent-status run` records the focused
  window at launch (`AGENT_STATUS_WINDOW_ID`); its hooks can call
  `SetWindowProperty` directly. Works today, but can't see kitty tabs.
- **The terminal knows.** A program emits an escape sequence (kitty user
  variable, `OSC 1337 SetUserVar`); a terminal bridge (niro's kitty watcher)
  forwards it. Works over ssh, sudo and containers, and **only the terminal
  knows which tab is visible**, so the bridge should publish only the active
  tab's properties and swap them on tab switch. This is what makes
  per-session time accounting correct with tabs.
- **The launch carries it (rung 2).** An activation token minted with a
  property payload; piri applies the properties to the window that redeems
  it, at map time. Covers daemon apps (Zed, browsers, single-instance
  terminals) where pids say nothing. Needs the token IPC from niro's
  `prose/idea/focus-on-open-consolidation-scope.md` §12.

## Consumers

- **niro history:** time per property value (per agent session, per project).
  Derived tables, or queries over `raw_event`.
- **Project membership (niro, rungs 1 + 3 merged):** at window open, niro's
  daemon sets `project=<slug>` from the birth workspace; reassigning is a
  `set-window-property`. The property is the live truth and history holds its
  timeline, so a separate `window_project` table becomes a derived index.
  Windows that existed before the daemon connected are adopted from their
  workspace on connect.
- **Palette / topbar:** filter and show by property.
- **Window rules (later):** see below.

## Milestones

1. **Store, IPC, event stream.** Actions, `Window.properties`, change
   detection, `niri msg windows` output, docs. Everything the time-tracking
   case needs.
2. **Rules set properties.** `window-rule { property "project" "niro"; }`.
   Precedence as for labels: an IPC property overrides a rule property with
   the same key; unsetting it shows the rule value again.
3. **Rules match properties.** `match property="agent-status.state=waiting"`
   (syntax open). Lets a property *drive* a label, border or opacity, for
   example a red label while an agent waits for confirmation, without the
   writer knowing about colours. Re-resolve rules when properties change.
   To avoid feedback loops, matching sees **IPC-set properties only**, never
   rule-set ones.
4. **Token-carried properties (rung 2).** With the activation-token IPC.

Column properties: not planned. Nothing asks for them yet.

## Open questions

1. **Name.** `property` (this doc) or `tag` (niro's spec)?
2. **Batch set.** One key per action means a writer that sets three keys
   emits three events. Worth a `SetWindowProperties { id, properties }` in
   M1, or wait until it hurts?
3. **Dedicated event.** `WindowPropertiesChanged { id, properties }` instead
   of re-sending the whole window. Only matters if writers churn (a status
   key updated on every tool call would). Measure in M1 before deciding.
4. **Status-like keys.** agent-status could mirror the session *state*
   (thinking/waiting/done) as a property, which is what M3 needs. That
   churns. Acceptable, given niro history already absorbs title spinner churn
   (and should dedupe), or should high-frequency keys be discouraged?
5. **Upstream.** Generic, small and additive, so it could be offered upstream
   as is. M3 (matching) is the part upstream would most likely want
   discussed first.
