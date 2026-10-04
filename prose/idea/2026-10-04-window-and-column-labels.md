# Idea: labels on windows and columns

Status: **idea**. Written 2026-10-04, against `ac98b635`. Describes the
feature as the user sees it. How to implement it is deliberately left out.

## Problem

Many windows look alike: a row of terminals, several browser windows, two
copies of the same editor. You can't tell at a glance which one is the
production shell, which one belongs to which project, or which one runs the
agent. The title bar (where there is one) is small grey text, and its colours
belong to the application's theme. kitty's titlebar colour, for example, is
reset by its automatic light/dark theme switching.

What is wanted is a **compositor-drawn, glanceable identity marker**: a
coloured strip, optionally with text, attached to a window or a column, which:

- works the same for every application, whoever draws the decorations;
- is independent of application themes;
- can be set **programmatically and dynamically**, also by a program running
  inside the window (a shell, an ssh session, an agent).

Today's substitutes:

- `niro-widget label` / `sep` (niro repo, `widgets/`): separate windows placed
  next to the window they describe. There is no real association. The label
  sits wherever it was put, and the user can move it anywhere.
  `prose/request/2026-09-25-open-window-into-focused-column.md` describes how
  it joins a column after the fact, and the races involved.
- Window rules matching on title (border/focus-ring colours). This is the
  fallback: it works, but titles are rewritten constantly by shells and
  applications, so it is fragile, and it can only recolour existing
  decorations, not add text.

## The concept

One primitive, the **label**: a strip along one edge of a target, with a
colour and optional text.

| Property | Values |
|---|---|
| target | a **window** or a **column** |
| side | `top`, `bottom`, `left`, `right` |
| key | a name chosen by whoever sets the label (`project`, `ssh`, …) |
| colour | the strip's colour |
| text | optional |

### Placement

Labels sit **inside the focus ring**, as part of the tile. A column label is
**outermost**: it spans the whole column, outside its windows' labels.

```
 focus ring
 ┌──────────────────────────────┐
 │ ███ column label (top) ████  │   spans the column
 │ ┌──────────────────────────┐ │
 │ │▓ window label (top)  ▓▓▓ │ │   per window
 │ │                          │ │
 │ │      window content      │ │
 │ │                          │ │
 │ └──────────────────────────┘ │
 └──────────────────────────────┘
```

A label takes space from the window, the way a border does. So adding or
removing a label resizes the window, but changing its colour or text does not.

### Several labels, melded along an edge

A target can carry several labels, each identified by its **key**. Labels on
the same edge **meld** into one strip: they split it lengthwise, and the strip
does not get thicker as labels are added. Its thickness is that of its
thickest label (text height, or a minimum for colour-only labels).

```
┌──────────────────────────────┐
│▓ sunstone ▓▓▓▓▓▓│░ prod ░░░░░│   two labels melded into one top strip
│█                             │
│█                             │   a colour-only label on the left
│█                             │
└──────────────────────────────┘
```

Keys let independent sources share a window without overwriting each other:
project tooling owns `project`, the ssh wrapper owns `ssh`, and each sets and
clears only its own label.

Along a shared edge, labels have a stable order (by key, or by an explicit
priority). Labels with text take the room their text needs, colour-only labels
a small fixed block, and the remainder is shared out.

### Text on vertical edges

How text runs on the `left` and `right` sides is **configurable**: stacked
letters (as `niro-widget sep` does) or rotated text.

### Focus

Labels of unfocused windows are drawn with a **configurable colour
transformation**: slightly dimmed, desaturated, or similar. This keeps the
colour recognisable while still showing which window has focus, the way the
border's active/inactive colours do.

### Tabbed columns

In a tabbed column, the labels of **all** the column's windows are stacked
together on the top edge (side configurable). They meld into one strip like
any other labels on an edge, which turns that strip into a tab bar: one
segment per tab, carrying each window's identity.

- They **replace** niri's tab indicator rather than sitting next to it.
  Otherwise there would be two tab bars, one inside the focus ring and one
  outside.
- Clicking a segment switches to that tab.

## Setting labels

- **Config (window rules):** static defaults, e.g. by app-id or title. The
  title match covers what the title-rule fallback does today, with text.
- **IPC, by id and key:** set, update and clear a label on a specific window or
  column at runtime. Roughly:

  ```
  niri msg action set-window-label --id 42 --key ssh --side top --color red "prod"
  niri msg action unset-window-label --id 42 --key ssh
  niri msg action set-column-label --id 42 --key project --side top "sunstone"
  ```

  (`set-column-label` takes the id of any window in the column, the way
  column actions do today.)
- **Precedence:** a label set over IPC overrides a rule-provided label with the
  same key.

Labels and their state are visible over IPC (`niri msg windows`), so tools such
as niro's window palette can show them too.

## Bridging from inside a terminal: kitty

The hard part of "a program inside the window sets its own label" is that the
program does not know which niri window it is in. The terminal does. kitty
already has the pieces:

- **User variables**: a program sets them with an escape sequence (`OSC 1337
  SetUserVar`), so it works over ssh, in containers and under sudo, with no
  sockets or environment variables. `kitten @ set-user-vars` does the same from
  outside.
- **Watchers**: Python scripts in the kitty config that get an
  `on_set_user_var` callback.

A watcher can turn, say, user variables `label_ssh=red:prod` into
`set-window-label --key ssh …` on the right niri window, with the variable name
as the key. This needs no kitty patch.

The remaining gap is mapping a kitty OS window to its niri window id. Process
id plus title is ambiguous, because one kitty process often owns many OS
windows. Correlating focus events (kitty sees an OS window gain focus and asks
niri for the focused window) is ugly but works. The user does not use kitty
tabs or splits, so one kitty window is one niri window and nothing more is
needed. If niri ever accepts a client-provided tag
(`prose/idea/2026-09-25-widget-windows.md`, direction 3), the mapping becomes
exact.

The same pattern fits other sources: a shell prompt hook, an ssh wrapper
colouring production hosts, niro marking windows by project (cf. niro
`prose/idea/active-project-palette.md` and the "per workspace color" backlog
entry).

## Relation to other notes

- `prose/idea/2026-09-25-widget-windows.md`: its "column decorations" middle
  ground (`set-column-label`, drawn like the tab indicator) is this idea,
  generalised to windows, all four sides, colour-only labels and several
  labels per target.
- `prose/request/2026-09-25-exclude-window-from-tabs.md` rejected "rendering
  the label as a column decoration" for **column headings**, to keep client
  rendering and the shared widget code. This idea is about **identity
  markers** instead, where being part of the window matters more. The widget
  windows remain useful as layout objects (separators, section headings).
- `prose/idea/2026-09-28-minimize-to-title-strip.md`: a collapsed column is
  also a niri-drawn strip with text. A collapsed column showing its labels'
  colours would be a natural combination.

## Open questions

- **Tab segments with several labels:** in a tabbed column, does a window with
  several labels show them all melded inside its tab segment, or only the
  first by order?
- **Interaction with the border:** does a label replace the border on its edge,
  or sit inside it?
- **Fullscreen and maximized windows:** keep labels, hide them, or make it
  configurable?
- **Floating windows:** same as tiled, presumably, but they have no column
  label.
- **Lifetime:** do IPC-set labels survive a window moving to another
  workspace or monitor (presumably yes, they belong to the window), and
  config reloads (presumably yes, unlike rule-provided ones)?
- **Overview and screencasts:** are labels drawn there, and in the window
  picker?
- **Interaction:** besides tab switching, do labels do anything on click
  (focus, drag the window like a title bar)?
