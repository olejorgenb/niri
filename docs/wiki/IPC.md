You can communicate with the running niri instance over an IPC socket.
Check `niri msg --help` for available commands.

The `--json` flag prints the response in JSON, rather than formatted.
For example, `niri msg --json outputs`.

> [!TIP]
> If you're getting parsing errors from `niri msg` after upgrading niri, make sure that you've restarted niri itself.
> You might be trying to run a newer `niri msg` against an older `niri` compositor.

### Event Stream

<sup>Since: 0.1.9</sup>

While most niri IPC requests return a single response, the event stream request will make niri continuously stream events into the IPC connection until it is closed.
This is useful for implementing various bars and indicators that update as soon as something happens, without continuous polling.

The event stream IPC is designed to give you the complete current state up-front, then follow up with updates to that state.
This way, your state can never "desync" from niri, and you don't need to make any other IPC information requests.

Where reasonable, event stream state updates are atomic, though this is not always the case.
For example, a window may end up with a workspace id for a workspace that had already been removed.
This can happen if the corresponding workspaces-changed event arrives before the corresponding window-changed event.

To get a taste of the events, run `niri msg event-stream`.
Though, this is more of a debug function than anything.
You can get raw events from `niri msg --json event-stream`, or by connecting to the niri socket and requesting an event stream manually.

You can find the full list of events along with documentation [here](https://niri-wm.github.io/niri/niri_ipc/enum.Event.html).

### Programmatic Access

`niri msg --json` is a thin wrapper over writing and reading to a socket.
When implementing more complex scripts and modules, you're encouraged to access the socket directly.

Connect to the UNIX domain socket located at `$NIRI_SOCKET` in the filesystem.
Write your request encoded in JSON on a single line, followed by a newline character, or by flushing and shutting down the write end of the connection.
Read the reply as JSON, also on a single line.

You can use `socat` to test communicating with niri directly:

```sh
$ socat STDIO "$NIRI_SOCKET"
"FocusedWindow"
{"Ok":{"FocusedWindow":{"id":12,"title":"t socat STDIO /run/u ~","app_id":"Alacritty","workspace_id":6,"is_focused":true}}}
```

The reply is an `Ok` or an `Err` wrapping the same JSON object as you get from `niri msg --json`.

For more complex requests, you can use `socat` to find how `niri msg` formats them:

```sh
$ socat STDIO UNIX-LISTEN:temp.sock
# then, in a different terminal:
$ env NIRI_SOCKET=./temp.sock niri msg action focus-workspace 2
# then, look in the socat terminal:
{"Action":{"FocusWorkspace":{"reference":{"Index":2}}}}
```

You can find all available requests and response types in the [niri-ipc sub-crate documentation](https://niri-wm.github.io/niri/niri_ipc/).

### Window Labels

Labels are colored strips, optionally with text, that niri draws along an edge of a window.
They work the same for every application and don't depend on its theme, so they make good glanceable identity markers: which terminal is the production shell, which window belongs to which project.

Labels are set and cleared by key, so several independent tools can label the same window without overwriting each other:

```sh
# Label window 42 with a red "prod" strip along the top.
niri msg action set-window-label --id 42 --key ssh --color red prod

# Add a color-only strip along the bottom of the focused window.
niri msg action set-window-label --key project --side bottom --color "#2e70c8"

# Remove the "ssh" label again.
niri msg action unset-window-label --id 42 --key ssh
```

Without `--id`, the actions apply to the focused window.
`--side` is `top` (the default), `bottom`, `left` or `right`.
`--color` takes the same color syntax as the config, for example `red` or `#ff000080`.
Setting a label with an existing key replaces it.

Labels on the same edge meld into one strip, ordered by `--priority` (ascending, default 0), then by key.
Labels with text take the width of their text, labels without text a small block, and the rest of the edge is shared out equally.

Labels take space from the window, so adding a label to a tiled window asks it to shrink, and the tile keeps its size.
A floating window keeps its size, and its tile grows outward.
See the [`labels` layout section](./Configuration:-Layout.md#labels) for strip thickness, font and the look of unfocused windows.

Labels belong to the window: they move with it and survive config reloads.
`niri msg windows` and the `labels` field of windows in the event stream show the labels of each window, including those from window rules.

Labels can also come from the [`label` window rule](./Configuration:-Window-Rules.md#label).
A label set over IPC overrides a rule label with the same key, and unsetting it brings the rule label back.

#### Column Labels

Columns can carry labels too, with the same options.
A column label spans the whole column, outside its windows, their borders and the tab indicator:

```sh
# Label the column of window 42 with a blue "sunstone" strip along the top.
niri msg action set-column-label --id 42 --key project --color "#2e70c8" sunstone

niri msg action unset-column-label --id 42 --key project
```

`--id` takes any window in the column; without it, the actions apply to the focused window's column.
Floating windows have no column, so the actions do nothing for them.

Column labels take space from the column's windows: a top or bottom label makes them shorter, and a left or right label narrows them (or widens a column with a fixed width).
They are hidden while the column is fullscreen, maximized or collapsed.
Clicking a column label focuses the column.

Column labels belong to the column and move with it.
A window that leaves the column alone (for example, moved to another workspace) takes the column's labels to its new column; a window that leaves a column with other windows in it, or that joins an existing column, doesn't.
`niri msg windows` and the `column_labels` field of windows in the event stream show the labels of each window's column.

### Dynamic Window Rules

Window rules can be set and unset at runtime by name:

```sh
niri msg action set-window-rule hold-float 'open-floating true'
niri msg action unset-window-rule hold-float
```

A tool that keeps one socket connection open can send these as `{"Action":{"SetWindowRule":{"name":"hold-float","rule":"open-floating true","oneshot":false}}}` and `{"Action":{"UnsetWindowRule":{"name":"hold-float"}}}`.
Since rules last until unset, a tool should unset its rule names when it starts, in case an earlier run exited without cleaning up.

See [Dynamic Window Rules](./Configuration:-Window-Rules.md#dynamic-window-rules) for how they combine with config rules.

### Backwards Compatibility

The JSON output *should* remain stable, as in:

- existing fields and enum variants should not be renamed
- non-optional existing fields should not be removed

However, new fields and enum variants will be added, so you should handle unknown fields or variants gracefully where reasonable.

The formatted/human-readable output (i.e. without `--json` flag) is **not** considered stable.
Please prefer the JSON output for scripts, since I reserve the right to make any changes to the human-readable output.

The `niri-ipc` sub-crate (like other niri sub-crates) is *not* API-stable in terms of the Rust semver; rather, it follows the version of niri itself.
In particular, new struct fields and enum variants will be added.
