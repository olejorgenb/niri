# Idea: hand a spawned program its window id up front

Status: **idea**. Written 2026-12-05, against `dc89d53d` (`piri-v26.04`).
From a niro/system discussion session. Describes the feature and what it
needs; how to implement it is left to a plan.

## Problem

A process inside a window wants to know *which* niri window it is in. The
driving case is the shell: shell history (`~/config/zsh`: history-keeper,
zsh-histdb) records cwd, command, timing, but no window, so niro's window
history and the shell history can't be joined. The same question comes up
for agent sessions (agent-status) and for quest attribution in niro.

Today's answers fall short:

- **Titles** -- rejected as a data channel (too hacky).
- **Focused window at launch** (agent-status's `run`) -- works when the user
  just typed into the terminal; wrong for terminals spawned in the background.
- **pid matching** -- kitty and ghostty can run several OS windows in one
  process (agent-status: "Rejected: kitty's ids", `prose/design/tracking.md`).
- **Put the window id in the env at spawn** -- impossible today: the id
  doesn't exist yet. kitty creates its OS window, then forks the shell
  (`startup_first_child`, `kitty/boss.py`), and only after that renders the
  first frame; niri assigns the id when the window **maps**
  (`MappedId::next()`, `src/window/mapped.rs`). The shell's env is fixed
  before niri has an id to give.

## Idea

**Reserve the id at spawn time**, export it, and assign it when the spawned
program's first window maps:

1. On `spawn`, before exec: `R = MAPPED_ID_COUNTER.next()`, set
   `NIRI_WINDOW_ID=R` in the child env, remember `spawn ▶ R`.
2. When a window maps: if its client belongs to a spawn with an unclaimed
   reservation, use `R` instead of `MappedId::next()`.
3. A reservation expires when the spawn is gone (scope empty / process
   exited). Unused ids just leave a gap; the counter is u64.

The terminal passes unknown env vars through, so the shell inherits
`NIRI_WINDOW_ID` and knows its window at fork time, with no lookup.

## What niri already has

- **Client pid per window.** Wayland gives the compositor the client's
  credentials (`SO_PEERCRED`); niri stores them on the mapped window
  (`get_credentials_for_surface`, `src/window/mapped.rs`; `pid` in IPC).
- **The spawned process's real pid, and a scope.** With the `systemd`
  feature (default), spawning double-forks, the intermediate child sends the
  grandchild pid back through a pipe, and niri puts it in a **transient
  systemd scope** (`src/utils/spawning.rs`). Matching "does this client
  belong to spawn S" can then use cgroup membership (`/proc/<pid>/cgroup`):
  inherited by all descendants, survives wrapper scripts, double forks and
  reparenting. Better than pid equality or an ancestry walk.
- **Activation tokens at spawn** (`XDG_ACTIVATION_TOKEN`,
  `DESKTOP_STARTUP_ID`, same file). Relevant for the fallback below.

## Limits

- **The env var means "the first window of this launch".** Env belongs to a
  process tree, ids to surfaces. A process that opens *more* windows passes
  the same var to all their children: a new kitty OS window opened from inside
  kitty (not a new niri spawn) starts its shell with the first window's id,
  and no pid/cgroup check can tell, since it is the same process. Fixing this
  needs the terminal (e.g. kitty overriding the var for later OS windows).
  Tabs/splits are fine: same niri window.
- **Single-instance / daemon programs.** The window's client is the daemon,
  in its own (older) scope, not the new spawn's: falls back to a normal id.
  Covering these needs the token route: the spawn's activation token is
  redeemed against the specific new surface (niro `prose/spec/project.md` §5
  rung 2; niro focus-on-open §12 `RequestActivationToken`).
- **Spawns that don't go through niri** (e.g. niro's own `subprocess`
  spawns, shells started by hand). Would need an IPC action: "spawn this for
  me", or "reserve an id for this pid/scope".

## To check

- Does anything assume window ids increase in map order (MRU, window picker,
  IPC consumers)? A reserved id can be assigned after higher ones.
- Without the `systemd` feature niri knows only the intermediate pid (which
  exits). An ancestry walk would be the fallback there.
- Var name: `NIRI_WINDOW_ID` claims more than it guarantees (see first
  limit). Something like `NIRI_SPAWN_WINDOW_ID` is more honest.
- Upstreamable? It is generic, but the multi-window caveat may be an
  objection.

## Related

- `prose/idea/2026-10-15-window-properties.md` -- generic per-window
  key=value store; this idea gives a process the id it would set properties
  on.
- An alternative with a smaller core change: a *launch id* in the env at
  spawn, matched to the window at map time and looked up by the shell later
  over IPC. No change to id allocation, but every consumer needs a lookup.
