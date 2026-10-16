# Idea: dynamic window rules

Status: **idea**. Written 2026-10-16, against `6eb5d016` (`piri-v26.04`).
Describes the feature and the decisions made so far. How to implement it is
left to a plan.

## Problem

How a new window opens is decided by window rules, and window rules only live
in the config. There is no way to say "for a while, open new windows like
*this*":

- **Hold a key to float.** Hold a key, launch something, and it opens
  floating. Release, and windows tile again. The key is held by an external
  tool (not a niri bind: niri binds have no release event).
- **Longer-lived toggles.** "Everything floats until I switch it back", or
  "new columns go to the left for now".
- **Placement into the focused column**, see
  `prose/request/2026-09-25-open-window-into-focused-column.md`. As a mode it
  is the same problem as floating.

The first attempt, `feat/open-floating-toggle` (`66fc7b8c`, not merged), was
a `toggle-open-floating` action backed by one `Niri` flag. It works, but it
covers one property, and every further mode would need its own action and
flag.

### What vanilla niri can already do

Put `include optional=true "float-all.kdl"` last in the config, with a
match-less `window-rule { open-floating true; }` in that file, and rename the
file to toggle it. Since 26.04, a missing optional include is still watched,
so the config reloads when the file appears. That needs no fork code, but each
toggle reloads the whole config, a missing file logs a warning on every
reload, and it is too slow and too heavy for a held key.

## The concept

**A mode is a window rule set at runtime.** A dynamic rule is an ordinary
window rule, with the same KDL body as in the config, added and removed over
IPC. A match-less dynamic rule is a mode. A dynamic rule with a matcher is a
temporary per-app rule. Every `open-*` property (and any property added later)
can be toggled at runtime for free, and whatever is added as a rule property
is usable both from config and as a mode.

The existing `open-*` rules, for reference: `open-on-output`,
`open-on-workspace`, `open-maximized`, `open-maximized-to-edges`,
`open-fullscreen`, `open-floating`, `open-focused`
(`niri-config/src/window_rule.rs:24`–`:37`).

## The primitive

Named rules, set and unset over IPC:

```
niri msg action set-window-rule --name hold-float 'open-floating true'
niri msg action unset-window-rule --name hold-float
```

- **Named.** Setting a name again replaces the rule, so a client needs no ids
  and no state.
- **Persistent.** A rule lives until it is unset, or until niri exits. It does
  not survive a restart.
- **Body is window-rule KDL**, parsed by niri-config's own window-rule parser,
  so matchers and all properties come for free.
- **Listing and an event**, so a bar can show the active modes. Shape to be
  decided by the plan.

### One-shot rules

`set-window-rule --oneshot name body`: the rule is removed when the first
window it matches is mapped. This supports "click to arm the next window's
placement" without holding a key for as long as the app takes to start.

- **Used up at map**, because floating and placement are decided there.
  Using it up at initial configure would remove it before map reads it.
- **Matched** means its matchers match the window, even if a specific config
  rule overrides some of its values for that window.
- **Known v1 races:** a window that was already starting when the rule was
  set (a slow browser), or a dialog, can take a match-less one-shot rule. A
  matcher narrows it: `match app-id=…`, or the new `match has-parent=false`
  to keep dialogs out. `has-parent` checks for an `xdg_toplevel` parent,
  which is what niri already treats as a dialog; it isn't called "dialog"
  because Wayland has no window type. The later fix is to let the first
  window that gets its initial configure *after* the rule was set claim it,
  the same mechanism as the deferred snapshot below.
- **No timeout.** An armed rule that is never used stays until unset; the
  listing shows it.

Prior art: Notion's `oneshot = true` winprop (below).

### Speed

IPC is not the bottleneck. niri's IPC socket keeps a connection open and
handles many newline-delimited JSON requests on it
(`src/ipc/server.rs:194`). A hold-key daemon keeps one connection and sends a
line on press and on release. On niri's side a change is a few bytes of KDL
parsed plus a rule recompute: well under a frame.

## Decisions

### Precedence: specificity

```
config rule with match/exclude   ▶ beats
dynamic rule                     ▶ beats
config rule without match        ▶ beats
app request / heuristics
```

A mode is a temporary change to the *global defaults*, so it replaces them but
loses to per-app exceptions written on purpose (a widget that must join a
column, a Picture-in-Picture window that must float). Any rule with a `match`
or `exclude`, including `at-startup`, counts as specific.

Conflicts only arise when two rules set the *same* property. A mode setting
only `open-floating` and a config rule setting only `open-on-workspace` for
an app both apply.

Implemented by building the rule list in that order before
`ResolvedWindowRules::compute`. One semantic change: a global config rule
written *after* a specific one used to win on a shared property and no longer
does. Rare, but it goes in the docs.

### Timing: no snapshot (v1)

A dynamic-rule change is handled like a config reload: rules are recomputed
for every window, mapped or not.

Background: a window is *configured* when niri has sent the initial configure
(rules resolved, output, workspace and sizes chosen), and *mapped* when the
app commits its first buffer and niri adds it to the layout. The gap is the
app's first-frame time, usually 10–100 ms. Upstream already re-resolves rules
in that gap on title/app-id change and config reload, and accepts the result.

Worst cases when a dynamic rule changes inside the gap:

| Property | Effect | Severity |
|---|---|---|
| `open-floating` | sized for one layer at configure, placed in the other at map; one resize right after opening | cosmetic |
| `open-column` / `column-insertion-position` | position follows the map-time rule; joining a column may mean one resize | cosmetic |
| `open-on-workspace` / `open-on-output` | frozen at configure, the change is ignored | none |
| `open-maximized`, `-to-edges`, `open-fullscreen` | frozen at configure, the change is ignored | none |
| `open-focused` | read at map, follows the map-time rule | none |

Semantics for users: floating and placement follow the rule that is active
when the window *appears*. Holding the key until the window shows up always
works. A quick tap mostly means the rule doesn't apply, and occasionally a
half-applied resize.

Mapped windows follow the live dynamic set for their non-`open-*` properties
(opacity, borders…), which makes "hold a key to make everything transparent"
possible.

**Later, if the tap resize is annoying:** sample the dynamic rules when a
window gets its initial configure, keep that sample until it maps (a fork side
table keyed by surface), and use live config rules plus the sample meanwhile.
Do not freeze config rules: that would regress late title matching and the
late floating heuristic.

## New rule properties: tiled placement

The tiled counterpart of `default-floating-position`. One new property decides
*whether* the window joins a column; the fork's existing
`column-insertion-position` decides *where* in it:

```kdl
open-column "right"    // new column right of the focused one (today's behaviour)
open-column "left"     // new column left of the focused one
open-column "focused"  // join the focused column
```

- **Inside a column**, the position comes from `column-insertion-position
  "top" | "bottom"` (default bottom; top is the first tab in a tabbed column).
  That property (`73258e33`) so far only steered
  `move-window-to-column-left/right`; it now also applies to new windows
  joining a column, and its docs drop "does not affect where new windows
  open". For a new column, top and bottom are the same, so it has no effect.
- **One property, not two.** An earlier draft had a separate
  `open-side "before" | "after"`. With the in-column position coming from
  `column-insertion-position`, a side only matters for a new column, and
  joining a column and opening a new one are mutually exclusive.
- **Not covered:** "directly below the focused tile". It could become a third
  `column-insertion-position` value later, which would help moves too.

How they compose with the existing rules:

- **Layer first.** They only apply when tiled; a floating window ignores them.
- **Joining a column wins over full width.** Width belongs to the column, so
  `open-maximized` is ignored when joining one, the same way floating already
  ignores it.
- **Destination.** "Focused column" on a workspace that isn't focused means
  that workspace's active column.
- **Parent.** A dialog keeps its placement next to its parent (`NextTo`).

This replaces `open-in-focused-column` from the request doc.

## Prior art: Notion

Checked in `~/explore-src/notion` at `ed695634`.

- **Winprops** are Notion's window rules, matched on class, role and
  instance. `target = "<region>"` attaches a window to a named frame and
  `new_group = "<layout>"` creates a group for it (`handle_target_winprops`,
  `ioncore/manage.c:74`): the precedent for `open-column`.
- **Runtime rules.** Winprops are added by calling Lua
  `ioncore.defwinprop{…}`, which any Lua code can do at any time (bindings,
  notionflux). There is no removal, apart from:
- **`oneshot = true`.** `ioncore.getwinprop` removes the winprop the first
  time it matches (`ioncore/ioncore_winprops.lua:58`). Added 2005-08-26
  (`7d6d4bae`), undocumented, no users in the tree.
- **Default placement is the focused frame** (`clientwin_do_manage_default`,
  `manage.c:183`), i.e. Notion's default is `open-column "focused"`.
  `ioncore.exec_on(reg, cmd)` does *not* place into `reg`; it only picks the
  X screen and the working directory (`ioncore/exec.c`,
  `ioncore/ioncore_wd.lua:116`).
- **Per-launch placement** exists only as a contrib hack
  (`contrib/scripts/legacy/environment_placement_hook.lua`): launch with
  `ION_USE_WS=<frame>`, then a manage hook reads `/proc/<_NET_WM_PID>/environ`
  and attaches the window there. "There are a lot of apps that this will not
  work with."

## Possible extensions

- **`pid` matcher** (not planned for now). niri knows each client's pid. A launcher spawns the app,
  then sets a one-shot rule with `match pid=…`. Cheap; fails for apps that
  fork or reuse a running instance (as Notion's hack does).
- **Rules bound to an activation token.** niri's `spawn` already creates an
  xdg-activation token and passes it in `XDG_ACTIVATION_TOKEN`
  (`src/utils/spawning.rs:153`). `spawn --rule '…' -- cmd` could bind a rule
  to that launch. More robust than pids, but only for apps that present the
  token, and the token may arrive after the initial configure.

## Rejected alternatives

- **One action and flag per mode** (`feat/open-floating-toggle`): doesn't
  generalize; each new mode costs fork code.
- **Rule lifetime tied to the IPC connection (lease).** `niri msg` closes its
  connection immediately, so leases can't be the default, and as an opt-in it
  adds little: with a persistent connection, unset-on-release costs the same.
  A client cleans up after a crash by unsetting its names at startup.
- **Dynamic rules always win (merged last).** Breaks per-app needs encoded in
  config. A per-rule `force=true` can be added if ever needed.
- **One-shot as the *only* primitive.** Races on which window is next.
  Kept instead as an option on a named rule (see "One-shot rules"), where a
  matcher can narrow it.
- **Freezing all `open-*` decisions at initial configure.** Regresses
  upstream's late title matching and floating heuristic.

## Open

- Exact IPC shape: `Action` variants (bindable, usable from `niri msg
  action`) vs a `Request`; the listing and event.
- A "below the focused tile" value for `column-insertion-position`, for both
  moves and new windows.
- Docs: `docs/wiki` pages for the IPC and the new properties.
